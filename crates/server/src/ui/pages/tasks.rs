//! Tasks: `/tasks` lists every task (`loopx_core::work`) grouped by project, what needs
//! you first, with the automations that belong to no project under their own heading
//! and the planned and closed ones folded below. `?project=` shows one project;
//! `?task=` opens a task's details beside the list (`detail`). The page asks
//! `/tasks/fragment` again every 3 seconds.

#[path = "tasks/detail.rs"]
mod detail;

use super::queue;
use super::runs::stop_message;
use crate::ui::badge::default_badge;
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use crate::ui::shell::{render_shell, ShellOpts};
use crate::ui::{icons, nav, pyfmt, tasks};
use loopx_core::orchestrate::{control, record};
use loopx_core::work::{self, Group, Kind, Outcome, StepState, Task};
use serde_json::json;
use std::path::Path;

pub fn register(r: &mut Registry) {
    r.get("/tasks", page);
    r.get("/tasks/fragment", fragment);
    r.get("/work", moved);
    r.post("/tasks/stop-run", post_stop_run);
    r.post("/tasks/orchestration/:action", post_orchestration);
}

pub(super) fn h(s: &str) -> String {
    pyfmt::escape(s)
}

/// The page's own address for a project filter and an open task.
pub(in crate::ui) fn href(project: &str, task: &str) -> String {
    let mut q = Vec::new();
    if !project.is_empty() {
        q.push(format!("project={}", pyfmt::quote(project, "")));
    }
    if !task.is_empty() {
        q.push(format!("task={}", pyfmt::quote(task, "")));
    }
    if q.is_empty() {
        "/tasks".into()
    } else {
        format!("/tasks?{}", q.join("&"))
    }
}

/// "now", "4m", "2h", "3d".
pub(super) fn age(ctx: &UiCtx, at: &str) -> String {
    let Some(at) = loopx_core::needs_you::parse_time(at) else {
        return String::new();
    };
    match (ctx.state.now() - at).num_minutes() {
        m if m < 1 => ctx.t("now"),
        m if m < 60 => format!("{m}m"),
        m if m < 24 * 60 => format!("{}h", m / 60),
        m => format!("{}d", m / (24 * 60)),
    }
}

pub(in crate::ui) fn step_name(ctx: &UiCtx, name: &str) -> String {
    match name {
        "Understand" => ctx.t("Understand"),
        "Code" => ctx.t("Code"),
        "Test" => ctx.t("Test"),
        "Review" => ctx.t("Review"),
        "Merge request" => ctx.t("Merge request"),
        "Answered" => ctx.t("Answered"),
        "Plan" => ctx.t("Plan"),
        "Work" => ctx.t("Work"),
        "Combine" => ctx.t("Combine"),
        "Reading the merge request" => ctx.t("Reading the merge request"),
        "Reading the review feedback" => ctx.t("Reading the review feedback"),
        "Preparing the worktree" => ctx.t("Preparing the worktree"),
        "Agent fixing the feedback" => ctx.t("Agent fixing the feedback"),
        "Checking and pushing the changes" => ctx.t("Checking and pushing the changes"),
        "Replying on the merge request" => ctx.t("Replying on the merge request"),
        other => other.to_string(),
    }
}

fn outcome_name(ctx: &UiCtx, o: Outcome) -> String {
    match o {
        Outcome::Answered => ctx.t("Answered"),
        Outcome::MrOpened => ctx.t("MR opened"),
        Outcome::Waiting => ctx.t("Waiting"),
        Outcome::Escalated => ctx.t("Escalated"),
        Outcome::Failed => ctx.t("Failed"),
        Outcome::Paused => ctx.t("Paused"),
        Outcome::Stopped => ctx.t("Stopped"),
        Outcome::Interrupted => ctx.t("Interrupted"),
        Outcome::Done => ctx.t("Done"),
    }
}

