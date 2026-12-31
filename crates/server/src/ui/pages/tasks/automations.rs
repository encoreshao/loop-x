//! The automations on the Tasks page: a light row for each one that runs, waits or
//! just failed, and its details beside the list: what it does now, its log and its schedule.

use super::super::loops::{next_run_tile, schedule_summary};
use super::super::needs_you::run_output;
use super::super::queue::{Activity, ActivityState};
use super::detail::{close_link, section};
use super::{age_of, h, Place, Show};
use crate::ui::pages::loops_common::relative_time_dt;
use crate::ui::routes::UiCtx;
use crate::ui::{icons, nav};
use loopx_core::run_history;
use loopx_core::work::{Group, Kind, Task};

const ISSUES: &str = "issue-loop";

/// The activities that get a row. The Issues loop's progress is its issues: it has no
/// row where they are listed (one in progress for a run, or a planned one while it
/// waits), and otherwise one under every filter.
pub fn shown(all: Vec<Activity>, tasks: &[Task], show: Show) -> Vec<Activity> {
    let listed = |groups: &[Group]| {
        show != Show::Automations && tasks.iter().any(|t| t.kind == Kind::Issue && groups.contains(&t.group))
    };
    all.into_iter()
        .filter(|a| match (a.loop_name.as_str(), a.state) {
            (ISSUES, ActivityState::Running) => !listed(&[Group::InProgress]),
            (ISSUES, ActivityState::Waiting) => !listed(&[Group::InProgress, Group::Planned]),
            (ISSUES, ActivityState::Failed) => false,
            _ => show != Show::Issues,
        })
        .collect()
}

/// How `?task=` names an automation's row.
const PREFIX: &str = "auto:";

/// A project profile job has no loop, so it goes by its page.
fn id_of(a: &Activity) -> String {
    format!("{PREFIX}{}", if a.loop_name.is_empty() { &a.href } else { &a.loop_name })
}

pub fn is_id(task: &str) -> bool {
    task.starts_with(PREFIX)
}

fn mark(state: ActivityState) -> &'static str {
    match state {
        ActivityState::Running => "active",
        ActivityState::Waiting => "planned",
        ActivityState::Failed => "failed",
    }
}

pub fn row(ctx: &UiCtx, a: &Activity, place: &Place, open: &str) -> String {
    let id = id_of(a);
    format!(
        "<a class='work-task work-auto' href='{}' data-work-task='{}'{}><span class='work-mark is-{mark}' aria-hidden='true'></span>\
         <span class='work-line'><span class='work-title'>{}</span><span class='work-age'>{}</span></span>\
         <span class='work-line work-sub'><span class='work-state is-{mark}' title='{text}'>{text}</span></span></a>",
        h(&place.href(&id)),
        h(&id),
        if id == open { " aria-current='true'" } else { "" },
        h(&a.name),
        h(&a.at.map(|at| age_of(ctx, at)).unwrap_or_default()),
        mark = mark(a.state),
        text = h(&a.text),
    )
}

/// How many of the latest log entries, and lines of the run's output, are shown.
const ENTRIES: usize = 12;
const LINES: usize = 60;

/// What this automation wrote to the shared log, the newest first.
fn log(ctx: &UiCtx, name: &str) -> String {
    let path = run_history::unified_log_path(&ctx.state.repo_root);
    let tail = run_history::read_unified_log_tail(2000, &path).unwrap_or_default();
    let rows: String = run_history::parse_unified_log_entries(&tail)
        .iter()
        .rev()
        .filter(|e| e.source.as_deref() == Some(name))
        .take(ENTRIES)
        .map(|e| {
            let at = e.timestamp.as_deref().unwrap_or_default();
            let detail = e.detail.as_deref().unwrap_or_default();
            let bad = if detail.contains("FAILED") { " class='is-err'" } else { "" };
            // The date is said by the title: the column has room for the time.
            format!(
                "<li{bad}><time title='{}'>{}</time><span>{}</span></li>",
                h(at),
                h(at.get(11..16).unwrap_or(at)),
                h(detail)
            )
        })
        .collect();
    if rows.is_empty() { rows } else { format!("<ol class='work-log'>{rows}</ol>") }
}

fn output(ctx: &UiCtx, name: &str) -> String {
    let status = loopx_core::status::read_status(&ctx.state.status_path_for_loop(name));
    let Some((_, text)) = run_output(ctx.state, &status).filter(|(_, t)| !t.is_empty()) else {
        return String::new();
    };
    let lines: Vec<&str> = text.lines().collect();
    let from = lines.len().saturating_sub(LINES);
    format!("<pre class='work-output'>{}</pre>", h(&lines[from..].join("\n")))
}

