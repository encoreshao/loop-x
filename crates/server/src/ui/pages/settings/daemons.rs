//! Daemons view: launchd agents of this checkout plus the loops registry.

use super::super::loops::schedule_summary;
use super::super::loops_common::{custom_select, flash_html, relative_time};
use crate::ui::consts;
use crate::ui::pyfmt;
use crate::ui::routes::UiCtx;
use crate::ui::rows;
use crate::ui::template::{Scope, Template};
use loopx_core::custom_loops::is_custom_entry;
use loopx_core::launchd::{self, Daemon};
use loopx_core::loops_config::{self, py_truthy};
use serde_json::Value;
use std::collections::BTreeSet;

pub const RETURN_TO_DEFAULT: &str = "/settings?view=daemons";
pub const RETURN_TO_ALLOWED: [&str; 2] = ["/loops", RETURN_TO_DEFAULT];

pub fn launchctl(ctx: &UiCtx) -> launchd::Launchctl {
    launchd::Launchctl {
        command: ctx.state.launchctl.clone(),
        list_file: Some(ctx.state.repo_root.join("outputs").join("launchctl_list.txt")),
    }
}

fn weekday_labels() -> Vec<(String, String)> {
    consts::list("dashboard_server", "_WEEKDAY_LABELS")
        .iter()
        .map(|p| {
            (
                p[0].as_str().unwrap_or("").to_string(),
                p[1].as_str().unwrap_or("").to_string(),
            )
        })
        .collect()
}

fn days_of_month() -> Vec<String> {
    (1..=31).map(|d| d.to_string()).collect()
}

/// `_schedule_form_html`: one daemon's schedule editor.
fn schedule_form(ctx: &UiCtx, d: &Daemon, csrf: &str) -> String {
    let entries: Vec<&Value> = match d.schedule.as_ref() {
        Some(Value::Array(a)) => a.iter().collect(),
        Some(v) if py_truthy(v) => vec![v],
        _ => Vec::new(),
    };
    let objs = || entries.iter().filter_map(|e| e.as_object());
    let mut hours: Vec<&Value> = Vec::new();
    let mut minutes: Vec<&Value> = Vec::new();
    for e in objs() {
        for (key, set) in [("Hour", &mut hours), ("Minute", &mut minutes)] {
            let v = e.get(key).unwrap_or(&Value::Null);
            if !set.contains(&v) {
                set.push(v);
            }
        }
    }
    let hour = if hours.len() == 1 { hours[0].as_i64().unwrap_or(9) } else { 9 };
    let minute = if minutes.len() == 1 { minutes[0].as_i64().unwrap_or(0) } else { 0 };
    let day_of_month = objs().find_map(|e| e.get("Day").cloned());
    let mut selected: BTreeSet<i64> = objs().filter_map(|e| e.get("Weekday").and_then(Value::as_i64)).collect();
    let frequency = if day_of_month.as_ref().is_some_and(py_truthy) {
        "Monthly"
    } else if !selected.is_empty() {
        "Weekly"
    } else {
        "Daily"
    };
    if selected.is_empty() {
        selected = (0..7).collect();
    }
    let checkboxes: String = weekday_labels()
        .iter()
        .map(|(value, label)| {
            let on = value.parse::<i64>().is_ok_and(|v| selected.contains(&v));
            format!(
                "<label class='md-checkbox weekday-check'><input type='checkbox' name='weekday' value='{value}'{}> {}</label>",
                if on { " checked" } else { "" },
                pyfmt::escape(&ctx.t(label))
            )
        })
        .collect();
    let day = day_of_month
        .as_ref()
        .filter(|v| py_truthy(v))
        .map(loops_config::py_str)
        .unwrap_or_else(|| "1".to_string());
    let day_select = custom_select_plain_str("day_of_month", &days_of_month(), &day);
    let freq_opts: Vec<(String, String)> = ["Daily", "Weekly", "Monthly"]
        .iter()
        .map(|f| (f.to_string(), ctx.t(f)))
        .collect();
    let freq_select = custom_select("frequency", &freq_opts, Some(frequency), None);
    let weekly = if frequency == "Weekly" { "" } else { " style='display:none'" };
    let monthly = if frequency == "Monthly" { "" } else { " style='display:none'" };
    format!(
        "<form method='post' action='/daemons/{}/schedule' class='daemon-action-form schedule-form'>\
{csrf}\
<input type='time' name='time' value='{hour:02}:{minute:02}'>\
{freq_select}\
<span class='weekday-checks weekly-controls'{weekly}>{checkboxes}</span>\
<span class='monthly-controls'{monthly}>{}</span>\
<button type='submit' class='btn btn-neutral'>{}</button>\
</form>",
        pyfmt::escape(&d.file),
        ctx.tf("on day {day}", &[("day", &day_select)]),
        pyfmt::escape(&ctx.t("Save schedule"))
    )
}

