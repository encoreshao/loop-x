//! One task's details: how far it got, what its agents do now, what it waits for,
//! its steps, plan, changes and facts. What LoopX does not know is left out.

use super::{age, h, standing, step_name, title, Place};
use crate::ui::pages::issue_loop::{changes_url, is_http, mr_number};
use crate::ui::pages::loops_common::relative_time;
use crate::ui::routes::UiCtx;
use crate::ui::{icons, tasks};
use loopx_core::checkpoints::{self, Checkpoint};
use loopx_core::orchestrate::record::{Phase, Record, SubStatus};
use loopx_core::work::{self, Group, Kind, Outcome, Sources, StepState, Task};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const STEPS_SHOWN: usize = 100;

pub(super) fn section(title: &str, body: &str) -> String {
    if body.is_empty() {
        return String::new();
    }
    format!("<section class='work-sec'><h3>{}</h3>{body}</section>", h(title))
}

fn part(title: &str, body: &str) -> String {
    if body.is_empty() {
        return String::new();
    }
    format!("<h4>{}</h4>{body}", h(title))
}

fn link(url: &str, label: &str) -> String {
    if !is_http(url) {
        return String::new();
    }
    format!(
        "<a href='{}' target='_blank' rel='noopener'>{}{}</a>",
        h(url),
        h(label),
        icons::icon("open_in_new")
    )
}

/// Back to the list, seen where only one pane fits. Escape follows it at any width.
pub(super) fn close_link(ctx: &UiCtx, place: &Place) -> String {
    format!(
        "<a class='pane-tool pane-back' href='{}' data-work-close>{}{}</a>",
        h(&place.href("")),
        icons::icon("arrow_back"),
        h(&ctx.t("List"))
    )
}

/// A link to a task that finished long ago, or never was.
pub fn gone(ctx: &UiCtx, place: &Place) -> String {
    format!(
        "<div class='pane-item'><div class='pane-scroll work-body' data-pane-scroll='main' tabindex='0'>{}<p class='work-gone'>{}</p></div></div>",
        close_link(ctx, place),
        h(&ctx.t("This task is no longer listed."))
    )
}

fn progress(ctx: &UiCtx, t: &Task) -> String {
    if t.steps.is_empty() {
        return String::new();
    }
    let items: String = t
        .steps
        .iter()
        .map(|s| {
            let (class, icon, words) = match s.state {
                StepState::Done => ("done", icons::icon("check"), ctx.t("Done")),
                StepState::Current => ("current", String::new(), ctx.t("In progress")),
                StepState::Stopped => ("stopped", icons::icon("close"), ctx.t("Stopped here")),
                StepState::Todo => ("todo", String::new(), ctx.t("Not started")),
            };
            format!(
                "<li class='is-{class}'><span class='work-dot' title='{0}'>{icon}</span><span>{1}</span><span class='work-sr'>{0}</span></li>",
                h(&words),
                h(&step_name(ctx, s.name))
            )
        })
        .collect();
    format!("<ol class='work-steps'>{items}</ol>")
}

fn now(ctx: &UiCtx, src: &Sources, t: &Task) -> String {
    work::now_doing(src, t)
        .iter()
        .map(|a| {
            let text = |k: &str| a[k].as_str().unwrap_or_default();
            let doing = match (text("tool"), text("detail")) {
                ("", "") => ctx.t("Agent is thinking"),
                ("", detail) => detail.to_string(),
                (tool, "") => tool.to_string(),
                (tool, detail) => format!("{tool}: {detail}"),
            };
            // Which of an orchestration's workers, or of an issue's repositories.
            let who = match &t.record {
                Some(r) => text("label").strip_prefix(r.id.as_str()).unwrap_or_default().trim().to_string(),
                None => text("label").split_once(" (").map(|(_, r)| r.trim_end_matches(')').to_string()).unwrap_or_default(),
            };
            let who = if who.is_empty() { String::new() } else { format!("<strong>{}</strong> ", h(&who)) };
            format!("<p class='work-now'>{who}<code>{}</code> <span>{}</span></p>", h(&doing), h(&age(ctx, text("at"))))
        })
        .collect()
}

