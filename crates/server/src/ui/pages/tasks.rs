//! Tasks: `/tasks` lists every task (`loopx_core::work`) and every automation that runs,
//! waits or just failed (`automations`): what needs you, then what is being worked on,
//! with the planned and closed ones folded below. `?project=` shows one project's tasks;
//! `?show=issues` or `?show=automations` one kind; `?task=` opens a task or an automation beside the list
//! (`detail`), in the panes of `ui/panes.rs`. The page asks `/tasks/fragment` again every 3 seconds.

#[path = "tasks/automations.rs"]
mod automations;
#[path = "tasks/detail.rs"]
mod detail;

use super::queue::{self, ActivityState};
use super::runs::stop_message;
use crate::ui::badge::default_badge;
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use crate::ui::shell::{render_shell, ShellOpts};
use crate::ui::{icons, nav, panes, pyfmt, tasks};
use chrono::{DateTime, Utc};
use loopx_core::orchestrate::{control, record};
use loopx_core::work::{self, Group, Kind, Outcome, StepState, Task};
use serde_json::json;
use std::path::Path;

pub fn register(r: &mut Registry) {
    r.get("/tasks", page);
    r.get("/tasks/fragment", fragment);
    r.get("/work", moved);
    r.post("/tasks/stop-run", post_stop_run);
    r.post("/tasks/stop-automation", post_stop_automation);
    r.post("/tasks/orchestration/:action", post_orchestration);
}

pub(super) fn h(s: &str) -> String {
    pyfmt::escape(s)
}

/// The page's own address for a project filter and an open task.
pub(in crate::ui) fn href(project: &str, task: &str) -> String {
    Place::new(project, "").href(task)
}

/// Which kind of work the list shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Show {
    All,
    Issues,
    Automations,
}

impl Show {
    /// Its value in the address; empty for All.
    fn key(self) -> &'static str {
        match self {
            Show::All => "",
            Show::Issues => "issues",
            Show::Automations => "automations",
        }
    }
}

/// What the list is narrowed to.
struct Place {
    project: String,
    show: Show,
}

impl Place {
    /// One project lists only its tasks, so there `show` says nothing.
    fn new(project: &str, show: &str) -> Place {
        let show = match show {
            "issues" if project.is_empty() => Show::Issues,
            "automations" if project.is_empty() => Show::Automations,
            _ => Show::All,
        };
        Place { project: project.to_string(), show }
    }

    fn of(ctx: &UiCtx) -> Place {
        let q = ctx.query();
        Place::new(q.first("project").unwrap_or_default(), q.first("show").unwrap_or_default())
    }

    /// The page's address here, with `task` open.
    fn href(&self, task: &str) -> String {
        let q: Vec<String> = [("project", self.project.as_str()), ("show", self.show.key()), ("task", task)]
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| format!("{k}={}", pyfmt::quote(v, "")))
            .collect();
        if q.is_empty() {
            "/tasks".into()
        } else {
            format!("/tasks?{}", q.join("&"))
        }
    }
}

/// "now", "4m", "2h", "3d".
pub(super) fn age(ctx: &UiCtx, at: &str) -> String {
    loopx_core::needs_you::parse_time(at).map(|at| age_of(ctx, at)).unwrap_or_default()
}

fn age_of(ctx: &UiCtx, at: DateTime<Utc>) -> String {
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

fn task_row(ctx: &UiCtx, t: &Task, place: &Place, open: &str) -> String {
    let (mark, words) = standing(ctx, t);
    let number = t.iid.as_ref().map(|i| format!("<span class='work-num'>#{}</span>", h(i))).unwrap_or_default();
    let selected = if t.id == open { " aria-current='true'" } else { "" };
    let kind = match t.kind {
        Kind::Issue => None,
        Kind::Orchestration => Some(ctx.t("Orchestration")),
        Kind::MrFix => Some(ctx.t("Fix now")),
    };
    let of: Vec<String> = kind.into_iter().chain(t.project.clone().filter(|_| place.project.is_empty())).collect();
    let of = if of.is_empty() {
        String::new()
    } else {
        format!("<span class='work-of'>{}</span>", h(&of.join(" · ")))
    };
    format!(
        "<a class='work-task' href='{}' data-work-task='{}'{selected}><span class='work-mark is-{mark}' aria-hidden='true'></span>\
         <span class='work-line'>{number}<span class='work-title'>{}</span><span class='work-age'>{}</span></span>\
         <span class='work-line work-sub'><span class='work-state is-{mark}'>{}</span>{of}</span></a>",
        h(&place.href(&t.id)),
        h(&t.id),
        h(&title(ctx, t)),
        h(&age(ctx, &t.updated_at)),
        h(&words),
    )
}

fn fold(ctx: &UiCtx, key: &str, label: &str, rows: &[String], open: bool) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let open = if open { " open" } else { "" };
    format!(
        "<details class='work-fold' data-work-fold='{key}'{open}><summary>{}{} <span>{}</span></summary><div class='work-fold-rows'>{}</div></details>",
        icons::icon("expand_more"),
        h(&ctx.t(label)),
        rows.len(),
        rows.concat(),
    )
}