fn custom_select_plain_str(name: &str, options: &[String], selected: &str) -> String {
    super::super::loops_common::custom_select_plain(name, options, Some(selected), None)
}

fn return_to_input(return_to: Option<&str>) -> String {
    match return_to {
        Some(r) if !r.is_empty() => format!(
            "<input type='hidden' name='return_to' value='{}'>",
            pyfmt::escape(r)
        ),
        _ => String::new(),
    }
}

/// `_loop_schedule_form_html`.
fn loop_schedule_form(ctx: &UiCtx, entry: &Value, csrf: &str) -> String {
    let empty = serde_json::Map::new();
    let schedule = entry.get("schedule").and_then(Value::as_object).unwrap_or(&empty);
    let freq_key = match schedule.get("frequency").and_then(Value::as_str) {
        Some(f @ ("daily" | "weekly" | "monthly" | "hourly")) => f.to_string(),
        _ => {
            if schedule.get("weekdays").and_then(Value::as_str) == Some("all") {
                "daily".to_string()
            } else {
                "weekly".to_string()
            }
        }
    };
    let mut frequency = freq_key.clone();
    frequency[..1].make_ascii_uppercase();
    let int_of = |key: &str, default: i64| -> Option<i64> {
        match schedule.get(key) {
            None => Some(default),
            Some(v) => v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())),
        }
    };
    let time_value = match (int_of("hour", 9), int_of("minute", 0)) {
        (Some(h), Some(m)) => format!("{h:02}:{m:02}"),
        _ => "09:00".to_string(),
    };
    let selected: BTreeSet<String> = match schedule.get("weekdays") {
        Some(Value::Array(a)) => a.iter().map(loops_config::py_str).collect(),
        _ => consts::list("dashboard_server", "_LOOP_WEEKDAY_LABELS")
            .iter()
            .map(|p| p[0].as_str().unwrap_or("").to_string())
            .collect(),
    };
    let checkboxes: String = consts::list("dashboard_server", "_LOOP_WEEKDAY_LABELS")
        .iter()
        .map(|p| {
            let (value, label) = (p[0].as_str().unwrap_or(""), p[1].as_str().unwrap_or(""));
            format!(
                "<label class='md-checkbox weekday-check'><input type='checkbox' name='weekday' value='{value}'{}> {}</label>",
                if selected.contains(value) { " checked" } else { "" },
                pyfmt::escape(&ctx.t(label))
            )
        })
        .collect();
    let day = schedule
        .get("day")
        .filter(|v| py_truthy(v))
        .map(loops_config::py_str)
        .unwrap_or_else(|| "1".to_string());
    let day_select = custom_select_plain_str("day_of_month", &days_of_month(), &day);
    let interval_value = match schedule.get("interval_minutes").filter(|v| py_truthy(v)) {
        Some(m) => format!("{}m", loops_config::py_str(m)),
        None => schedule
            .get("interval_hours")
            .filter(|v| py_truthy(v))
            .map(loops_config::py_str)
            .unwrap_or_else(|| "4".to_string()),
    };
    let mut interval_options: Vec<(String, String)> = Vec::new();
    for m in consts::list("dashboard_server", "_LOOP_MINUTE_INTERVAL_CHOICES") {
        let m = m.as_str().unwrap_or("");
        interval_options.push((format!("{m}m"), ctx.tf("{n} minutes", &[("n", m)])));
    }
    for h in consts::list("dashboard_server", "_LOOP_HOURLY_INTERVAL_CHOICES") {
        let h = h.as_str().unwrap_or("");
        interval_options.push((h.to_string(), ctx.tf("{n} hour(s)", &[("n", h)])));
    }
    let interval_select = custom_select("interval_hours", &interval_options, Some(&interval_value), None);
    let freqs: Vec<(String, String)> =
        ["Daily", "Weekly", "Monthly", "Hourly"].iter().map(|f| (f.to_string(), ctx.t(f))).collect();
    let freq_select = custom_select("frequency", &freqs, Some(&frequency), None);
    let hide = |show: bool| if show { "" } else { " style='display:none'" };
    let name = pyfmt::escape(&entry.get("name").map_or("?".to_string(), loops_config::py_str));
    let (missed, precheck) = super::super::loops_common::schedule_extras(ctx, schedule);
    let field = |class: &str, show: bool, label: String, control: String| {
        format!(
            "<div class='set-field {class}'{}><span>{}</span><div>{control}</div></div>",
            hide(show),
            pyfmt::escape(&label)
        )
    };
    format!(
        "<form method='post' action='/daemons/loops/{name}/schedule' class='set-form schedule-form'>{csrf}{}{}{}{}{}{}{}\
<button type='submit' class='btn btn-neutral'>{}</button></form>",
        return_to_input(None),
        field("", true, ctx.t("Repeats"), freq_select),
        field("weekly-controls", frequency == "Weekly", ctx.t("On these days"), format!("<span class='weekday-checks'>{checkboxes}</span>")),
        field("monthly-controls", frequency == "Monthly", ctx.t("Day of the month"), day_select),
        field("hourly-controls", frequency == "Hourly", ctx.t("Every"), interval_select),
        field("time-control", frequency != "Hourly", ctx.t("Time"), format!("<input type='time' name='time' value='{time_value}'>{missed}")),
        field("", true, ctx.t("Check first"), precheck),
        pyfmt::escape(&ctx.t("Save schedule")),
    )
}

