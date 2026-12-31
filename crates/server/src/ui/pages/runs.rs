//! The Runs hub: `/runs` (views `loop-runs`, `history`, `logs`), the run detail
//! and history file pages, and the run-control POST routes (Run now, Stop,
//! delete a history file). Ports `_loop_runs_body`, `_history_body`,
//! `_logs_body`, `render_loop_run_detail_page`, the `/history/<name>` and
//! `/topic-monitor/history/<name>` routes and section 6.2 of
//! `docs/contract/http-api.md`.

use crate::ui::badge::default_badge;
use crate::ui::hub::{self, hub_by_key, render_hub_page, Hub};
use crate::ui::markdown::render_markdown;
use crate::ui::panes::{self, PaneList};
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use crate::ui::shell::{render_shell, ShellOpts};
use crate::ui::state::UiState;
use crate::ui::template::{Scope, Template};
use crate::ui::{consts, icons, pyfmt};
use loopx_core::ledger::{self, RunQuery, RunRecord};
use loopx_core::loops_config;
use loopx_core::run_control::{self, Launcher, StopOutcome, TriggerOutcome};
use loopx_core::run_history::{self, HistoryDelete, LogEntry};
use loopx_core::{ai_cli_config, loop_serialize};
use serde_json::Value;
use std::path::PathBuf;

pub fn register(r: &mut Registry) {
    r.get("/runs", runs_hub);
    r.get("/loop-runs/*rest", loop_run_detail);
    r.get("/history/*rest", history_page);
    r.get("/topic-monitor/history/*rest", topic_history_page);

    r.post("/run-now", run_now);
    r.post("/gitlab/stop", stop_gitlab);
    r.post("/topic-monitor/stop", stop_topic);
    r.post("/topic-monitor/run-now", run_topic);
    r.post("/inbox/run-now", run_inbox);
    r.post("/loops/:name/run-now", run_loop);
    r.post("/history/clear", clear_gitlab_history);
    r.post("/topic-monitor/history/clear", clear_topic_history);
    // Python only checks the token once the path ends in `/delete`; anything
    // else under these prefixes is a plain 404.
    r.post_unchecked("/history/*rest", delete_history);
    r.post_unchecked("/topic-monitor/history/*rest", delete_topic_history);
}

// ---- paths ----------------------------------------------------------------

fn loop_runs_dir(ctx: &UiCtx) -> PathBuf {
    ctx.state.repo_root.join("outputs").join("loop-runs")
}

fn history_dir(ctx: &UiCtx) -> PathBuf {
    ctx.state.repo_root.join("outputs").join("history")
}

pub(super) fn topic_history_dir(ctx: &UiCtx) -> PathBuf {
    ctx.state
        .repo_root
        .join("outputs")
        .join("topic-monitor")
        .join("history")
}

fn topic_status_path(ctx: &UiCtx) -> PathBuf {
    ctx.state
        .repo_root
        .join("outputs")
        .join("topic-monitor")
        .join("status.json")
}

// ---- small helpers --------------------------------------------------------

fn s_of(v: &Value, key: &str) -> String {
    v.get(key).map(loopx_core::pydumps::py_str).unwrap_or_default()
}

fn render(name: &str, scope: &Scope) -> String {
    Template::named(name)
        .render(scope)
        .unwrap_or_else(|e| panic!("{e}"))
}

fn esc_t(ctx: &UiCtx, text: &str) -> String {
    pyfmt::escape(&ctx.t(text))
}

/// `_loop_run_state_pill_class`.
fn state_pill_class(final_state: &str) -> &'static str {
    match final_state {
        "completed" => "pill-green",
        "running" => "pill-blue",
        "failed" | "escalated" => "pill-red",
        _ => "pill-grey",
    }
}

/// Python's `f"{value:.{prec}g}"`.
fn fmt_g(value: f64, prec: usize) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    if !value.is_finite() {
        return if value.is_nan() {
            "nan".into()
        } else if value > 0.0 {
            "inf".into()
        } else {
            "-inf".into()
        };
    }
    let sci = format!("{:.*e}", prec - 1, value);
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let strip = |s: &str| -> String {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s.to_string()
        }
    };
    if exp < -4 || exp >= prec as i32 {
        format!(
            "{}e{}{:02}",
            strip(mantissa),
            if exp < 0 { '-' } else { '+' },
            exp.abs()
        )
    } else {
        let decimals = (prec as i32 - 1 - exp).max(0) as usize;
        strip(&format!("{value:.decimals$}"))
    }
}

// ---- ledger-backed pieces -------------------------------------------------

fn ledger_runs(ctx: &UiCtx, days: Option<i64>) -> Vec<RunRecord> {
    ledger::iter_runs_at(
        &RunQuery {
            days,
            events_dir: Some(&ctx.state.events_dir),
            ..Default::default()
        },
        ctx.state.now(),
    )
}

