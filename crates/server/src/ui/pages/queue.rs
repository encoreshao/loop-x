//! Agents: `/queue` shows every loop that is running, waiting for its
//! turn or just finished, with Stop / Move to front / Remove; the topbar pill
//! (`pill_html`) links here and polls `/queue/pill`. The queue itself lives in
//! `loopx_core::run_queue`; this page only reads it and presses its buttons.

use crate::ui::badge::{default_badge, progress_text};
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use crate::ui::shell::{render_shell, ShellOpts};
use crate::ui::state::UiState;
use crate::ui::{consts, icons, profile_jobs, pyfmt};
use chrono::{Local, NaiveDateTime};
use loopx_core::run_queue::{self, Entry, RunQueue, Snapshot};
use serde_json::json;

const RECENT: usize = 10;

pub fn register(r: &mut Registry) {
    r.get("/queue", page);
    r.get("/queue/fragment", fragment);
    r.get("/queue/pill", pill);
    r.post("/queue/stop", post_stop);
    r.post("/queue/front", post_front);
}

fn queue_for(state: &UiState) -> RunQueue {
    RunQueue::new(state.home_dir.join("run_queue.json"))
}

fn now_iso() -> String {
    loopx_core::loop_scheduler::isoformat(Local::now().naive_local())
}