/// `(the row's mark, where the task stands in words)`.
pub(super) fn standing(ctx: &UiCtx, t: &Task) -> (&'static str, String) {
    match (t.group, t.outcome) {
        (Group::NeedsYou, _) => ("needs", ctx.t("Needs you")),
        (Group::Planned, _) => ("planned", ctx.t("Planned")),
        (Group::Closed, Some(o)) => (
            match o {
                Outcome::Answered | Outcome::MrOpened | Outcome::Done => "done",
                Outcome::Failed | Outcome::Escalated | Outcome::Interrupted => "failed",
                Outcome::Waiting | Outcome::Paused | Outcome::Stopped => "idle",
            },
            outcome_name(ctx, o),
        ),
        _ => {
            let step = t.steps.iter().position(|s| s.state == StepState::Current);
            let name = step.map(|i| step_name(ctx, t.steps[i].name)).unwrap_or_default();
            let text = match (t.kind, t.count, step) {
                (Kind::Orchestration, Some((done, all)), Some(1)) => ctx.tf(
                    "{done} of {total} done",
                    &[("done", &done.to_string()), ("total", &all.to_string())],
                ),
                (Kind::MrFix, _, Some(i)) => ctx.tf(
                    "{step} · step {n} of {total}",
                    &[
                        ("step", &name),
                        ("n", &(i + 1).to_string()),
                        ("total", &t.steps.len().to_string()),
                    ],
                ),
                _ if t.attempt > 1 => {
                    ctx.tf("{step} · attempt {n}", &[("step", &name), ("n", &t.attempt.to_string())])
                }
                _ => name,
            };
            ("active", text)
        }
    }
}

pub(in crate::ui) fn title(ctx: &UiCtx, t: &Task) -> String {
    match (&t.iid, t.title.trim()) {
        (Some(iid), "") => ctx.tf("Issue #{number}", &[("number", iid)]),
        (None, "") => ctx.t("Untitled task"),
        (_, title) => title.to_string(),
    }
}

fn task_row(ctx: &UiCtx, t: &Task, project: &str, open: &str) -> String {
    let (mark, words) = standing(ctx, t);
    let number = t.iid.as_ref().map(|i| format!("<span class='work-num'>#{}</span>", h(i))).unwrap_or_default();
    let selected = if t.id == open { " aria-current='true'" } else { "" };
    let kind = match t.kind {
        Kind::Issue => None,
        Kind::Orchestration => Some(ctx.t("Orchestration")),
        Kind::MrFix => Some(ctx.t("Fix now")),
    };
    // The heading says the project, except in the lists that mix them.
    let mixed = project.is_empty() && matches!(t.group, Group::Planned | Group::Closed);
    let of: Vec<String> = kind.into_iter().chain(t.project.clone().filter(|_| mixed)).collect();
    let of = if of.is_empty() {
        String::new()
    } else {
        format!("<span class='work-of'>{}</span>", h(&of.join(" · ")))
    };
    format!(
        "<a class='work-task' href='{}' data-work-task='{}'{selected}><span class='work-mark is-{mark}' aria-hidden='true'></span>\
         {number}<span class='work-title'>{}</span>{of}<span class='work-state is-{mark}'>{}</span><span class='work-age'>{}</span></a>",
        h(&href(project, &t.id)),
        h(&t.id),
        h(&title(ctx, t)),
        h(&words),
        h(&age(ctx, &t.updated_at)),
    )
}

fn heading(ctx: &UiCtx, alias: &str, project: &str, active: usize) -> String {
    let name = if project.is_empty() {
        format!("<a href='{}'>{}</a>", h(&href(alias, "")), h(alias))
    } else {
        h(alias)
    };
    let count = if active == 0 {
        String::new()
    } else {
        format!("<span>{}</span>", h(&ctx.tf("{count} active", &[("count", &active.to_string())])))
    };
    format!("<div class='work-group-head'><h2>{name}</h2>{count}</div>")
}

fn fold(ctx: &UiCtx, key: &str, label: &str, rows: &[String], open: bool) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let open = if open { " open" } else { "" };
    format!(
        "<details class='work-fold' data-work-fold='{key}'{open}><summary>{}{} <span>{}</span></summary>{}</details>",
        icons::icon("expand_more"),
        h(&ctx.t(label)),
        rows.len(),
        rows.concat(),
    )
}