/// `_incomplete_runs_html`: runs that started in the last 30 days but never
/// recorded a result or a terminal event.
fn incomplete_runs_html(ctx: &UiCtx) -> String {
    const DAYS: i64 = 30;
    let runs: Vec<RunRecord> = ledger_runs(ctx, Some(DAYS))
        .into_iter()
        .filter(|r| !r.complete)
        .collect();
    if runs.is_empty() {
        return String::new();
    }
    let rows: String = runs
        .iter()
        .map(|r| {
            let name = r
                .loop_name
                .as_deref()
                .filter(|n| !n.is_empty())
                .map_or_else(|| ctx.t("Unknown automation"), str::to_string);
            let run_id = r.run_id.clone().unwrap_or_default();
            let when = r
                .started_at
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("?");
            format!(
                "<div class='history-entry'><div class='history-entry-header'>\
                 <strong>{}</strong>\
                 <div class='pill-row'><span class='pill pill-grey'>{}</span></div>\
                 </div>\
                 <p class='history-entry-overview'>run_id: {} &middot; {}</p></div>",
                pyfmt::escape(&name),
                esc_t(ctx, "incomplete"),
                pyfmt::escape(&run_id),
                pyfmt::escape(&ctx.tf("started {when}", &[("when", when)])),
            )
        })
        .collect();
    let note = ctx.tf(
        "Started but never recorded a result in the last {days} days: crashed, killed, or still running.",
        &[("days", &DAYS.to_string())],
    );
    format!(
        "<section class=\"card\"><div class=\"section-header\">{}\
         <h2>{}</h2></div><p>{}</p>{rows}</section>",
        consts::ds("_SECTION_ICON_LOOP_RUNS"),
        esc_t(ctx, "Incomplete runs"),
        pyfmt::escape(&note),
    )
}

/// `_loop_runs_overview_html`.
fn loop_runs_overview_html(ctx: &UiCtx) -> String {
    let summary = loop_serialize::summarize_results(Some(&ledger_runs(ctx, None)));
    let pct = |rate: Option<f64>| rate.map_or_else(|| "\u{2014}".to_string(), |r| format!("{:.0}%", r * 100.0));
    let cost = |v: Option<f64>| v.map_or_else(|| "\u{2014}".to_string(), |v| format!("${v:.2}"));
    let score = |v: Option<f64>| v.map_or_else(|| "\u{2014}".to_string(), |v| fmt_g(v, 4));
    let tiles = [
        ("history", "Total Runs", summary.total_runs.to_string()),
        ("check_circle", "Success Rate", pct(summary.success_rate)),
        ("warning", "Escalation Rate", pct(summary.escalation_rate)),
        ("bolt", "Average Cost", cost(summary.average_cost_usd)),
        ("speed", "Automation Efficiency Score", score(summary.efficiency_score)),
    ];
    let tiles_html: String = tiles
        .iter()
        .map(|(icon, label, value)| {
            let mut scope = Scope::new(ctx.lang);
            scope
                .var("icon", icons::icon_with(icon, "dash-stat-icon"))
                .var("value", value.as_str())
                .set("html.escape(label)", esc_t(ctx, label));
            render("runs_overview_tile", &scope)
        })
        .collect();
    let mut scope = Scope::new(ctx.lang);
    scope.var("tiles_html", tiles_html);
    render("runs_overview", &scope)
}

// ---- Loop Runs ------------------------------------------------------------

fn read_runs(ctx: &UiCtx) -> Vec<Value> {
    let mut paths = loop_serialize::list_results(Some(&loop_runs_dir(ctx)));
    paths.reverse();
    paths
        .iter()
        .filter_map(|p| loop_serialize::read_result(p).ok())
        .collect()
}

/// The totals, and the runs that never recorded a result.
fn loop_runs_body(ctx: &UiCtx) -> String {
    let mut scope = Scope::new(ctx.lang);
    scope.set("_incomplete_runs_html()", incomplete_runs_html(ctx));
    if read_runs(ctx).is_empty() {
        return render("runs_loop_runs_empty", &scope);
    }
    scope.set("_loop_runs_overview_html(summary)", loop_runs_overview_html(ctx));
    render("runs_loop_runs_body", &scope)
}

// ---- the list beside a run -------------------------------------------------

