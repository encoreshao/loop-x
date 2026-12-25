//! The Insights hub (`/insights`: analytics, cost, budget, memory) and the
//! Harness hub (`/harness`: gates, audit): `_analytics_body`,
//! `_cost_body`, `_budget_body`, `_gates_body` and `_audit_body` of
//! `bin/web/dashboard_server.py`; the Memory view lives in `memory.rs`, which also owns
//! the only POST routes under this hub (`/insights/memory/...`) and shows their results
//! through its own whitelisted `notice` codes. The flash query parameter is ignored by
//! every view.

use crate::ui::badge::default_badge;
use crate::ui::consts;
use crate::ui::hub::{hub_by_key, render_hub_page};
use crate::ui::icons as glyphs;
use crate::ui::pyfmt::{self, escape};
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use loopx_core::{
    budget, cost, events, gate_stats, health, learning, ledger, loop_audit, loop_serialize,
    metrics, pydumps,
};
use serde_json::Value;
use std::path::Path;

pub fn register(r: &mut Registry) {
    r.get("/insights", insights);
    r.get("/harness", harness);
    r.get("/licenses/axe-core/*rest", axe_licence);
}

/// The licences of the axe-core bundled into the binary for the browser check.
fn axe_licence(ctx: &UiCtx) -> UiResponse {
    use loopx_core::a11y::{AXE_LICENSE, AXE_SOURCE, AXE_THIRD_PARTY_LICENSE};
    let body = match ctx.param("rest") {
        "LICENSE.txt" => AXE_LICENSE,
        "LICENSE-3RD-PARTY.txt" => AXE_THIRD_PARTY_LICENSE,
        "SOURCE.txt" => AXE_SOURCE,
        _ => return UiResponse::not_found(ctx.lang),
    };
    UiResponse {
        status: 200,
        headers: vec![
            ("Content-Type".to_string(), "text/plain; charset=utf-8".to_string()),
            ("Cache-Control".to_string(), "public, max-age=86400".to_string()),
        ],
        body: body.as_bytes().to_vec(),
    }
}

fn query_view(ctx: &UiCtx) -> Option<String> {
    ctx.query().first("view").map(str::to_string)
}

/// `int(query["days"][0])`, with a non-int becoming 7, then the page's own
/// `days not in (7, 30, 90)` fallback.
fn query_days(ctx: &UiCtx) -> i64 {
    let days = ctx
        .query()
        .first("days")
        .and_then(|raw| {
            let t = raw.trim();
            let t = t.strip_prefix('+').unwrap_or(t);
            if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
                return None;
            }
            t.parse::<i64>().ok()
        })
        .unwrap_or(7);
    if matches!(days, 7 | 30 | 90) {
        days
    } else {
        7
    }
}

fn insights(ctx: &UiCtx) -> UiResponse {
    let hub = hub_by_key("insights").expect("insights hub");
    let view = query_view(ctx);
    if view.as_deref() == Some("memory") {
        return super::memory::moved(ctx);
    }
    let key = crate::ui::hub::resolve_view(&hub, view.as_deref())
        .key
        .clone();
    let body = match key.as_str() {
        "cost" => cost_body(ctx),
        "budget" => budget_body(ctx),
        _ => analytics_body(ctx),
    };
    UiResponse::html(render_hub_page(
        ctx,
        &hub,
        view.as_deref(),
        &body,
        &default_badge(ctx),
    ))
}

fn harness(ctx: &UiCtx) -> UiResponse {
    let hub = hub_by_key("harness").expect("harness hub");
    let view = query_view(ctx);
    let key = crate::ui::hub::resolve_view(&hub, view.as_deref())
        .key
        .clone();
    let body = match key.as_str() {
        "audit" => audit_body(ctx),
        _ => gates_body(ctx),
    };
    UiResponse::html(render_hub_page(
        ctx,
        &hub,
        view.as_deref(),
        &body,
        &default_badge(ctx),
    ))
}

// ---------------------------------------------------------------- shared bits

pub(super) fn icon(name: &str) -> &'static str {
    consts::ds(name)
}

pub(super) fn n_of(v: &Value) -> String {
    pydumps::py_str(v)
}

pub(super) fn f_of(v: &Value) -> Option<f64> {
    v.as_f64()
}

/// `f"{x:.Nf}"`.
pub(super) fn fixed(x: f64, places: usize) -> String {
    format!("{x:.places$}")
}

fn py_capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars.flat_map(char::to_lowercase)).collect(),
        None => String::new(),
    }
}

/// `_three_state_pill_class`.
fn three_state_pill_class(status: &str) -> &'static str {
    match status.to_lowercase().as_str() {
        "pass" | "ok" => "pill-green",
        "fail" | "exceeded" => "pill-red",
        _ => "pill-grey",
    }
}

/// `_stat_tile_html`: `value` is already-rendered text (not escaped).
fn stat_tile(icon: &str, label: &str, value: &str, tooltip: Option<&str>, detail: Option<&str>) -> String {
    let tooltip_attr = tooltip
        .map(|t| format!(" title=\"{}\"", escape(t)))
        .unwrap_or_default();
    let detail_html = detail
        .filter(|d| !d.is_empty())
        .map(|d| format!("<span class='dash-stat-detail'>{}</span>", escape(d)))
        .unwrap_or_default();
    let icon_svg = glyphs::icon_with(icon, "dash-stat-icon");
    format!(
        "<div class='dash-stat-tile'{tooltip_attr}>\
         {icon_svg}\
         <span class='dash-stat-value'>{value}</span>\
         <span class='dash-stat-label'>{}</span>\
         {detail_html}</div>",
        escape(label)
    )
}

fn na_stat_tile(ctx: &UiCtx, icon: &str, label: &str, reason: &str) -> String {
    let icon_svg = glyphs::icon_with(icon, "dash-stat-icon");
    format!(
        "<div class='dash-stat-tile' title=\"{}\">\
         {icon_svg}\
         <span class='dash-stat-value'>{}</span>\
         <span class='dash-stat-label'>{}</span></div>",
        escape(reason),
        escape(&ctx.t("N/A")),
        escape(label)
    )
}

pub(super) fn page_title(ctx: &UiCtx, title: &str, subtitle: &str) -> String {
    format!(
        "<div class=\"page-title\">\n<h1>{}</h1>\n<p class=\"subtitle\">{}</p>\n</div>\n",
        escape(&ctx.t(title)),
        escape(&ctx.t(subtitle))
    )
}

fn days_selector(ctx: &UiCtx, prefix: &str, days: i64) -> String {
    [7, 30, 90]
        .iter()
        .map(|n| {
            format!(
                "<a href='/insights?{prefix}days={n}' class=\"{}\">{}</a>",
                if *n == days { "active" } else { "" },
                escape(&ctx.tf("{n}d", &[("n", &n.to_string())]))
            )
        })
        .collect()
}

fn utc_window(ctx: &UiCtx, days: i64) -> (chrono::NaiveDate, String, String) {
    let until = ctx.state.now().date_naive();
    let since = until - chrono::Duration::days(days - 1);
    (until, since.to_string(), until.to_string())
}

// ------------------------------------------------------------------ analytics

const AUTONOMY_PLACEHOLDER_TOOLTIP: &str = "placeholder: currently identical to resolution rate";
const ESCALATION_TOOLTIP: &str = "1 - (escalated / processed) - higher is healthier";
const FIRST_PASS_VERIFICATION_TOOLTIP: &str =
    "currently identical to Verification \u{2014} the automation has no retry behavior yet";

fn health_label(name: &str) -> String {
    match name {
        "escalation" => "Non-escalation".to_string(),
        "cost_efficiency" => "Cost efficiency".to_string(),
        "retry_rate" => "Retry rate".to_string(),
        "learning_effectiveness" => "Learning effectiveness".to_string(),
        other => py_capitalize(other),
    }
}