fn hidden(ctx: &UiCtx, t: &Task, place: &Place) -> String {
    format!(
        "{}<input type='hidden' name='task' value='{}'><input type='hidden' name='project' value='{}'>\
         <input type='hidden' name='show' value='{}'>",
        ctx.csrf_input(),
        h(&t.id),
        h(&place.project),
        place.show.key()
    )
}

fn needs(ctx: &UiCtx, t: &Task) -> String {
    let said = |v: &Value| {
        ["question", "detail", "body", "reason"]
            .iter()
            .filter_map(|k| v[*k].as_str())
            .find(|s| !s.is_empty())
            .unwrap_or_default()
            .replace('_', " ")
    };
    match (&t.needs, &t.record) {
        (Some(item), _) => format!(
            "<p>{}</p><p><a href='/needs-you'>{}</a></p>",
            h(&said(item)),
            h(&ctx.t("Answer under Needs you"))
        ),
        (None, Some(r)) if t.group == Group::NeedsYou && r.phase == Phase::AwaitingApproval => {
            let limit = loopx_core::orchestrate::config::load(
                &ctx.state.home_dir.join("orchestrate.json"),
            )
            .worker_budget_usd
                * r.plan.len() as f64;
            let ask = if r.cli == "codex" {
                ctx.tf(
                    "Approve this plan of {count} subtasks? Codex reports no cost, so time limits apply.",
                    &[("count", &r.plan.len().to_string())],
                )
            } else {
                ctx.tf(
                    "Approve this plan of {count} subtasks? It can spend up to {limit}.",
                    &[("count", &r.plan.len().to_string()), ("limit", &format!("${limit:.2}"))],
                )
            };
            format!("<p>{}</p>", h(&ask))
        }
        _ => String::new(),
    }
}

fn actions(ctx: &UiCtx, t: &Task, all: &[Task], place: &Place) -> String {
    let mut out = String::new();
    if let Some(r) = &t.record {
        let button = |action: &str, style: &str, label: &str, confirm: &str| {
            let confirm = if confirm.is_empty() { String::new() } else { format!(" data-confirm='{}'", h(confirm)) };
            format!(
                "<form method='post' action='/tasks/orchestration/{action}'>{}<input type='hidden' name='id' value='{}'>\
                 <button type='submit' class='btn {style}'{confirm}>{}</button></form>",
                hidden(ctx, t, place),
                h(&r.id),
                h(label)
            )
        };
        if t.group == Group::NeedsYou && r.phase == Phase::AwaitingApproval {
            out.push_str(&button("approve", "btn-primary", &ctx.t("Approve"), ""));
        }
        let over = [Outcome::Stopped, Outcome::Interrupted, Outcome::Failed];
        if t.outcome.is_some_and(|o| over.contains(&o)) {
            out.push_str(&button("resume", "btn-primary", &ctx.t("Resume"), ""));
        } else if !matches!(r.phase, Phase::Delivered | Phase::NeedsYou) {
            let ask = ctx.t("Stop this orchestration and all its agents? You can resume it later.");
            out.push_str(&button("stop", "btn-warning", &ctx.t("Stop"), &ask));
        }
    }
    if t.live {
        let n = all
            .iter()
            .filter(|o| o.live || (o.kind == Kind::Issue && o.group == Group::Planned))
            .count();
        let ask = if n > 1 {
            ctx.tf(
                "Stop the whole issue run? It stops all {count} issues it is working on or has planned.",
                &[("count", &n.to_string())],
            )
        } else {
            ctx.t("Stop this issue run?")
        };
        out.push_str(&format!(
            "<form method='post' action='/tasks/stop-run'>{}<button type='submit' class='btn btn-warning' data-confirm='{}'>{}</button></form>",
            hidden(ctx, t, place),
            h(&ask),
            h(&ctx.t("Stop run"))
        ));
    }
    if let Some(item) = t.needs.as_ref().filter(|i| i["resume_command"].is_string()) {
        out.push_str(&format!(
            "<form method='post' action='/needs-you/continue'>{}<input type='hidden' name='id' value='{}'>\
             <button type='submit' class='btn btn-neutral'>{}</button></form>",
            ctx.csrf_input(),
            h(item["id"].as_str().unwrap_or_default()),
            h(&ctx.t("Continue in Terminal"))
        ));
    }
    if out.is_empty() {
        out
    } else {
        format!("<div class='work-actions'>{out}</div>")
    }
}