/// The tabs, a Summary row and the runs of `view`. `open` is the address of the open
/// run or report.
fn runs_list(ctx: &UiCtx, view: &str, open: &str) -> PaneList {
    let hub: Hub = hub_by_key("runs").expect("runs hub");
    let summary = panes::row(&panes::Row {
        id: "",
        href: &format!("/runs?view={view}"),
        open: open.is_empty(),
        lead: &icons::icon("monitoring"),
        title: &ctx.t("Summary"),
        state: "",
        about: "",
    });
    let rows = if view == "history" { history_rows(ctx, open) } else { run_rows(ctx, open) };
    PaneList {
        title: ctx.t(&hub.label),
        head: hub::tab_strip_html(ctx.lang, &hub.path, &hub.views, view, ""),
        rows: format!("<div class='pane-rows'>{summary}{rows}</div>"),
        up: Some(("/insights".into(), ctx.t("Insights"))),
        ..Default::default()
    }
}

fn none_yet(ctx: &UiCtx) -> String {
    format!("<p class='pane-empty'>{}</p>", esc_t(ctx, "(none yet)"))
}

fn run_rows(ctx: &UiCtx, open: &str) -> String {
    let rows: String = read_runs(ctx)
        .iter()
        .map(|data| {
            let id = s_of(data, "run_id");
            let state = s_of(data, "final_state");
            let href = format!("/loop-runs/{}", pyfmt::quote(&id, "/"));
            panes::row(&panes::Row {
                id: "",
                href: &href,
                open: href == open,
                lead: "",
                title: &s_of(data, "definition_name"),
                state: &format!("<span class='pill {}'>{}</span>", state_pill_class(&state), pyfmt::escape(&state)),
                about: &id,
            })
        })
        .collect();
    panes::group(&ctx.t("Runs")) + &if rows.is_empty() { none_yet(ctx) } else { rows }
}

fn history_rows(ctx: &UiCtx, open: &str) -> String {
    let group = |label: &str, prefix: &str, query: &str, dir: PathBuf, names: Vec<String>| {
        let rows: String = names
            .iter()
            .map(|name| {
                let href = format!("{prefix}{}{query}", pyfmt::quote(name, "/"));
                let content = run_history::read_history_file(name, &dir).unwrap_or_default();
                panes::row(&panes::Row {
                    id: "",
                    href: &href,
                    open: href == open,
                    lead: "",
                    title: name,
                    state: "",
                    about: &run_history::extract_history_overview(&content, 240),
                })
            })
            .collect();
        panes::group(&ctx.t(label)) + &if rows.is_empty() { none_yet(ctx) } else { rows }
    };
    let (issues, topics) = (history_dir(ctx), topic_history_dir(ctx));
    let (issue_names, topic_names) = (run_history::list_run_history(&issues), run_history::list_topic_history(None, &topics));
    group("Issue Automation", "/history/", "", issues, issue_names)
        + &group("Topic Monitor", "/topic-monitor/history/", FROM_RUNS, topics, topic_names)
}

/// On a Topic Monitor report opened from Runs: the list beside it stays the runs.
const FROM_RUNS: &str = "?from=runs";

// ---- Run History ----------------------------------------------------------

pub(super) fn history_entry_html(
    ctx: &UiCtx,
    name: &str,
    detail_href: &str,
    delete_href: &str,
    overview: &str,
    tags: &[String],
) -> String {
    let tags_html: String = tags
        .iter()
        .map(|t| format!("<span class='pill pill-grey'>{}</span>", pyfmt::escape(t)))
        .collect();
    let mut scope = Scope::new(ctx.lang);
    scope
        .var("detail_href", detail_href)
        .var("safe_name", pyfmt::escape(name))
        .var("tags_html", tags_html)
        .var("delete_href", delete_href)
        .var("csrf_input", ctx.csrf_input())
        .var(
            "delete_confirm",
            pyfmt::escape(&ctx.tf("Delete {name}? This can't be undone.", &[("name", name)])),
        )
        .var("name", name)
        .var("overview", overview);
    render("runs_history_entry", &scope)
}

/// How many reports each automation has, and Clear history.
fn history_body(ctx: &UiCtx) -> String {
    let counted = |n: usize, action: &str| {
        let count = format!("<p>{}</p>", pyfmt::escape(&ctx.tf("{count} report(s)", &[("count", &n.to_string())])));
        (super::loops::clear_history_form(ctx, action, n), count)
    };
    let issues = run_history::list_run_history(&history_dir(ctx)).len();
    let topics = run_history::list_topic_history(None, &topic_history_dir(ctx)).len();
    let (gitlab_clear, gitlab_items) = counted(issues, "/history/clear");
    let (topic_clear, topic_items) = counted(topics, "/topic-monitor/history/clear");
    let mut scope = Scope::new(ctx.lang);
    scope
        .var("gitlab_clear", gitlab_clear)
        .var("topic_clear", topic_clear)
        .var("gitlab_items", gitlab_items)
        .var("topic_items", topic_items);
    render("runs_history_body", &scope)
}

// ---- Logs -----------------------------------------------------------------