/// The loop's own AI CLI account folder (`ai_config_dir`); blank is the default account.
fn loop_account_form(ctx: &UiCtx, entry: &Value, csrf: &str) -> String {
    let name = pyfmt::escape(&entry.get("name").map_or("?".to_string(), loops_config::py_str));
    let dir = entry.get("ai_config_dir").and_then(Value::as_str).unwrap_or("");
    format!(
        "<form method='post' action='/daemons/loops/{name}/account' class='set-form'>{csrf}{}\
<div class='set-field'><span>{}</span><div>\
<input type='text' name='ai_config_dir' class='precheck-input' value='{}' maxlength='{}' placeholder='{}'><small>{}</small></div></div>\
<button type='submit' class='btn btn-neutral'>{}</button></form>",
        return_to_input(None),
        pyfmt::escape(&ctx.t("AI account")),
        pyfmt::escape(dir),
        loops_config::MAX_AI_CONFIG_DIR_CHARS,
        pyfmt::escape(&ctx.t("AI account folder (optional)")),
        pyfmt::escape(&ctx.t("Run this automation on another Claude Code, Codex or Grok account: that account's config folder (CLAUDE_CONFIG_DIR, CODEX_HOME or GROK_HOME). Blank uses your default account.")),
        pyfmt::escape(&ctx.t("Save account")),
    )
}

fn loop_action(ctx: &UiCtx, entry: &Value, label: &str, csrf: &str) -> String {
    let name = pyfmt::escape(&entry.get("name").map_or("?".to_string(), loops_config::py_str));
    let enabled = entry.get("enabled").is_none_or(py_truthy);
    let (action, class, says) = if enabled {
        ("disable", "is-on", ctx.tf("Disable {name}", &[("name", label)]))
    } else {
        ("enable", "is-off", ctx.tf("Enable {name}", &[("name", label)]))
    };
    let says = pyfmt::escape(&says);
    format!(
        "<form method='post' action='/daemons/loops/{name}/{action}'>{csrf}{}\
<button type='submit' class='switch {class}' role='switch' aria-checked='{enabled}' aria-label='{says}' title='{says}'>\
<span class='switch-thumb'></span></button></form>",
        return_to_input(None)
    )
}