/// Whole seconds since a naive local ISO timestamp, with or without fractional
/// seconds (0 when unreadable).
fn age_secs(iso: Option<&str>) -> i64 {
    let parse = |t: &str| {
        NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S%.f")
            .or_else(|_| NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S"))
            .ok()
    };
    iso.and_then(parse)
        .map_or(0, |t| (Local::now().naive_local() - t).num_seconds().max(0))
}

#[cfg(test)]
mod age_tests {
    use super::*;

    #[test]
    fn age_reads_timestamps_with_and_without_fractions() {
        let now = Local::now().naive_local();
        let past = now - chrono::Duration::seconds(125);
        let plain = past.format("%Y-%m-%dT%H:%M:%S").to_string();
        let frac = past.format("%Y-%m-%dT%H:%M:%S%.6f").to_string();
        assert!((age_secs(Some(&plain)) - 125).abs() <= 2);
        assert!((age_secs(Some(&frac)) - 125).abs() <= 2);
        assert_eq!(age_secs(Some("nonsense")), 0);
    }
}

fn short_age(secs: i64) -> String {
    match secs {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m", s / 60),
        s => format!("{}h {}m", s / 3600, s % 3600 / 60),
    }
}

/// What each of the GitLab loop's agents last did, from the hooks' activity
/// files (one per issue, since issues run in parallel):
/// "web #7: Agent is running Bash: cargo test · 1m ago".
fn agent_activity(ctx: &UiCtx) -> Option<String> {
    let base = loopx_core::agent_activity::beside(&ctx.state.status_path_for_loop("issue-loop"));
    let lines: Vec<String> = loopx_core::agent_activity::read_all(&base)
        .iter()
        .filter(|a| !loopx_core::profile_progress::is_profile_record(a))
        .filter_map(|a| one_activity(ctx, a))
        .collect();
    (!lines.is_empty()).then(|| lines.join(" · "))
}

fn one_activity(ctx: &UiCtx, a: &serde_json::Value) -> Option<String> {
    let text = |k: &str| a.get(k).and_then(serde_json::Value::as_str).filter(|v| !v.is_empty());
    let doing = match (text("event")?, text("tool"), text("detail")) {
        ("PreToolUse", Some(tool), Some(detail)) => {
            ctx.tf("Agent is running {tool}: {detail}", &[("tool", tool), ("detail", detail)])
        }
        ("PreToolUse", Some(tool), None) => ctx.tf("Agent is running {tool}", &[("tool", tool)]),
        ("Notification", _, Some(message)) => ctx.tf("Agent is waiting: {message}", &[("message", message)]),
        ("Stop", ..) => ctx.t("Agent finished its turn"),
        ("Start", ..) => ctx.t("Agent is starting"),
        _ => ctx.t("Agent is thinking"),
    };
    let ago = text("at")
        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
        .map(|t| (chrono::Utc::now() - t.with_timezone(&chrono::Utc)).num_seconds().max(0));
    let doing = match ago {
        Some(secs) => ctx.tf("{doing} · {time} ago", &[("doing", &doing), ("time", &short_age(secs))]),
        None => doing,
    };
    Some(match text("label") {
        Some(label) => ctx.tf("{task}: {activity}", &[("task", label), ("activity", &doing)]),
        None => doing,
    })
}

/// `progress` plus, for the GitLab loop, what its agent is doing.
fn with_agent_activity(ctx: &UiCtx, loop_name: &str, progress: String) -> String {
    match (loop_name == "issue-loop").then(|| agent_activity(ctx)).flatten() {
        Some(activity) => format!("{progress} · {activity}"),
        None => progress,
    }
}

// ----- the topbar pill -----

/// A loop's status file when it says the loop is running and its process is alive.
fn live_status(ctx: &UiCtx, name: &str) -> Option<serde_json::Value> {
    let status = loopx_core::status::read_status(&ctx.state.status_path_for_loop(name));
    (crate::snapshot::effective_state(&status) == "running").then_some(status)
}

/// A GitLab loop run started outside the queue (launchd, Run now): the pill and
/// the page both show it alongside the queue's own running entries.
fn outside_gitlab_run(ctx: &UiCtx, snap: &Snapshot) -> Option<serde_json::Value> {
    if snap.running.iter().any(|e| e.loop_name == "issue-loop") {
        return None;
    }
    live_status(ctx, "issue-loop")
}

/// The Creator's running Find videos / Generate video jobs (started from the Creator
/// page or the chat), as `(loop name, status)` with the job's current stage. They run
/// outside the queue, so the pill and the page add them here.
fn creator_running(ctx: &UiCtx) -> Vec<(String, serde_json::Value)> {
    let dir = loopx_core::creator::jobs::jobs_dir(&ctx.state.home_dir);
    let settled = loopx_core::creator::jobs::settle_outputs(
        loopx_core::creator::jobs::list_jobs(&dir),
        &ctx.state.user_home,
    );
    let mut out: Vec<(String, serde_json::Value)> =
        loopx_core::creator::notify::loop_statuses(&dir, &settled, chrono::Utc::now())
            .into_iter()
            .filter(|(_, doc)| {
                doc.get("state").and_then(serde_json::Value::as_str) == Some("running")
            })
            .collect();
    out.extend(mr_fix_running(ctx));
    out.extend(release_running(ctx));
    out
}

/// The running release MR job (MR Review → Live), as `("release-mr", status)` with its step.
fn release_running(ctx: &UiCtx) -> Vec<(String, serde_json::Value)> {
    let jobs = loopx_core::release_mr::job::list(&loopx_core::release_mr::job::jobs_dir(&ctx.state.home_dir));
    loopx_core::release_mr::job::island_entry(&jobs, chrono::Utc::now())
        .filter(|doc| doc.get("state").and_then(serde_json::Value::as_str) == Some("running"))
        .map(|doc| ("release-mr".to_string(), doc))
        .into_iter()
        .collect()
}

/// The running "Fix now" job from the Merge requests view, as `("mr-fix", status)` with its step.
fn mr_fix_running(ctx: &UiCtx) -> Vec<(String, serde_json::Value)> {
    let jobs = loopx_core::mr_fix::jobs::list(&loopx_core::mr_fix::jobs::jobs_dir(&ctx.state.home_dir));
    loopx_core::mr_fix::jobs::island_entry(&jobs, chrono::Utc::now())
        .filter(|doc| doc.get("state").and_then(serde_json::Value::as_str) == Some("running"))
        .map(|doc| ("mr-fix".to_string(), doc))
        .into_iter()
        .collect()
}

/// What a running loop is doing right now, from its status file: the GitLab loop
/// first (it also runs outside the queue), then each running queue entry, then a
/// running Creator job, then a project profile job. A profile job not shown is
/// counted ("· +1 more").
fn running_progress(ctx: &UiCtx, snap: &Snapshot) -> Option<String> {
    let profiles = profile_jobs::running(ctx);
    let (shown, rest) = match std::iter::once("issue-loop")
        .chain(snap.running.iter().map(|e| e.loop_name.as_str()))
        .find_map(|name| live_status(ctx, name))
        .or_else(|| creator_running(ctx).into_iter().next().map(|(_, doc)| doc))
        .map(|status| progress_text(ctx.lang, &status))
    {
        Some(text) => (text, profiles.len()),
        // A project's own step says more than the sync's project count.
        None => {
            let first = profiles.iter().find(|j| !j.is_sync()).or(profiles.first())?;
            (profile_jobs::progress_text(ctx, first), profiles.len() - 1)
        }
    };
    Some(if rest > 0 {
        ctx.tf("{progress} · +{count} more", &[("progress", &shown), ("count", &rest.to_string())])
    } else {
        shown
    })
}

/// One line per running loop or job, as the topbar pill sees them: the GitLab
/// loop, each running queue entry, and the Creator / Fix now / Release MR jobs.
/// `Loop name  progress`; used by the Terminal's running strip.
pub fn running_summaries(ctx: &UiCtx) -> Vec<String> {
    let snap = queue_for(ctx.state).snapshot(1);
    let line = |name: &str, status: &serde_json::Value| {
        let label = match name {
            "mr-fix" => ctx.t("Fix now"),
            "release-mr" => ctx.t("Release MR"),
            n => loopx_core::loops_config::display_name(n),
        };
        format!("{label}  {}", progress_text(ctx.lang, status))
    };
    let mut out = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for name in std::iter::once("issue-loop").chain(snap.running.iter().map(|e| e.loop_name.as_str())) {
        if seen.contains(&name) {
            continue;
        }
        seen.push(name);
        match live_status(ctx, name) {
            Some(status) => out.push(line(name, &status)),
            None if name != "issue-loop" => out.push(format!(
                "{}  {}",
                loopx_core::loops_config::display_name(name),
                ctx.t("Running")
            )),
            None => {}
        }
    }
    out.extend(creator_running(ctx).iter().map(|(name, status)| line(name, status)));
    out.extend(profile_jobs::running(ctx).iter().map(|j| profile_jobs::progress_text(ctx, j)));
    out
}

/// `(css class, label, busy)` for the topbar pill: a running loop's progress,
/// else the queue's counts.
fn pill_parts(ctx: &UiCtx, snap: &Snapshot) -> (&'static str, String, bool) {
    if let Some(progress) = running_progress(ctx, snap) {
        return ("pill pill-blue", progress, true);
    }
    let (running, queued) = (snap.running.len(), snap.queued.len());
    if running > 0 {
        let label = if queued > 0 {
            ctx.tf(
                "{running} running · {queued} queued",
                &[("running", &running.to_string()), ("queued", &queued.to_string())],
            )
        } else {
            ctx.tf("{running} running", &[("running", &running.to_string())])
        };
        return ("pill pill-blue", label, true);
    }
    if queued > 0 {
        return ("pill pill-blue", ctx.tf("{queued} queued", &[("queued", &queued.to_string())]), false);
    }
    if snap.recent.first().is_some_and(|e| e.state == "failed") {
        return ("pill pill-red", ctx.t("Last run failed"), false);
    }
    ("pill pill-outline", ctx.t("Agents"), false)
}

/// The widest the header pill's text gets; the full text stays in its tooltip.
const PILL_MAX_CHARS: usize = 60;

fn clip_pill(label: &str) -> String {
    if label.chars().count() <= PILL_MAX_CHARS {
        return label.to_string();
    }
    let head: String = label.chars().take(PILL_MAX_CHARS - 1).collect();
    format!("{}\u{2026}", head.trim_end())
}

fn pill_icon(busy: bool) -> String {
    if busy {
        consts::ds("_SPINNER_ICON").to_string()
    } else {
        icons::icon("speed")
    }
}

/// The topbar link to Agents, which also says what a running loop is doing;
/// `JS in shell.tpl` keeps it current.
pub fn pill_html(ctx: &UiCtx) -> String {
    let snap = queue_for(ctx.state).snapshot(1);
    let (class, full, busy) = pill_parts(ctx, &snap);
    let label = pyfmt::escape(&clip_pill(&full));
    let title = pyfmt::escape(&full);
    let active = if ctx.req.path == "/queue" { " is-active" } else { "" };
    format!(
        "<a class='topbar-agents {class}{active}' id='queue-pill' href='/queue' title='{title}'>{}<span>{label}</span></a>",
        pill_icon(busy),
    )
}

fn pill(ctx: &UiCtx) -> UiResponse {
    let snap = queue_for(ctx.state).snapshot(1);
    let (class, full, busy) = pill_parts(ctx, &snap);
    UiResponse::json(
        200,
        &json!({"class": class, "label": clip_pill(&full), "title": full, "icon": pill_icon(busy)}),
    )
}

// ----- the page -----

fn reason_label(ctx: &UiCtx, reason: &str) -> String {
    match reason {
        "manual" => ctx.t("Manual"),
        "catch-up" => ctx.t("Catch-up"),
        "event" => ctx.t("Event"),
        "approval" => ctx.t("Approval"),
        "timer" => ctx.t("Timer"),
        "outside" => ctx.t("Outside the queue"),
        _ => ctx.t("Scheduled"),
    }
}

fn action_button(ctx: &UiCtx, action: &str, style: &str, id: &str, label: &str, icon: &str) -> String {
    // What the toast says once the action has gone through (or failed).
    let done = match (action, style) {
        ("front", _) => ctx.t("Moved to the front of the queue"),
        (_, "btn-danger") => ctx.t("Stopping the run"),
        _ => ctx.t("Removed from the queue"),
    };
    format!(
        "<button type='button' class='btn {style}' data-queue-action='{action}' data-id='{}' data-toast-ok='{}' data-toast-fail='{}'>{}{}</button>",
        pyfmt::escape(id),
        pyfmt::escape(&done),
        pyfmt::escape(&ctx.t("Something went wrong - try again.")),
        icons::icon(icon),
        pyfmt::escape(label),
    )
}

/// A loop's name in a row; the release MR job links to the page that shows its progress.
fn loop_name_html(ctx: &UiCtx, name: &str) -> String {
    if name == "mr-fix" {
        return format!("<a href='/loops/mr-review-loop'>{}</a>", pyfmt::escape(&ctx.t("Fix now")));
    }
    if name == "release-mr" {
        return format!("<a href='/loops/mr-review-loop'>{}</a>", pyfmt::escape(&ctx.t("Release MR")));
    }
    pyfmt::escape(name)
}

fn row(ctx: &UiCtx, e: &Entry, detail: &str, actions: &str) -> String {
    let (pill_class, state_label) = match e.state.as_str() {
        "running" => ("pill-blue", ctx.t("Running")),
        "queued" => ("pill-outline", ctx.t("Waiting")),
        "done" => ("pill-green", ctx.t("Done")),
        "failed" => ("pill-red", ctx.t("Failed")),
        "cancelled" => ("pill-outline", ctx.t("Cancelled")),
        _ => ("pill-outline", ctx.t("Skipped")),
    };
    format!(
        "<div class='history-entry queue-row'><div class='history-entry-header'><strong>{}{}</strong>\
         <div class='pill-row'><span class='pill {pill_class}'>{}</span><span class='pill pill-outline'>{}</span></div>\
         <div class='queue-actions'>{actions}</div></div>\
         <p class='history-entry-overview'>{}</p></div>",
        loop_name_html(ctx, &e.loop_name),
        match e.args.as_slice() {
            [alias, iid] => pyfmt::escape(&format!(" \u{b7} {alias} #{iid}")),
            _ => String::new(),
        },
        pyfmt::escape(&state_label),
        pyfmt::escape(&reason_label(ctx, &e.reason)),
        pyfmt::escape(detail),
    )
}

/// A running project profile job: its name linking to the project's Memory page,
/// its kind, what it is doing ("Asking the AI · step 3 of 5") and a step bar.
fn profile_row(ctx: &UiCtx, job: &loopx_core::profile_progress::JobView) -> String {
    let since = chrono::DateTime::parse_from_rfc3339(&job.started_at)
        .map(|t| (ctx.state.now() - t.with_timezone(&chrono::Utc)).num_seconds().max(0))
        .ok();
    let step = profile_jobs::step_detail(ctx, job);
    let detail = match since {
        Some(secs) => format!("{step} · {}", ctx.tf("running for {time}", &[("time", &short_age(secs))])),
        None => step,
    };
    let bar = if job.steps > 0 {
        let pct = job.step.min(job.steps).saturating_mul(100) / job.steps;
        format!(
            "<div class='queue-progress' role='progressbar' aria-label='{}' aria-valuemin='0' aria-valuenow='{}' aria-valuemax='{}'><span style='width:{pct}%'></span></div>",
            pyfmt::escape(&ctx.t("Progress")),
            job.step.min(job.steps),
            job.steps,
        )
    } else {
        String::new()
    };
    format!(
        "<div class='history-entry queue-row'><div class='history-entry-header'><strong><a href='{}'>{}</a></strong>\
         <div class='pill-row'><span class='pill pill-blue'>{}</span><span class='pill pill-outline'>{}</span></div></div>\
         <p class='history-entry-overview'>{}</p>{bar}</div>",
        pyfmt::escape(&profile_jobs::href(job)),
        pyfmt::escape(&profile_jobs::title(ctx, job)),
        pyfmt::escape(&ctx.t("Running")),
        pyfmt::escape(&profile_jobs::kind_label(ctx, job)),
        pyfmt::escape(&detail),
    )
}

fn section(title: &str, empty: &str, rows: Vec<String>) -> String {
    let inner = if rows.is_empty() {
        format!("<p>{}</p>", pyfmt::escape(empty))
    } else {
        rows.concat()
    };
    format!(
        "<section class='card'><div class='section-header'><h2>{}</h2></div>{inner}</section>",
        pyfmt::escape(title),
    )
}

fn sections_html(ctx: &UiCtx, snap: &Snapshot) -> String {
    let outside = outside_gitlab_run(ctx, snap).map(|status| {
        let e = Entry {
            id: String::new(),
            loop_name: "issue-loop".into(),
            reason: "outside".into(),
            priority: 0,
            enqueued_at: String::new(),
            state: "running".into(),
            started_at: None,
            finished_at: None,
            pid: None,
            exit_code: None,
            note: None,
            cancel_requested: false,
            args: Vec::new(),
        };
        let progress = with_agent_activity(ctx, "issue-loop", progress_text(ctx.lang, &status));
        row(ctx, &e, &progress, "")
    });
    let creator = creator_running(ctx).into_iter().map(|(name, status)| {
        let e = Entry {
            id: String::new(),
            loop_name: name,
            reason: "manual".into(),
            priority: 0,
            enqueued_at: String::new(),
            state: "running".into(),
            started_at: None,
            finished_at: None,
            pid: None,
            exit_code: None,
            note: None,
            cancel_requested: false,
            args: Vec::new(),
        };
        let progress = progress_text(ctx.lang, &status);
        let since = status
            .get("updated_at")
            .and_then(serde_json::Value::as_str)
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
            .map(|t| (chrono::Utc::now() - t.with_timezone(&chrono::Utc)).num_seconds().max(0));
        let detail = match since {
            Some(secs) => format!("{progress} · {}", ctx.tf("running for {time}", &[("time", &short_age(secs))])),
            None => progress,
        };
        row(ctx, &e, &detail, "")
    });
    let profiles: Vec<String> = profile_jobs::running(ctx).iter().map(|j| profile_row(ctx, j)).collect();
    let running = outside
        .into_iter()
        .chain(creator)
        .chain(profiles)
        .chain(snap.running.iter().map(|e| {
            let progress = live_status(ctx, &e.loop_name)
                .map(|s| with_agent_activity(ctx, &e.loop_name, progress_text(ctx.lang, &s)));
            let elapsed = ctx.tf(
                "running for {time}",
                &[("time", &short_age(age_secs(e.started_at.as_deref())))],
            );
            let detail = match progress {
                Some(p) => format!("{p} · {elapsed}"),
                None => elapsed,
            };
            row(ctx, e, &detail, &action_button(ctx, "stop", "btn-danger", &e.id, &ctx.t("Stop"), "close"))
        }))
        .collect();
    let queued = snap
        .queued
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let detail = ctx.tf(
                "#{position} in line · waiting {time}",
                &[
                    ("position", &(i + 1).to_string()),
                    ("time", &short_age(age_secs(Some(&e.enqueued_at)))),
                ],
            );
            let mut actions = String::new();
            if i > 0 {
                actions.push_str(&action_button(ctx, "front", "btn-tonal", &e.id, &ctx.t("Move to front"), "arrow_upward"));
            }
            actions.push_str(&action_button(ctx, "stop", "btn-warning", &e.id, &ctx.t("Remove"), "close"));
            row(ctx, e, &detail, &actions)
        })
        .collect();
    let recent = snap
        .recent
        .iter()
        .map(|e| {
            let ago = short_age(age_secs(e.finished_at.as_deref()));
            let detail = match &e.note {
                Some(n) => format!("{} · {n}", ctx.tf("finished {time} ago", &[("time", &ago)])),
                None => ctx.tf("finished {time} ago", &[("time", &ago)]),
            };
            row(ctx, e, &detail, "")
        })
        .collect();
    [
        section(&ctx.t("Running"), &ctx.t("Nothing is running"), running),
        section(&ctx.t("Up next"), &ctx.t("Nothing is waiting"), queued),
        section(&ctx.t("Recent"), &ctx.t("No runs yet"), recent),
    ]
    .concat()
}