fn logs_body(ctx: &UiCtx) -> String {
    let log_path = run_history::unified_log_path(&ctx.state.repo_root);
    let tail = run_history::read_unified_log_tail(500, &log_path).filter(|t| !t.is_empty());
    let log_html = match tail {
        Some(tail) => {
            let prefixes = crate::ui::gitlab::issue_url_prefixes(ctx.state);
            let mut entries = run_history::parse_unified_log_entries(&tail);
            entries.reverse();
            let inner: String = entries
                .iter()
                .map(|e| log_entry_html(e, &prefixes))
                .collect();
            format!("<div class='log-entries'>{inner}</div>")
        }
        None => format!("<p>{}</p>", esc_t(ctx, "No log entries yet.")),
    };
    let selected = ai_cli_config::get_selected_cli(&ctx.state.ai_cli_config_path());
    let cli_name = crate::ui::ai_cli::display_name(&selected);
    let mut scope = Scope::new(ctx.lang);
    scope
        .var("log_html", log_html)
        .var("ai_cli_name", cli_name);
    render("runs_logs_body", &scope)
}

/// `_log_entry_html`, with the GitLab prefixes already computed once per page
/// (Python recomputes them per entry from the same files; the result is equal).
pub(crate) fn log_entry_html(entry: &LogEntry, prefixes: &crate::ui::markdown::GitlabPrefixes) -> String {
    let header = match (&entry.source, &entry.detail, &entry.timestamp) {
        (Some(source), Some(detail), Some(ts)) => format!(
            "<span class='log-entry-source'>{}</span>\
             <span class='log-entry-detail'>{}</span>\
             <span class='log-entry-time'>{}</span>",
            pyfmt::escape(source),
            pyfmt::escape(detail),
            pyfmt::escape(ts),
        ),
        _ => "<span class='log-entry-meta'>(continued from an earlier entry)</span>".to_string(),
    };
    let body = if entry.body.is_empty() {
        String::new()
    } else {
        format!(
            "<div class='log-entry-body markdown'>{}</div>",
            render_markdown(&entry.body, prefixes)
        )
    };
    format!("<div class='log-entry'><div class='log-entry-header'>{header}</div>{body}</div>")
}

// ---- GET routes -----------------------------------------------------------

fn runs_hub(ctx: &UiCtx) -> UiResponse {
    let hub: Hub = hub_by_key("runs").expect("runs hub");
    let view = ctx.query().first("view").map(str::to_string);
    let current = crate::ui::hub::resolve_view(&hub, view.as_deref()).key.clone();
    let body = match current.as_str() {
        "history" => history_body(ctx),
        "logs" => logs_body(ctx),
        _ => loop_runs_body(ctx),
    };
    if current != "logs" {
        let pane = Some(runs_list(ctx, &current, ""));
        let title = format!("{} \u{b7} LoopX Engineering", ctx.t(&hub.label));
        return UiResponse::html(render_shell(ctx, &title, "runs", &default_badge(ctx), &body, ShellOpts { pane, ..Default::default() }));
    }
    UiResponse::html(render_hub_page(
        ctx,
        &hub,
        view.as_deref(),
        &body,
        &default_badge(ctx),
    ))
}

/// The raw (still percent-encoded) remainder of the request path after `prefix`,
/// as Python's `split.path[len(prefix):]` sees it.
fn raw_rest<'a>(ctx: &'a UiCtx, prefix: &str) -> &'a str {
    ctx.req.path.strip_prefix(prefix).unwrap_or("")
}