/// When the Issues automation looks for work again: "Issues · 2026-12-26 10:00".
fn next_run(ctx: &UiCtx) -> Option<String> {
    const NAME: &str = "issue-loop";
    let due = ctx.t("Due now");
    let on = nav::registered_loops(ctx.state)
        .iter()
        .any(|l| l["name"].as_str() == Some(NAME) && nav::loop_is_visible(ctx.state, l));
    let (at, _) = super::loops::next_run_tile(ctx, NAME).filter(|_| on)?;
    (at == due || at.starts_with(|c: char| c.is_ascii_digit()))
        .then(|| format!("{} · {at}", loopx_core::loops_config::display_name(NAME)))
}

fn group(title: &str, rows: &[String]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    format!(
        "<section class='work-group'><div class='work-group-head'><h2>{}</h2><span>{}</span></div>{}</section>",
        h(title),
        rows.len(),
        rows.concat()
    )
}

/// Nothing runs and nothing waits for the user: a calm sign of it, and what comes next.
fn idle_html(ctx: &UiCtx) -> String {
    let next = next_run(ctx)
        .map(|n| format!("<p>{}</p>", h(&ctx.tf("Next: {run}", &[("run", &n)]))))
        .unwrap_or_default();
    format!(
        "<div class='work-idle'><span class='work-idle-mark' aria-hidden='true'>{}</span><strong>{}</strong>{next}</div>",
        icons::icon("check"),
        h(&ctx.t("Nothing in progress"))
    )
}

fn list_html(ctx: &UiCtx, all: &[Task], activities: Vec<queue::Activity>, place: &Place, open: &str) -> String {
    let project = place.project.as_str();
    let tasks = |g: Group| -> Vec<String> {
        all.iter()
            .filter(|t| t.group == g && place.show != Show::Automations)
            .filter(|t| project.is_empty() || t.project.as_deref() == Some(project))
            .map(|t| task_row(ctx, t, place, open))
            .collect()
    };
    let activities = if project.is_empty() {
        automations::shown(activities, all, place.show)
    } else {
        Vec::new()
    };
    let autos = |s: ActivityState| -> Vec<String> {
        activities.iter().filter(|a| a.state == s).map(|a| automations::row(ctx, a, place, open)).collect()
    };
    let needs = tasks(Group::NeedsYou);
    let now = [tasks(Group::InProgress), autos(ActivityState::Running)].concat();
    let planned = [tasks(Group::Planned), autos(ActivityState::Waiting)].concat();
    let closed = [autos(ActivityState::Failed), tasks(Group::Closed)].concat();
    let idle = needs.is_empty() && now.is_empty();
    let top = if idle {
        idle_html(ctx)
    } else {
        group(&ctx.t("Needs you"), &needs) + &group(&ctx.t("In progress"), &now)
    };
    // Both labels are spelled out for the translation check.
    let _ = (ctx.t("Planned"), ctx.t("Closed"));
    [
        top,
        fold(ctx, "planned", "Planned", &planned, false),
        fold(ctx, "closed", "Closed", &closed, idle),
    ]
    .concat()
}

/// All / Issues / Automations. Outside the list, so a refresh leaves it alone.
fn filter_html(ctx: &UiCtx, place: &Place) -> String {
    if !place.project.is_empty() {
        return String::new();
    }
    let links: String = [
        (Show::All, ctx.t("All")),
        (Show::Issues, ctx.t("Issues")),
        (Show::Automations, ctx.t("Automations")),
    ]
    .iter()
    .map(|(show, label)| {
        let current = if *show == place.show { " aria-current='true'" } else { "" };
        let to = Place { project: String::new(), show: *show }.href("");
        format!("<a href='{}'{current}>{}</a>", h(&to), h(label))
    })
    .collect();
    format!("<nav class='work-show' aria-label='{}'>{links}</nav>", h(&ctx.t("Show")))
}