fn steps(ctx: &UiCtx, src: &Sources, t: &Task) -> String {
    let (lines, complete) = work::timeline(src, t, STEPS_SHOWN);
    let rows: String = lines
        .iter()
        .map(|l| {
            format!(
                "<li class='is-{}'><time title='{}'>{}</time><span>{}</span></li>",
                l.level.css(),
                h(&l.at),
                h(&age(ctx, &l.at)),
                h(&l.text)
            )
        })
        .collect();
    let note = if complete {
        String::new()
    } else {
        format!("<p class='work-note'>{}</p>", h(&ctx.t("The agents' own earlier steps are no longer available.")))
    };
    if rows.is_empty() {
        return note;
    }
    format!("<ol class='work-log'>{rows}</ol>{note}")
}

/// The planner's plan of the newest run that kept one.
fn issue_plan(ctx: &UiCtx, t: &Task) -> String {
    let (Some(p), Some(iid)) = (&t.project, &t.iid) else {
        return String::new();
    };
    let suffix = format!("_{p}_{iid}");
    let plan = t.run_ids.iter().find_map(|run| {
        let run = run.strip_suffix(&suffix)?;
        let path = loopx_core::issue_runner::handoff_path(run, p, iid, &ctx.state.repo_root);
        let text = std::fs::read_to_string(loopx_core::issue_phases::plan_path(&path)).ok()?;
        serde_json::from_str::<Value>(&text).ok()
    });
    let Some(plan) = plan else { return String::new() };
    let list = |key: &str, text: &dyn Fn(&Value) -> String| -> String {
        plan[key]
            .as_array()
            .into_iter()
            .flatten()
            .map(text)
            .filter(|s| !s.is_empty())
            .map(|s| format!("<li>{}</li>", h(&s)))
            .collect()
    };
    let todo = list("steps", &|s| match s {
        Value::String(s) => s.clone(),
        other => ["title", "description", "step"]
            .iter()
            .find_map(|k| other[*k].as_str())
            .unwrap_or_default()
            .to_string(),
    });
    let proof = list("acceptance_criteria", &|c| c["statement"].as_str().unwrap_or_default().to_string());
    let mut out = String::new();
    if !todo.is_empty() {
        out.push_str(&format!("<ol class='work-plan'>{todo}</ol>"));
    }
    if !proof.is_empty() {
        out.push_str(&format!("<h4>{}</h4><ul class='work-plan'>{proof}</ul>", h(&ctx.t("Done when"))));
    }
    out
}

fn subtasks(ctx: &UiCtx, r: &Record) -> String {
    let rows: String = r
        .plan
        .iter()
        .map(|s| {
            let st = r.subtasks.get(&s.id);
            let (mark, words) = match st.map_or(SubStatus::Queued, |s| s.status) {
                SubStatus::Queued => ("planned", ctx.t("Queued")),
                SubStatus::Running => ("active", ctx.t("Running")),
                SubStatus::Succeeded => ("done", ctx.t("Done")),
                SubStatus::Failed => ("failed", ctx.t("Failed")),
                SubStatus::NeedsHuman => ("needs", ctx.t("Needs you")),
                SubStatus::Skipped => ("idle", ctx.t("Skipped")),
                SubStatus::Conflict => ("failed", ctx.t("Merge conflict")),
            };
            let note = st.map(|s| {
                let said = s.report.as_ref().and_then(|v| v["summary"].as_str()).unwrap_or_default();
                s.note.as_deref().unwrap_or(said).to_string()
            });
            let small = |s: &str| if s.is_empty() { String::new() } else { format!("<small>{}</small>", h(s)) };
            format!(
                "<li><span class='work-mark is-{mark}' aria-hidden='true'></span><div><strong>{}</strong>{}{}</div><span class='work-state is-{mark}'>{}</span></li>",
                h(&s.title),
                small(&note.unwrap_or_default()),
                small(&if s.depends_on.is_empty() { String::new() } else {
                    ctx.tf("After {subtasks}", &[("subtasks", &s.depends_on.join(", "))])
                }),
                h(&words)
            )
        })
        .collect();
    if rows.is_empty() { rows } else { format!("<ul class='work-subs'>{rows}</ul>") }
}