fn loop_run_detail(ctx: &UiCtx) -> UiResponse {
    let run_id = raw_rest(ctx, "/loop-runs/");
    let data = loop_serialize::list_results(Some(&loop_runs_dir(ctx)))
        .iter()
        .filter_map(|p| loop_serialize::read_result(p).ok())
        .find(|d| s_of(d, "run_id") == run_id);
    let Some(data) = data else {
        return UiResponse::not_found(ctx.lang);
    };
    let final_state = s_of(&data, "final_state");
    let iterations: Vec<Value> = data
        .get("iterations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let blocks: String = iterations
        .iter()
        .map(|iteration| {
            let verifiers: Vec<Value> = iteration
                .get("verification_results")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut items: String = verifiers
                .iter()
                .map(|v| {
                    let passed = loopx_core::loop_serialize::truthy(&loop_serialize::effective_passed(v));
                    format!(
                        "<li>{} {}</li>",
                        if passed { "\u{2713}" } else { "\u{2717}" },
                        pyfmt::escape(&s_of(v, "name"))
                    )
                })
                .collect();
            if items.is_empty() {
                items = format!("<li>{}</li>", esc_t(ctx, "(no verifiers configured)"));
            }
            let mut scope = Scope::new(ctx.lang);
            scope
                .set(
                    "html.escape(_t('Iteration {number}', number=iteration['iteration']))",
                    pyfmt::escape(&ctx.tf("Iteration {number}", &[("number", &s_of(iteration, "iteration"))])),
                )
                .set("html.escape(iteration['state'])", pyfmt::escape(&s_of(iteration, "state")))
                .var("verifier_items", items);
            render("runs_detail_iteration", &scope)
        })
        .collect();
    let mut scope = Scope::new(ctx.lang);
    scope
        .set("html.escape(data['definition_name'])", pyfmt::escape(&s_of(&data, "definition_name")))
        .set("html.escape(data['run_id'])", pyfmt::escape(&s_of(&data, "run_id")))
        .var("pill_class", state_pill_class(&final_state))
        .set("html.escape(data['final_state'])", pyfmt::escape(&final_state))
        .set(
            "html.escape(_t('Stop reason: {reason}', reason=data['stop_reason']))",
            pyfmt::escape(&ctx.tf("Stop reason: {reason}", &[("reason", &s_of(&data, "stop_reason"))])),
        )
        .set("''.join(iteration_blocks)", blocks);
    let body = render("runs_detail_body", &scope);
    UiResponse::html(render_shell(
        ctx,
        &format!("{} \u{b7} LoopX Engineering", s_of(&data, "definition_name")),
        "loop_runs",
        &default_badge(ctx),
        &body,
        ShellOpts { pane: Some(runs_list(ctx, "loop-runs", &ctx.req.path)), ..Default::default() },
    ))
}

fn history_file_page(
    ctx: &UiCtx,
    prefix: &str,
    dir: PathBuf,
    active_page: &str,
) -> UiResponse {
    let name = raw_rest(ctx, prefix);
    let Some(content) = run_history::read_history_file(name, &dir) else {
        return UiResponse::not_found(ctx.lang);
    };
    let title = run_history::path_name(name);
    let prefixes = crate::ui::gitlab::issue_url_prefixes(ctx.state);
    let pane = (active_page == "history").then(|| {
        let from = if prefix == "/history/" { "" } else { FROM_RUNS };
        runs_list(ctx, "history", &format!("{}{from}", ctx.req.path))
    });
    let body = format!(
        "<div class='page-title run-file-title'><h1>{}</h1>{}</div><div class='markdown'>{}</div>",
        pyfmt::escape(&title),
        delete_form(ctx, &title, &format!("{}/delete", ctx.req.path)),
        render_markdown(&content, &prefixes)
    );
    UiResponse::html(render_shell(
        ctx,
        &title,
        active_page,
        &default_badge(ctx),
        &body,
        ShellOpts { pane, ..Default::default() },
    ))
}

fn delete_form(ctx: &UiCtx, name: &str, action: &str) -> String {
    format!(
        "<form method='post' action='{}'>{}<button type='submit' class='btn btn-warning' data-confirm='{}'>{}{}</button></form>",
        pyfmt::escape(action),
        ctx.csrf_input(),
        pyfmt::escape(&ctx.tf("Delete {name}? This can't be undone.", &[("name", name)])),
        icons::icon("delete"),
        esc_t(ctx, "Delete"),
    )
}

fn history_page(ctx: &UiCtx) -> UiResponse {
    history_file_page(ctx, "/history/", history_dir(ctx), "history")
}

fn topic_history_page(ctx: &UiCtx) -> UiResponse {
    let page = if ctx.query().first("from") == Some("runs") { "history" } else { "loop:topic-loop" };
    history_file_page(ctx, "/topic-monitor/history/", topic_history_dir(ctx), page)
}

// ---- POST routes ----------------------------------------------------------

fn launcher<'a>(ctx: &'a UiCtx, fallback: &'a PathBuf, queue: &'a std::path::Path) -> Launcher<'a> {
    Launcher {
        queue: Some(queue),
        cmd: &ctx.state.run_cmd,
        cwd: &ctx.state.repo_root,
        fallback_path: fallback,
    }
}

fn trigger_message(ctx: &UiCtx, outcome: TriggerOutcome, started: &str) -> (bool, String) {
    match outcome {
        TriggerOutcome::AlreadyRunning => (false, ctx.t("A run is already in progress")),
        TriggerOutcome::LauncherMissing(path) => (
            false,
            ctx.tf("run-loop-now.sh not found at {path}", &[("path", &path)]),
        ),
        TriggerOutcome::Queued(ahead) => (
            true,
            ctx.tf(
                "Queued - {count} run(s) ahead of it; it starts when they finish",
                &[("count", &ahead.to_string())],
            ),
        ),
        TriggerOutcome::Started => (true, ctx.t(started)),
    }
}

pub(super) fn stop_message(ctx: &UiCtx, outcome: StopOutcome) -> (bool, String) {
    match outcome {
        StopOutcome::NoRun => (false, ctx.t("No run is currently in progress")),
        StopOutcome::ClearedStale => (
            true,
            ctx.t("Cleared a stale running state (no active process found)"),
        ),
        StopOutcome::Stopped => (true, ctx.t("Run stopped")),
    }
}