fn health_detail(ctx: &UiCtx, name: &str, details: &Value) -> Option<String> {
    let value = details.get(name)?.get("value")?.as_f64()?;
    match name {
        "cost_efficiency" => Some(ctx.tf("${usd} per verified issue", &[("usd", &fixed(value, 2))])),
        "retry_rate" => Some(ctx.tf("{pct}% of runs retried", &[("pct", &fixed(value * 100.0, 0))])),
        "learning_effectiveness" => Some(ctx.tf(
            "{points} pts with memory",
            &[("points", &format!("{:+.0}", value * 100.0))],
        )),
        _ => None,
    }
}

fn health_section(ctx: &UiCtx, health: &Value, metrics_report: &Value) -> String {
    let score = f_of(&health["score"]);
    let score_text = score.map_or_else(|| ctx.t("N/A"), |s| format!("{}/100", fixed(s, 0)));
    let mut partial_note = String::new();
    if health["is_partial"].as_bool().unwrap_or(false) {
        let missing: Vec<&str> = health["missing_components"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let text = ctx.tf(
            "Partial score \u{2014} not yet tracked: {missing}",
            &[("missing", &missing.join(", "))],
        );
        partial_note = format!(
            "<p class='analytics-health-note' title=\"{}\">{}</p>",
            escape(health["missing_reason"].as_str().unwrap_or("")),
            escape(&text)
        );
    }
    let placeholder = metrics_report["quality_and_autonomy"]["autonomy_rate_is_placeholder"]
        .as_bool()
        .unwrap_or(false);
    let tiles: String = health["components"]
        .as_object()
        .map(|m| {
            m.iter()
                .map(|(name, value)| {
                    let tooltip = if name == "escalation" {
                        Some(ctx.t(ESCALATION_TOOLTIP))
                    } else if name == "autonomy" && placeholder {
                        Some(ctx.t(AUTONOMY_PLACEHOLDER_TOOLTIP))
                    } else {
                        None
                    };
                    let value_text = f_of(value).map_or_else(|| ctx.t("N/A"), |v| fixed(v, 0));
                    let detail = health_detail(ctx, name, &health["details"]);
                    stat_tile(
                        "check_circle",
                        &ctx.t(&health_label(name)),
                        &value_text,
                        tooltip.as_deref(),
                        detail.as_deref(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    format!(
        "\n<section class=\"card\">\n<div class=\"section-header\">{}<h2>{}</h2></div>\n\
         <p class=\"analytics-health-score\">{score_text}</p>\n{partial_note}\n\
         <div class=\"dash-stats-grid\">{tiles}</div>\n</section>\n",
        icon("_SECTION_ICON_ANALYTICS"),
        escape(&ctx.t("Automation Health"))
    )
}

fn pct1(rate: &Value) -> Option<String> {
    f_of(rate).map(|r| format!("{}%", fixed(r * 100.0, 1)))
}

fn outcomes_section(ctx: &UiCtx, m: &Value) -> String {
    let issue = &m["issue"];
    let qa = &m["quality_and_autonomy"];
    let autonomy_text = pct1(&qa["autonomy_rate"]).unwrap_or_else(|| ctx.t("N/A"));
    let autonomy_tooltip = qa["autonomy_rate_is_placeholder"]
        .as_bool()
        .unwrap_or(false)
        .then(|| ctx.t(AUTONOMY_PLACEHOLDER_TOOLTIP));
    let tiles = [
        stat_tile("history", &ctx.t("Processed"), &n_of(&issue["issues_processed"]), None, None),
        stat_tile("check_circle", &ctx.t("Completed"), &n_of(&issue["issues_completed"]), None, None),
        stat_tile("warning", &ctx.t("Escalated"), &n_of(&issue["issues_escalated"]), None, None),
        stat_tile("error", &ctx.t("Failed"), &n_of(&issue["issues_failed"]), None, None),
        stat_tile("bolt", &ctx.t("Autonomy"), &autonomy_text, autonomy_tooltip.as_deref(), None),
    ]
    .concat();
    format!(
        "\n<section class=\"card\">\n<div class=\"section-header\">{}<h2>{}</h2></div>\n\
         <div class=\"dash-stats-grid\">{tiles}</div>\n</section>\n",
        icon("_SECTION_ICON_ACTIVITY"),
        escape(&ctx.t("Outcomes"))
    )
}

fn quality_section(ctx: &UiCtx, m: &Value) -> String {
    let verification = &m["verification"];
    let qa = &m["quality_and_autonomy"];
    let verification_text = pct1(&verification["verification_pass_rate"]).unwrap_or_else(|| ctx.t("N/A"));
    let first_pass_text =
        pct1(&verification["first_pass_verification_rate"]).unwrap_or_else(|| ctx.t("N/A"));
    let tiles = [
        stat_tile("check_circle", &ctx.t("Verification"), &verification_text, None, None),
        stat_tile(
            "check_circle",
            &ctx.t("First-pass verification"),
            &first_pass_text,
            Some(&ctx.t(FIRST_PASS_VERIFICATION_TOOLTIP)),
            None,
        ),
        na_stat_tile(
            ctx,
            "merge",
            &ctx.t("First-pass MR"),
            &ctx.t("needs Phase 10 human-review data, not built yet"),
        ),
        na_stat_tile(
            ctx,
            "history",
            &ctx.t("Retry rate"),
            qa["retry_rate_unavailable_reason"].as_str().unwrap_or(""),
        ),
        na_stat_tile(
            ctx,
            "error",
            &ctx.t("Regression"),
            &ctx.t("not defined by any sprint built so far"),
        ),
    ]
    .concat();
    format!(
        "\n<section class=\"card\">\n<div class=\"section-header\">{}<h2>{}</h2></div>\n\
         <div class=\"dash-stats-grid\">{tiles}</div>\n</section>\n",
        icon("_SECTION_ICON_LOGS"),
        escape(&ctx.t("Quality"))
    )
}

fn sorted_count_rows(ctx: &UiCtx, counts: &Value) -> String {
    let mut items: Vec<(&String, &Value)> = counts.as_object().map(|m| m.iter().collect()).unwrap_or_default();
    items.sort_by(|a, b| a.0.cmp(b.0));
    let rows: String = items
        .iter()
        .map(|(k, v)| format!("<li><span class='k'>{}</span><span>{}</span></li>", escape(k), n_of(v)))
        .collect();
    if rows.is_empty() {
        format!(
            "<li><span class='k'>{}</span><span>-</span></li>",
            escape(&ctx.t("No data"))
        )
    } else {
        rows
    }
}

fn risk_section(ctx: &UiCtx, m: &Value) -> String {
    let c = &m["classification"];
    let mut tiles = stat_tile("check_circle", &ctx.t("Classified"), &n_of(&c["classified_total"]), None, None);
    for level in ["LOW", "MEDIUM", "HIGH", "CRITICAL"] {
        let count = c["by_risk_level"].get(level).map_or_else(|| "0".to_string(), n_of);
        tiles.push_str(&stat_tile("warning", &ctx.t(&py_capitalize(level)), &count, None, None));
    }
    format!(
        "\n<section class=\"card\">\n<div class=\"section-header\">{}<h2>{}</h2></div>\n\
         <div class=\"dash-stats-grid\">{tiles}</div>\n<div class=\"analytics-breakdown-columns\">\n\
         <div><h3>{}</h3><ul class=\"field-list\">{}</ul></div>\n\
         <div><h3>{}</h3><ul class=\"field-list\">{}</ul></div>\n</div>\n</section>\n",
        icon("_SECTION_ICON_RISK"),
        escape(&ctx.t("Risk & Classification")),
        escape(&ctx.t("By type")),
        sorted_count_rows(ctx, &c["by_type"]),
        escape(&ctx.t("By complexity")),
        sorted_count_rows(ctx, &c["by_complexity"])
    )
}

fn failure_section(ctx: &UiCtx, m: &Value) -> String {
    let ft = &m["failure_taxonomy"];
    let tiles = if ft["total"].as_i64().unwrap_or(0) == 0 {
        na_stat_tile(
            ctx,
            "error",
            &ctx.t("Failure breakdown"),
            &ctx.t("no escalations in this window"),
        )
    } else {
        let mut pcts: Vec<(&String, f64)> = ft["by_category_pct"]
            .as_object()
            .map(|o| o.iter().map(|(k, v)| (k, v.as_f64().unwrap_or(0.0))).collect())
            .unwrap_or_default();
        pcts.sort_by(|a, b| (-a.1).partial_cmp(&(-b.1)).unwrap_or(std::cmp::Ordering::Equal));
        let mut out = stat_tile("error", &ctx.t("Escalations"), &n_of(&ft["total"]), None, None);
        for (category, pct) in pcts {
            out.push_str(&stat_tile(
                "error",
                &ctx.t(&py_capitalize(category)),
                &format!("{}%", fixed(pct * 100.0, 1)),
                None,
                None,
            ));
        }
        out
    };
    format!(
        "\n<section class=\"card\">\n<div class=\"section-header\">{}<h2>{}</h2></div>\n\
         <div class=\"dash-stats-grid\">{tiles}</div>\n</section>\n",
        icon("_SECTION_ICON_FAILURE"),
        escape(&ctx.t("Failure Breakdown"))
    )
}

fn learning_section(ctx: &UiCtx, report: &learning::LearningReport) -> String {
    let reuse = report.reuse.to_value();
    let rate = |v: &Value| pct1(v).unwrap_or_else(|| ctx.t("N/A"));
    let tiles = [
        stat_tile("lightbulb", &ctx.t("Lessons created"), &n_of(&reuse["lessons_created"]), None, None),
        stat_tile("lightbulb", &ctx.t("Total reuses"), &n_of(&reuse["total_reuses"]), None, None),
        stat_tile("lightbulb", &ctx.t("Reuse rate"), &rate(&reuse["memory_reuse_rate"]), None, None),
        stat_tile("lightbulb", &ctx.t("Success rate"), &rate(&reuse["memory_success_rate"]), None, None),
        na_stat_tile(
            ctx,
            "lightbulb",
            &ctx.t("Failures prevented"),
            reuse["failures_prevented_reason"].as_str().unwrap_or(""),
        ),
    ]
    .concat();
    format!(
        "\n<section class=\"card\">\n<div class=\"section-header\">{}<h2>{}</h2></div>\n\
         <div class=\"dash-stats-grid\">{tiles}</div>\n</section>\n",
        icon("_SECTION_ICON_MEMORY"),
        escape(&ctx.t("Learning"))
    )
}

fn fmt_trend_value(value: f64, unit: &str) -> String {
    if unit == "$" {
        cost::fmt_money_value(value)
    } else {
        format!("{}%", fixed(value, 1))
    }
}

/// `_trend_line_chart_svg` (default 520x140 size).
fn trend_chart(ctx: &UiCtx, label: &str, points: &[(String, Option<f64>)], unit: &str, note: Option<&str>) -> String {
    let (width, height) = (520.0_f64, 140.0_f64);
    let note_html = note
        .filter(|n| !n.is_empty())
        .map(|n| format!("<p class='trend-chart-note'>{}</p>", escape(n)))
        .unwrap_or_default();
    let values: Vec<f64> = points.iter().filter_map(|(_, v)| *v).collect();
    if values.is_empty() {
        return format!(
            "<div class='trend-chart trend-chart-empty'><p class='trend-chart-title'>{}</p>{note_html}<p>{}</p></div>",
            escape(label),
            escape(&ctx.t("no data in this window"))
        );
    }
    let (pad_left, pad_right, pad_top, pad_bottom) = (8.0, 8.0, 12.0, 12.0);
    let plot_w = width - pad_left - pad_right;
    let plot_h = height - pad_top - pad_bottom;
    let max_value = values.iter().cloned().fold(f64::MIN, f64::max);
    let (mut v_min, mut v_max) = if unit == "%" { (0.0, 100.0) } else { (0.0, max_value) };
    if v_min == v_max {
        v_min -= 1.0;
        v_max += 1.0;
    }
    let n = points.len();
    let x_at = |i: usize| {
        pad_left + if n > 1 { plot_w * i as f64 / (n - 1) as f64 } else { plot_w / 2.0 }
    };
    let y_at = |v: f64| pad_top + plot_h - ((v - v_min) / (v_max - v_min) * plot_h);

    let mut segments: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut current: Vec<(f64, f64)> = Vec::new();
    for (i, (_, v)) in points.iter().enumerate() {
        match v {
            None => {
                if !current.is_empty() {
                    segments.push(std::mem::take(&mut current));
                }
            }
            Some(v) => current.push((x_at(i), y_at(*v))),
        }
    }
    if !current.is_empty() {
        segments.push(current);
    }
    let polylines: String = segments
        .iter()
        .map(|seg| {
            format!(
                "<polyline points='{}' fill='none' stroke='var(--md-primary)' stroke-width='2' \
                 stroke-linecap='round' stroke-linejoin='round' />",
                seg.iter()
                    .map(|(x, y)| format!("{x:.1},{y:.1}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            )
        })
        .collect();
    let dots: String = points
        .iter()
        .enumerate()
        .filter_map(|(i, (date_label, v))| {
            v.map(|v| {
                format!(
                    "<circle cx='{:.1}' cy='{:.1}' r='3' fill='var(--md-primary)'><title>{}: {}</title></circle>",
                    x_at(i),
                    y_at(v),
                    escape(date_label),
                    fmt_trend_value(v, unit)
                )
            })
        })
        .collect();
    let baseline_y = pad_top + plot_h;
    let axis = format!(
        "<line x1='{}' y1='{}' x2='{}' y2='{}' stroke='var(--md-outline-variant)' stroke-width='1' />",
        pad_left as i64,
        baseline_y as i64,
        (width - pad_right) as i64,
        baseline_y as i64
    );
    let max_label = if unit == "$" {
        format!(
            "<p class='trend-chart-note'>{}</p>",
            escape(&ctx.tf("max: {value}", &[("value", &fmt_trend_value(max_value, unit))]))
        )
    } else {
        String::new()
    };
    let aria = ctx.tf("{label} trend", &[("label", label)]);
    format!(
        "<div class='trend-chart'><p class='trend-chart-title'>{}</p>{note_html}{max_label}\
         <svg viewBox='0 0 {} {}' width='100%' height='{}' role='img' aria-label='{}'>{axis}{polylines}{dots}</svg></div>",
        escape(label),
        width as i64,
        height as i64,
        height as i64,
        escape(&aria)
    )
}

fn trend_section(ctx: &UiCtx, days: i64, today: chrono::NaiveDate, window: &[Value]) -> String {
    let bucket_days = if days <= 7 { 1 } else { 7 };
    let reports = metrics::bucketed_reports(
        Some(&ctx.state.events_dir),
        days,
        bucket_days,
        Some(window),
        today,
    );
    let label_of = |r: &metrics::Report| {
        let (s, u) = (
            r.since_date.clone().unwrap_or_default(),
            r.until_date.clone().unwrap_or_default(),
        );
        if s == u {
            s
        } else {
            format!("{s}\u{2013}{u}")
        }
    };
    let pct = |rate: Option<f64>| rate.map(|r| r * 100.0);
    let autonomy: Vec<_> = reports
        .iter()
        .map(|r| (label_of(r), pct(r.quality_and_autonomy.autonomy_rate)))
        .collect();
    let resolution: Vec<_> = reports
        .iter()
        .map(|r| (label_of(r), pct(r.quality_and_autonomy.resolution_rate)))
        .collect();
    let verification: Vec<_> = reports
        .iter()
        .map(|r| (label_of(r), pct(r.verification.verification_pass_rate)))
        .collect();
    let cost_points: Vec<_> = reports
        .iter()
        .map(|r| {
            let (s, u) = (r.since_date.as_deref(), r.until_date.as_deref());
            let slice = events::filter_by_date(window.to_vec(), s, u);
            let report = cost::build_cost_report(Some(&ctx.state.events_dir), s, u, Some(&slice));
            (label_of(r), report.cost.cost_per_resolution)
        })
        .collect();
    let note = (!reports.is_empty()).then(|| ctx.t(AUTONOMY_PLACEHOLDER_TOOLTIP));
    let charts = [
        trend_chart(ctx, &ctx.t("Autonomy rate"), &autonomy, "%", note.as_deref()),
        trend_chart(ctx, &ctx.t("Resolution rate"), &resolution, "%", None),
        trend_chart(ctx, &ctx.t("Verification pass rate"), &verification, "%", None),
        trend_chart(ctx, &ctx.t("Cost per resolution"), &cost_points, "$", None),
        format!(
            "<div class='trend-chart trend-chart-empty'><p class='trend-chart-title'>{}</p><p>{}</p></div>",
            escape(&ctx.t("MR acceptance")),
            escape(&ctx.t("Not yet tracked \u{2014} needs Phase 10 human-review data."))
        ),
    ]
    .concat();
    format!(
        "\n<section class=\"card\">\n<div class=\"section-header\">{}<h2>{}</h2></div>\n\
         <div class=\"trend-charts-grid\">{charts}</div>\n</section>\n",
        icon("_SECTION_ICON_ANALYTICS"),
        escape(&ctx.t("Trend"))
    )
}

fn analytics_body(ctx: &UiCtx) -> String {
    let days = query_days(ctx);
    let (today, since, until) = utc_window(ctx, days);
    let dir = &ctx.state.events_dir;
    let window = events::iter_events(Some(dir), Some(&since), Some(&until));
    let metrics_report = metrics::build_report(Some(dir), Some(&since), Some(&until), None, Some(&window));
    let learning_report =
        learning::build_learning_report(Some(dir), Some(&since), Some(&until), None, Some(&window));
    let runs = ledger::iter_runs(&ledger::RunQuery {
        days: None,
        loop_name: None,
        events_dir: Some(dir),
        since_date: Some(&since),
        until_date: Some(&until),
    });
    let outcomes = learning::memory_outcomes(&window);
    let health_report =
        health::compute_health_score(&metrics_report, Some(&runs), Some(&outcomes)).to_value();
    let metrics_value = metrics_report.to_value();
    format!(
        "\n{}\n<div class=\"analytics-days-selector\">{}</div>\n\n<div class=\"analytics-sections\">\n\
         {}\n{}\n{}\n{}\n{}\n{}\n{}\n</div>\n",
        page_title(ctx, "Analytics", "How the automation is performing - no logs required."),
        days_selector(ctx, "", days),
        health_section(ctx, &health_report, &metrics_value),
        outcomes_section(ctx, &metrics_value),
        quality_section(ctx, &metrics_value),
        risk_section(ctx, &metrics_value),
        failure_section(ctx, &metrics_value),
        learning_section(ctx, &learning_report),
        trend_section(ctx, days, today, &window)
    )
}

// ----------------------------------------------------------------------- cost

fn cost_body(ctx: &UiCtx) -> String {
    let days = query_days(ctx);
    let (_, since, until) = utc_window(ctx, days);
    let dir = &ctx.state.events_dir;
    let report = cost::build_cost_report(Some(dir), Some(&since), Some(&until), None).cost;
    let runs = ledger::iter_runs(&ledger::RunQuery {
        days: None,
        loop_name: None,
        events_dir: Some(dir),
        since_date: None,
        until_date: None,
    });
    let summary = loop_serialize::summarize_run_costs(Some(&runs));

    let money = |v: Option<f64>| v.map_or_else(|| ctx.t("N/A"), cost::fmt_money_value);
    let tiles = [
        stat_tile("smart_toy", &ctx.t("AI cost"), &cost::fmt_money_value(report.total_cost_usd), None, None),
        stat_tile("smart_toy", &ctx.t("Cost / issue"), &money(report.cost_per_issue), None, None),
        stat_tile("smart_toy", &ctx.t("Cost / resolution"), &money(report.cost_per_resolution), None, None),
    ]
    .concat();
    let cost_section = format!(
        "\n<section class=\"card\">\n<div class=\"section-header\">{}<h2>{}</h2></div>\n\
         <div class=\"dash-stats-grid\">{tiles}</div>\n</section>\n",
        icon("_SECTION_ICON_AI_CLI"),
        escape(&ctx.t("Cost"))
    );
    let tokens = |t: Option<f64>| {
        t.map_or_else(
            || ctx.t("N/A"),
            |t| ctx.tf("{n} tokens", &[("n", &cost::fmt_count(t.round() as i64))]),
        )
    };
    let percent = |r: Option<f64>| r.map_or_else(|| ctx.t("N/A"), |r| format!("{:.0}%", r * 100.0));
    let context_tiles = [
        stat_tile(
            "smart_toy",
            &ctx.t("Context per run"),
            &tokens(report.context_per_run),
            Some(&ctx.t("Average tokens a run sends to the model: the instructions, files and tool results it reads, fresh or from the cache.")),
            None,
        ),
        stat_tile(
            "smart_toy",
            &ctx.t("Cache hit rate"),
            &percent(report.cache_hit_rate),
            Some(&ctx.t("Share of input read from the prompt cache, which costs a tenth of fresh input.")),
            None,
        ),
        stat_tile(
            "smart_toy",
            &ctx.t("Written to cache"),
            &tokens((report.priced_runs > 0).then(|| report.total_cache_write_tokens as f64 / report.priced_runs as f64)),
            Some(&ctx.t("Average tokens per run written to the prompt cache: context that was new to the cache.")),
            None,
        ),
    ]
    .concat();
    let context_section = format!(
        "\n<section class=\"card\">\n<div class=\"section-header\">{}<h2>{}</h2></div>\n\
         <div class=\"dash-stats-grid\">{context_tiles}</div>\n</section>\n",
        icon("_SECTION_ICON_AI_CLI"),
        escape(&ctx.t("Context"))
    );
    let rt_tiles = [
        stat_tile("loop", &ctx.t("Runs"), &summary.total_runs.to_string(), None, None),
        stat_tile(
            "payments",
            &ctx.t("Estimated cost"),
            &cost::fmt_money_value(summary.total_cost_usd),
            None,
            None,
        ),
        stat_tile("payments", &ctx.t("Cost / run"), &money(summary.cost_per_run_usd), None, None),
    ]
    .concat();
    let runtime_section = format!(
        "\n<section class=\"card\">\n<div class=\"section-header\">{}<h2>{}</h2></div>\n\
         <div class=\"dash-stats-grid\">{rt_tiles}</div>\n</section>\n",
        icon("_SECTION_ICON_COST"),
        escape(&ctx.t("Automation Runtime Cost"))
    );
    format!(
        "\n{}\n<div class=\"analytics-days-selector\">{}</div>\n\n<div class=\"analytics-sections\">\n{cost_section}\n{context_section}\n{runtime_section}\n</div>\n",
        page_title(ctx, "Cost", "What the automation is spending, from both cost sources it tracks."),
        days_selector(ctx, "view=cost&", days)
    )
}

// --------------------------------------------------------------------- budget

fn budget_dimension_tile(ctx: &UiCtx, icon: &str, label: &str, dimension: &Value) -> String {
    let empty = match dimension {
        Value::Null => true,
        Value::Object(o) => o.is_empty(),
        _ => false,
    };
    if empty {
        return String::new();
    }
    let pick = |names: [&str; 3]| -> Value {
        names
            .iter()
            .find_map(|n| dimension.get(*n).cloned())
            .unwrap_or(Value::Null)
    };
    let used = pick(["used", "used_seconds", "used_usd"]);
    let limit = pick(["limit", "limit_seconds", "limit_usd"]);
    let status = dimension.get("status").cloned().unwrap_or_else(|| Value::String(String::new()));
    let status_text = n_of(&status);
    let value = if limit.is_null() {
        ctx.tf("{used} / \u{2014} (no limit configured)", &[("used", &n_of(&used))])
    } else {
        format!("{} / {}", n_of(&used), n_of(&limit))
    };
    let icon_svg = glyphs::icon_with(icon, "dash-stat-icon");
    format!(
        "<div class='dash-stat-tile'>\
         {icon_svg}\
         <span class='dash-stat-value'>{}</span>\
         <span class='dash-stat-label'>{}</span>\
         <span class='pill {}'>{}</span></div>",
        escape(&value),
        escape(label),
        three_state_pill_class(&status_text),
        escape(&status_text)
    )
}

fn rollup_section(ctx: &UiCtx, title: &str, key_header: &str, rows: &[(String, budget::BudgetGroup)]) -> String {
    if rows.is_empty() {
        return format!(
            "\n<section class=\"card\">\n<div class=\"section-header\"><h2>{}</h2></div>\n<p>{}</p>\n</section>\n",
            escape(title),
            escape(&ctx.t("No data yet for this breakdown."))
        );
    }
    let body: String = rows
        .iter()
        .map(|(key, g)| {
            let pills: String = [("ok", g.status_counts.ok), ("warning", g.status_counts.warning), ("exceeded", g.status_counts.exceeded)]
                .iter()
                .filter(|(_, c)| *c > 0)
                .map(|(s, c)| format!("<span class='pill {}'>{s} {c}</span>", three_state_pill_class(s)))
                .collect();
            format!(
                "<tr><td>{}</td><td>{}</td><td>${}</td><td class='pill-row'>{pills}</td></tr>",
                escape(key),
                g.runs,
                fixed(g.cost_used_usd, 2)
            )
        })
        .collect();
    format!(
        "\n<section class=\"card\">\n<div class=\"section-header\"><h2>{}</h2></div>\n\
         <div class='table-wrap'><table class='daemons'>\n\
         <thead><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr></thead>\n\
         <tbody>{body}</tbody>\n</table></div>\n</section>\n",
        escape(title),
        escape(key_header),
        escape(&ctx.t("Runs")),
        escape(&ctx.t("Cost")),
        escape(&ctx.t("Status"))
    )
}

fn budget_body(ctx: &UiCtx) -> String {
    let runs_dir = ctx.state.repo_root.join("outputs").join("loop-runs");
    let mut with_budget: Vec<(Value, Value)> = Vec::new();
    for path in loop_serialize::list_results(Some(&runs_dir)).into_iter().rev() {
        let Ok(data) = loop_serialize::read_result(&path) else {
            continue;
        };
        let Some(last) = data.get("iterations").and_then(Value::as_array).and_then(|a| a.last()) else {
            continue;
        };
        let budget = last.get("budget").cloned().unwrap_or(Value::Null);
        let empty = match &budget {
            Value::Null => true,
            Value::Object(o) => o.is_empty(),
            _ => false,
        };
        if empty {
            continue;
        }
        with_budget.push((data.clone(), budget));
    }
    let heading = page_title(ctx, "Budget", "Budget usage for every recorded LoopRuntime run, most recent first.");
    if with_budget.is_empty() {
        return format!(
            "\n{heading}<div class=\"grid\"><section class=\"card\">\n<p>{}</p>\n</section></div>\n",
            ctx.tf(
                "No runs yet - run {command} to produce one.",
                &[("command", "<code>loopx loop exec &lt;loop.yaml&gt;</code>")]
            )
        );
    }

    let ledger_runs = ledger::iter_runs(&ledger::RunQuery {
        days: None,
        loop_name: None,
        events_dir: Some(&ctx.state.events_dir),
        since_date: None,
        until_date: None,
    });
    let budget_runs: Vec<budget::BudgetRun> = ledger_runs
        .iter()
        .filter_map(|r| {
            Some(budget::BudgetRun {
                loop_name: r.loop_name.clone()?,
                run_id: r.run_id.clone()?,
                has_result: r.has_result,
                has_iterations: !r.iterations.is_empty(),
                budget_overall: r.budget_overall.as_deref().and_then(budget::BudgetStatus::parse),
                total_cost_usd: r.total_cost_usd,
            })
        })
        .collect();
    let by_loop: Vec<_> = budget::summarize_by_loop(&budget_runs)
        .into_iter()
        .map(|s| (s.definition_name, s.group))
        .collect();
    let by_time = |granularity: &str, limit: usize| -> Vec<(String, budget::BudgetGroup)> {
        budget::summarize_by_time(&budget_runs, granularity, Some(limit))
            .unwrap_or_default()
            .into_iter()
            .map(|s| (s.bucket, s.group))
            .collect()
    };
    let rollups = [
        rollup_section(ctx, &ctx.t("By automation"), &ctx.t("Automation"), &by_loop),
        rollup_section(ctx, &ctx.t("By day"), &ctx.t("Day"), &by_time("day", 14)),
        rollup_section(ctx, &ctx.t("By week"), &ctx.t("Week"), &by_time("week", 8)),
        rollup_section(ctx, &ctx.t("By month"), &ctx.t("Month"), &by_time("month", 6)),
    ]
    .concat();

    let rows: String = with_budget
        .iter()
        .map(|(data, budget)| {
            let run_id = data["run_id"].as_str().unwrap_or("");
            let overall = budget.get("overall").map_or_else(String::new, n_of);
            let tiles = [
                budget_dimension_tile(ctx, "loop", &ctx.t("Iterations"), &budget["iterations"]),
                budget_dimension_tile(ctx, "history", &ctx.t("Runtime (s)"), &budget["runtime"]),
                budget_dimension_tile(ctx, "payments", &ctx.t("Cost ($)"), &budget["cost"]),
            ]
            .concat();
            format!(
                "\n<section class=\"card\">\n<div class=\"history-entry-header\">\n\
                 <a href='/loop-runs/{}'><strong>{}</strong></a>\n\
                 <div class='pill-row'><span class='pill {}'>{}</span></div>\n</div>\n\
                 <p class='history-entry-overview'>run_id: {}</p>\n\
                 <div class=\"dash-stats-grid\">{tiles}</div>\n</section>\n",
                pyfmt::quote(run_id, "/"),
                escape(data["definition_name"].as_str().unwrap_or("")),
                three_state_pill_class(&overall),
                escape(&overall),
                escape(run_id)
            )
        })
        .collect();
    format!(
        "\n{heading}\n<div class=\"grid\">\n{rollups}\n</div>\n\n<div class=\"page-title\">\n<h2>{}</h2>\n</div>\n\n<div class=\"grid\">\n{rows}\n</div>\n",
        escape(&ctx.t("Runs"))
    )
}

pub(super) fn truthy(v: &Value) -> bool {
    loopx_core::loops_config::py_truthy(v)
}

// --------------------------------------------------------------------- gates

fn loop_yamls(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("loop.yaml"))
        .filter(|p| p.is_file())
        .collect();
    out.sort();
    out
}

fn gate_rate_text(ctx: &UiCtx, rate: Option<f64>) -> String {
    rate.map_or_else(|| ctx.t("N/A"), |r| format!("{}%", fixed(r * 100.0, 0)))
}

fn could_not_run(ctx: &UiCtx, n: i64) -> String {
    if n == 1 {
        ctx.t("1 could not run")
    } else {
        ctx.tf("{n} could not run", &[("n", &n.to_string())])
    }
}

fn gate_tile(icon: &str, value: &str, label: &str, detail: &str) -> String {
    let icon_svg = glyphs::icon_with(icon, "dash-stat-icon");
    format!(
        "<div class='dash-stat-tile'>\
         {icon_svg}\
         <span class='dash-stat-value'>{}</span>\
         <span class='dash-stat-label'>{}</span>\
         <span class='dash-stat-detail'>{}</span></div>",
        escape(value),
        escape(label),
        escape(detail)
    )
}

fn with_errors(ctx: &UiCtx, detail: String, errors: i64) -> String {
    if errors > 0 {
        format!("{detail} \u{00b7} {}", could_not_run(ctx, errors))
    } else {
        detail
    }
}

fn gate_card(title: &str, subtitle: &str, grid: &str, tiles: &str) -> String {
    format!(
        "<section class=\"card\">\n<div class=\"section-header\"><h2>{}</h2></div>\n<p class='section-subtitle'>{}</p>\n<div class=\"dash-stats-grid {grid}\">{tiles}</div>\n</section>\n",
        escape(title),
        escape(subtitle)
    )
}

fn check_name(ctx: &UiCtx, id: &str) -> String {
    match id {
        "project_commands" => ctx.t("Project checks"),
        "ui_check" => ctx.t("Browser check"),
        "perf_check" => ctx.t("Performance check"),
        "agent_review" => ctx.t("Code review"),
        "dependency_audit" => ctx.t("Dependency audit"),
        "security_scan" => ctx.t("Secret scan"),
        "lint" => ctx.t("Lint"),
        "tests" => ctx.t("Tests"),
        other => other.to_string(),
    }
}

fn gates_body(ctx: &UiCtx) -> String {
    let since = (ctx.state.now().date_naive() - chrono::Duration::days(6)).to_string();
    let evs = events::iter_events(Some(&ctx.state.events_dir), Some(&since), None);
    let stats = gate_stats::gate_stats(&evs);
    let total = &stats.total;
    let threshold = (gate_stats::AGREEMENT_THRESHOLD * 100.0) as i64;
    let rate_detail = if total.agreement_rate.is_some() {
        ctx.tf(
            "How often the checks agreed the fix worked. Switch to gate at {threshold}% or more over a week.",
            &[("threshold", &threshold.to_string())],
        )
    } else {
        ctx.t("Only measured while an automation runs in observe mode.")
    };
    let retried_label = ctx.t("Retried \u{2192} passed");
    let dependency_detail = ctx.t("A dependency has a known high or critical vulnerability.");
    let secret_detail = ctx.t("Found a credential or key in the diff.");
    let project_tiles = [
        gate_tile("fact_check", &gate_rate_text(ctx, total.agreement_rate), &ctx.t("Agreement rate"), &rate_detail),
        gate_tile(
            "error",
            &total.gated_blocks.to_string(),
            &ctx.t("Blocked by gate"),
            &ctx.t("Fixes stopped because a blocking check failed."),
        ),
        gate_tile(
            "autorenew",
            &total.retried_then_passed.to_string(),
            &retried_label,
            &ctx.t("Failed the checks first, then passed after the agent tried again."),
        ),
        gate_tile(
            "warning",
            &total.escalated_verification.to_string(),
            &ctx.t("Escalated"),
            &ctx.t("Handed back to you: failed checks, a bad handoff or a merge request that would not open."),
        ),
        gate_tile(
            "visibility",
            &total.review_would_block.to_string(),
            &ctx.t("Review blocked"),
            &with_errors(
                ctx,
                ctx.t("A second agent reviewed the diff and found a blocker or a major bug."),
                total.review_errors,
            ),
        ),
    ]
    .concat();
    let advisory_tiles = [
        gate_tile(
            "space_dashboard",
            &total.ui_would_block.to_string(),
            &ctx.t("Browser check would block"),
            &ctx.t("A page the fix changed failed to load or showed errors."),
        ),
        gate_tile(
            "palette",
            &total.a11y_would_block.to_string(),
            &ctx.t("Accessibility would block"),
            &ctx.t("A changed page gained a new serious accessibility problem."),
        ),
        gate_tile(
            "edit_note",
            &total.ui_undeclared.to_string(),
            &ctx.t("UI fixes without a browser check"),
            &ctx.t("The fix changed UI files but named no pages to check."),
        ),
        gate_tile(
            "extension",
            &total.dependency_would_block.to_string(),
            &ctx.t("Dependency audit would block"),
            &dependency_detail,
        ),
        gate_tile("search", &total.security_would_block.to_string(), &ctx.t("Secret scan would block"), &secret_detail),
    ]
    .concat();
    let human = &stats.human;
    let human_tiles = [
        gate_tile(
            "fact_check",
            &human.mrs_checked.to_string(),
            &ctx.t("MRs checked"),
            &ctx.t("Merge requests assigned to you that MR Review checked."),
        ),
        gate_tile("search", &human.security_would_block.to_string(), &ctx.t("Secret scan would block"), &secret_detail),
        gate_tile(
            "extension",
            &human.dependency_would_block.to_string(),
            &ctx.t("Dependency audit would block"),
            &with_errors(ctx, dependency_detail.clone(), human.errors),
        ),
    ]
    .concat();
    let quality = loopx_core::review::stats::compute(&ctx.state.repo_root.join("outputs").join("loops"));
    let addressed_detail = match quality.addressed_rate() {
        Some(r) => ctx.tf(
            "{pct}% of findings looked fixed by a later commit.",
            &[("pct", &format!("{:.0}", r * 100.0))],
        ),
        None => ctx.t("No findings recorded yet."),
    };
    let quality_tiles = [
        gate_tile(
            "git_pull_request",
            &quality.mrs.to_string(),
            &ctx.t("MRs reviewed"),
            &ctx.t("Merge requests with findings in the review ledger."),
        ),
        gate_tile(
            "fact_check",
            &quality.findings.to_string(),
            &ctx.t("Findings posted"),
            &ctx.t("Drafted as inline notes on those merge requests."),
        ),
        gate_tile("check_circle", &quality.addressed.to_string(), &ctx.t("Looked addressed"), &addressed_detail),
        gate_tile(
            "forum",
            &quality.replied.to_string(),
            &ctx.t("Findings with replies"),
            &ctx.t("Replies feed the weekly learned preferences."),
        ),
    ]
    .concat();
    let rows: String = stats
        .by_project
        .iter()
        .map(|(project, row)| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape(project),
                row.issues,
                escape(&gate_rate_text(ctx, row.agreement_rate)),
                row.gated_blocks,
                row.retried_then_passed,
                row.escalated_verification,
                row.review_would_block,
                row.ui_would_block,
                row.a11y_would_block,
                row.ui_undeclared,
                row.dependency_would_block,
                row.security_would_block
            )
        })
        .collect();
    let table = if rows.is_empty() {
        format!("<p>{}</p>", escape(&ctx.t("No data yet for this breakdown.")))
    } else {
        format!(
            "<div class='table-wrap'><table class='daemons'><thead><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr></thead><tbody>{rows}</tbody></table></div>",
            escape(&ctx.t("Project")),
            escape(&ctx.t("Issues")),
            escape(&ctx.t("Agreement rate")),
            escape(&ctx.t("Blocked by gate")),
            escape(&retried_label),
            escape(&ctx.t("Escalated")),
            escape(&ctx.t("Review blocked")),
            escape(&ctx.t("Browser check would block")),
            escape(&ctx.t("Accessibility would block")),
            escape(&ctx.t("UI fixes without a browser check")),
            escape(&ctx.t("Dependency audit would block")),
            escape(&ctx.t("Secret scan would block"))
        )
    };
    let modes: String = loop_yamls(&ctx.state.repo_root.join("loops"))
        .iter()
        .filter_map(|p| loop_audit::load(p).ok())
        .filter(|(def, _)| !def.verification.required.is_empty())
        .map(|(def, _)| {
            let gate = def.verification.mode == "gate";
            let checks: Vec<String> = def.verification.required.iter().map(|id| check_name(ctx, id)).collect();
            format!(
                "<li><strong>{}</strong> <span class='pill {}'>{}</span> <span class='subtitle'>{}</span></li>",
                escape(&def.name),
                if gate { "pill-green" } else { "pill-grey" },
                escape(&ctx.t(if gate { "gate" } else { "observe" })),
                escape(&checks.join(", "))
            )
        })
        .collect();
    let modes = if modes.is_empty() {
        format!("<p>{}</p>", escape(&ctx.t("No automation declares verification checks.")))
    } else {
        format!("<ul class='plain'>{modes}</ul>")
    };
    format!(
        "\n{}{}{}{}<section class=\"card\">\n<div class=\"section-header\"><h2>{}</h2></div>\n<p class='section-subtitle'>{}</p>\n{table}\n</section>\n\
         <section class=\"card\">\n<div class=\"section-header\"><h2>{}</h2></div>\n<p class='section-subtitle'>{}</p>\n{modes}\n</section>\n",
        page_title(
            ctx,
            "Gates",
            "After an agent says it fixed an issue, LoopX checks the work itself before the merge request opens. Numbers cover the last 7 days."
        ),
        gate_card(
            &ctx.t("Blocking checks"),
            &ctx.t("LoopX re-runs the project's lint and tests, then a second agent reviews the diff. In gate mode a failure sends the fix back to the agent, and to you if it still fails."),
            "gates-grid",
            &project_tiles
        ),
        gate_card(
            &ctx.t("Advisory checks"),
            &ctx.t("These report problems without stopping a merge request. Each number counts issues whose last check would have blocked."),
            "gates-grid",
            &advisory_tiles
        ),
        gate_card(
            &ctx.t("Human merge requests"),
            &ctx.t("The same model-free gates as LoopX fixes, run by MR Review on MRs assigned to you. Advisory: nothing is blocked."),
            "gates-grid gates-grid-wide",
            &human_tiles
        ) + &gate_card(
            &ctx.t("Review quality"),
            &ctx.t("From MR Review's findings ledger, all time: what it raised, what later commits addressed, and what people replied to."),
            "gates-grid",
            &quality_tiles
        ),
        escape(&ctx.t("By project")),
        escape(&ctx.t("The same counts for each project.")),
        escape(&ctx.t("Verification mode")),
        escape(&ctx.t("Observe: the checks run and are recorded, nothing is blocked. Gate: a failed blocking check sends the fix back and stops the merge request. Set it with verification.mode in the automation's loop.yaml."))
    )
}

// --------------------------------------------------------------------- audit

fn audit_body(ctx: &UiCtx) -> String {
    let heading = page_title(ctx, "Audit", "Automation Ready Score for every automation definition under loops/.");
    let paths = loop_yamls(&ctx.state.repo_root.join("loops"));
    if paths.is_empty() {
        return format!(
            "\n{heading}<div class=\"grid\"><section class=\"card\">\n<p>{}</p>\n</section></div>\n",
            escape(&ctx.t("No automation definitions found under loops/."))
        );
    }
    let cards: String = paths
        .iter()
        .filter_map(|path| {
            let (definition, nulls) = loop_audit::load(path).ok()?;
            let report = loop_audit::audit_with(&definition, nulls, &loopx_core::policy::PolicyEngine::new());
            let check_items: String = report
                .checks
                .iter()
                .map(|c| {
                    format!(
                        "<li><span class='pill {}'>{}</span> <strong>{}</strong> &mdash; {}</li>",
                        three_state_pill_class(c.status.as_str()),
                        escape(c.status.as_str()),
                        escape(c.name),
                        escape(&c.detail)
                    )
                })
                .collect();
            let score_text = report
                .score
                .map_or_else(|| ctx.t("N/A"), |s| format!("{} / 100", fixed(s, 0)));
            let partial = if report.is_partial {
                format!(
                    "<p class='subtitle'>{}</p>",
                    escape(&ctx.tf(
                        "Partial - missing: {components}",
                        &[("components", &report.missing_components.join(", "))]
                    ))
                )
            } else {
                String::new()
            };
            Some(format!(
                "\n<section class=\"card\">\n<div class=\"section-header\">{}<h2>{}</h2></div>\n<p>{}</p>\n{partial}\n<ul class='plain'>{check_items}</ul>\n</section>\n",
                icon("_SECTION_ICON_AUDIT"),
                escape(&definition.name),
                ctx.tf(
                    "Automation Ready Score: {score}",
                    &[("score", &format!("<strong>{}</strong>", escape(&score_text)))]
                )
            ))
        })
        .collect();
    format!("\n{heading}\n<div class=\"grid\">\n{cards}\n</div>\n")
}

#[cfg(test)]
mod tests {
    use crate::ui::routes::UiRequest;
    use crate::ui::state::UiState;
    use chrono::{TimeZone, Utc};

    fn gates_page(review_events: &[&str]) -> String {
        gates_page_in("en", review_events)
    }

    fn gates_page_in(lang: &str, review_events: &[&str]) -> String {
        let dir = tempfile::tempdir().unwrap();
        let now = Utc.with_ymd_and_hms(2026, 11, 22, 12, 0, 0).unwrap();
        let state = UiState::explicit(dir.path(), &dir.path().join("loopx"), dir.path(), dir.path(), "tok", Some(now));
        std::fs::create_dir_all(&state.events_dir).unwrap();
        let lines: Vec<String> = review_events
            .iter()
            .enumerate()
            .map(|(i, data)| {
                format!(
                    r#"{{"event_type":"verification.review_completed","run_id":"r","project":"p","issue_iid":{i},"timestamp":"2026-11-22T10:00:00Z","data":{data}}}"#
                )
            })
            .collect();
        std::fs::write(state.events_dir.join("2026-11-22.jsonl"), lines.join("\n") + "\n").unwrap();
        let req = UiRequest::get("/harness").with_header("cookie", &format!("loop_lang={lang}"));
        let r = state.registry.dispatch(&state, &req).unwrap();
        String::from_utf8(r.body).unwrap()
    }

    #[test]
    fn one_review_that_could_not_run_is_singular_in_french() {
        let html = gates_page_in("fr", &[r#"{"error":"timeout"}"#]);
        assert!(html.contains("1 n’a pas pu s’exécuter"), "{html}");
    }

    #[test]
    fn the_review_tile_counts_reviews_that_could_not_run() {
        let html = gates_page(&[
            r#"{"error":"timeout"}"#,
            r#"{"error":"bad json"}"#,
            r#"{"observed_passed":false}"#,
        ]);
        assert!(html.contains("2 could not run"), "{html}");
    }

    #[test]
    fn gates_page_shows_review_quality_from_the_findings_ledgers() {
        let dir = tempfile::tempdir().unwrap();
        let now = Utc.with_ymd_and_hms(2026, 11, 22, 12, 0, 0).unwrap();
        let state = UiState::explicit(dir.path(), &dir.path().join("loopx"), dir.path(), dir.path(), "tok", Some(now));
        let ledgers = state.repo_root.join("outputs/loops/mr-review-loop/findings");
        std::fs::create_dir_all(&ledgers).unwrap();
        std::fs::write(
            ledgers.join("work_9_7.json"),
            r#"{"findings": [{"id": "a", "severity": "major", "status": "addressed"},
                             {"id": "b", "severity": "minor", "status": "open", "replies": [{"note_id": 3}]}]}"#,
        )
        .unwrap();
        let r = state.registry.dispatch(&state, &UiRequest::get("/harness")).unwrap();
        let html = String::from_utf8(r.body).unwrap();
        let card = &html[html.find("<h2>Review quality</h2>").expect("review quality card")..];
        let card = &card[..card.find("</section>").unwrap()];
        for want in ["MRs reviewed", "Findings posted", "Looked addressed", "50% of findings looked fixed by a later commit.", "Findings with replies"] {
            assert!(card.contains(want), "{want}: {card}");
        }
    }

    #[test]
    fn gates_page_shows_human_mr_card() {
        let dir = tempfile::tempdir().unwrap();
        let now = Utc.with_ymd_and_hms(2026, 11, 22, 12, 0, 0).unwrap();
        let state = UiState::explicit(dir.path(), &dir.path().join("loopx"), dir.path(), dir.path(), "tok", Some(now));
        std::fs::create_dir_all(&state.events_dir).unwrap();
        let human = |mr: &str, sha: &str, secret: bool| {
            format!(
                r#"{{"event_type":"mr_review.gates_completed","run_id":"r","project":"g/app","issue_iid":null,"timestamp":"2026-11-22T10:00:00Z","data":{{"source":"human_mr","mr":"{mr}","iid":1,"head_sha":"{sha}","posted":true,"security":{{"observed_passed":{},"blocking_rules":[],"advisory":0,"unscanned":0}},"dependency":{{"ran":false,"observed_passed":null,"error":false,"blocking_ids":[]}}}}}}"#,
                !secret
            )
        };
        let lines = [human("g/app!1", "a", true), human("g/app!1", "b", false), human("g/app!2", "a", true)];
        std::fs::write(state.events_dir.join("2026-11-22.jsonl"), lines.join("\n") + "\n").unwrap();
        let r = state.registry.dispatch(&state, &UiRequest::get("/harness")).unwrap();
        let html = String::from_utf8(r.body).unwrap();
        let card = &html[html.find("<h2>Human merge requests</h2>").expect("human MR card")..];
        assert!(card.contains("The same model-free gates as LoopX fixes"), "{card}");
        let tile = |label: &str| {
            let end = card.find(&format!("<span class='dash-stat-label'>{label}</span>")).unwrap();
            let start = card[..end].rfind("<span class='dash-stat-value'>").unwrap();
            card[start..end].trim_start_matches("<span class='dash-stat-value'>").trim_end_matches("</span>").to_string()
        };
        assert_eq!(tile("MRs checked"), "2");
        assert_eq!(tile("Secret scan would block"), "1");
        assert_eq!(tile("Dependency audit would block"), "0");
    }

    #[test]
    fn human_mr_card_says_when_a_dependency_audit_could_not_run() {
        let dir = tempfile::tempdir().unwrap();
        let now = Utc.with_ymd_and_hms(2026, 11, 22, 12, 0, 0).unwrap();
        let state = UiState::explicit(dir.path(), &dir.path().join("loopx"), dir.path(), dir.path(), "tok", Some(now));
        std::fs::create_dir_all(&state.events_dir).unwrap();
        let line = r#"{"event_type":"mr_review.gates_completed","run_id":"r","project":"g/app","issue_iid":null,"timestamp":"2026-11-22T10:00:00Z","data":{"source":"human_mr","mr":"g/app!1","iid":1,"head_sha":"a","posted":true,"security":{"observed_passed":true,"blocking_rules":[],"advisory":0,"unscanned":0},"dependency":{"ran":false,"observed_passed":null,"error":true,"blocking_ids":[]}}}"#;
        std::fs::write(state.events_dir.join("2026-11-22.jsonl"), format!("{line}\n")).unwrap();
        let r = state.registry.dispatch(&state, &UiRequest::get("/harness")).unwrap();
        let html = String::from_utf8(r.body).unwrap();
        let card = &html[html.find("<h2>Human merge requests</h2>").expect("human MR card")..];
        let card = &card[..card.find("</section>").unwrap()];
        assert!(card.contains("1 could not run"), "{card}");
    }

    #[test]
    fn gates_page_counts_browser_accessibility_and_undeclared_ui() {
        let dir = tempfile::tempdir().unwrap();
        let now = Utc.with_ymd_and_hms(2026, 11, 22, 12, 0, 0).unwrap();
        let state = UiState::explicit(dir.path(), &dir.path().join("loopx"), dir.path(), dir.path(), "tok", Some(now));
        std::fs::create_dir_all(&state.events_dir).unwrap();
        let ui = |iid: i64, project: &str, data: &str| {
            format!(
                r#"{{"event_type":"verification.ui_completed","run_id":"r","project":"{project}","issue_iid":{iid},"timestamp":"2026-11-22T10:00:00Z","data":{data}}}"#
            )
        };
        let lines = [
            ui(1, "web", r#"{"observed_passed":false,"blocking_rules":["page-error"],"a11y_blocking":0}"#),
            ui(2, "web", r#"{"observed_passed":false,"blocking_rules":["color-contrast"],"a11y_blocking":1}"#),
            ui(3, "api", r#"{"observed_passed":true,"undeclared_ui":true}"#),
        ];
        std::fs::write(state.events_dir.join("2026-11-22.jsonl"), lines.join("\n") + "\n").unwrap();
        let r = state.registry.dispatch(&state, &UiRequest::get("/harness")).unwrap();
        let html = String::from_utf8(r.body).unwrap();
        let tile = |label: &str| {
            let end = html.find(&format!("<span class='dash-stat-label'>{label}</span>")).expect(label);
            let start = html[..end].rfind("<span class='dash-stat-value'>").unwrap();
            html[start..end].trim_start_matches("<span class='dash-stat-value'>").trim_end_matches("</span>").to_string()
        };
        assert_eq!(tile("Browser check would block"), "1");
        assert_eq!(tile("Accessibility would block"), "1");
        assert_eq!(tile("UI fixes without a browser check"), "1");
        assert!(html.contains("<th>UI fixes without a browser check</th>"), "{html}");
        assert!(html.contains("<tr><td>web</td>"), "{html}");
    }

    #[test]
    fn the_bundled_axe_core_licences_are_served() {
        let dir = tempfile::tempdir().unwrap();
        let state = UiState::explicit(dir.path(), &dir.path().join("loopx"), dir.path(), dir.path(), "tok", None);
        let get = |path: &str| state.registry.dispatch(&state, &UiRequest::get(path)).unwrap();
        for (path, needle) in [
            ("/licenses/axe-core/LICENSE.txt", "Mozilla Public License"),
            ("/licenses/axe-core/LICENSE-3RD-PARTY.txt", "MIT License"),
            ("/licenses/axe-core/SOURCE.txt", "github.com/dequelabs/axe-core/tree/v"),
        ] {
            let r = get(path);
            assert_eq!(r.status, 200, "{path}");
            assert_eq!(r.content_type(), Some("text/plain; charset=utf-8"));
            assert!(String::from_utf8(r.body).unwrap().contains(needle), "{path}");
        }
        assert_eq!(get("/licenses/axe-core/axe.min.js").status, 404);
        assert_eq!(get("/licenses/axe-core/..%2fLICENSE.txt").status, 404);
    }

    #[test]
    fn the_harness_hub_has_no_evals_view() {
        let dir = tempfile::tempdir().unwrap();
        let state = UiState::explicit(dir.path(), &dir.path().join("loopx"), dir.path(), dir.path(), "tok", None);
        let r = state.registry.dispatch(&state, &UiRequest::get("/harness?view=evals")).unwrap();
        let html = String::from_utf8(r.body).unwrap();
        assert!(!html.contains("view=evals"), "{html}");
        assert!(!html.contains("Golden evals"), "{html}");
        assert!(html.contains("<h1>Gates</h1>"), "{html}");
    }

    #[test]
    fn gates_page_explains_every_check() {
        let html = gates_page(&[]);
        for needle in [
            "LoopX re-runs the project",
            "Only measured while an automation runs in observe mode.",
            "Fixes stopped because a blocking check failed.",
            "A second agent reviewed the diff and found a blocker",
            "Found a credential or key in the diff.",
        ] {
            assert!(html.contains(needle), "missing {needle:?}");
        }
    }

    #[test]
    fn verification_mode_lists_only_loops_that_declare_checks() {
        let dir = tempfile::tempdir().unwrap();
        let loops = dir.path().join("loops");
        for (name, yaml) in [
            ("gitlab-issue", include_str!("../../../../../loops/gitlab-issue/loop.yaml")),
            ("daily-digest", include_str!("../../../../../loops/daily-digest/loop.yaml")),
        ] {
            std::fs::create_dir_all(loops.join(name)).unwrap();
            std::fs::write(loops.join(name).join("loop.yaml"), yaml).unwrap();
        }
        let state = UiState::explicit(dir.path(), &dir.path().join("loopx"), dir.path(), dir.path(), "tok", None);
        let r = state.registry.dispatch(&state, &UiRequest::get("/harness")).unwrap();
        let html = String::from_utf8(r.body).unwrap();
        let card = &html[html.find("<h2>Verification mode</h2>").expect("mode card")..];
        assert!(card.contains("<strong>gitlab-issue-loop</strong> <span class='pill pill-green'>gate</span>"), "{card}");
        assert!(card.contains("Project checks, Browser check, Performance check, Code review, Dependency audit, Secret scan"), "{card}");
        assert!(!card.contains("daily-digest"), "{card}");
    }

    #[test]
    fn the_review_tile_says_nothing_about_errors_when_there_are_none() {
        let html = gates_page(&[r#"{"observed_passed":false}"#]);
        assert!(!html.contains("could not run"), "{html}");
    }
}