/// What git says about an issue's branch and snapshots, kept a few seconds so an
/// open task does not start git on every refresh.
#[derive(Clone, Default)]
struct Repo {
    branch: Option<String>,
    checkpoints: Vec<Checkpoint>,
}

fn repo(path: &str, iid: &str) -> Repo {
    const KEEP: Duration = Duration::from_secs(15);
    type Kept = HashMap<(String, String), (Instant, Repo)>;
    static CACHE: Mutex<Option<Kept>> = Mutex::new(None);
    let key = (path.to_string(), iid.to_string());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let kept = cache.get_or_insert_with(HashMap::new);
    kept.retain(|_, (at, _)| at.elapsed() < KEEP);
    if let Some((_, r)) = kept.get(&key) {
        return r.clone();
    }
    let r = Repo {
        branch: loopx_core::worktree::find_issue_branch(path, iid).ok().flatten(),
        checkpoints: checkpoints::list(Path::new(path), iid).unwrap_or_default(),
    };
    kept.insert(key, (Instant::now(), r.clone()));
    r
}

fn changes(ctx: &UiCtx, t: &Task, repo: &Repo) -> String {
    if let Some(r) = &t.record {
        let branches: String = std::iter::once(&r.integration_branch)
            .chain(r.subtasks.values().map(|s| &s.branch))
            .map(|b| format!("<li><code>{}</code></li>", h(b)))
            .collect();
        return format!("<ul class='work-changes'>{branches}</ul>");
    }
    let (Some(p), Some(iid)) = (&t.project, &t.iid) else {
        return String::new();
    };
    let rows: String = repo
        .checkpoints
        .iter()
        .rev()
        .map(|c| {
            format!(
                "<li><a href='{}'>{}</a><span>{}</span><span class='diff-stat-add'>+{}</span><span class='diff-stat-del'>&minus;{}</span></li>",
                h(&changes_url(p, iid, Some(c.seq))),
                h(&ctx.tf("Iteration {n}", &[("n", &c.iteration.to_string())])),
                h(&if c.files == 1 {
                    ctx.t("1 file")
                } else {
                    ctx.tf("{count} files", &[("count", &c.files.to_string())])
                }),
                c.insertions,
                c.deletions
            )
        })
        .collect();
    if rows.is_empty() { rows } else { format!("<ul class='work-changes'>{rows}</ul>") }
}

fn facts(ctx: &UiCtx, t: &Task, repo: &Repo, worktree: Option<String>) -> String {
    let code = |s: &str| format!("<code>{}</code>", h(s));
    let mut rows: Vec<(String, String)> = Vec::new();
    if !t.started_at.is_empty() {
        rows.push((ctx.t("Started"), h(&relative_time(ctx.state.now(), &t.started_at))));
    }
    if !t.updated_at.is_empty() && t.kind != Kind::MrFix {
        rows.push((ctx.t("Last activity"), h(&relative_time(ctx.state.now(), &t.updated_at))));
    }
    // An orchestration lists its branches in a section of their own.
    if let Some(b) = &repo.branch {
        rows.push((ctx.t("Branch"), code(b)));
    }
    let worktree = t.record.as_ref().and_then(|r| r.integration_worktree.clone()).or(worktree);
    if let Some(w) = worktree {
        rows.push((ctx.t("Worktree"), code(&w)));
    }
    if !t.cli.is_empty() {
        rows.push((ctx.t("Agent CLI"), h(&crate::ui::ai_cli::display_name(&t.cli))));
    }
    if t.attempt > 1 {
        rows.push((ctx.t("Attempt"), t.attempt.to_string()));
    }
    if !t.checks.is_empty() {
        rows.push((ctx.t("Checks"), t.checks.iter().map(|c| code(c)).collect::<Vec<_>>().join("<br>")));
    }
    if let Some(c) = t.cost_usd {
        rows.push((ctx.t("Cost"), format!("${c:.2}")));
    }
    let rows: String = rows.iter().map(|(k, v)| format!("<div><dt>{}</dt><dd>{v}</dd></div>", h(k))).collect();
    format!("<dl class='work-facts'>{rows}</dl>")
}