const STARTED: &str = "Run started - check back here for progress";

fn run_script_path(ctx: &UiCtx) -> PathBuf {
    ctx.state.repo_root.join("run-loop-now.sh")
}

/// Starts one of the three built-in loops; `None` for any other name.
pub(crate) fn trigger_named(state: &UiState, name: &str) -> Option<TriggerOutcome> {
    let fallback = state.repo_root.join("run-loop-now.sh");
    let queue = state.home_dir.join("run_queue.json");
    let launcher = Launcher { cmd: &state.run_cmd, cwd: &state.repo_root, fallback_path: &fallback, queue: Some(&queue) };
    // The issue loop's old id (`gitlab-loop`) starts it too.
    let name = loopx_core::loops_config::canonical_loop_name(name);
    Some(match name {
        "issue-loop" => run_control::trigger_manual_run(&state.status_path(), name, &launcher),
        "topic-loop" => run_control::trigger_topic_monitor_run(
            &state.repo_root.join("outputs").join("topic-monitor").join("status.json"),
            name,
            &launcher,
        ),
        "inbox-triage-loop" => run_control::trigger_inbox_triage_run(&state.status_path_for_loop(name), name, &launcher),
        // Any other registered (plugin) loop starts as its own Run now button does.
        _ if crate::ui::hub::builtin_loop_page(name).is_none()
            && loops_config::get_loop(name, &state.loops_config_path(), Some(&state.loops_template_path())).is_ok() =>
        {
            run_control::trigger_manual_run(&state.status_path_for_loop(name), name, &launcher)
        }
        _ => return None,
    })
}

fn run_now(ctx: &UiCtx) -> UiResponse {
    let fallback = run_script_path(ctx);
    let queue = ctx.state.home_dir.join("run_queue.json");
    let outcome = run_control::trigger_manual_run(
        &ctx.state.status_path(),
        "issue-loop",
        &launcher(ctx, &fallback, &queue),
    );
    let (ok, message) = trigger_message(ctx, outcome, STARTED);
    UiResponse::flash_redirect(ok, &message, gitlab_return_path(ctx.req.header("referer")))
}

/// `/run-now` is posted from both the dashboard and the GitLab loop page; send the
/// user back to whichever one they clicked from.
fn gitlab_return_path(referer: Option<&str>) -> &'static str {
    let path = referer
        .map(|r| r.split_once("://").map_or(r, |(_, rest)| rest.find('/').map_or("", |i| &rest[i..])))
        .unwrap_or("");
    let path = path.split(['?', '#']).next().unwrap_or("");
    if path.trim_end_matches('/') == "/loops/issue-loop" {
        "/loops/issue-loop"
    } else {
        "/"
    }
}


fn stop_gitlab(ctx: &UiCtx) -> UiResponse {
    let (ok, message) = stop_message(ctx, run_control::stop_gitlab_loop(&ctx.state.status_path()));
    UiResponse::flash_redirect(ok, &message, "/?view=activity")
}

fn stop_topic(ctx: &UiCtx) -> UiResponse {
    let outcome = run_control::stop_topic_loop(
        &ctx.state.status_path_for_loop("topic-loop"),
        &topic_status_path(ctx),
    );
    let (ok, message) = stop_message(ctx, outcome);
    UiResponse::flash_redirect(ok, &message, "/?view=activity")
}

fn run_topic(ctx: &UiCtx) -> UiResponse {
    let fallback = run_script_path(ctx);
    let queue = ctx.state.home_dir.join("run_queue.json");
    let outcome = run_control::trigger_topic_monitor_run(
        &topic_status_path(ctx),
        "topic-loop",
        &launcher(ctx, &fallback, &queue),
    );
    let (ok, message) = trigger_message(ctx, outcome, STARTED);
    UiResponse::flash_redirect(ok, &message, "/loops/topic-loop")
}

fn run_inbox(ctx: &UiCtx) -> UiResponse {
    let fallback = run_script_path(ctx);
    let queue = ctx.state.home_dir.join("run_queue.json");
    let outcome = run_control::trigger_inbox_triage_run(
        &ctx.state.status_path_for_loop("inbox-triage-loop"),
        "inbox-triage-loop",
        &launcher(ctx, &fallback, &queue),
    );
    let (ok, message) = trigger_message(ctx, outcome, "Inbox triage started - check back here for results");
    UiResponse::flash_redirect(ok, &message, "/loops/inbox-triage-loop")
}