fn fragment_html(ctx: &UiCtx) -> String {
    sections_html(ctx, &queue_for(ctx.state).snapshot(RECENT))
}

fn body_html(ctx: &UiCtx) -> String {
    format!(
        "<h1>{}</h1><p>{} {}</p>{}<div id='queue-root' class='queue-root'>{}</div>{STYLE}{SCRIPT}",
        pyfmt::escape(&ctx.t("Agents")),
        pyfmt::escape(&ctx.t(
            "Automations that are due wait here and run one at a time; a run you start by hand goes first."
        )),
        pyfmt::escape(&ctx.t("Project profile builds show here too while they run.")),
        ctx.csrf_input(),
        fragment_html(ctx),
    )
}

/// The step bar of a running project profile job: a hairline track with the
/// accent fill, eased as it moves.
const STYLE: &str = "<style>\
.queue-progress{height:4px;margin-top:.6rem;border-radius:999px;background:var(--md-surface-container-highest);overflow:hidden}\
.queue-progress>span{display:block;height:100%;border-radius:inherit;background:var(--md-primary);transition:width .3s cubic-bezier(0.32,0.72,0,1)}\
@media (prefers-reduced-motion:reduce){.queue-progress>span{transition:none}}\
</style>";

/// Refreshes the page every 3 s and presses the row buttons.
const SCRIPT: &str = "<script>(function(){\
var root=document.getElementById('queue-root');if(!root)return;\
var busy=false;\
function refresh(){if(busy||document.hidden)return;\
fetch('/queue/fragment').then(function(r){return r.text()}).then(function(h){if(!busy)root.innerHTML=h}).catch(function(){});}\
setInterval(refresh,3000);\
root.addEventListener('click',function(ev){\
var b=ev.target.closest('[data-queue-action]');if(!b)return;\
var token=document.querySelector(\"input[name='csrf_token']\");\
var p=new URLSearchParams();p.set('id',b.getAttribute('data-id'));p.set('csrf_token',token?token.value:'');\
busy=true;b.disabled=true;\
var okMsg=b.getAttribute('data-toast-ok'),failMsg=b.getAttribute('data-toast-fail');\
fetch('/queue/'+b.getAttribute('data-queue-action'),{method:'POST',body:p}).then(function(r){return r.json()}).then(function(d){if(window.loopxToast)window.loopxToast(d.ok?okMsg:failMsg,!!d.ok)}).catch(function(){if(window.loopxToast)window.loopxToast(failMsg,false)}).then(function(){busy=false;refresh()});\
});})();</script>";