pub fn html(ctx: &UiCtx, src: &Sources, t: &Task, all: &[Task], place: &Place) -> String {
    let (mark, words) = standing(ctx, t);
    let configured = tasks::projects(ctx.state);
    let entry = t.project.as_deref().map(|p| &configured["projects"][p]);
    let checkout = entry.and_then(|e| e["local_path"].as_str()).filter(|p| Path::new(p).is_dir());
    let (repo, worktree) = match (checkout, &t.iid) {
        (Some(path), Some(iid)) => {
            let root = configured["worktree_root"].as_str().unwrap_or_default();
            let wt = loopx_core::worktree::worktree_path(path, iid, root);
            (repo(path, iid), Some(wt).filter(|w| !root.is_empty() && Path::new(w).is_dir()))
        }
        _ => (Repo::default(), None),
    };
    let number = t.iid.as_ref().map(|i| format!("<span class='work-num'>#{}</span> ", h(i))).unwrap_or_default();
    let mr = match mr_number(&t.mr_url) {
        Some(n) if t.mr_url.contains("/pull/") => ctx.tf("Pull request #{number}", &[("number", n)]),
        Some(n) => ctx.tf("Merge request !{number}", &[("number", n)]),
        None => ctx.t("Merge request"),
    };
    // A Fix now job is known by its merge request, which MR Review lists.
    let fix = if t.mr_ref.is_empty() {
        String::new()
    } else {
        format!("<a href='/loops/mr-review-loop'>{}</a>", h(&t.mr_ref))
    };
    let links = [link(&t.url, &ctx.t("Open issue")), link(&t.mr_url, &mr), fix].concat();
    let reason = if t.group == Group::Closed && !t.reason.is_empty() {
        format!("<p class='work-reason'>{}</p>", h(&t.reason.replace('_', " ")))
    } else {
        String::new()
    };
    let plan = match &t.record {
        Some(r) => subtasks(ctx, r),
        None => issue_plan(ctx, t),
    };
    let so_far = [
        progress(ctx, t),
        part(&ctx.t("Now"), &now(ctx, src, t)),
        part(&ctx.t("Steps"), &steps(ctx, src, t)),
    ]
    .concat();
    [
        format!(
            "<div class='pane-item'><header class='pane-head work-head'><div class='work-bar'>{}<p class='work-crumb'>{}</p>\
             <button type='button' class='pane-tool' data-pane-details aria-controls='pane-details' aria-expanded='false'>{}</button></div><h2>{number}{}</h2><p class='work-standing'><span class='work-mark is-{mark}' aria-hidden='true'></span>{}</p><p class='work-links'>{links}</p>{reason}</header><div class='pane-scroll work-body' data-pane-scroll='main' tabindex='0'>",
            close_link(ctx, place),
            h(t.project.as_deref().unwrap_or_default()),
            h(&ctx.t("Details")),
            h(&title(ctx, t)),
            h(&words),
        ),
        section(&ctx.t("Needs you"), &needs(ctx, t)),
        actions(ctx, t, all, place),
        section(&ctx.t("Progress"), &so_far),
        section(&if t.record.is_some() { ctx.t("Subtasks") } else { ctx.t("Plan") }, &plan),
        format!(
            "</div></div><aside class='pane-details' id='pane-details' data-pane-scroll='details' tabindex='-1' aria-label='{}'>\
             <button type='button' class='pane-tool pane-shut' data-pane-details aria-controls='pane-details' aria-label='{}'>{}</button>",
            h(&ctx.t("Details")),
            h(&ctx.t("Close")),
            icons::icon("close"),
        ),
        section(&ctx.t("Details"), &facts(ctx, t, &repo, worktree)),
        section(&if t.record.is_some() { ctx.t("Branches") } else { ctx.t("Changes") }, &changes(ctx, t, &repo)),
        "</aside>".into(),
    ]
    .concat()
}