/// `POST /loops/<name>/run-now`: 404 for the built-in hub loops and for any
/// name that is not registered.
fn run_loop(ctx: &UiCtx) -> UiResponse {
    let name = ctx.param("name");
    let builtin = crate::ui::hub::builtin_loop_page(name).is_some();
    let registered = loops_config::get_loop(
        name,
        &ctx.state.loops_config_path(),
        Some(&ctx.state.loops_template_path()),
    )
    .is_ok();
    if builtin || !registered {
        return UiResponse::not_found(ctx.lang);
    }
    let (ok, message) = trigger_plugin_loop(ctx, name);
    UiResponse::flash_redirect(ok, &message, &format!("/loops/{}", pyfmt::quote(name, "/")))
}

/// Starts a registered plugin loop as its Run now button does: `(ok, message)`.
pub(crate) fn trigger_plugin_loop(ctx: &UiCtx, name: &str) -> (bool, String) {
    let fallback = run_script_path(ctx);
    let queue = ctx.state.home_dir.join("run_queue.json");
    let outcome = run_control::trigger_manual_run(
        &ctx.state.status_path_for_loop(name),
        name,
        &launcher(ctx, &fallback, &queue),
    );
    trigger_message(ctx, outcome, STARTED)
}

fn delete_in(ctx: &UiCtx, prefix: &str, dir: PathBuf) -> UiResponse {
    let Some(inner) = ctx
        .req
        .path
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix("/delete"))
    else {
        return UiResponse::not_found(ctx.lang);
    };
    if !ctx.csrf_ok() {
        return UiResponse::forbidden();
    }
    let name = pyfmt::unquote(inner);
    let (ok, message) = match run_history::delete_history_file(&name, &dir) {
        HistoryDelete::Invalid(n) => (
            false,
            ctx.tf(
                "Invalid history filename: {name}",
                &[("name", &loops_config::py_repr_str(&n))],
            ),
        ),
        HistoryDelete::NotFound(n) => (false, ctx.tf("{name} not found", &[("name", &n)])),
        HistoryDelete::Deleted(n) => (true, ctx.tf("Deleted {name}", &[("name", &n)])),
    };
    UiResponse::flash_redirect(ok, &message, "/runs?view=history")
}

fn delete_history(ctx: &UiCtx) -> UiResponse {
    delete_in(ctx, "/history/", history_dir(ctx))
}

fn delete_topic_history(ctx: &UiCtx) -> UiResponse {
    delete_in(ctx, "/topic-monitor/history/", topic_history_dir(ctx))
}

fn clear_gitlab_history(ctx: &UiCtx) -> UiResponse {
    let dir = history_dir(ctx);
    super::loops::clear_reports(ctx, &dir, &run_history::list_run_history(&dir), "/runs?view=history")
}

fn clear_topic_history(ctx: &UiCtx) -> UiResponse {
    let dir = topic_history_dir(ctx);
    super::loops::clear_reports(ctx, &dir, &run_history::list_topic_history(None, &dir), "/runs?view=history")
}

#[cfg(test)]
mod return_path_tests {
    use super::gitlab_return_path;

    #[test]
    fn run_now_returns_to_the_gitlab_page_it_was_clicked_from() {
        let from = |r| gitlab_return_path(Some(r));
        assert_eq!(from("http://127.0.0.1:18420/loops/issue-loop"), "/loops/issue-loop");
        assert_eq!(from("http://127.0.0.1:18420/loops/issue-loop?view=live&flash=x"), "/loops/issue-loop");
        assert_eq!(from("http://127.0.0.1:18420/"), "/");
        assert_eq!(from("http://127.0.0.1:18420/loops/issue-loop-evil"), "/");
        assert_eq!(gitlab_return_path(None), "/");
    }
}

#[cfg(test)]
mod trigger_named_tests {
    use super::trigger_named;
    use crate::ui::UiState;
    use loopx_core::run_control::TriggerOutcome;

    fn state_with_plugin(dir: &std::path::Path) -> UiState {
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(
            home.join("loops.json"),
            r#"[{"name": "demo-digest-loop", "entry_point": "loops/demo-digest-loop", "enabled": true}]"#,
        )
        .unwrap();
        UiState::explicit(dir, &home, dir, dir, "tok", None)
    }

    #[test]
    fn a_registered_plugin_loop_can_be_started_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let state = state_with_plugin(dir.path());
        let status = state.status_path_for_loop("demo-digest-loop");
        std::fs::create_dir_all(status.parent().unwrap()).unwrap();
        std::fs::write(&status, r#"{"state": "running"}"#).unwrap();
        // Running already: the trigger is found and refused, so nothing is launched.
        assert!(matches!(
            trigger_named(&state, "demo-digest-loop"),
            Some(TriggerOutcome::AlreadyRunning)
        ));
    }