/// One automation: when it runs and how its last run went, in words. Its forms open under it.
fn loop_row(ctx: &UiCtx, entry: &Value, csrf: &str) -> String {
    let name = entry.get("name").map_or("?".to_string(), loops_config::py_str);
    let label = loops_config::display_name(&name);
    let status = loopx_core::status::read_status(&ctx.state.status_path_for_loop(&name));
    let updated = status.get("updated_at").and_then(Value::as_str).unwrap_or("");
    let last = if updated.is_empty() {
        ctx.t("Not run yet")
    } else {
        ctx.tf("Last run {ago}", &[("ago", &relative_time(ctx.state.now(), updated))])
    };
    let effective = crate::snapshot::effective_state(&status);
    let when = pyfmt::escape(&schedule_summary(ctx, entry));
    // A run that is going on says so itself.
    let about = if effective == "running" { when } else { format!("{when} · {}", pyfmt::escape(&last)) };
    let state = match effective.as_str() {
        "running" => rows::status("busy", &ctx.t("Running"), ""),
        "failed" | "stale" => rows::status("bad", &ctx.t("Last run failed"), ""),
        _ => String::new(),
    };
    let page = format!("/loops/{}?view=settings", pyfmt::quote(&name, ""));
    let id = format!("edit-{}", pyfmt::escape(&name));
    let edit = pyfmt::escape(&ctx.t("Edit"));
    let named = pyfmt::escape(&ctx.tf("Edit {name}", &[("name", &label)]));
    // One made by the user has its own form, which has no shell command in it.
    let (button, below) = if is_custom_entry(entry) {
        (format!("<a class='btn btn-neutral' href='{}' aria-label='{named}'>{edit}</a>", pyfmt::escape(&page)), String::new())
    } else {
        (
            format!("<button type='button' class='btn btn-neutral' data-set-open aria-controls='{id}' aria-expanded='false' aria-label='{named}'>{edit}</button>"),
            format!(
                "<div class='set-edit' id='{id}' hidden>{}{}</div>",
                loop_schedule_form(ctx, entry, csrf),
                loop_account_form(ctx, entry, csrf)
            ),
        )
    };
    rows::row(&rows::Row {
        title: &label,
        about: &format!("<p>{about}</p>"),
        status: &state,
        actions: &format!("{button}{}", loop_action(ctx, entry, &label, csrf)),
        below: &below,
        ..Default::default()
    })
}

/// The automations that are on, then the ones that are off.
fn registered_loops(ctx: &UiCtx) -> String {
    let loops =
        loops_config::list_loops(&ctx.state.loops_config_path(), Some(&ctx.state.loops_template_path())).unwrap_or_default();
    if loops.is_empty() {
        return format!("<p>{}</p>", pyfmt::escape(&ctx.t("No automations registered yet.")));
    }
    let csrf = ctx.csrf_input();
    let (on, off): (Vec<&Value>, Vec<&Value>) =
        loops.iter().partition(|l| l.get("enabled").is_none_or(py_truthy));
    let group = |heading: String, some: &[&Value]| {
        if some.is_empty() {
            return String::new();
        }
        let list: String = some.iter().map(|l| loop_row(ctx, l, &csrf)).collect();
        rows::group(&heading, some.len(), "", &list)
    };
    [group(ctx.t("Turned on"), &on), group(ctx.t("Turned off"), &off), rows::SCRIPT.into()].concat()
}