fn page(ctx: &UiCtx) -> UiResponse {
    UiResponse::html(render_shell(
        ctx,
        "Agents · LoopX Engineering",
        "queue",
        &default_badge(ctx),
        &body_html(ctx),
        ShellOpts::default(),
    ))
}

fn fragment(ctx: &UiCtx) -> UiResponse {
    UiResponse::html(fragment_html(ctx))
}

// ----- the buttons -----

fn form_id(ctx: &UiCtx) -> String {
    pyfmt::Form::parse(&String::from_utf8_lossy(&ctx.req.body))
        .first("id")
        .unwrap_or("")
        .to_string()
}

fn post_stop(ctx: &UiCtx) -> UiResponse {
    let outcome = run_queue::stop_entry(&queue_for(ctx.state), &form_id(ctx), &now_iso());
    let ok = !matches!(outcome, Ok(run_queue::CancelOutcome::NotFound) | Err(_));
    UiResponse::json(200, &json!({"ok": ok}))
}

fn post_front(ctx: &UiCtx) -> UiResponse {
    let ok = queue_for(ctx.state).move_to_front(&form_id(ctx)).unwrap_or(false);
    UiResponse::json(200, &json!({"ok": ok}))
}

#[cfg(test)]
mod tests {
    use crate::ui::routes::UiRequest;
    use crate::ui::state::UiState;
    use axum::http::Method;
    use loopx_core::run_queue::{Reason, RunQueue};