    #[test]
    fn an_unregistered_name_is_not_a_loop() {
        let dir = tempfile::tempdir().unwrap();
        let state = state_with_plugin(dir.path());
        assert!(trigger_named(&state, "nope-loop").is_none());
        assert!(trigger_named(&state, "../etc").is_none());
    }
}

#[cfg(test)]
mod clear_history_tests {
    use crate::ui::routes::{UiRequest, UiResponse};
    use crate::ui::UiState;
    use axum::http::Method;
    use std::path::{Path, PathBuf};

    fn fixture() -> (tempfile::TempDir, UiState, PathBuf, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        let gitlab = d.path().join("outputs/history");
        let topic = d.path().join("outputs/topic-monitor/history");
        for (dir, files) in [(&gitlab, ["2026-12-01_080000.md", "2026-12-02_080000.md"]), (&topic, ["2026-12-01-ai.md", "2026-12-02-ai.md"])] {
            std::fs::create_dir_all(dir).unwrap();
            for f in files {
                std::fs::write(dir.join(f), "# run\n").unwrap();
            }
            std::fs::write(dir.join("keep.json"), "{}").unwrap();
        }
        (d, st, gitlab, topic)
    }

    fn post(st: &UiState, path: &str, body: &str) -> UiResponse {
        st.registry
            .dispatch(st, &UiRequest::new(Method::POST, path).with_body(body.to_string()))
            .unwrap()
    }

    fn md_count(dir: &Path) -> usize {
        std::fs::read_dir(dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".md")).count()
    }

    #[test]
    fn the_history_view_offers_clear_all_for_each_section_with_runs() {
        let (_d, st, _g, topic) = fixture();
        std::fs::remove_dir_all(&topic).unwrap();
        let html = st.registry.dispatch(&st, &UiRequest::get("/runs?view=history")).unwrap().body_text();
        assert!(html.contains("action='/history/clear'"), "{html}");
        assert!(!html.contains("action='/topic-monitor/history/clear'"), "{html}");
    }

    #[test]
    fn a_report_opens_beside_the_list_it_was_opened_from() {
        let (_d, st, _g, _t) = fixture();
        let get = |path: &str| st.registry.dispatch(&st, &UiRequest::get(path)).unwrap().body_text();
        let list = get("/runs?view=history");
        let topic = "/topic-monitor/history/2026-12-01-ai.md";
        assert!(list.contains("href='/history/2026-12-01_080000.md'") && list.contains(&format!("href='{topic}?from=runs'")), "{list}");
        let open = |href: &str| format!("<a class='pane-row is-open' href='{href}' aria-current='true'>");
        assert!(list.contains(&open("/runs?view=history")), "the summary: {list}");
        let html = get("/history/2026-12-01_080000.md");
        assert!(html.contains(&open("/history/2026-12-01_080000.md")), "{html}");
        assert!(html.contains("action='/history/2026-12-01_080000.md/delete'"), "{html}");
        let html = get(&format!("{topic}?from=runs"));
        assert!(html.contains(&open(&format!("{topic}?from=runs"))), "{html}");
        // From the automation's own pages it stays with the automations.
        let html = get(topic);
        assert!(!html.contains("class='pane-row") && html.contains("nav-list"), "{html}");
        // A list of its own links back to its view; Logs has no list and shows the view's.
        assert!(list.contains("<a class='pane-up' href='/insights'>"), "{list}");
        let logs = get("/runs?view=logs");
        assert!(!logs.contains("class='pane-row") && logs.contains("href='/insights?view=cost'"), "{logs}");
    }

    #[test]
    fn clearing_the_issue_loop_history_removes_only_its_reports() {
        let (_d, st, gitlab, topic) = fixture();
        let r = post(&st, "/history/clear", "csrf_token=tok");
        let to = r.header("Location").unwrap();
        assert!(to.starts_with("/runs?view=history&flash=") && to.contains("ok=1"), "{to}");
        assert_eq!(md_count(&gitlab), 0);
        assert!(gitlab.join("keep.json").exists());
        assert_eq!(md_count(&topic), 2);
    }

    #[test]
    fn clearing_the_topic_history_removes_only_its_reports() {
        let (_d, st, gitlab, topic) = fixture();
        let r = post(&st, "/topic-monitor/history/clear", "csrf_token=tok");
        assert!(r.header("Location").unwrap().contains("ok=1"));
        assert_eq!(md_count(&topic), 0);
        assert!(topic.join("keep.json").exists());
        assert_eq!(md_count(&gitlab), 2);
    }

    #[test]
    fn clearing_without_csrf_is_refused() {
        let (_d, st, gitlab, topic) = fixture();
        assert_eq!(post(&st, "/history/clear", "").status, 403);
        assert_eq!(post(&st, "/topic-monitor/history/clear", "csrf_token=nope").status, 403);
        assert_eq!((md_count(&gitlab), md_count(&topic)), (2, 2));
    }
}