/// When the next enabled automation runs: "Issues · 2026-12-26 10:00".
fn next_run(ctx: &UiCtx) -> Option<String> {
    let due = ctx.t("Due now");
    nav::registered_loops(ctx.state)
        .iter()
        .filter(|l| nav::loop_is_visible(ctx.state, l))
        .filter_map(|l| l["name"].as_str())
        .filter_map(|name| {
            let (at, _) = super::loops::next_run_tile(ctx, name)?;
            let order = match &at {
                a if *a == due => String::new(),
                a if a.starts_with(|c: char| c.is_ascii_digit()) => a.clone(),
                _ => return None,
            };
            Some((order, format!("{} · {at}", loopx_core::loops_config::display_name(name))))
        })
        .min()
        .map(|(_, text)| text)
}

fn list_html(ctx: &UiCtx, all: &[Task], project: &str, open: &str) -> String {
    let shown: Vec<&Task> =
        all.iter().filter(|t| project.is_empty() || t.project.as_deref() == Some(project)).collect();
    // The issue run is left out of the automations once one of its issues is a row.
    let listed = all
        .iter()
        .any(|t| t.kind == Kind::Issue && matches!(t.group, Group::InProgress | Group::Planned));
    let rows = queue::rows(ctx, listed);
    let task = |t: &&Task| task_row(ctx, t, project, open);
    let active = |t: &&&Task| matches!(t.group, Group::NeedsYou | Group::InProgress);

    // Projects in the order of their first task: needs you first, then newest.
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    let mut other: Vec<String> = Vec::new();
    let mut put = |alias: Option<&str>, html: String| match alias {
        None => other.push(html),
        Some(a) => match groups.iter_mut().find(|(g, _)| g == a) {
            Some((_, rows)) => rows.push(html),
            None => groups.push((a.to_string(), vec![html])),
        },
    };
    for t in shown.iter().filter(active) {
        put(t.project.as_deref(), task(t));
    }
    for (alias, html) in rows.running {
        if project.is_empty() || alias.as_deref() == Some(project) {
            put(alias.as_deref(), html);
        }
    }
    let group = |head: String, rows: &[String]| {
        format!("<section class='card work-group'>{head}{}</section>", rows.concat())
    };
    let mut out: Vec<String> =
        groups.iter().map(|(alias, rows)| group(heading(ctx, alias, project, rows.len()), rows)).collect();
    if !other.is_empty() {
        let head = format!("<div class='work-group-head'><h2>{}</h2></div>", h(&ctx.t("Other automations")));
        out.push(group(head, &other));
    }
    let idle = out.is_empty();
    if idle {
        let next = next_run(ctx)
            .map(|n| format!("<p>{}</p>", h(&ctx.tf("Next: {run}", &[("run", &n)]))))
            .unwrap_or_default();
        out.push(format!(
            "<section class='card work-empty'><h2>{}</h2>{next}</section>",
            h(&ctx.t("Nothing in progress"))
        ));
    }
    let of = |g: Group| shown.iter().filter(move |t| t.group == g).map(task).collect::<Vec<_>>();
    let (mut planned, mut closed) = (of(Group::Planned), of(Group::Closed));
    if project.is_empty() {
        planned.extend(rows.queued);
        closed.extend(rows.recent);
    }
    // Both labels are spelled out for the translation check.
    let _ = (ctx.t("Planned"), ctx.t("Closed"));
    out.push(fold(ctx, "planned", "Planned", &planned, false));
    out.push(fold(ctx, "closed", "Closed", &closed, idle));
    out.concat()
}

struct View {
    list: String,
    detail: String,
    active: tasks::ActiveTasks,
}

fn view(ctx: &UiCtx) -> View {
    let q = ctx.query();
    let project = q.first("project").unwrap_or_default().to_string();
    let open = q.first("task").unwrap_or_default().to_string();
    tasks::with_sources(ctx.state, &super::needs_you::items(ctx.state), |src| {
        let all = work::tasks(src);
        let detail = match (open.as_str(), all.iter().find(|t| t.id == open)) {
            ("", _) => String::new(),
            (_, Some(t)) => detail::html(ctx, src, t, &all, &project),
            (_, None) => detail::gone(ctx, &project),
        };
        View { list: list_html(ctx, &all, &project, &open), detail, active: tasks::group(&all) }
    })
}