fn stop(ctx: &UiCtx, a: &Activity, id: &str, place: &Place) -> String {
    let (action, entry) = match (&a.entry, a.loop_name.as_str(), a.state) {
        (Some(entry), ..) => ("stop-automation", entry.as_str()),
        // A run started outside the queue.
        (None, ISSUES, ActivityState::Running) => ("stop-run", ""),
        _ => return String::new(),
    };
    let label = if a.state == ActivityState::Running { ctx.t("Stop") } else { ctx.t("Remove") };
    format!(
        "<form method='post' action='/tasks/{action}'>{}<input type='hidden' name='id' value='{}'><input type='hidden' name='task' value='{}'>\
         <input type='hidden' name='show' value='{}'><button type='submit' class='btn btn-neutral'>{}</button></form>",
        ctx.csrf_input(),
        h(entry),
        h(id),
        place.show.key(),
        h(&label)
    )
}

fn facts(ctx: &UiCtx, name: &str, a: Option<&Activity>) -> String {
    let mut rows: Vec<(String, String)> = Vec::new();
    if let Some((a, at)) = a.and_then(|a| Some((a, a.at?))) {
        let label = match a.state {
            ActivityState::Running => ctx.t("Started"),
            ActivityState::Waiting => ctx.t("Waiting since"),
            ActivityState::Failed => ctx.t("Failed"),
        };
        rows.push((label, relative_time_dt(ctx.state.now(), at.fixed_offset())));
    }
    if let Some(l) = nav::registered_loops(ctx.state).iter().find(|l| l["name"].as_str() == Some(name)) {
        rows.push((ctx.t("Schedule"), schedule_summary(ctx, l)));
    }
    if let Some((next, _)) = next_run_tile(ctx, name) {
        rows.push((ctx.t("Next run"), next));
    }
    let rows: String =
        rows.iter().map(|(k, v)| format!("<div><dt>{}</dt><dd>{}</dd></div>", h(k), h(v))).collect();
    format!("<dl class='work-facts'>{rows}</dl>")
}

/// The open automation. One that is no longer listed still says how its last run went;
/// `None` when there is no such automation.
pub fn detail(ctx: &UiCtx, all: &[Activity], id: &str, place: &Place) -> Option<String> {
    let a = all.iter().find(|a| id_of(a) == id);
    let name = id.strip_prefix(PREFIX)?;
    let known = nav::registered_loops(ctx.state).iter().any(|l| l["name"].as_str() == Some(name));
    let last = loopx_core::status::read_status(&ctx.state.status_path_for_loop(name));
    let failed = matches!(crate::snapshot::effective_state(&last).as_str(), "failed" | "stale");
    let (title, href, mark, words) = match a {
        Some(a) => (a.name.clone(), a.href.clone(), mark(a.state), a.text.clone()),
        None if known => (
            loopx_core::loops_config::display_name(name),
            format!("/loops/{}", crate::ui::pyfmt::quote(name, "")),
            if failed { "failed" } else { "planned" },
            if failed { ctx.t("Last run failed") } else { ctx.t("Not running") },
        ),
        None => return None,
    };
    let running = a.is_some_and(|a| a.state == ActivityState::Running);
    let now = if running {
        format!(
            "<div class='work-live' role='status'><span class='md-spinner' aria-hidden='true'></span><p>{}</p></div>",
            h(&words)
        )
    } else {
        String::new()
    };
    let (log, output) = if name.starts_with('/') { Default::default() } else { (log(ctx, name), output(ctx, name)) };
    let log = if log.is_empty() { format!("<p class='work-note'>{}</p>", h(&ctx.t("No log entries yet."))) } else { log };
    let details = h(&ctx.t("Details"));
    Some(
        [
            format!(
                "<div class='pane-item'><header class='pane-head work-head'><div class='work-bar'>{}<p class='work-crumb'>{}</p>\
                 <button type='button' class='pane-tool' data-pane-details aria-controls='pane-details' aria-expanded='false'>{details}</button></div>\
                 <h2>{}</h2><p class='work-standing'><span class='work-mark is-{mark}' aria-hidden='true'></span>{}</p></header>\
                 <div class='pane-scroll work-body' data-pane-scroll='main' tabindex='0'>",
                close_link(ctx, place),
                h(&ctx.t("Automation")),
                h(&title),
                h(&match a.map(|a| a.state) {
                    Some(ActivityState::Running) => ctx.t("Running"),
                    _ => words.clone(),
                }),
            ),
            now,
            format!(
                "<div class='work-actions'>{}<a class='btn btn-neutral' href='{}'>{}</a></div>",
                a.map(|a| stop(ctx, a, id, place)).unwrap_or_default(),
                h(&href),
                h(&ctx.t("Open automation"))
            ),
            section(&ctx.t("Steps"), &log),
            section(&ctx.t("Run output"), &output),
            format!(
                "</div></div><aside class='pane-details' id='pane-details' data-pane-scroll='details' tabindex='-1' aria-label='{details}'>\
                 <button type='button' class='pane-tool pane-shut' data-pane-details aria-controls='pane-details' aria-label='{}'>{}</button>",
                h(&ctx.t("Close")),
                icons::icon("close"),
            ),
            section(&ctx.t("Details"), &facts(ctx, name, a)),
            "</aside>".into(),
        ]
        .concat(),
    )
}