    fn state(dir: &std::path::Path) -> UiState {
        UiState::explicit(dir, dir, dir, &dir.join("update"), "tok", None)
    }

    fn post(st: &UiState, path: &str, body: &str) -> crate::ui::routes::UiResponse {
        st.registry
            .dispatch(st, &UiRequest::new(Method::POST, path).with_body(body.to_string()))
            .unwrap()
    }

    #[test]
    fn an_empty_queue_says_so_and_the_pill_is_idle() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let page = st.registry.dispatch(&st, &UiRequest::get("/queue")).unwrap();
        assert_eq!(page.status, 200);
        let html = page.body_text();
        assert!(html.contains("Nothing is running") && html.contains("Nothing is waiting"), "{html}");
        let pill = st.registry.dispatch(&st, &UiRequest::get("/queue/pill")).unwrap();
        assert!(pill.body_text().contains("Agents"));
    }

    #[test]
    fn the_topbar_pill_is_selected_only_on_the_agents_page() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let on = st.registry.dispatch(&st, &UiRequest::get("/queue")).unwrap().body_text();
        assert!(on.contains("topbar-agents pill pill-outline is-active"), "{on}");
        let off = st.registry.dispatch(&st, &UiRequest::get("/runs")).unwrap().body_text();
        assert!(off.contains("topbar-agents pill pill-outline'"), "{off}");
    }

    #[test]
    fn running_and_waiting_loops_show_on_the_page_and_in_the_pill() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let q = RunQueue::new(d.path().join("run_queue.json"));
        q.enqueue("issue-loop", Reason::Scheduled, "2026-10-27T10:00:00").unwrap();
        q.enqueue("topic-loop", Reason::Scheduled, "2026-10-27T10:00:01").unwrap();
        q.enqueue("inbox-triage-loop", Reason::Scheduled, "2026-10-27T10:00:02").unwrap();
        q.claim_next("2026-10-27T10:00:05", 1).unwrap();
        let html = st.registry.dispatch(&st, &UiRequest::get("/queue/fragment")).unwrap().body_text();
        assert!(html.contains("issue-loop") && html.contains("topic-loop") && html.contains("inbox-triage-loop"));
        assert!(html.contains("#2 in line"), "{html}");
        assert!(html.contains("data-toast-ok='Stopping the run'"), "{html}");
        assert!(html.contains("data-toast-ok='Moved to the front of the queue'"), "{html}");
        assert!(html.contains("data-toast-ok='Removed from the queue'"), "{html}");
        assert!(html.contains("data-toast-fail='Something went wrong - try again.'"), "{html}");
        let pill = st.registry.dispatch(&st, &UiRequest::get("/queue/pill")).unwrap().body_text();
        assert!(pill.contains("1 running") && pill.contains("2 queued"), "{pill}");
        let shell = st.registry.dispatch(&st, &UiRequest::get("/queue")).unwrap().body_text();
        assert!(shell.contains("id='queue-pill'") && shell.contains("1 running · 2 queued"));
    }

    #[test]
    fn an_approval_resume_names_its_issue() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let q = RunQueue::new(d.path().join("run_queue.json"));
        let args = ["web".to_string(), "7".to_string()];
        q.enqueue_with_args("issue-loop", &args, Reason::Approval, "2026-10-27T10:00:00")
            .unwrap();
        let html = st.registry.dispatch(&st, &UiRequest::get("/queue/fragment")).unwrap().body_text();
        assert!(html.contains("issue-loop") && html.contains(" · web #7</strong>"), "{html}");
        assert!(html.contains(">Approval<"), "{html}");
    }

    #[test]
    fn event_reason_has_a_label() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let q = RunQueue::new(d.path().join("run_queue.json"));
        q.enqueue("mr-autofix-loop", Reason::Event, "2026-10-27T10:00:00").unwrap();
        let html = get(&st, "/queue/fragment", "en");
        assert!(html.contains(">Event<"), "{html}");
        assert!(!html.contains(">Scheduled<"), "{html}");
        let ja = get(&st, "/queue/fragment", "ja");
        assert!(!ja.contains(">Event<"), "{ja}");
    }

    fn write_status(dir: &std::path::Path, rel: &str, body: &str) {
        let path = dir.join("outputs").join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    #[test]
    fn a_running_creator_job_shows_its_stage_in_the_pill_and_on_the_page() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let jobs = d.path().join("creator/jobs");
        std::fs::create_dir_all(&jobs).unwrap();
        let id = "20261022T115800-gen000000";
        let started = chrono::Utc::now().to_rfc3339();
        std::fs::write(
            jobs.join(format!("{id}.json")),
            serde_json::json!({"id": id, "kind": "generate", "key": "https://www.ted.com/talks/x", "state": "running",
                   "pid": i64::from(std::process::id()), "started_at": started})
            .to_string(),
        )
        .unwrap();
        std::fs::write(jobs.join(format!("{id}.log")), "").unwrap();
        let pill = st.registry.dispatch(&st, &UiRequest::get("/queue/pill")).unwrap().body_text();
        assert!(pill.contains("Processing") && pill.contains("pill-blue"), "{pill}");
        let html = st.registry.dispatch(&st, &UiRequest::get("/queue/fragment")).unwrap().body_text();
        assert!(html.contains("creator-generate-video") && html.contains("running for"), "{html}");
        assert!(!html.contains("Nothing is running"), "{html}");
    }

    #[test]
    fn a_running_release_mr_job_is_an_agent_with_its_step_and_a_link_to_the_live_page() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let dir = loopx_core::release_mr::job::jobs_dir(d.path());
        let j = loopx_core::release_mr::job::start(&dir, "app", "g/app", "staging", "master", loopx_core::release_mr::job::Mode::Create, &|_: &std::path::Path| Ok(i64::from(std::process::id()))).unwrap();
        loopx_core::release_mr::job::set_step(&dir, &j.id, 1, "42 commits").unwrap();
        let pill = st.registry.dispatch(&st, &UiRequest::get("/queue/pill")).unwrap().body_text();
        assert!(pill.contains("Reading the changes") && pill.contains("pill-blue"), "{pill}");
        let html = st.registry.dispatch(&st, &UiRequest::get("/queue/fragment")).unwrap().body_text();
        assert!(html.contains("Release MR") && html.contains("href='/loops/mr-review-loop'"), "{html}");
        assert!(html.contains("Reading the changes") && html.contains("42 commits") && html.contains("running for"), "{html}");
        assert!(!html.contains("Nothing is running"), "{html}");
        loopx_core::release_mr::job::update(&dir, &j.id, |j| j.state = "ready".into()).unwrap();
        let after = st.registry.dispatch(&st, &UiRequest::get("/queue/fragment")).unwrap().body_text();
        assert!(!after.contains("Reading the changes"), "a settled job is no longer an agent: {after}");
    }

    #[test]
    fn the_agents_pill_lists_a_running_mr_fix() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let dir = loopx_core::mr_fix::jobs::jobs_dir(d.path());
        loopx_core::mr_fix::jobs::start(&dir, "work:9!1", "Fix <login>", &|_| Ok(i64::from(std::process::id()))).unwrap();
        let pill = st.registry.dispatch(&st, &UiRequest::get("/queue/pill")).unwrap().body_text();
        assert!(pill.contains("work:9!1") && pill.contains("pill-blue"), "{pill}");
        let html = st.registry.dispatch(&st, &UiRequest::get("/queue/fragment")).unwrap().body_text();
        assert!(html.contains("Fix now") && html.contains("running for") && html.contains("work:9!1"), "{html}");
        assert!(html.contains("Reading the merge request") && html.contains("step 1 of 6"), "{html}");
        assert!(!html.contains("Nothing is running"), "{html}");
    }

    #[test]
    fn the_pill_carries_a_running_loops_progress_with_a_spinner() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        write_status(
            d.path(),
            "status.json",
            r#"{"state": "running", "current_issue": "web #1362", "current_step": "analyzing"}"#,
        );
        let pill = st.registry.dispatch(&st, &UiRequest::get("/queue/pill")).unwrap().body_text();
        let pill: serde_json::Value = serde_json::from_str(&pill).unwrap();
        assert_eq!(pill["label"], "Processing web #1362 — Analyzing");
        assert_eq!(pill["class"], "pill pill-blue");
        assert!(pill["icon"].as_str().unwrap().contains("md-spinner"), "{pill}");
        let shell = st.registry.dispatch(&st, &UiRequest::get("/runs")).unwrap().body_text();
        let start = shell.find("id='queue-pill'").unwrap();
        let tag = &shell[start..start + shell[start..].find("</a>").unwrap()];
        assert!(tag.contains("md-spinner") && tag.contains("Processing web #1362 — Analyzing"), "{tag}");
        assert_eq!(shell.matches("Processing web #1362").count(), 2, "only the pill and its title");
    }

    fn mr_review_running(d: &std::path::Path, issue: &str) -> UiState {
        let st = state(d);
        let q = RunQueue::new(d.join("run_queue.json"));
        q.enqueue("mr-review-loop", Reason::Scheduled, "2026-10-27T10:00:00").unwrap();
        q.claim_next("2026-10-27T10:00:05", 1).unwrap();
        write_status(
            d,
            "status/mr-review-loop.json",
            &serde_json::json!({"state": "running", "current_issue": issue, "current_step": "Reviewing"}).to_string(),
        );
        st
    }

    #[test]
    fn a_running_mr_review_names_the_merge_request_in_the_pill_and_on_the_page() {
        let d = tempfile::tempdir().unwrap();
        let st = mr_review_running(d.path(), "g/p!7 \u{2014} Fix login");
        let pill = st.registry.dispatch(&st, &UiRequest::get("/queue/pill")).unwrap().body_text();
        let pill: serde_json::Value = serde_json::from_str(&pill).unwrap();
        assert_eq!(pill["label"], "Processing g/p!7 \u{2014} Fix login \u{2014} Reviewing");
        assert!(pill["icon"].as_str().unwrap().contains("md-spinner"), "{pill}");
        let html = st.registry.dispatch(&st, &UiRequest::get("/queue/fragment")).unwrap().body_text();
        assert!(
            html.contains("mr-review-loop") && html.contains("Processing g/p!7 \u{2014} Fix login \u{2014} Reviewing \u{b7} running for"),
            "{html}"
        );
        assert!(!html.contains("Starting up"), "{html}");
    }

    #[test]
    fn an_untrusted_mr_title_is_escaped_in_the_pill_and_the_row_and_the_pill_is_clipped() {
        let d = tempfile::tempdir().unwrap();
        let title = "g/p!7 \u{2014} <img src=x onerror=1> & more";
        let st = mr_review_running(d.path(), title);
        let shell = st.registry.dispatch(&st, &UiRequest::get("/runs")).unwrap().body_text();
        assert!(!shell.contains("<img src=x"), "raw tag in the shell: {shell}");
        assert!(shell.contains("&lt;img src=x onerror=1&gt; &amp; more"), "{shell}");
        let html = st.registry.dispatch(&st, &UiRequest::get("/queue/fragment")).unwrap().body_text();
        assert!(!html.contains("<img src=x"), "{html}");
        assert!(html.contains("&lt;img src=x onerror=1&gt; &amp; more"), "{html}");
        // JSON carries plain text (the page sets it with textContent), clipped for the header;
        // the title attribute and the Agents row keep the full text.
        let long = format!("g/p!7 \u{2014} {}", "w".repeat(120));
        let d2 = tempfile::tempdir().unwrap();
        let st = mr_review_running(d2.path(), &long);
        let pill = st.registry.dispatch(&st, &UiRequest::get("/queue/pill")).unwrap().body_text();
        let pill: serde_json::Value = serde_json::from_str(&pill).unwrap();
        let label = pill["label"].as_str().unwrap();
        assert_eq!(label.chars().count(), 60, "{label}");
        assert!(label.ends_with('\u{2026}'), "{label}");
        assert!(pill["title"].as_str().unwrap().contains(&"w".repeat(120)), "{pill}");
        let html = st.registry.dispatch(&st, &UiRequest::get("/queue/fragment")).unwrap().body_text();
        assert!(html.contains(&"w".repeat(120)), "the Agents row shows the full text");
    }

    #[test]
    fn a_gitlab_run_outside_the_queue_shows_under_running_like_the_pill() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        write_status(
            d.path(),
            "status.json",
            r#"{"state": "running", "current_issue": "web #10", "current_step": "running_verification"}"#,
        );
        let html = st.registry.dispatch(&st, &UiRequest::get("/queue/fragment")).unwrap().body_text();
        assert!(!html.contains("Nothing is running"), "{html}");
        assert!(html.contains("issue-loop") && html.contains("Processing web #10"), "{html}");
    }

    #[test]
    fn a_gitlab_run_says_what_its_agent_is_doing() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        write_status(d.path(), "status.json", r#"{"state": "running", "current_issue": "web #10", "current_step": "analyzing"}"#);
        let at = (chrono::Utc::now() - chrono::Duration::seconds(75)).to_rfc3339();
        write_status(
            d.path(),
            "agent-activity.json",
            &serde_json::json!({"at": at, "label": "web #10", "event": "PreToolUse", "tool": "Bash", "detail": "cargo test <x>"}).to_string(),
        );
        let html = st.registry.dispatch(&st, &UiRequest::get("/queue/fragment")).unwrap().body_text();
        assert!(html.contains("Agent is running Bash: cargo test &lt;x&gt; · 1m ago"), "{html}");
        write_status(
            d.path(),
            "agent-activity.json",
            &serde_json::json!({"at": chrono::Utc::now().to_rfc3339(), "label": "web #10", "event": "Notification", "tool": null, "detail": "needs permission"}).to_string(),
        );
        let html = st.registry.dispatch(&st, &UiRequest::get("/queue/fragment")).unwrap().body_text();
        assert!(html.contains("Agent is waiting: needs permission"), "{html}");
    }

    #[test]
    fn parallel_issues_each_say_what_their_agent_is_doing() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        write_status(d.path(), "status.json", r#"{"state": "running", "current_step": "analyzing"}"#);
        let now = chrono::Utc::now().to_rfc3339();
        write_status(
            d.path(),
            "agent-activity/web-10.json",
            &serde_json::json!({"at": now, "label": "web #10", "event": "PreToolUse", "tool": "Bash", "detail": "cargo test"}).to_string(),
        );
        write_status(
            d.path(),
            "agent-activity/api-2.json",
            &serde_json::json!({"at": now, "label": "api #2", "event": "Start", "tool": null, "detail": null}).to_string(),
        );
        let html = st.registry.dispatch(&st, &UiRequest::get("/queue/fragment")).unwrap().body_text();
        assert!(html.contains("web #10: Agent is running Bash: cargo test"), "{html}");
        assert!(html.contains("api #2: Agent is starting"), "{html}");
    }

    #[test]
    fn an_idle_gitlab_loop_shows_no_stale_agent_activity() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        write_status(d.path(), "status.json", r#"{"state": "idle"}"#);
        write_status(
            d.path(),
            "agent-activity.json",
            r#"{"at": "2026-10-31T09:00:00+00:00", "label": "web #10", "event": "Stop", "tool": null, "detail": null}"#,
        );
        let html = st.registry.dispatch(&st, &UiRequest::get("/queue/fragment")).unwrap().body_text();
        assert!(!html.contains("Agent "), "{html}");
    }

    #[test]
    fn a_queued_gitlab_run_is_not_listed_twice() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let q = RunQueue::new(d.path().join("run_queue.json"));
        q.enqueue("issue-loop", Reason::Scheduled, "2026-10-27T10:00:00").unwrap();
        q.claim_next("2026-10-27T10:00:05", 1).unwrap();
        write_status(d.path(), "status.json", r#"{"state": "running", "current_step": "analyzing"}"#);
        let html = st.registry.dispatch(&st, &UiRequest::get("/queue/fragment")).unwrap().body_text();
        assert_eq!(html.matches("<strong>issue-loop</strong>").count(), 1, "{html}");
        assert!(html.contains("Analyzing"), "{html}");
    }

    #[test]
    fn a_queued_loops_own_progress_wins_over_the_run_count() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let q = RunQueue::new(d.path().join("run_queue.json"));
        q.enqueue("topic-loop", Reason::Scheduled, "2026-10-27T10:00:00").unwrap();
        q.claim_next("2026-10-27T10:00:05", 1).unwrap();
        write_status(
            d.path(),
            "status/topic-loop.json",
            r#"{"state": "running", "current_step": "analyzing"}"#,
        );
        let pill = st.registry.dispatch(&st, &UiRequest::get("/queue/pill")).unwrap().body_text();
        assert!(pill.contains(r#""label": "Analyzing""#), "{pill}");
    }

    fn profile_job(d: &std::path::Path, alias: &str, n: usize) -> loopx_core::profile_progress::ProfileJob {
        use loopx_core::profile_progress::{JobKind, ProfileJob, Progress, Step};
        let base = loopx_core::agent_activity::beside(&d.join("outputs/status.json"));
        let job = ProfileJob::start(&base, JobKind::Build, alias);
        let step = [Step::Scan, Step::Issues, Step::Ai, Step::Check, Step::Save][n - 1];
        job.step(n, 5, step);
        job
    }

    fn get(st: &UiState, path: &str, lang: &str) -> String {
        st.registry
            .dispatch(st, &UiRequest::get(path).with_header("cookie", &format!("loop_lang={lang}")))
            .unwrap()
            .body_text()
    }

    #[test]
    fn the_section_headings_and_empty_states_are_translated() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let html = get(&st, "/queue/fragment", "ja");
        for english in ["Up next", "Recent<", "Nothing is running", "Nothing is waiting", "No runs yet"] {
            assert!(!html.contains(english), "{english} left untranslated: {html}");
        }
    }

    #[test]
    fn a_running_profile_build_shows_its_step_in_the_pill_and_as_an_agents_row() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let _job = profile_job(d.path(), "web", 3);
        let pill: serde_json::Value = serde_json::from_str(&get(&st, "/queue/pill", "en")).unwrap();
        assert_eq!(pill["label"], "Profile \u{b7} web \u{2014} Asking the AI (3/5)");
        assert_eq!(pill["class"], "pill pill-blue");
        assert!(pill["icon"].as_str().unwrap().contains("md-spinner"), "{pill}");
        let html = get(&st, "/queue/fragment", "en");
        assert!(!html.contains("Nothing is running"), "{html}");
        assert!(html.contains("href='/insights?view=memory&amp;project=web'"), "{html}");
        assert!(html.contains("Profile \u{b7} web") && html.contains("Profile build"), "{html}");
        assert!(html.contains("Asking the AI \u{b7} step 3 of 5"), "{html}");
        assert!(html.contains("class='queue-progress'") && html.contains("aria-valuenow='3' aria-valuemax='5'"), "{html}");
        let shell = get(&st, "/runs", "en");
        assert!(shell.contains("Profile \u{b7} web \u{2014} Asking the AI (3/5)"), "the header pill");
    }

    #[test]
    fn a_running_guide_build_is_not_shown_as_a_profile_build() {
        use loopx_core::profile_progress::{JobKind, ProfileJob, Progress, Step};
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let base = loopx_core::agent_activity::beside(&d.path().join("outputs/status.json"));
        let guide = ProfileJob::start(&base, JobKind::Guide, "web");
        guide.step(2, 5, Step::Page);
        let pill = get(&st, "/queue/pill", "en");
        assert!(!pill.contains("Profile"), "{pill}");
        let html = get(&st, "/queue/fragment", "en");
        assert!(!html.contains("Profile build") && !html.contains("Profile \u{b7} web"), "{html}");
        drop(guide);
    }

    #[test]
    fn profile_steps_are_translated() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let _job = profile_job(d.path(), "web", 3);
        let pill: serde_json::Value = serde_json::from_str(&get(&st, "/queue/pill", "fr")).unwrap();
        assert_eq!(pill["label"], "Profil \u{b7} web \u{2014} Interrogation de l'IA (3/5)");
        let html = get(&st, "/queue/fragment", "fr");
        assert!(!html.contains("Asking the AI") && !html.contains("Profile build"), "{html}");
        assert!(html.contains("Interrogation de l&#x27;IA \u{b7} étape 3 sur 5"), "escaped in the page: {html}");
    }

    #[test]
    fn a_second_profile_job_is_counted_in_the_pill() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let _a = profile_job(d.path(), "web", 3);
        let _b = profile_job(d.path(), "api", 1);
        let pill: serde_json::Value = serde_json::from_str(&get(&st, "/queue/pill", "en")).unwrap();
        assert!(pill["title"].as_str().unwrap().ends_with(" \u{b7} +1 more"), "{pill}");
        let html = get(&st, "/queue/fragment", "en");
        assert_eq!(html.matches("Profile build").count(), 2, "{html}");
    }

    #[test]
    fn a_profile_record_never_echoes_its_free_text_and_is_not_an_issue_agent() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        write_status(d.path(), "status.json", r#"{"state": "running", "current_step": "analyzing"}"#);
        write_status(
            d.path(),
            "agent-activity/profile.web.json",
            &serde_json::json!({"at": chrono::Utc::now().to_rfc3339(), "label": "<img src=x>", "event": "Profile",
                "tool": "profile", "detail": "<b>README says hi</b>", "kind": "build", "section": null,
                "alias": "web", "step": 2, "steps": 5, "step_code": "issues", "pid": std::process::id()})
            .to_string(),
        );
        let html = get(&st, "/queue/fragment", "en");
        assert!(html.contains("Reading issues \u{b7} step 2 of 5"), "{html}");
        assert!(!html.contains("README") && !html.contains("img src"), "{html}");
        assert!(!html.contains("Agent is"), "a profile job is not one of the issue loop's agents: {html}");
        let gone = get(&st, "/queue/fragment", "en");
        assert!(gone.contains("Profile build"));
        std::fs::remove_file(d.path().join("outputs/agent-activity/profile.web.json")).unwrap();
        assert!(!get(&st, "/queue/fragment", "en").contains("Profile build"));
    }

    #[test]
    fn a_profile_record_left_by_a_dead_process_shows_nowhere() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let mut child = std::process::Command::new("true").spawn().unwrap();
        child.wait().unwrap();
        write_status(
            d.path(),
            "agent-activity/profile~web~deadbeef.json",
            &serde_json::json!({"at": "2026-11-12T10:00:00+00:00", "started_at": "2026-11-12T10:00:00+00:00",
                "label": "Profile \u{b7} web", "event": "Profile", "tool": "profile", "detail": "Asking the AI",
                "kind": "build", "section": null, "alias": "web", "step": 3, "steps": 5, "step_code": "ai",
                "pid": child.id()})
            .to_string(),
        );
        let pill: serde_json::Value = serde_json::from_str(&get(&st, "/queue/pill", "en")).unwrap();
        assert_eq!(pill["label"], "Agents", "{pill}");
        let html = get(&st, "/queue/fragment", "en");
        assert!(html.contains("Nothing is running") && !html.contains("Profile"), "{html}");
        let term: serde_json::Value = serde_json::from_str(&get(&st, "/terminal/lines", "en")).unwrap();
        assert_eq!(term["running"], serde_json::json!([]), "{term}");
    }

    #[test]
    fn a_sync_row_is_labelled_profile_sync() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        // A sync that started well before the project job it is running now.
        write_status(
            d.path(),
            "agent-activity/profile-sync.json",
            &serde_json::json!({"at": chrono::Utc::now().to_rfc3339(), "started_at": "2020-01-01T09:00:00+00:00",
                "label": "Profile sync", "event": "Profile", "tool": "profile", "detail": "web", "kind": "sync",
                "section": null, "alias": "web", "step": 1, "steps": 2, "step_code": "project", "pid": std::process::id()})
            .to_string(),
        );
        let _web = profile_job(d.path(), "web", 3);
        let pill: serde_json::Value = serde_json::from_str(&get(&st, "/queue/pill", "en")).unwrap();
        assert_eq!(
            pill["label"], "Profile \u{b7} web \u{2014} Asking the AI (3/5) \u{b7} +1 more",
            "the project's own step beats the sync's count"
        );
        let html = get(&st, "/queue/fragment", "en");
        assert!(html.contains("<span class='pill pill-outline'>Profile sync</span>"), "{html}");
        assert!(!html.contains("Weekly sync"), "a Sync now run is not the weekly one: {html}");
        let page = get(&st, "/queue", "en");
        assert!(page.contains("Project profile builds show here too while they run."), "{page}");
    }

    #[test]
    fn the_buttons_need_csrf_and_move_or_remove_waiting_runs() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let q = RunQueue::new(d.path().join("run_queue.json"));
        q.enqueue("a", Reason::Scheduled, "t0").unwrap();
        q.enqueue("b", Reason::Scheduled, "t1").unwrap();
        let b = q.snapshot(0).queued[1].id.clone();
        assert_eq!(post(&st, "/queue/front", &format!("id={b}")).status, 403);
        assert!(post(&st, "/queue/front", &format!("id={b}&csrf_token=tok")).body_text().contains("true"));
        assert_eq!(q.snapshot(0).queued[0].loop_name, "b");
        assert!(post(&st, "/queue/stop", &format!("id={b}&csrf_token=tok")).body_text().contains("true"));
        assert_eq!(q.snapshot(0).queued.len(), 1);
        assert!(post(&st, "/queue/stop", "id=nope&csrf_token=tok").body_text().contains("false"));
    }
}