fn body_html(ctx: &UiCtx) -> String {
    let v = view(ctx);
    let q = ctx.query();
    let project = q.first("project").unwrap_or_default();
    let back = if project.is_empty() {
        String::new()
    } else {
        format!("<a class='work-all' href='/tasks'>{}{}</a>", icons::icon("arrow_back"), h(&ctx.t("All projects")))
    };
    let open = if v.detail.is_empty() { "" } else { " has-detail" };
    format!(
        "{STYLE}{back}<h1>{}</h1>{}<div id='work' class='work{open}'><div class='work-list' id='work-list'>{}</div>\
         <aside class='card work-detail' id='work-detail' tabindex='-1' aria-label='{}'>{}</aside></div>{SCRIPT}",
        h(&if project.is_empty() { ctx.t("Tasks") } else { project.to_string() }),
        ctx.csrf_input(),
        v.list,
        h(&ctx.t("Task details")),
        v.detail,
    )
}

fn page(ctx: &UiCtx) -> UiResponse {
    UiResponse::html(render_shell(
        ctx,
        "Tasks · LoopX Engineering",
        "tasks",
        &default_badge(ctx),
        &body_html(ctx),
        ShellOpts::default(),
    ))
}

fn fragment(ctx: &UiCtx) -> UiResponse {
    let v = view(ctx);
    UiResponse::json(200, &json!({
            "list": v.list,
            "detail": v.detail,
            "nav": nav::tasks_list_html(ctx, &v.active, true),
            "nav_marks": nav::tasks_marks_html(ctx.lang, &v.active),
        }))
}

/// The addresses the page had before.
pub(super) fn moved(ctx: &UiCtx) -> UiResponse {
    let query = if ctx.req.query.is_empty() { String::new() } else { format!("?{}", ctx.req.query) };
    UiResponse::redirect(301, &format!("/tasks{query}"))
}

// ----- actions -----

/// Back to the task the button was pressed on.
fn back(ctx: &UiCtx, ok: bool, message: &str) -> UiResponse {
    let f = ctx.form();
    let get = |k: &str| f.first(k).unwrap_or_default().to_string();
    UiResponse::flash_redirect(ok, message, &href(&get("project"), &get("task")))
}

fn post_stop_run(ctx: &UiCtx) -> UiResponse {
    let outcome = loopx_core::run_control::stop_gitlab_loop(&ctx.state.status_path());
    let (ok, message) = stop_message(ctx, outcome);
    back(ctx, ok, &message)
}

fn post_orchestration(ctx: &UiCtx) -> UiResponse {
    // One at a time: a second press waits here, then finds the first one's process.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let id = ctx.form().first("id").unwrap_or_default().to_string();
    let runs = record::runs_dir(&ctx.state.home_dir);
    let start = |runs: &Path, id: &str| -> Result<i64, String> {
        match &ctx.state.orchestrate_launch {
            Some(launch) => launch(runs, id),
            None if ctx.state.spawn_processes => {
                loopx_core::chat_tools::orchestrate::real_launch()(runs, id)
            }
            None => Err(ctx.t("This server does not start agent jobs")),
        }
    };
    let launch = |id: &str| control::launch(&runs, id, &|id: &str| start(&runs, id));
    let starting = record::load(&runs, &id)
        .is_ok_and(|r| r.approved && r.pid.is_some_and(tasks::alive));
    let done = match ctx.param("action") {
        "approve" if starting => Err(ctx.t("It is already starting")),
        "approve" => control::approve(&runs, &id)
            .and_then(|_| launch(&id))
            .map(|_| ctx.t("Plan approved, work is starting")),
        "resume" => {
            // One whose coordinator died is `working` until someone notices.
            control::settle_dead(&runs, &tasks::alive);
            control::resume(&runs, &id, &tasks::alive)
                .and_then(|_| launch(&id))
                .map(|_| ctx.t("Resumed"))
        }
        "stop" => control::stop(&runs, &id, &control::group_alive, &control::kill_group)
            .map(|_| ctx.t("Stopped")),
        _ => return UiResponse::not_found(ctx.lang),
    };
    match done {
        Ok(message) => back(ctx, true, &message),
        Err(message) => back(ctx, false, &message),
    }
}

const STYLE: &str = include_str!("tasks/style.html");
const SCRIPT: &str = include_str!("tasks/script.html");

#[cfg(test)]
#[path = "tasks/tests.rs"]
mod tests;