/// Picks the project the list shows: the configured ones, those that still have tasks,
/// and the one in the address whatever it is.
fn project_menu(ctx: &UiCtx, all: &[Task], place: &Place) -> String {
    let configured = tasks::projects(ctx.state);
    let mut names: Vec<&str> = configured["projects"].as_object().into_iter().flatten().map(|(k, _)| k.as_str()).collect();
    names.extend(all.iter().filter_map(|t| t.project.as_deref()));
    names.extend([place.project.as_str()].into_iter().filter(|p| !p.is_empty()));
    names.sort_by_key(|n| (n.to_lowercase(), n.to_string()));
    names.dedup();
    let option = |value: &str, label: &str| {
        let selected = if value == place.project { " selected" } else { "" };
        format!("<option value='{}'{selected}>{}</option>", h(value), h(label))
    };
    format!(
        "<span class='work-pick'><select class='work-project' aria-label='{}'>{}{}</select>{}</span>",
        h(&ctx.t("Project")),
        option("", &ctx.t("All projects")),
        names.iter().map(|n| option(n, n)).collect::<String>(),
        icons::icon("unfold_more"),
    )
}

/// What the main pane says when no task is open.
fn nothing_open(ctx: &UiCtx, any: bool) -> String {
    let title = if any { ctx.t("Select a task") } else { ctx.t("Nothing in progress") };
    let about = if any { ctx.t("Its progress and details open here.") } else { ctx.t("Work shows up here as soon as it starts.") };
    format!("<div class='pane-none'><h2>{}</h2><p>{}</p></div>", h(&title), h(&about))
}

struct View {
    menu: String,
    list: String,
    open: bool,
    detail: String,
    active: tasks::ActiveTasks,
}

fn view(ctx: &UiCtx) -> View {
    let place = Place::of(ctx);
    let open = ctx.query().first("task").unwrap_or_default().to_string();
    tasks::with_sources(ctx.state, &super::needs_you::items(ctx.state), |src| {
        let all = work::tasks(src);
        let detail_of = |id: &str| automations::detail(ctx, &queue::activities(ctx), id, &place);
        let list = list_html(ctx, &all, queue::activities(ctx), &place, &open);
        let detail = match (open.as_str(), all.iter().find(|t| t.id == open)) {
            ("", _) => nothing_open(ctx, list.contains("data-work-task")),
            (_, Some(t)) => detail::html(ctx, src, t, &all, &place),
            (id, None) if automations::is_id(id) => detail_of(id).unwrap_or_else(|| detail::gone(ctx, &place)),
            (_, None) => detail::gone(ctx, &place),
        };
        View { menu: project_menu(ctx, &all, &place), list, open: !open.is_empty(), detail, active: tasks::group(&all) }
    })
}

fn body_html(ctx: &UiCtx) -> String {
    let v = view(ctx);
    let place = Place::of(ctx);
    let head = format!(
        "<div class='work-top'><h1>{}</h1>{}</div>{}",
        h(&ctx.t("Tasks")),
        v.menu,
        filter_html(ctx, &place)
    );
    let panes = panes::html(&panes::Panes {
        slim: false,
        list_label: &ctx.t("Tasks"),
        main_label: &ctx.t("Task details"),
        list_head: &head,
        list_id: "work-list",
        list: &v.list,
        main_id: "work-detail",
        main: &v.detail,
        open: v.open,
    });
    format!("{STYLE}{}{panes}{SCRIPT}", ctx.csrf_input())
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
            "open": v.open,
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
    UiResponse::flash_redirect(ok, message, &Place::new(&get("project"), &get("show")).href(&get("task")))
}

fn post_stop_run(ctx: &UiCtx) -> UiResponse {
    let outcome = loopx_core::run_control::stop_gitlab_loop(&ctx.state.status_path());
    let (ok, message) = stop_message(ctx, outcome);
    back(ctx, ok, &message)
}

fn post_stop_automation(ctx: &UiCtx) -> UiResponse {
    let id = ctx.form().first("id").unwrap_or_default().to_string();
    if queue::stop_entry(ctx, &id) {
        back(ctx, true, &ctx.t("Stopped"))
    } else {
        back(ctx, false, &ctx.t("It is no longer running"))
    }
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