fn daemon_row(ctx: &UiCtx, d: &Daemon, csrf: &str) -> String {
    if let Some(err) = &d.error {
        return format!(
            "<tr><td>{}</td><td colspan='5'>{}</td></tr>",
            pyfmt::escape(&d.file),
            pyfmt::escape(&ctx.tf("error parsing plist: {error}", &[("error", err)]))
        );
    }
    let label = d.label.clone().filter(|l| !l.is_empty()).unwrap_or_else(|| d.file.clone());
    let safe_file = pyfmt::escape(&d.file);
    let safe_label = pyfmt::escape(&label);
    let (pill, action) = if d.loaded {
        let text = match &d.pid {
            Some(pid) => ctx.tf("loaded (pid {pid})", &[("pid", &pyfmt::escape(pid))]),
            None => ctx.t("loaded"),
        };
        let disable = pyfmt::escape(&ctx.tf("Disable {name}", &[("name", &label)]));
        (
            format!(
                "<span class='pill pill-green'>{}{}</span>",
                consts::ds("_CHECK_ICON"),
                pyfmt::escape(&text)
            ),
            format!(
                "<form method='post' action='/daemons/{safe_file}/disable' class='daemon-action-form'>{csrf}\
<button type='submit' class='switch is-on' role='switch' aria-checked='true' aria-label='{disable}' title='{disable}'>\
<span class='switch-thumb'></span></button></form>"
            ),
        )
    } else {
        let enable = pyfmt::escape(&ctx.tf("Enable {name}", &[("name", &label)]));
        let confirm = pyfmt::escape(&ctx.tf(
            "Enable {name}? This will let it start running on its schedule.",
            &[("name", &label)],
        ));
        (
            format!("<span class='pill pill-grey'>{}</span>", pyfmt::escape(&ctx.t("not loaded"))),
            format!(
                "<form method='post' action='/daemons/{safe_file}/enable' class='daemon-action-form'>{csrf}\
<button type='submit' class='switch is-off' role='switch' aria-checked='false' aria-label='{enable}' title='{enable}' data-confirm=\"{confirm}\">\
<span class='switch-thumb'></span></button></form>"
            ),
        )
    };
    let runs: Vec<String> = d.program_arguments.iter().map(loops_config::py_str).collect();
    if launchd::is_managed_daemon(&d.file) {
        // Installed and removed from its connector's view only (opt-in, with a
        // confirmation): no switch and no schedule here.
        let managed = format!(
            "<a class='pill pill-link' href=\"{}\">{}</a>",
            pyfmt::escape(&crate::ui::pages::slack_agent::listener_href(ctx.state)),
            pyfmt::escape(&ctx.t("Managed by Slack settings"))
        );
        return format!(
            "<tr><td>{safe_label}</td><td>{pill}</td><td>{}</td><td><code>{}</code></td><td>—</td><td>{managed}</td></tr>",
            pyfmt::escape(&launchd::describe_trigger(d)),
            pyfmt::escape(&runs.join(" "))
        );
    }
    let schedule = if d.schedule.is_some() {
        schedule_form(ctx, d, csrf)
    } else {
        "—".to_string()
    };
    format!(
        "<tr><td>{safe_label}</td><td>{pill}</td><td>{}</td><td><code>{}</code></td><td>{schedule}</td><td>{action}</td></tr>",
        pyfmt::escape(&launchd::describe_trigger(d)),
        pyfmt::escape(&runs.join(" "))
    )
}

pub fn body(ctx: &UiCtx, flash: Option<&str>, flash_ok: bool) -> String {
    let ctl = launchctl(ctx);
    let daemons = launchd::get_daemons_status(&ctx.state.repo_root.join("launchd"), &ctl.list_output());
    let csrf = ctx.csrf_input();
    let rows: String = daemons.iter().map(|d| daemon_row(ctx, d, &csrf)).collect();
    let daemons_html = if rows.is_empty() {
        format!("<p>{}</p>", pyfmt::escape(&ctx.t("No launchd agents are installed. In the LoopX app, scheduled automations run from the app itself while it is open (LoopX Settings → Run scheduled automations while LoopX is open), checking every 15 minutes; the schedules are in Registered Automations below.")))
    } else {
        format!(
            "<div class='table-wrap'><table class='daemons'>\
<thead><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr></thead>\
<tbody>{rows}</tbody></table></div>",
            pyfmt::escape(&ctx.t("Label")),
            pyfmt::escape(&ctx.t("Status")),
            pyfmt::escape(&ctx.t("Trigger")),
            pyfmt::escape(&ctx.t("Runs")),
            pyfmt::escape(&ctx.t("Schedule")),
            pyfmt::escape(&ctx.t("Action"))
        )
    };
    let subtitle =
        pyfmt::escape(&ctx.t("When each automation runs and how its last run went. Edit one to change its schedule."));
    let mut scope = Scope::new(ctx.lang);
    scope
        .var("flash_html", flash_html(flash, flash_ok))
        .var("daemons_html", daemons_html)
        .var("registered_loops_subtitle", subtitle)
        .var("registered_loops_html", registered_loops(ctx));
    Template::named("settings_daemons_body")
        .render(&scope)
        .unwrap_or_else(|e| panic!("{e}"))
}
