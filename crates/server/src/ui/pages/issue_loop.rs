//! The GitLab loop's page `/loops/issue-loop` (views Live, Tasks, Worktrees,
//! Projects), its lazily loaded fragments `GET /gitlab/live` and
//! `GET /settings/fragment`, the issue tracking switch
//! (`POST /gitlab/issues/<alias>/<iid>/enable|disable`), removing an issue's
//! branch and worktree (`POST /gitlab/worktrees/<alias>/<iid>/remove`, or
//! `.../<alias>/mr/<iid>/remove` for a merge request's) and
//! the GitLab configuration POSTs (`/settings/gitlab/*`, `/settings/access-bundles*`,
//! `/settings/loop-config`, `/settings/loop-projects*`).

use super::loops_common::{
    custom_select_plain, empty_state_html, esc_t, flash_html, mask_secret, relative_time,
    relative_time_dt, render_loop_page, run_now_action_html, stop_action_html,
};
use crate::ui::badge::status_badge_markup;
use crate::ui::hub::{builtin_loop_page, resolve_view};
use crate::ui::pyfmt::{self, Form};
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use crate::ui::template::{Scope, Template};
use crate::ui::icons::icon;
use crate::ui::{ai_cli, consts, gitlab as ui_gitlab};
use chrono::{DateTime, Local, Utc};
use loopx_core::config::use_worktree;
use loopx_core::loops_config::py_truthy;
use loopx_core::run_control::{self, Launcher, TriggerOutcome};
use loopx_core::worktree::{self, CheckoutProblem, RootProblem};
use loopx_core::providers::Provider;
use loopx_core::{events, gitlab, issue_tracking_config, pydumps, pyjson, status};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

const PROJECTS_URL: &str = "/loops/issue-loop?view=projects";

pub fn register(r: &mut Registry) {
    r.get("/loops/issue-loop", page);
    r.get("/gitlab/live", live_fragment);
    r.get("/settings/fragment", settings_fragment);
    r.post("/gitlab/issues/*rest", issue_tracking_toggle);
    r.post("/gitlab/worktrees/:alias/:iid/remove", remove_worktree);
    r.post("/gitlab/worktrees/:alias/mr/:iid/remove", remove_mr_worktree);
    r.post("/settings/gitlab/default", |c| {
        flash_post(c, |c, f| set_default_instance(c, f.first("instance").unwrap_or("")))
    });
    r.post("/settings/gitlab/instances", |c| {
        flash_post(c, |c, f| {
            upsert_instance(
                c,
                f.first("alias").unwrap_or(""),
                f.first("url").unwrap_or(""),
                f.first("token").unwrap_or(""),
            )
        })
    });
    r.post("/settings/gitlab/instances/:alias/delete", |c| {
        flash_post(c, |c, _| delete_instance(c, c.param("alias")))
    });
    r.post("/settings/gitlab/projects", |c| {
        flash_post(c, |c, f| save_project(c, f.first("alias").unwrap_or(""), f, None))
    });
    r.post("/settings/gitlab/projects/:alias/delete", |c| {
        flash_post(c, |c, _| delete_project(c, c.param("alias")))
    });
    r.post("/settings/access-bundles", |c| {
        flash_post(c, |c, f| {
            upsert_bundle(
                c,
                f.first("name").unwrap_or(""),
                f.first("instance").unwrap_or(""),
                f.first("token").unwrap_or(""),
                f.first("webhook_url").unwrap_or(""),
            )
        })
    });
    r.post("/settings/access-bundles/:name/delete", |c| {
        flash_post(c, |c, _| delete_bundle(c, c.param("name")))
    });
    r.post("/settings/access-bundles/:name/clear-webhook", |c| {
        flash_post(c, |c, _| clear_bundle_webhook(c, c.param("name")))
    });
    r.post("/settings/loop-config", |c| {
        flash_post(c, |c, f| {
            update_loop_settings(
                c,
                f.first("assignee_username").unwrap_or(""),
                f.first("worktree_root").unwrap_or(""),
                f.first("gitlab_instance").unwrap_or(""),
            )
        })
    });
    r.post("/settings/loop-projects/:alias/track", |c| {
        flash_post(c, |c, f| {
            track_project(
                c,
                c.param("alias"),
                f.first("local_path").unwrap_or(""),
                f.first("target_branch").unwrap_or(""),
                f.first("use_worktree").is_some(),
            )
        })
    });
    r.post("/settings/folders", folder_list);
    r.post("/settings/folder-info", folder_info);
    r.post("/settings/loop-projects/:alias/settings", |c| {
        flash_post(c, |c, f| save_project_settings(c, c.param("alias"), f))
    });
    r.post("/settings/loop-projects/:alias/instructions", |c| {
        flash_post(c, |c, f| save_instructions(c, c.param("alias"), f.first("custom_instructions").unwrap_or("")))
    });
    r.post("/settings/loop-projects/connected", |c| {
        flash_post(c, |c, f| {
            add_connected_project(
                c,
                &ConnectedProjectForm {
                    alias: f.first("alias").unwrap_or(""),
                    account: f.first("account").unwrap_or(""),
                    repo: f.first("repo").unwrap_or(""),
                    local_path: f.first("local_path").unwrap_or(""),
                    target_branch: f.first("target_branch").unwrap_or(""),
                    assignee: f.first("assignee_username").unwrap_or(""),
                    use_worktree: f.first("use_worktree").is_some(),
                },
            )
        })
    });
    r.post("/settings/loop-projects/:alias/worktree/:state", |c| {
        flash_post(c, |c, _| match c.param("state") {
            "on" => set_project_worktree(c, c.param("alias"), true),
            "off" => set_project_worktree(c, c.param("alias"), false),
            other => (false, name_msg(c, "Unknown setting: {name}", other)),
        })
    });
    r.post("/settings/loop-projects/:alias/delete", |c| {
        flash_post(c, |c, _| delete_tracked_project(c, c.param("alias")))
    });
    r.post("/settings/loop-projects/:alias/remove", |c| {
        flash_post(c, |c, _| remove_connected_project(c, c.param("alias")))
    });
}

// ---------------------------------------------------------------------------
// paths and config files

fn gitlab_config_path(ctx: &UiCtx) -> PathBuf {
    ctx.state.user_home.join(".gitlab").join("config.json")
}

fn slack_config_path(ctx: &UiCtx) -> PathBuf {
    ctx.state.user_home.join(".slack").join("config.json")
}

fn projects_path(ctx: &UiCtx) -> PathBuf {
    ctx.state.home_dir.join("projects.json")
}

/// `read_gitlab_config` & co: `{}` when the file is missing or malformed.
fn read_json_or_empty(path: &Path) -> Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or_else(|| json!({}))
}

/// `_atomic_write_json`: temp file in the same directory, mode 0600, rename.
fn write_json_atomic(value: &Value, path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, pyjson::to_string_pretty(value)).map_err(|e| e.to_string())?;
    let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

fn obj_mut<'a>(v: &'a mut Value, key: &str) -> &'a mut Map<String, Value> {
    if !v.get(key).is_some_and(Value::is_object) {
        v[key] = json!({});
    }
    v[key].as_object_mut().expect("object")
}

fn text(v: &Value, key: &str) -> String {
    v.get(key)
        .map(|x| if x.is_null() { String::new() } else { pydumps::py_str(x) })
        .unwrap_or_default()
}

fn keys_of(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_object)
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// page

fn page(ctx: &UiCtx) -> UiResponse {
    let (flash, flash_ok) = ctx.flash();
    let hub = builtin_loop_page("issue-loop").expect("gitlab hub");
    let q = ctx.query();
    let view = q.first("view");
    let body = match resolve_view(&hub, view).key.as_str() {
        "live" => live_body(ctx, flash.as_deref(), flash_ok),
        "tasks" => tasks_body(ctx),
        "todos" => super::todos::body(ctx, flash.as_deref(), flash_ok),
        "worktrees" if q.first("iid").is_some() => changes_body(ctx),
        "worktrees" => worktrees_body(ctx, flash.as_deref(), flash_ok),
        _ => projects_body(ctx, flash.as_deref(), flash_ok),
    };
    UiResponse::html(render_loop_page(ctx, &hub, "issue-loop", view, &body, None))
}

fn render(name: &str, scope: &Scope) -> String {
    Template::named(name)
        .render(scope)
        .unwrap_or_else(|e| panic!("{e}"))
}

/// The last fetched Tasks data ([`crate::ui::live_cache`]), painted while `/gitlab/live` loads.
const TASKS_CACHE: &str = "gitlab-tasks";

/// Paints the last fetched list at once (under a "refreshing" note) when there
/// is one, else a spinner; `/gitlab/live` then swaps in the fresh list.
fn tasks_body(ctx: &UiCtx) -> String {
    let cached = crate::ui::live_cache::read(ctx.state, TASKS_CACHE)
        .and_then(|(data, saved)| Some((live_fragment_html(ctx, &tasks_cache_from(&data)?), saved)));
    let mut scope = Scope::new(ctx.lang);
    scope.var(
        "lazy_inner",
        crate::ui::live_cache::placeholder(ctx, cached, &ctx.t("Loading live issues and merge requests")),
    );
    render("issue_tasks_body", &scope)
}

fn projects_body(ctx: &UiCtx, flash: Option<&str>, flash_ok: bool) -> String {
    let mut scope = Scope::new(ctx.lang);
    scope.var("flash_html", flash_html(flash, flash_ok));
    // The fragment opens on the tab the page was asked for (a form's redirect).
    let source = active_source(ctx);
    let query = if source == ALL_SOURCES { String::new() } else { format!("?source={}", pyfmt::quote(&source, "")) };
    scope.var("source_query", pyfmt::escape(&query));
    render("issue_projects_body", &scope)
}

// ---------------------------------------------------------------------------
// Live view: status card and the last run's results from the events ledger

const RECENT_EVENT_DAYS: i64 = 14;

struct IssueRow {
    project: Value,
    iid: Value,
    outcome: &'static str,
    detail: String,
    /// What the AI CLI itself said when the call failed (`issue.agent_failed`).
    cli_message: Option<String>,
    /// The agent's last steps before it failed.
    steps: Vec<String>,
    mr_url: String,
    /// The other projects' merge requests of a linked issue: (project, URL).
    linked_mrs: Vec<(String, String)>,
    timestamp: String,
    title: String,
    web_url: String,
    /// The checks the agent chose (`verification.commands`), already HTML.
    checks: String,
}

struct Activity {
    updated_at: Option<String>,
    issues: Vec<IssueRow>,
    /// The run-start warning for a CLI without a tool allowlist.
    warning: Option<String>,
}

fn str_or_empty(v: Option<&Value>) -> String {
    match v {
        Some(x) if py_truthy(x) => pydumps::py_str(x),
        _ => String::new(),
    }
}

/// `gitlab_last_run_activity`: the newest run in the events ledger.
fn last_run_activity(ctx: &UiCtx) -> Option<Activity> {
    let since = (ctx.state.now() - chrono::Duration::days(RECENT_EVENT_DAYS))
        .date_naive()
        .format("%Y-%m-%d")
        .to_string();
    let all = events::iter_events(Some(&ctx.state.events_dir), Some(&since), None);
    let mut run_id: Option<Value> = None;
    let mut keys: Vec<String> = Vec::new();
    let mut issues: Vec<IssueRow> = Vec::new();
    let mut updated: Option<String> = None;
    let mut warnings: Vec<(Value, String)> = Vec::new();
    for event in &all {
        let etype = event.get("event_type").map(pydumps::py_str).unwrap_or_default();
        if etype == "run.started" {
            if let Some(w) = event.pointer("/data/warning").and_then(Value::as_str) {
                warnings.push((event.get("run_id").cloned().unwrap_or(Value::Null), w.to_string()));
            }
            continue;
        }
        let iid = event.get("issue_iid").cloned().unwrap_or(Value::Null);
        if !(etype.starts_with("issue.") || etype == "verification.commands") || iid.is_null() {
            continue;
        }
        let this_run = event.get("run_id").cloned().unwrap_or(Value::Null);
        if run_id.as_ref() != Some(&this_run) {
            run_id = Some(this_run);
            keys.clear();
            issues.clear();
        }
        let project = event.get("project").cloned().unwrap_or(Value::Null);
        let key = pydumps::dumps(&json!([project, iid]));
        let idx = match keys.iter().position(|k| *k == key) {
            Some(i) => i,
            None => {
                keys.push(key);
                issues.push(IssueRow {
                    project,
                    iid,
                    outcome: "in_progress",
                    detail: String::new(),
                    cli_message: None,
                    steps: Vec::new(),
                    mr_url: String::new(),
                    linked_mrs: Vec::new(),
                    timestamp: String::new(),
                    title: String::new(),
                    web_url: String::new(),
                    checks: String::new(),
                });
                issues.len() - 1
            }
        };
        let row = &mut issues[idx];
        let empty = Map::new();
        let data = event.get("data").and_then(Value::as_object).unwrap_or(&empty);
        match etype.as_str() {
            "issue.queued" => {
                row.title = str_or_empty(data.get("title"));
                row.web_url = str_or_empty(data.get("web_url"));
                continue;
            }
            "verification.commands" => {
                let commands: Vec<String> = ["lint", "test"]
                    .iter()
                    .map(|k| str_or_empty(data.get(*k)))
                    .filter(|c| !c.trim().is_empty())
                    .map(|c| format!("<code>{}</code>", pyfmt::escape(&c)))
                    .collect();
                let summary = pyfmt::escape(&str_or_empty(data.get("summary")));
                row.checks = [summary, commands.join(" ")]
                    .into_iter()
                    .filter(|p| !p.is_empty())
                    .collect::<Vec<_>>()
                    .join(" \u{2014} ");
                continue;
            }
            "issue.completed" => {
                row.outcome = match data.get("action").and_then(Value::as_str) {
                    Some("fix") => "fix",
                    Some("answer") => "answered",
                    _ => "waiting",
                };
                row.mr_url = str_or_empty(data.get("mr_url"));
                row.linked_mrs = data
                    .get("linked_mrs")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|m| (str_or_empty(m.get("project")), str_or_empty(m.get("mr_url"))))
                    .filter(|(_, url)| is_http(url))
                    .collect();
            }
            "issue.escalated" | "issue.deferred" => {
                row.outcome = if etype == "issue.escalated" { "escalated" } else { "deferred" };
                row.detail = str_or_empty(data.get("reason"));
                keep_failure_detail(row, data);
            }
            "issue.failed" | "issue.agent_failed" => {
                row.outcome = "failed";
                let reason = str_or_empty(data.get("reason"));
                row.detail = if reason.is_empty() {
                    str_or_empty(data.get("error"))
                } else {
                    reason
                };
                row.cli_message = data.get("cli").is_some_and(py_truthy).then(|| {
                    let said = str_or_empty(data.get("message"));
                    if said.is_empty() { str_or_empty(data.get("stderr_excerpt")) } else { said }
                });
                row.steps = steps_of(data);
            }
            _ => continue,
        }
        let ts = str_or_empty(event.get("timestamp"));
        row.timestamp = ts.clone();
        updated = Some(ts);
    }
    let run_id = run_id?;
    let warning = warnings.into_iter().find(|(r, _)| *r == run_id).map(|(_, w)| w);
    Some(Activity { updated_at: updated, issues, warning })
}

fn steps_of(data: &Map<String, Value>) -> Vec<String> {
    data.get("steps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// An escalation or pause after a failed call keeps what the CLI said; its own
/// message and steps, when it carries them, win.
fn keep_failure_detail(row: &mut IssueRow, data: &Map<String, Value>) {
    let said = str_or_empty(data.get("message"));
    if !said.is_empty() {
        row.cli_message = Some(said);
    }
    let steps = steps_of(data);
    if !steps.is_empty() {
        row.steps = steps;
    }
}

fn outcome_pill(outcome: &str) -> (&'static str, &'static str) {
    match outcome {
        "deferred" => ("skipped", "Paused"),
        "fix" => ("done", "MR opened"),
        "answered" => ("done", "Answered"),
        "waiting" => ("skipped", "Waiting"),
        "escalated" => ("failed", "Escalated"),
        "failed" => ("failed", "Failed"),
        _ => ("skipped", "In progress"),
    }
}

fn local_minute(dt: DateTime<chrono::FixedOffset>) -> String {
    dt.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string()
}

fn status_card(ctx: &UiCtx, status: &Value, activity: &Option<Activity>, csrf: &str) -> String {
    let action = if status.get("state").and_then(Value::as_str) == Some("running") {
        stop_action_html(
            ctx,
            "/gitlab/stop",
            &ctx.t("Stop the running issue automation? The in-progress issue's work will be abandoned."),
            csrf,
        )
    } else if !read_json_or_empty(&projects_path(ctx))
        .get("projects")
        .is_some_and(py_truthy)
    {
        run_now_action_html(
            ctx,
            "/run-now",
            csrf,
            Some(&ctx.t(
                "No projects configured yet - <a href='/loops/issue-loop?view=projects'>add one on the GitLab page</a>.",
            )),
        )
    } else {
        run_now_action_html(
            ctx,
            "/run-now",
            csrf,
            None,
        )
    };
    let head = format!(
        "<div class='status-head'><div class='section-header'><h2>{}</h2>{}</div>{action}</div>",
        esc_t(ctx, "Status"),
        status_badge_markup(ctx.lang, status)
    );
    let next = super::loops::next_run_tile(ctx, "issue-loop").map(|(value, sub)| ("", ctx.t("Next run"), value, sub));
    let Some(activity) = activity else {
        return format!(
            "<section class='card'>{head}<p class='section-subtitle'>{}</p>{}</section>",
            esc_t(ctx, "No runs recorded yet."),
            stat_tiles(next.as_slice())
        );
    };
    let finished = activity.updated_at.as_deref().and_then(super::loops_common::aware);
    let when = finished.map(local_minute).unwrap_or_default();
    let ago = finished
        .map(|f| relative_time_dt(ctx.state.now(), f))
        .unwrap_or_default();
    let count = |kinds: &[&str]| {
        activity
            .issues
            .iter()
            .filter(|i| kinds.contains(&i.outcome))
            .count()
            .to_string()
    };
    let mut tiles = vec![("", ctx.t("Last run"), when, ago)];
    tiles.extend(next);
    tiles.extend([
        ("done", ctx.t("Done"), count(&["fix", "answered"]), String::new()),
        ("", ctx.t("Waiting"), count(&["waiting"]), String::new()),
        ("failed", ctx.t("Escalated"), count(&["escalated"]), String::new()),
        ("failed", ctx.t("Failed"), count(&["failed"]), String::new()),
    ]);
    let body = stat_tiles(&tiles);
    let link = format!(
        "<p class='status-link'><a href='/runs?view=history'>{}</a></p>",
        esc_t(ctx, "View run history")
    );
    let warning = activity
        .warning
        .as_deref()
        .map(|w| ai_cli::warning_notice(ctx.lang, w))
        .unwrap_or_default();
    format!("<section class='card'>{head}{warning}{body}{link}</section>")
}

/// `(kind, label, value, sub)` tiles; empty when there are none.
fn stat_tiles(tiles: &[(&str, String, String, String)]) -> String {
    if tiles.is_empty() {
        return String::new();
    }
    let mut body = String::from("<div class='stat-tiles'>");
    for (kind, label, value, sub) in tiles {
        let kind_class = if kind.is_empty() {
            String::new()
        } else {
            format!(" stat-{kind}")
        };
        body.push_str(&format!(
            "<div class='stat-tile{kind_class}'><span class='stat-label'>{}</span><span class='stat-value'>{}</span>",
            pyfmt::escape(label),
            pyfmt::escape(value)
        ));
        if !sub.is_empty() {
            body.push_str(&format!("<span class='stat-sub'>{}</span>", pyfmt::escape(sub)));
        }
        body.push_str("</div>");
    }
    body.push_str("</div>");
    body
}

pub(super) fn is_http(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// The merge request number in a GitLab MR URL (`…/-/merge_requests/<n>[/…]`)
/// or a GitHub pull request URL (`…/pull/<n>[/…]`).
pub(super) fn mr_number(url: &str) -> Option<&str> {
    let rest = url.split("/merge_requests/").nth(1).or_else(|| url.split("/pull/").nth(1))?;
    let n = rest.split(['/', '?', '#']).next()?;
    (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then_some(n)
}

fn item_provider(item: &Value) -> Option<Provider> {
    item.get("provider").and_then(Value::as_str).and_then(Provider::from_kind)
}

/// The tag a project's heading carries when its items came from a connected
/// provider (`GitHub`); GitLab projects carry none.
fn provider_label(entry: &AliasState) -> Option<&'static str> {
    entry
        .issues
        .iter()
        .chain(&entry.mrs)
        .find_map(item_provider)
        .filter(|p| p.connected())
        .map(Provider::label)
}

/// How the item's provider numbers change requests (GitLab `!n`, GitHub `#n`).
fn mr_prefix(item: &Value) -> &'static str {
    item_provider(item).unwrap_or(Provider::Gitlab).change_request_prefix()
}

fn last_run_card(ctx: &UiCtx, activity: &Option<Activity>) -> String {
    let head = format!(
        "<div class='section-header'><h2>{}</h2></div>",
        esc_t(ctx, "Last run results")
    );
    let Some(activity) = activity.as_ref().filter(|a| !a.issues.is_empty()) else {
        return format!(
            "<section class='card'>{head}<p class='section-subtitle'>{}</p></section>",
            esc_t(ctx, "Nothing saved yet. Results appear here after the next run.")
        );
    };
    let prefixes = ui_gitlab::issue_url_prefixes(ctx.state);
    let mut rows = String::new();
    for issue in &activity.issues {
        let (kind, label) = outcome_pill(issue.outcome);
        let mut url = issue.web_url.clone();
        let project = issue.project.as_str().unwrap_or("");
        let iid = pydumps::py_str(&issue.iid);
        if url.is_empty() {
            if let Some(prefix) = issue.project.as_str().and_then(|p| prefixes.get(p)) {
                url = format!("{prefix}/-/issues/{iid}");
            }
        }
        let text = if issue.title.is_empty() {
            format!("#{iid} ({})", pydumps::py_str(&issue.project).replace("None", if project.is_empty() { "None" } else { project }))
        } else {
            format!("#{iid} {}", issue.title)
        };
        let mut title = pyfmt::escape(&text);
        if is_http(&url) {
            title = format!(
                "<a href='{}' target='_blank' rel='noopener'>{title}</a>",
                pyfmt::escape(&url)
            );
        }
        let mr = if is_http(&issue.mr_url) {
            let label = match mr_number(&issue.mr_url) {
                Some(n) if issue.mr_url.contains("/pull/") => {
                    pyfmt::escape(&ctx.tf("Pull request #{number}", &[("number", n)]))
                }
                Some(n) => pyfmt::escape(&ctx.tf("Merge request !{number}", &[("number", n)])),
                None => esc_t(ctx, "Merge request"),
            };
            format!(
                "<a class='result-mr' href='{}' target='_blank' rel='noopener'>{}{label}{}</a>",
                pyfmt::escape(&issue.mr_url),
                icon("merge"),
                icon("open_in_new")
            )
        } else {
            String::new()
        };
        let mr = issue.linked_mrs.iter().fold(mr, |mut out, (project, url)| {
            let label = match mr_number(url) {
                Some(n) => ctx.tf("{project} !{number}", &[("project", project), ("number", n)]),
                None => project.clone(),
            };
            out.push_str(&format!(
                "<a class='result-mr' href='{}' target='_blank' rel='noopener'>{}{}{}</a>",
                pyfmt::escape(url),
                icon("merge"),
                pyfmt::escape(&label),
                icon("open_in_new")
            ));
            out
        });
        let mut detail = if issue.detail.is_empty() {
            String::new()
        } else {
            format!(
                "<p class='result-summary'>{}</p>",
                pyfmt::escape(&issue.detail.replace('_', " "))
            )
        };
        let failed_call = matches!(issue.outcome, "failed" | "escalated" | "deferred");
        if let Some(message) = issue.cli_message.as_deref().filter(|_| failed_call) {
            if !message.is_empty() {
                detail.push_str(&format!("<p class='result-summary'>{}</p>", pyfmt::escape(message)));
            }
            if issue.outcome != "escalated" {
                detail.push_str(&format!("<p class='result-summary'>{}</p>", ai_cli::settings_link(ctx.lang)));
            }
        }
        if failed_call && !issue.steps.is_empty() {
            let items: String = issue.steps.iter().map(|s| format!("<li><code>{}</code></li>", pyfmt::escape(s))).collect();
            detail.push_str(&format!(
                "<details class='result-steps'><summary>{}</summary><ol>{items}</ol></details>",
                pyfmt::escape(&ctx.tf("Agent's last steps ({count})", &[("count", &issue.steps.len().to_string())]))
            ));
        }
        if !issue.checks.is_empty() {
            detail.push_str(&format!(
                "<p class='result-summary'>{}: {}</p>",
                esc_t(ctx, "Checks"),
                issue.checks
            ));
        }
        let ago = match super::loops_common::aware(&issue.timestamp) {
            Some(stamp) => format!(
                "<span class='result-time' title='{}'>{}{}</span>",
                pyfmt::escape(&local_minute(stamp)),
                icon("schedule"),
                pyfmt::escape(&relative_time_dt(ctx.state.now(), stamp))
            ),
            None => String::new(),
        };
        // Time and MR get their own line under the title, so they line up
        // from row to row however long the title is.
        let meta = if ago.is_empty() && mr.is_empty() {
            String::new()
        } else {
            format!("<div class='result-meta'>{ago}{mr}</div>")
        };
        rows.push_str(&format!(
            "<li class='result-row result-{kind}'><div class='result-head'><span class='result-title'>{title}</span><span class='pill history-pill history-{kind}'>{}</span></div>{meta}{detail}</li>",
            esc_t(ctx, label)
        ));
    }
    format!("<section class='card'>{head}<ul class='result-list'>{rows}</ul></section>")
}

fn live_body(ctx: &UiCtx, flash: Option<&str>, flash_ok: bool) -> String {
    let csrf = ctx.csrf_input();
    let status = status::read_status(&ctx.state.status_path());
    let activity = last_run_activity(ctx);
    let has_projects = read_json_or_empty(&projects_path(ctx))
        .get("projects")
        .is_some_and(py_truthy);
    if !has_projects && activity.is_none() {
        return format!(
            "{}<section class='card'><div class='section-header'><h2>{}</h2>{}</div>{}</section>",
            flash_html(flash, flash_ok),
            esc_t(ctx, "Status"),
            status_badge_markup(ctx.lang, &status),
            empty_state_html(
                &pyfmt::escape_text(&ctx.t("No projects configured yet, so there's nothing to check for issues or MRs.")),
                PROJECTS_URL,
                &esc_t(ctx, "Set up a project"),
            )
        );
    }
    format!(
        "{}{}{}",
        flash_html(flash, flash_ok),
        status_card(ctx, &status, &activity, &csrf),
        last_run_card(ctx, &activity)
    )
}

// ---------------------------------------------------------------------------
// Worktrees view: every local issue branch of the tracked checkouts

const WORKTREES_URL: &str = "/loops/issue-loop?view=worktrees";

/// `(alias, local_path)` of every tracked project that has a checkout.
fn tracked_checkouts(ctx: &UiCtx) -> Vec<(String, String)> {
    read_json_or_empty(&projects_path(ctx))
        .get("projects")
        .and_then(Value::as_object)
        .map(|projects| {
            projects
                .iter()
                .filter_map(|(alias, p)| {
                    let path = p.get("local_path")?.as_str()?.trim();
                    (!path.is_empty()).then(|| (alias.clone(), path.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Which list a loop branch belongs to on the Worktrees view.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BranchKind {
    Issue,
    MergeRequest,
}

impl BranchKind {
    fn cached_rows(self, s: &AliasState) -> &[Value] {
        match self {
            BranchKind::Issue => &s.issues,
            BranchKind::MergeRequest => &s.mrs,
        }
    }

    /// The GitLab web path segment and the reference sigil.
    fn segment_and_sigil(self) -> (&'static str, &'static str) {
        match self {
            BranchKind::Issue => ("issues", "#"),
            BranchKind::MergeRequest => ("merge_requests", "!"),
        }
    }
}

/// The title (from the cached Tasks list) and link of `alias #iid` (or
/// `alias !iid`); without a cached row, the link is built from the alias's
/// GitLab instance URL.
fn branch_ref(
    cached: &[(String, AliasState)],
    gitlab_config: &Value,
    alias: &str,
    kind: BranchKind,
    iid: &str,
) -> (String, String) {
    let (segment, _) = kind.segment_and_sigil();
    let row = cached
        .iter()
        .filter(|(a, _)| a == alias)
        .flat_map(|(_, s)| kind.cached_rows(s))
        .find(|i| item_str(i, "iid", "") == iid);
    let title = row.map(|i| item_str(i, "title", "")).unwrap_or_default();
    let url = row.map(|i| item_str(i, "web_url", "")).filter(|u| is_http(u));
    let url = url.unwrap_or_else(|| {
        let (project_id, instance, _) = gitlab::resolve_project_alias(Some(gitlab_config), alias, None);
        let instance = instance.unwrap_or_else(|| text(gitlab_config, "default"));
        let base = gitlab_config
            .pointer(&format!("/instances/{instance}/url"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim_end_matches('/');
        // A numeric project id has no web path to build a link from.
        if is_http(base) && project_id.contains('/') {
            format!("{base}/{project_id}/-/{segment}/{iid}")
        } else {
            String::new()
        }
    });
    (title, url)
}

/// A bash/zsh helper that cds into the worktree checked out on a branch, run
/// from inside the project's checkout.
const WT_SNIPPET: &str = r#"wt() {
  local dir
  [[ -n $1 ]] || { echo "usage: wt <branch>" >&2; return 2; }
  dir=$(git worktree list --porcelain | awk -v b="refs/heads/$1" '
    /^worktree /{p=substr($0,10)} $0=="branch "b{print p; exit}')
  [[ -n $dir ]] || { echo "no worktree for branch: $1" >&2; return 1; }
  cd "$dir"
}"#;

const SH_KEYWORDS: [&str; 14] = [
    "local", "return", "cd", "if", "then", "else", "fi", "for", "while", "do", "done", "case", "esac", "in",
];
const SH_COMMANDS: [&str; 6] = ["git", "awk", "echo", "sed", "grep", "export"];

fn sh_span(class: &str, text: &str) -> String {
    format!("<span class='{class}'>{}</span>", pyfmt::escape(text))
}

/// Wraps the parts of a short shell script in `sh-*` spans (comments, strings,
/// variables, keywords, commands, flags) so it reads like the Terminal view.
/// Only wraps: removing the tags gives back the escaped script, so copying the
/// block copies the plain code.
fn highlight_shell(code: &str) -> String {
    let chars: Vec<char> = code.chars().collect();
    let word_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | '-');
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let at_word_start = i == 0 || chars[i - 1].is_whitespace();
        if c == '#' && at_word_start {
            let end = chars[i..].iter().position(|&x| x == '\n').map_or(chars.len(), |n| i + n);
            out.push_str(&sh_span("sh-cmt", &chars[i..end].iter().collect::<String>()));
            i = end;
        } else if c == '"' || c == '\'' {
            let mut end = i + 1;
            while end < chars.len() && chars[end] != c {
                end += if chars[end] == '\\' && c == '"' { 2 } else { 1 };
            }
            let end = (end + 1).min(chars.len());
            out.push_str(&sh_span("sh-str", &chars[i..end].iter().collect::<String>()));
            i = end;
        } else if c == '$' && chars.get(i + 1).is_some_and(|n| n.is_ascii_alphanumeric() || matches!(n, '_' | '?' | '@' | '#' | '{')) {
            let mut end = i + 1;
            if chars[end] == '{' {
                while end < chars.len() && chars[end] != '}' {
                    end += 1;
                }
                end = (end + 1).min(chars.len());
            } else if chars[end].is_ascii_alphanumeric() || chars[end] == '_' {
                while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '_') {
                    end += 1;
                }
            } else {
                end += 1;
            }
            out.push_str(&sh_span("sh-var", &chars[i..end].iter().collect::<String>()));
            i = end;
        } else if word_char(c) {
            let mut end = i;
            while end < chars.len() && word_char(chars[end]) {
                end += 1;
            }
            let word: String = chars[i..end].iter().collect();
            let is_function = chars.get(end) == Some(&'(') && chars.get(end + 1) == Some(&')');
            if SH_KEYWORDS.contains(&word.as_str()) {
                out.push_str(&sh_span("sh-kw", &word));
            } else if is_function {
                out.push_str(&sh_span("sh-fn", &word));
            } else if SH_COMMANDS.contains(&word.as_str()) {
                out.push_str(&sh_span("sh-cmd", &word));
            } else if word.len() > 1 && word.starts_with('-') && at_word_start {
                out.push_str(&sh_span("sh-flag", &word));
            } else {
                out.push_str(&pyfmt::escape(&word));
            }
            i = end;
        } else {
            out.push_str(&pyfmt::escape(&c.to_string()));
            i += 1;
        }
    }
    out
}

fn wt_snippet_card(ctx: &UiCtx) -> String {
    format!(
        "<section class='card'><div class='section-header'><h2>{}</h2><button type='button' class='btn btn-neutral' style='margin-left: auto;' data-copy-target='wt-snippet' data-copied-label='{}'><svg class='icon' aria-hidden='true'><use href='#i-content_copy'/></svg> <span data-copy-label>{}</span></button></div><p class='section-subtitle'>{}</p><pre class='term-code' id='wt-snippet'>{}</pre></section>",
        esc_t(ctx, "Switch to a worktree"),
        esc_t(ctx, "Copied"),
        esc_t(ctx, "Copy"),
        esc_t(ctx, "Add this function to your ~/.zshrc or ~/.bashrc. Then, from inside the project's checkout, run wt with an issue branch in quotes (for example wt 'bug#7-login-crash') to jump into its worktree and check the change."),
        highlight_shell(WT_SNIPPET),
    )
}

fn worktrees_body(ctx: &UiCtx, flash: Option<&str>, flash_ok: bool) -> String {
    let cached = crate::ui::live_cache::read(ctx.state, TASKS_CACHE)
        .and_then(|(data, _)| tasks_cache_from(&data))
        .unwrap_or_default();
    let gitlab_config = read_json_or_empty(&gitlab_config_path(ctx));
    let mut issue_rows = Vec::new();
    let mut mr_rows = Vec::new();
    let mut errors = String::new();
    for (alias, local_path) in tracked_checkouts(ctx) {
        for (kind, listed, rows) in [
            (BranchKind::Issue, worktree::list_issue_branches(&local_path), &mut issue_rows),
            (BranchKind::MergeRequest, worktree::list_mr_branches(&local_path), &mut mr_rows),
        ] {
            match listed {
                Ok(branches) => {
                    for b in branches {
                        rows.push(branch_row(ctx, &cached, &gitlab_config, (&alias, &local_path), kind, &b));
                    }
                }
                Err(e) => {
                    errors.push_str(&error_notice(ctx, &Some(format!("{alias}: {}", e.message))));
                    break;
                }
            }
        }
    }
    let issues = branch_table(ctx, BranchKind::Issue, &issue_rows);
    let mrs = branch_table(ctx, BranchKind::MergeRequest, &mr_rows);
    format!(
        "{}{}<section class='card'><div class='section-header'><h2>{}</h2></div><p class='section-subtitle'>{}</p>{errors}{issues}</section><section class='card'><div class='section-header'><h2>{}</h2></div><p class='section-subtitle'>{}</p>{mrs}</section>",
        flash_html(flash, flash_ok),
        wt_snippet_card(ctx),
        esc_t(ctx, "Worktrees"),
        esc_t(ctx, "The branches the automation started for issues, with their worktrees. Each automation run removes the clean ones whose issue is closed or merged. Removing one deletes the worktree folder and the local branch."),
        esc_t(ctx, "Merge request worktrees"),
        esc_t(ctx, "Worktrees Fix now made to work on a merge request's branch. Each automation run removes the clean ones whose merge request is merged or closed."),
    )
}

fn branch_table(ctx: &UiCtx, kind: BranchKind, rows: &[String]) -> String {
    if rows.is_empty() {
        let empty = match kind {
            BranchKind::Issue => esc_t(ctx, "No issue branches in progress."),
            BranchKind::MergeRequest => esc_t(ctx, "No merge request worktrees."),
        };
        return format!("<p style='color: var(--md-on-surface-variant);'>{empty}</p>");
    }
    let headers = [
        match kind {
            BranchKind::Issue => esc_t(ctx, "Issue"),
            BranchKind::MergeRequest => esc_t(ctx, "Merge request"),
        },
        esc_t(ctx, "Project"),
        esc_t(ctx, "Branch"),
        esc_t(ctx, "Worktree"),
        esc_t(ctx, "State"),
        esc_t(ctx, "Last commit"),
        String::new(),
    ];
    table(&headers, rows)
}

fn branch_row(
    ctx: &UiCtx,
    cached: &[(String, AliasState)],
    gitlab_config: &Value,
    (alias, local_path): (&str, &str),
    kind: BranchKind,
    b: &worktree::LoopBranch,
) -> String {
    let (title, url) = branch_ref(cached, gitlab_config, alias, kind, &b.iid);
    let number = format!("{}{}", kind.segment_and_sigil().1, b.iid);
    let number = if url.is_empty() {
        number
    } else {
        format!("<a href='{}' target='_blank' rel='noopener'>{number}</a>", pyfmt::escape(&url))
    };
    let item = if title.is_empty() {
        number
    } else {
        format!("{number} {}", pyfmt::escape(&title))
    };
    let place = match (&b.worktree, b.in_checkout) {
        (Some(path), _) => format!("<code>{}</code>", pyfmt::escape(path)),
        (None, true) => esc_t(ctx, "In the checkout"),
        (None, false) => esc_t(ctx, "No worktree"),
    };
    let state = if b.dirty {
        format!("<span class='pill pill-red'>{}</span>", esc_t(ctx, "Uncommitted changes"))
    } else {
        format!("<span class='pill pill-grey'>{}</span>", esc_t(ctx, "Clean"))
    };
    let changes = if kind == BranchKind::Issue
        && loopx_core::checkpoints::count(Path::new(local_path), &b.iid) > 0
    {
        format!(
            "<a class='btn btn-neutral' href='{}'><svg class='icon' aria-hidden='true'><use href='#i-code'/></svg> {}</a>",
            pyfmt::escape(&changes_url(alias, &b.iid, None)),
            esc_t(ctx, "Changes")
        )
    } else {
        String::new()
    };
    let remove = if b.in_checkout {
        String::new()
    } else {
        let (confirm, action) = match kind {
            BranchKind::Issue => (
                ctx.tf(
                    "Remove {branch} and its worktree for {alias} #{iid}? Uncommitted changes in it are lost; a branch already pushed to GitLab is kept.",
                    &[("branch", &b.branch), ("alias", alias), ("iid", &b.iid)],
                ),
                format!("/gitlab/worktrees/{}/{}/remove", pyfmt::quote(alias, ""), b.iid),
            ),
            BranchKind::MergeRequest => (
                ctx.tf(
                    "Remove {branch} and its worktree for {alias} !{iid}? Uncommitted or unpushed changes in it are lost; the merge request and its branch on GitLab are kept.",
                    &[("branch", &b.branch), ("alias", alias), ("iid", &b.iid)],
                ),
                format!("/gitlab/worktrees/{}/mr/{}/remove", pyfmt::quote(alias, ""), b.iid),
            ),
        };
        format!(
            "<form method='post' action='{action}' class='daemon-action-form'>{}<button type='submit' class='btn btn-warning' data-confirm=\"{}\"><svg class='icon' aria-hidden='true'><use href='#i-delete'/></svg> {}</button></form>",
            ctx.csrf_input(),
            pyfmt::escape(&confirm),
            esc_t(ctx, "Remove")
        )
    };
    format!(
        "<tr><td>{item}</td><td>{}</td><td><code>{}</code></td><td>{place}</td><td>{state}</td><td>{}</td><td><div class='branch-actions'>{changes}{remove}</div></td></tr>",
        pyfmt::escape(alias),
        pyfmt::escape(&b.branch),
        pyfmt::escape(&relative_time(ctx.state.now(), &b.last_commit)),
    )
}

pub(super) fn changes_url(alias: &str, iid: &str, seq: Option<u32>) -> String {
    let seq = seq.map(|n| format!("&seq={n}")).unwrap_or_default();
    format!("{WORKTREES_URL}&alias={}&iid={iid}{seq}", pyfmt::quote(alias, ""))
}

/// What each agent iteration changed in one issue's worktree, from its checkpoints.
fn changes_body(ctx: &UiCtx) -> String {
    let q = ctx.query();
    let alias = q.first("alias").unwrap_or_default().to_string();
    let iid = q.first("iid").unwrap_or_default().to_string();
    let back = format!(
        "<a class='btn btn-neutral' href='{WORKTREES_URL}'><svg class='icon' aria-hidden='true'><use href='#i-arrow_back'/></svg> {}</a>",
        esc_t(ctx, "Worktrees")
    );
    let header = format!(
        "<div class='section-header'><h2>{}</h2><div class='branch-actions'>{back}</div></div><p class='section-subtitle'>{}</p>",
        pyfmt::escape(&ctx.tf("Changes for {alias} #{iid}", &[("alias", &alias), ("iid", &iid)])),
        esc_t(ctx, "A snapshot of the worktree after each agent iteration. Each one shows only what that iteration changed, including work it committed."),
    );
    let checkout = tracked_checkouts(ctx).into_iter().find(|(a, _)| *a == alias).map(|(_, p)| p);
    let listed = match &checkout {
        None => Err(ctx.tf("{name} is not a tracked project with a checkout", &[("name", &alias)])),
        Some(path) => loopx_core::checkpoints::list(Path::new(path), &iid),
    };
    let checkpoints = match listed {
        Ok(c) if !c.is_empty() => c,
        Ok(_) => {
            return format!(
                "<section class='card'>{header}<p style='color: var(--md-on-surface-variant);'>{}</p></section>",
                esc_t(ctx, "No snapshots yet. One is taken after each agent iteration that changes the worktree.")
            )
        }
        Err(e) => return format!("<section class='card'>{header}{}</section>", error_notice(ctx, &Some(e))),
    };
    let selected = q
        .first("seq")
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|n| checkpoints.iter().any(|c| c.seq == *n))
        .unwrap_or_else(|| checkpoints.last().map_or(1, |c| c.seq));
    let rows: Vec<String> = checkpoints
        .iter()
        .rev()
        .map(|c| {
            let label = ctx.tf("Iteration {n}", &[("n", &c.iteration.to_string())]);
            let link = if c.seq == selected {
                format!("<strong>{}</strong>", pyfmt::escape(&label))
            } else {
                format!("<a href='{}'>{}</a>", pyfmt::escape(&changes_url(&alias, &iid, Some(c.seq))), pyfmt::escape(&label))
            };
            format!(
                "<tr><td>{link}</td><td><code>{}</code></td><td>{}</td><td>{}</td><td><span class='diff-stat-add'>+{}</span> <span class='diff-stat-del'>&minus;{}</span></td></tr>",
                pyfmt::escape(&c.run_id),
                pyfmt::escape(&relative_time(ctx.state.now(), &c.created)),
                c.files,
                c.insertions,
                c.deletions,
            )
        })
        .collect();
    let headers = [
        esc_t(ctx, "Snapshot"),
        esc_t(ctx, "Run"),
        esc_t(ctx, "Taken"),
        esc_t(ctx, "Files"),
        esc_t(ctx, "Lines"),
    ];
    let diff = match loopx_core::checkpoints::diff(Path::new(checkout.as_deref().unwrap_or_default()), &iid, selected) {
        Ok(d) => {
            let note = if d.truncated {
                format!(
                    "<p class='section-subtitle'>{}</p>",
                    pyfmt::escape(&ctx.tf("Showing the first {n} lines.", &[("n", &loopx_core::checkpoints::DIFF_LINE_CAP.to_string())]))
                )
            } else {
                String::new()
            };
            format!("<pre class='term-code diff-view'>{}</pre>{note}", diff_lines(&d.text))
        }
        Err(e) => error_notice(ctx, &Some(e)),
    };
    format!("<section class='card'>{header}{}{diff}</section>", table(&headers, &rows))
}

fn diff_lines(text: &str) -> String {
    text.lines()
        .map(|line| {
            let class = if line.starts_with("+++") || line.starts_with("---") || line.starts_with("diff --git") {
                "diff-file"
            } else if line.starts_with("@@") {
                "diff-hunk"
            } else if line.starts_with('+') {
                "diff-add"
            } else if line.starts_with('-') {
                "diff-del"
            } else {
                ""
            };
            let line = pyfmt::escape(line);
            if class.is_empty() {
                format!("{line}\n")
            } else {
                format!("<span class='{class}'>{line}</span>\n")
            }
        })
        .collect()
}

/// Deletes one issue's local branch and worktree, refused while a run is going.
fn remove_worktree(ctx: &UiCtx) -> UiResponse {
    let alias = ctx.param("alias");
    let Some(iid) = py_int(ctx.param("iid")).filter(|n| *n > 0).map(|n| n.to_string()) else {
        return UiResponse::not_found(ctx.lang);
    };
    let (ok, message) = if status::read_status(&ctx.state.status_path())
        .get("state")
        .and_then(Value::as_str)
        == Some("running")
    {
        (false, ctx.t("The issue automation is running - wait for it to finish or stop it before removing a worktree"))
    } else if let Some((_, local_path)) = tracked_checkouts(ctx).into_iter().find(|(a, _)| a == alias) {
        match worktree::remove_issue_branch(&local_path, &iid) {
            Ok(branch) => (
                true,
                ctx.tf(
                    "Removed {branch} for {alias} #{iid}",
                    &[("branch", &branch), ("alias", alias), ("iid", &iid)],
                ),
            ),
            Err(e) => (false, e.message),
        }
    } else {
        (false, name_msg(ctx, "{name} is not a tracked project with a checkout", alias))
    };
    UiResponse::flash_redirect(ok, &message, WORKTREES_URL)
}

/// Deletes one merge request's `loop/mr-<iid>` branch and worktree, refused
/// while a Fix now run for that merge request is going.
fn remove_mr_worktree(ctx: &UiCtx) -> UiResponse {
    let alias = ctx.param("alias");
    let Some(iid) = py_int(ctx.param("iid")).filter(|n| *n > 0).map(|n| n.to_string()) else {
        return UiResponse::not_found(ctx.lang);
    };
    let jobs = loopx_core::mr_fix::jobs::list(&loopx_core::mr_fix::jobs::jobs_dir(&ctx.state.home_dir));
    let fixing = jobs.iter().any(|j| j.state == "running" && j.mr_ref.ends_with(&format!("!{iid}")));
    let (ok, message) = if fixing {
        (false, ctx.t("Fix now is running on this merge request - wait for it to finish or stop it before removing its worktree"))
    } else if let Some((_, local_path)) = tracked_checkouts(ctx).into_iter().find(|(a, _)| a == alias) {
        match worktree::remove_mr_branch(&local_path, &iid) {
            Ok(branch) => (
                true,
                ctx.tf(
                    "Removed {branch} for {alias} !{iid}",
                    &[("branch", &branch), ("alias", alias), ("iid", &iid)],
                ),
            ),
            Err(e) => (false, e.message),
        }
    } else {
        (false, name_msg(ctx, "{name} is not a tracked project with a checkout", alias))
    };
    UiResponse::flash_redirect(ok, &message, WORKTREES_URL)
}

// ---------------------------------------------------------------------------
// GET /gitlab/live

/// One project alias's `{issues, mrs, issues_error, mrs_error}`.
#[derive(Debug, Clone)]
pub struct AliasState {
    pub issues: Vec<Value>,
    pub mrs: Vec<Value>,
    pub issues_error: Option<String>,
    pub mrs_error: Option<String>,
}

/// `_describe_gitlab_api_error`: the first meaningful line of the failure.
fn describe_error(message: &str) -> String {
    for line in message.trim().lines() {
        let line = line.trim();
        if !line.is_empty() && !line.contains("Warning:") && !line.starts_with("warnings.warn(") {
            return line.to_string();
        }
    }
    message.to_string()
}

fn api_error_text(e: gitlab::GitlabError) -> String {
    match e {
        gitlab::GitlabError::Http { status, url, body } => {
            format!("HTTP Error: {status} for url: {url}\nResponse: {body}")
        }
        other => other.to_string(),
    }
}

/// `_merge_gitlab_items`: de-duplicated by `id`.
fn merge_items(lists: Vec<Vec<Value>>) -> Vec<Value> {
    let mut seen: Vec<Value> = Vec::new();
    let mut out = Vec::new();
    for item in lists.into_iter().flatten() {
        let id = item.get("id").cloned().unwrap_or(Value::Null);
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        out.push(item);
    }
    out
}

fn fetch_alias(config: &Option<Value>, alias: &str, username: &str) -> AliasState {
    let (project_id, instance, bundle) = gitlab::resolve_project_alias(config.as_ref(), alias, None);
    let client = gitlab::Client::from_config(config.as_ref(), instance.as_deref(), bundle.as_deref());
    let client = match client {
        Ok(c) => c,
        Err(e) => {
            let msg = describe_error(&api_error_text(e));
            return AliasState {
                issues: vec![],
                mrs: vec![],
                issues_error: Some(msg.clone()),
                mrs_error: Some(msg),
            };
        }
    };
    let mut state = AliasState {
        issues: vec![],
        mrs: vec![],
        issues_error: None,
        mrs_error: None,
    };
    let issues = (|| -> Result<Vec<Value>, gitlab::GitlabError> {
        let mut assigned = client.list_issues_filtered(&project_id, "opened", &[], Some(username), None)?;
        let mut authored = client.list_issues_filtered(&project_id, "opened", &[], None, Some(username))?;
        for item in &mut assigned {
            item["_assigned_to_me"] = Value::Bool(true);
        }
        for item in &mut authored {
            item["_assigned_to_me"] = Value::Bool(false);
        }
        Ok(merge_items(vec![assigned, authored]))
    })();
    match issues {
        Ok(items) => state.issues = items,
        Err(e) => state.issues_error = Some(describe_error(&api_error_text(e))),
    }
    let mrs = (|| -> Result<Vec<Value>, gitlab::GitlabError> {
        let assigned = client.list_merge_requests(&project_id, "opened", Some(username), None)?;
        let authored = client.list_merge_requests(&project_id, "opened", None, Some(username))?;
        Ok(merge_items(vec![assigned, authored]))
    })();
    match mrs {
        Ok(items) => state.mrs = items,
        Err(e) => state.mrs_error = Some(describe_error(&api_error_text(e))),
    }
    state
}

/// The dashboard's connector accounts (sandbox-aware paths and Keychain).
fn hosted_source(ctx: &UiCtx) -> Option<loopx_core::connectors_config::ConfigConnectors> {
    use super::connectors as conn;
    let store = conn::store(ctx.state).ok()?;
    Some(
        loopx_core::connectors_config::ConfigConnectors::real()
            .with_paths(conn::paths(ctx.state))
            .with_store(store)
            .with_http(conn::http(ctx.state)),
    )
}

/// A `code_host` project's issues and change requests (see
/// `loopx_core::hosted::dashboard_lists`).
fn fetch_hosted(source: Option<&loopx_core::connectors_config::ConfigConnectors>, project: &Value) -> AliasState {
    let failed = |message: String| AliasState {
        issues: vec![],
        mrs: vec![],
        issues_error: Some(message.clone()),
        mrs_error: Some(message),
    };
    let Some(source) = source else {
        return failed("the Keychain could not be opened".into());
    };
    match loopx_core::hosted::resolve_project(source, project) {
        Err(e) => failed(e.to_string()),
        Ok(r) => {
            let (issues, mrs) = loopx_core::hosted::dashboard_lists(&r, project);
            AliasState {
                issues_error: issues.as_ref().err().cloned(),
                mrs_error: mrs.as_ref().err().cloned(),
                issues: issues.unwrap_or_default(),
                mrs: mrs.unwrap_or_default(),
            }
        }
    }
}

/// `get_live_gitlab_state`: `[(alias, state)]` for every tracked project, each
/// fetched on its own thread.
pub fn live_state(ctx: &UiCtx) -> Vec<(String, AliasState)> {
    let Ok(cfg) = loopx_core::config::Config::load(&projects_path(ctx)) else {
        return Vec::new();
    };
    let (Ok(username), Ok(aliases)) = (cfg.assignee_username(), cfg.aliases()) else {
        return Vec::new();
    };
    if aliases.is_empty() {
        return Vec::new();
    }
    let gitlab_config: Option<Value> = std::fs::read_to_string(gitlab_config_path(ctx))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    // `code_host` projects (GitHub, ...) go through the connector accounts.
    let hosted: Vec<Option<Value>> = aliases
        .iter()
        .map(|a| cfg.project(a).ok().filter(loopx_core::hosted::is_hosted))
        .collect();
    let source = hosted.iter().any(Option::is_some).then(|| hosted_source(ctx)).flatten();
    std::thread::scope(|scope| {
        let handles: Vec<_> = aliases
            .iter()
            .zip(&hosted)
            .map(|(alias, project)| {
                let (config, username, source) = (&gitlab_config, &username, &source);
                let handle = scope.spawn(move || match project {
                    Some(p) => fetch_hosted(source.as_ref(), p),
                    None => fetch_alias(config, alias, username),
                });
                (alias.clone(), handle)
            })
            .collect();
        handles
            .into_iter()
            .map(|(alias, h)| {
                let state = h.join().unwrap_or(AliasState {
                    issues: vec![],
                    mrs: vec![],
                    issues_error: Some("fetch failed".into()),
                    mrs_error: Some("fetch failed".into()),
                });
                (alias, state)
            })
            .collect()
    })
}

fn tracking_toggle_html(ctx: &UiCtx, alias: &str, issue_iid: &Value) -> String {
    let safe_alias = pyfmt::quote(alias, "");
    let iid = pydumps::py_str(issue_iid);
    let path = ctx.state.home_dir.join("issue_tracking.json");
    let enabled = issue_tracking_config::is_issue_enabled(alias, &iid, &path).unwrap_or(true);
    let (action, class, checked, label) = if enabled {
        ("disable", "is-on", "true", ctx.tf("Stop tracking #{iid}", &[("iid", &iid)]))
    } else {
        ("enable", "is-off", "false", ctx.tf("Track #{iid} again", &[("iid", &iid)]))
    };
    let safe_label = pyfmt::escape(&label);
    let on_msg = pyfmt::escape(&ctx.tf("Tracking #{iid} again", &[("iid", &iid)]));
    let off_msg = pyfmt::escape(&ctx.tf("Stopped tracking #{iid}", &[("iid", &iid)]));
    let fail_msg = pyfmt::escape(&ctx.t("Something went wrong - try again."));
    format!(
        "<form method='post' action='/gitlab/issues/{safe_alias}/{iid}/{action}' data-issue-iid='{iid}' data-toast-on='{on_msg}' data-toast-off='{off_msg}' data-toast-fail='{fail_msg}' class='daemon-action-form issue-tracking-toggle'>{}<button type='submit' class='switch {class}' role='switch' aria-checked='{checked}' aria-label='{safe_label}' title='{safe_label}'><span class='switch-thumb'></span></button></form>",
        ctx.csrf_input()
    )
}

/// The switch at the top of the Tasks list: one click enables or disables tracking
/// for every issue in My Queue (the ones that carry a per-issue switch). It is on
/// only while all of them are tracked; the form lists the issues it applies to.
fn tracking_all_html(ctx: &UiCtx, groups: &[(String, Vec<&Value>)]) -> String {
    let path = ctx.state.home_dir.join("issue_tracking.json");
    let mut refs = String::new();
    let mut all_on = true;
    let mut count = 0;
    for (alias, items) in groups {
        for item in items {
            let Some(iid) = item.get("iid").filter(|v| !v.is_null()) else { continue };
            let iid = pydumps::py_str(iid);
            count += 1;
            all_on &= issue_tracking_config::is_issue_enabled(alias, &iid, &path).unwrap_or(true);
            refs.push_str(&format!(
                "<input type='hidden' name='issue' value='{}'>",
                pyfmt::escape(&format!("{alias}#{iid}"))
            ));
        }
    }
    if count == 0 {
        return String::new();
    }
    let (action, class, checked, label) = if all_on {
        ("disable", "is-on", "true", ctx.t("Stop tracking all issues"))
    } else {
        ("enable", "is-off", "false", ctx.t("Track all issues"))
    };
    let safe_label = pyfmt::escape(&label);
    let on_msg = pyfmt::escape(&ctx.t("Tracking all issues"));
    let off_msg = pyfmt::escape(&ctx.t("Stopped tracking all issues"));
    let fail_msg = pyfmt::escape(&ctx.t("Something went wrong - try again."));
    format!(
        "<div class='tracking-all'><span class='tracking-all-label'>{}</span><form method='post' action='/gitlab/issues/bulk/{action}' data-toast-on='{on_msg}' data-toast-off='{off_msg}' data-toast-fail='{fail_msg}' data-label-on='{}' data-label-off='{}' class='daemon-action-form issue-tracking-all'>{}{refs}<button type='submit' class='switch {class}' role='switch' aria-checked='{checked}' aria-label='{safe_label}' title='{safe_label}'><span class='switch-thumb'></span></button></form></div>",
        esc_t(ctx, "Track all issues"),
        pyfmt::escape(&ctx.t("Stop tracking all issues")),
        pyfmt::escape(&ctx.t("Track all issues")),
        ctx.csrf_input()
    )
}

/// "Run now" for one tracked issue: starts the loop on just this issue. Hidden by
/// CSS while the row's tracking switch is off (the route refuses it then too).
fn issue_run_html(ctx: &UiCtx, alias: &str, issue_iid: &Value) -> String {
    let safe_alias = pyfmt::quote(alias, "");
    let iid = pydumps::py_str(issue_iid);
    let label = pyfmt::escape(&ctx.tf("Run the issue automation on #{iid} now", &[("iid", &iid)]));
    format!(
        "<form method='post' action='/gitlab/issues/{safe_alias}/{iid}/run' class='daemon-action-form issue-run-now'>{}<button type='submit' class='btn btn-tonal' aria-label='{label}' title='{label}'><svg class='icon' aria-hidden='true'><use href='#i-bolt'/></svg> {}</button></form>",
        ctx.csrf_input(),
        esc_t(ctx, "Run now")
    )
}

fn item_str(item: &Value, key: &str, default: &str) -> String {
    match item.get(key) {
        Some(Value::Null) | None => default.to_string(),
        Some(v) => pydumps::py_str(v),
    }
}

fn gitlab_item(ctx: &UiCtx, item: &Value, prefix: &str, alias: Option<&str>, compact: bool) -> String {
    let updated = relative_time(ctx.state.now(), &item_str(item, "updated_at", ""));
    let labels = item.get("labels").and_then(Value::as_array).cloned().unwrap_or_default();
    let pills: String = labels
        .iter()
        .map(|l| format!("<span class='pill pill-grey'>{}</span>", pyfmt::escape(&pydumps::py_str(l))))
        .collect();
    let label_row = if pills.is_empty() {
        String::new()
    } else {
        format!("<div class='pill-row'>{pills}</div>")
    };
    let iid = item.get("iid").filter(|v| !v.is_null());
    let toggle = match (alias, iid) {
        (Some(a), Some(i)) => format!("{}{}", issue_run_html(ctx, a, i), tracking_toggle_html(ctx, a, i)),
        _ => String::new(),
    };
    let link = format!(
        "<a class='gitlab-item-title' href='{}' target='_blank' rel='noopener'>{prefix}{} {}</a>",
        pyfmt::escape(&item_str(item, "web_url", "#")),
        pyfmt::escape(&item_str(item, "iid", "?")),
        pyfmt::escape(&item_str(item, "title", ""))
    );
    if compact {
        return format!(
            "<li class='gitlab-item'><div class='gitlab-item-row'>{link}<span class='gitlab-item-meta'>{}</span>{toggle}</div>{label_row}</li>",
            pyfmt::escape(&updated)
        );
    }
    let assignees = item.get("assignees").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut names: Vec<String> = Vec::new();
    for a in &assignees {
        let n = a.get("name").filter(|v| py_truthy(v));
        names.push(match n {
            Some(n) => pydumps::py_str(n),
            None => item_str(a, "username", ""),
        });
    }
    let assignee_names = if names.is_empty() {
        ctx.t("Unassigned")
    } else {
        names.join(", ")
    };
    let alias_pill = match alias {
        Some(a) => format!("<span class='pill pill-blue'>{}</span> ", pyfmt::escape(a)),
        None => String::new(),
    };
    format!(
        "<li class='gitlab-item'><div class='gitlab-item-row'>{link}<span class='gitlab-item-meta'>{alias_pill}{} &middot; {}</span>{toggle}</div>{label_row}</li>",
        pyfmt::escape(&assignee_names),
        pyfmt::escape(&updated)
    )
}

fn error_notice(ctx: &UiCtx, message: &Option<String>) -> String {
    match message {
        Some(m) if !m.is_empty() => format!(
            "<p class='inline-error'><svg class='icon' aria-hidden='true'><use href='#i-error'/></svg> {}</p>",
            ctx.tf("Couldn't check: {message}", &[("message", &pyfmt::escape(m))])
        ),
        _ => String::new(),
    }
}

fn is_mine(item: &Value) -> bool {
    item.get("_assigned_to_me").is_some_and(py_truthy)
}

fn live_fragment(ctx: &UiCtx) -> UiResponse {
    let live = live_state(ctx);
    let previous = crate::ui::live_cache::read(ctx.state, TASKS_CACHE)
        .and_then(|(d, _)| tasks_cache_from(&d))
        .unwrap_or_default();
    crate::ui::live_cache::write(
        ctx.state,
        TASKS_CACHE,
        tasks_cache_json(&merge_tasks_cache(&previous, live.clone())),
    );
    UiResponse::html(live_fragment_html(ctx, &live))
}

fn tasks_cache_json(live: &[(String, AliasState)]) -> Value {
    Value::Array(
        live.iter()
            .map(|(alias, s)| {
                json!({"alias": alias, "issues": s.issues, "mrs": s.mrs,
                       "issues_error": s.issues_error, "mrs_error": s.mrs_error})
            })
            .collect(),
    )
}

fn tasks_cache_from(data: &Value) -> Option<Vec<(String, AliasState)>> {
    let list = |v: &Value, k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    data.as_array()?
        .iter()
        .map(|v| {
            Some((
                text(v, "alias")?,
                AliasState {
                    issues: list(v, "issues"),
                    mrs: list(v, "mrs"),
                    issues_error: text(v, "issues_error"),
                    mrs_error: text(v, "mrs_error"),
                },
            ))
        })
        .collect()
}

/// What to cache after a fetch: the fresh data, except that a failed half
/// (issues or MRs) of a project keeps its last good rows (the page itself
/// still shows the error).
fn merge_tasks_cache(previous: &[(String, AliasState)], fresh: Vec<(String, AliasState)>) -> Vec<(String, AliasState)> {
    fresh
        .into_iter()
        .map(|(alias, mut s)| {
            if let Some((_, old)) = previous.iter().find(|(a, _)| *a == alias) {
                if s.issues_error.is_some() && old.issues_error.is_none() {
                    s.issues = old.issues.clone();
                    s.issues_error = None;
                }
                if s.mrs_error.is_some() && old.mrs_error.is_none() {
                    s.mrs = old.mrs.clone();
                    s.mrs_error = None;
                }
            }
            (alias, s)
        })
        .collect()
}

pub fn live_fragment_html(ctx: &UiCtx, live: &[(String, AliasState)]) -> String {
    if live.is_empty() {
        return empty_state_html(
            &pyfmt::escape_text(&ctx.t("No projects configured yet, so there's nothing to check for issues or MRs.")),
            PROJECTS_URL,
            &esc_t(ctx, "Set up a project"),
        );
    }
    let mut groups: Vec<(String, Vec<&Value>)> = Vec::new();
    for (alias, entry) in live {
        let mut assigned: Vec<&Value> = entry.issues.iter().filter(|i| is_mine(i)).collect();
        if !assigned.is_empty() {
            assigned.sort_by_key(|b| std::cmp::Reverse(item_str(b, "updated_at", "")));
            groups.push((alias.clone(), assigned));
        }
    }
    let total: usize = groups.iter().map(|(_, items)| items.len()).sum();
    let mut ordered: Vec<usize> = (0..groups.len()).collect();
    ordered.sort_by(|&a, &b| {
        item_str(groups[b].1[0], "updated_at", "").cmp(&item_str(groups[a].1[0], "updated_at", ""))
    });
    let (priority_body, priority_subtitle);
    if groups.is_empty() {
        priority_body = format!(
            "<p style='color: var(--md-on-surface-variant);'>{}</p>",
            esc_t(ctx, "Nothing assigned to you right now.")
        );
        priority_subtitle = String::new();
    } else if groups.len() == 1 {
        let (alias, items) = &groups[ordered[0]];
        let rows: String = items
            .iter()
            .map(|i| gitlab_item(ctx, i, "#", Some(alias), true))
            .collect();
        priority_body = format!("<ul class='plain gitlab-list'>{rows}</ul>");
        let n = total.to_string();
        priority_subtitle = format!(
            "<p>{}</p>",
            pyfmt::escape(&if total == 1 {
                ctx.tf("{count} issue", &[("count", &n)])
            } else {
                ctx.tf("{count} issues", &[("count", &n)])
            })
        );
    } else {
        let mut blocks = String::new();
        for &i in &ordered {
            let (alias, items) = &groups[i];
            let rows: String = items
                .iter()
                .map(|it| gitlab_item(ctx, it, "#", Some(alias), true))
                .collect();
            blocks.push_str(&format!(
                "<div class='attn-group'><h4 class='attn-group-title'>{} <span class='badge-count'>{}</span></h4><ul class='plain gitlab-list'>{rows}</ul></div>",
                pyfmt::escape(alias),
                items.len()
            ));
        }
        priority_body = blocks;
        priority_subtitle = format!(
            "<p>{}</p>",
            pyfmt::escape(&ctx.tf(
                "{count} issues across {projects} projects",
                &[("count", &total.to_string()), ("projects", &groups.len().to_string())]
            ))
        );
    }
    let mut out = tracking_all_html(ctx, &groups);
    out.push_str(&format!(
        "<div class='project-block'><h3>{}</h3>{priority_subtitle}{priority_body}</div>",
        esc_t(ctx, "My Queue")
    ));
    for (alias, entry) in live {
        // A project with no issues, no MRs and nothing to report has nothing to show.
        if entry.issues.is_empty() && entry.mrs.is_empty() && entry.issues_error.is_none() && entry.mrs_error.is_none() {
            continue;
        }
        let backlog: Vec<&Value> = entry.issues.iter().filter(|i| !is_mine(i)).collect();
        let none_item = format!("<li>{}</li>", esc_t(ctx, "(none)"));
        let issue_items: String = backlog
            .iter()
            .map(|i| gitlab_item(ctx, i, "#", None, false))
            .collect();
        let mr_items: String = entry
            .mrs
            .iter()
            .map(|m| gitlab_item(ctx, m, mr_prefix(m), None, false))
            .collect();
        let heading = match provider_label(entry) {
            Some(p) => format!("{} <span class='pill pill-grey'>{p}</span>", pyfmt::escape(alias)),
            None => pyfmt::escape(alias),
        };
        out.push_str(&format!(
            "<div class='project-block'><h3>{}</h3><div class='gitlab-subsection'><p class='gitlab-subhead'>{} <span class='badge-count'>{}</span></p>{}<ul class='plain gitlab-list'>{}</ul></div><div class='gitlab-subsection'><p class='gitlab-subhead'>MRs <span class='badge-count'>{}</span></p>{}<ul class='plain gitlab-list'>{}</ul></div></div>",
            heading,
            esc_t(ctx, "Backlog"),
            backlog.len(),
            error_notice(ctx, &entry.issues_error),
            if issue_items.is_empty() { &none_item } else { &issue_items },
            entry.mrs.len(),
            error_notice(ctx, &entry.mrs_error),
            if mr_items.is_empty() { &none_item } else { &mr_items },
        ));
    }
    out
}

// ---------------------------------------------------------------------------
// POST /gitlab/issues/<alias>/<iid>/enable|disable|run

fn issue_tracking_toggle(ctx: &UiCtx) -> UiResponse {
    let rest = ctx.param("rest").to_string();
    if let Some(middle) = rest.strip_suffix("/run") {
        return issue_run(ctx, middle);
    }
    let (enabled, middle) = if let Some(m) = rest.strip_suffix("/enable") {
        (true, m)
    } else if let Some(m) = rest.strip_suffix("/disable") {
        (false, m)
    } else {
        return UiResponse::not_found(ctx.lang);
    };
    if middle == "bulk" {
        let issues: Vec<(String, String)> = ctx
            .form()
            .all("issue")
            .iter()
            .filter_map(|v| v.rsplit_once('#'))
            .filter(|(a, i)| !a.is_empty() && py_int(i).is_some())
            .map(|(a, i)| (a.to_string(), i.to_string()))
            .collect();
        let path = ctx.state.home_dir.join("issue_tracking.json");
        let (ok, message) = match issue_tracking_config::set_issues_enabled(&issues, enabled, &path) {
            Ok(()) => (true, format!("{} tracking for {} issues", if enabled { "Enabled" } else { "Disabled" }, issues.len())),
            Err(e) => (false, e),
        };
        return UiResponse::json(200, &json!({"ok": ok, "enabled": enabled, "message": message}));
    }
    let (alias, iid_part) = middle.rsplit_once('/').unwrap_or(("", middle));
    let Some(iid) = py_int(iid_part) else {
        return UiResponse::not_found(ctx.lang);
    };
    let path = ctx.state.home_dir.join("issue_tracking.json");
    let (ok, message) = match issue_tracking_config::set_issue_enabled(alias, iid, enabled, &path) {
        Ok(m) => (true, m),
        Err(e) => (false, e),
    };
    UiResponse::json(200, &json!({"ok": ok, "enabled": enabled, "message": message}))
}

/// Starts the GitLab loop on one tracked issue, then shows the Live view.
fn issue_run(ctx: &UiCtx, middle: &str) -> UiResponse {
    let (alias, iid_part) = middle.rsplit_once('/').unwrap_or(("", middle));
    let Some(iid) = py_int(iid_part) else {
        return UiResponse::not_found(ctx.lang);
    };
    let back = "/loops/issue-loop?view=live";
    let path = ctx.state.home_dir.join("issue_tracking.json");
    if !issue_tracking_config::is_issue_enabled(alias, iid, &path).unwrap_or(true) {
        let message = ctx.tf("#{iid} is not tracked - turn its switch on first", &[("iid", &iid.to_string())]);
        return UiResponse::flash_redirect(false, &message, back);
    }
    let fallback = ctx.state.repo_root.join("run-loop-now.sh");
    let launcher = Launcher {
        cmd: &ctx.state.run_cmd,
        cwd: &ctx.state.repo_root,
        fallback_path: &fallback,
        queue: None,
    };
    let (ok, message) = match run_control::trigger_issue_run(&ctx.state.status_path(), alias, iid, &launcher) {
        TriggerOutcome::AlreadyRunning => (false, ctx.t("A run is already in progress")),
        TriggerOutcome::LauncherMissing(p) => (false, ctx.tf("run-loop-now.sh not found at {path}", &[("path", &p)])),
        TriggerOutcome::Started | TriggerOutcome::Queued(_) => (
            true,
            ctx.tf("Started work on {alias} #{iid}", &[("alias", alias), ("iid", &iid.to_string())]),
        ),
    };
    UiResponse::flash_redirect(ok, &message, back)
}

/// Python's `int(text)`: optional sign and underscores between digits, surrounding spaces.
fn py_int(s: &str) -> Option<i64> {
    let t = s.trim();
    let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
        || !digits.chars().all(|c| c.is_ascii_digit() || c == '_')
    {
        return None;
    }
    t.replace('_', "").parse().ok()
}

// ---------------------------------------------------------------------------
// the GitLab configuration forms (GET /settings/fragment)

fn settings_fragment(ctx: &UiCtx) -> UiResponse {
    UiResponse::html(settings_fragment_html(ctx))
}

fn input_text(name: &str, value: &str, placeholder: &str, extra: &str) -> String {
    format!(
        "<input type='text' name='{name}' value='{}' placeholder='{placeholder}'{extra}>",
        pyfmt::escape(value)
    )
}

fn delete_form(ctx: &UiCtx, action: &str, confirm: &str, csrf: &str) -> String {
    format!(
        "<form method='post' action='{action}' class='daemon-action-form'>{csrf}<button type='submit' class='btn btn-warning' data-confirm=\"{}\"><svg class='icon' aria-hidden='true'><use href='#i-delete'/></svg> {}</button></form>",
        pyfmt::escape(confirm),
        esc_t(ctx, "Delete")
    )
}

fn table(headers: &[String], rows: &[String]) -> String {
    let heads: String = headers.iter().map(|h| format!("<th>{h}</th>")).collect();
    format!(
        "<div class='table-wrap'><table class='daemons'><thead><tr>{heads}</tr></thead><tbody>{}</tbody></table></div>",
        rows.concat()
    )
}

/// The per-project custom instructions the agent follows for that project only.
fn instructions_form(ctx: &UiCtx, alias: &str, project: &Value, csrf: &str) -> String {
    format!(
        "<form method='post' action='/settings/loop-projects/{}/instructions' class='project-instructions' data-ajax-card>{csrf}<textarea name='custom_instructions' aria-label=\"{}\" rows='5' maxlength='{}' placeholder='{}'>{}</textarea><div class='project-instructions-foot'><span class='loop-meta-item'>{}</span><button type='submit' class='btn btn-neutral'>{}</button></div></form>",
        pyfmt::quote(alias, ""),
        esc_t(ctx, "Custom instructions"),
        loopx_core::prompt::MAX_PROJECT_INSTRUCTIONS,
        esc_t(ctx, "Conventions, style, areas to avoid or extra checks for this project"),
        pyfmt::escape(&text(project, "custom_instructions")),
        esc_t(ctx, "Guidance only: they never override the automation's safety rules."),
        esc_t(ctx, "Save instructions"),
    )
}

/// One labelled field of a settings form, `span` of the six columns wide.
fn proj_field(ctx: &UiCtx, label: &str, span: u8, input: String) -> String {
    format!(
        "<div class='proj-field span-{span}'><span class='proj-field-label'>{}</span>{input}</div>",
        esc_t(ctx, label)
    )
}

/// The checkout input with its Browse button (opens the folder picker, which fills the
/// checkout, the repository and the branch of the folder you pick).
fn checkout_input(ctx: &UiCtx, value: &str) -> String {
    format!(
        "<div class='proj-input-row'>{}<button type='button' class='btn btn-neutral proj-browse' data-pick-folder>{} {}</button></div>",
        input_text("local_path", value, "/abs/path/to/checkout", ""),
        icon("folder"),
        esc_t(ctx, "Browse")
    )
}

/// A GitLab project's one settings form: where it lives (repository, instance, access
/// bundle) and where the loop works on it (checkout, target branch), on as few lines as fit.
/// Whether it uses a worktree is the switch on the card, not a field here.
fn project_settings_form(
    ctx: &UiCtx,
    alias: &str,
    project: &Value,
    tracked: Option<&Value>,
    instances: &[String],
    bundles: &[String],
    csrf: &str,
) -> String {
    let none = ctx.t("(use instance default)");
    let entry = tracked.unwrap_or(&Value::Null);
    let setup = format!(
        "{}<span class='proj-field-hint'>{}</span>",
        input_text("setup_cmd", &text(entry, "setup_cmd"), "pnpm install --frozen-lockfile", ""),
        esc_t(ctx, "Runs once in each new worktree. List gitignored files to copy in .worktreeinclude.")
    );
    let fields = format!(
        "{}{}{}{}{}{}",
        proj_field(ctx, "Repository", 3, input_text("project_id", &text(project, "project_id"), "namespace/project", "")),
        proj_field(ctx, "Local checkout", 3, checkout_input(ctx, &text(entry, "local_path"))),
        proj_field(ctx, "Instance", 2, custom_select_plain("instance", instances, Some(&text(project, "instance")), None)),
        proj_field(ctx, "Bundle", 2, custom_select_plain("bundle", bundles, Some(&text(project, "bundle")), Some(&none))),
        proj_field(
            ctx,
            "Target branch",
            2,
            input_text("target_branch", &text(entry, "target_branch"), &esc_t(ctx, "target branch"), "")
        ),
        proj_field(ctx, "Worktree setup command", 6, setup),
    );
    format!(
        "<form method='post' action='/settings/loop-projects/{}/settings' class='proj-form' data-ajax-card>{csrf}<div class='proj-fields'>{fields}</div><div class='proj-form-foot'><button type='submit' class='btn btn-neutral'>{}</button></div></form>",
        pyfmt::quote(alias, ""),
        esc_t(ctx, "Save")
    )
}

/// The same settings form for a project tracked through a connector account (GitHub...):
/// repository, account, login, checkout and target branch. It posts to the add handler,
/// which updates an existing alias.
fn connected_settings_form(
    ctx: &UiCtx,
    alias: &str,
    project: &Value,
    provider: Provider,
    accounts: &[(String, String)],
    csrf: &str,
) -> String {
    let host = &project["code_host"];
    let fields = format!(
        "{}{}{}{}{}",
        proj_field(ctx, "Repository", 2, input_text("repo", &text(host, "repo"), repo_placeholder(provider), "")),
        proj_field(ctx, "Account", 2, super::loops_common::custom_select("account", accounts, Some(&text(host, "account")), None)),
        proj_field(
            ctx,
            "Login",
            2,
            input_text("assignee_username", &text(project, "assignee_username"), &esc_t(ctx, "Login there (optional)"), "")
        ),
        proj_field(ctx, "Local checkout", 4, checkout_input(ctx, &text(project, "local_path"))),
        proj_field(
            ctx,
            "Target branch",
            2,
            input_text("target_branch", &text(project, "target_branch"), &esc_t(ctx, "target branch"), "")
        ),
    );
    // The worktree choice has its own switch on the card; the form keeps whatever it is.
    let keep_worktree = if use_worktree(project) { "<input type='hidden' name='use_worktree' value='1'>" } else { "" };
    format!(
        "<form method='post' action='/settings/loop-projects/connected' class='proj-form' data-ajax-card>{csrf}<input type='hidden' name='alias' value=\"{}\">{keep_worktree}<div class='proj-fields'>{fields}</div><div class='proj-form-foot'><button type='submit' class='btn btn-neutral'>{}</button></div></form>",
        pyfmt::escape(alias),
        esc_t(ctx, "Save")
    )
}

/// Save a GitLab project's settings form: the alias (repository, instance, bundle) and its
/// checkout and target branch (both empty means issues only for a tracked project). An
/// untracked project stays untracked unless a checkout is given, which starts tracking it.
/// The per-project settings form, which always carries the setup command (a
/// blank one is left out of the body, so a missing value clears it).
fn save_project_settings(ctx: &UiCtx, alias: &str, f: &Form) -> (bool, String) {
    save_project(ctx, alias, f, Some(f.first("setup_cmd").unwrap_or("").trim()))
}

/// Saves the alias and its checkout; `setup` is `None` for a form without the
/// setup command field.
fn save_project(ctx: &UiCtx, alias: &str, f: &Form, setup: Option<&str>) -> (bool, String) {
    let first = |k: &str| f.first(k).unwrap_or("");
    if let Some(Err(why)) = setup.filter(|c| !c.is_empty()).map(loopx_core::verify_commands::check_setup_command) {
        return (false, ctx.tf("Setup command not saved: {reason}", &[("reason", &why)]));
    }
    let (ok, message) = upsert_project(ctx, alias, first("project_id"), first("instance"), first("bundle"));
    if !ok {
        return (ok, message);
    }
    let (ok, message) = track_from_settings(ctx, alias, f, message);
    if let (true, Some(setup)) = (ok, setup) {
        if let Err(e) = save_setup_cmd(ctx, alias, setup) {
            return (false, e);
        }
    }
    (ok, message)
}

/// Stores (or, when empty, removes) a tracked project's `setup_cmd`.
fn save_setup_cmd(ctx: &UiCtx, alias: &str, setup: &str) -> Result<(), String> {
    let path = projects_path(ctx);
    let mut config = read_json_or_empty(&path);
    let Some(entry) = config.get_mut("projects").and_then(|p| p.get_mut(alias)).and_then(Value::as_object_mut) else {
        return Ok(());
    };
    if setup.is_empty() {
        entry.remove("setup_cmd");
    } else {
        entry.insert("setup_cmd".into(), json!(setup));
    }
    write_json_atomic(&config, &path)
}

/// Starts or updates tracking from the settings form; `saved` is the message
/// for an alias saved without a checkout.
fn track_from_settings(ctx: &UiCtx, alias: &str, f: &Form, saved: String) -> (bool, String) {
    let first = |k: &str| f.first(k).unwrap_or("");
    let config = read_json_or_empty(&projects_path(ctx));
    let (local_path, branch) = (first("local_path").trim(), first("target_branch").trim());
    if !has_key(&config, "projects", alias) {
        if local_path.is_empty() && branch.is_empty() {
            return (true, saved);
        }
        return track_project(ctx, alias, local_path, branch, true);
    }
    let worktree = use_worktree(&config["projects"][alias]);
    track_project(ctx, alias, local_path, branch, worktree)
}

/// An on switch that stops tracking `alias` (removes its projects.json entry).
fn untrack_switch(ctx: &UiCtx, alias: &str, csrf: &str) -> String {
    let label = pyfmt::escape(&ctx.tf("Stop tracking {alias}", &[("alias", alias)]));
    let confirm = pyfmt::escape(&ctx.tf("Stop tracking project {alias}?", &[("alias", alias)]));
    format!(
        "<form method='post' action='/settings/loop-projects/{}/delete' class='daemon-action-form'>{csrf}<button type='submit' class='switch is-on' role='switch' aria-checked='true' aria-label='{label}' title='{label}' data-confirm=\"{confirm}\"><span class='switch-thumb'></span></button></form>",
        pyfmt::quote(alias, "")
    )
}

/// The Add project panel under a source's cards: it starts with the checkout and Browse
/// (the folder you pick fills in the alias, repository and branch), then the rest.
fn add_project_panel(ctx: &UiCtx, csrf: &str, action: &str, fields: String) -> String {
    format!(
        "<form method='post' action='{action}' class='proj-form proj-add'>{csrf}<div class='proj-add-head'><h3>{}</h3><p>{}</p></div><div class='proj-fields'>{fields}</div><div class='proj-form-foot'><button type='submit' class='btn btn-neutral'>{} {}</button></div></form>",
        esc_t(ctx, "Add project"),
        esc_t(ctx, "Start with Browse: the folder you pick fills in the alias, repository and branch."),
        icon("add"),
        esc_t(ctx, "Add project")
    )
}

/// What one project card shows. `tracked` is the project's projects.json entry when the
/// loop tracks it; `settings` is the collapsed Project settings body (may be empty).
struct ProjectCard<'a> {
    alias: &'a str,
    /// HTML under the alias: the repository, its account or instance.
    subtitle: String,
    tracked: Option<&'a Value>,
    settings: String,
    /// The Delete button shown beside the Tracked switch (empty when the switch is the
    /// only way to remove the project).
    delete: String,
}

/// The worktree on/off switch of a tracked project that has a checkout.
fn worktree_switch(ctx: &UiCtx, alias: &str, project: &Value, csrf: &str) -> String {
    let on = use_worktree(project);
    let (state, class, checked) = if on { ("off", "is-on", "true") } else { ("on", "is-off", "false") };
    let label = esc_t(ctx, "Use worktree");
    format!(
        "<div class='loop-toggle'><form method='post' action='/settings/loop-projects/{}/worktree/{state}' class='daemon-action-form'>{csrf}<button type='submit' class='switch {class}' role='switch' aria-checked='{checked}' aria-label='{label}' title='{label}'><span class='switch-thumb'></span></button></form><span class='loop-toggle-text'>{label}</span></div>",
        pyfmt::quote(alias, "")
    )
}

/// The Custom instructions section: always visible as a one-line preview, it opens to the
/// editor.
fn instructions_section(ctx: &UiCtx, alias: &str, project: &Value, csrf: &str, group: &str) -> String {
    let current = text(project, "custom_instructions");
    let flat: String = current.split_whitespace().collect::<Vec<_>>().join(" ");
    let preview = if flat.is_empty() {
        format!("<span class='proj-preview is-empty'>{}</span>", esc_t(ctx, "None set"))
    } else {
        let short: String = flat.chars().take(160).collect();
        let more = if flat.chars().count() > 160 { "\u{2026}" } else { "" };
        format!("<span class='proj-preview'>{}{more}</span>", pyfmt::escape(&short))
    };
    format!(
        "<details class='proj-section' name=\"{group}\"><summary><span class='proj-section-title'>{}</span>{preview}<span class='proj-chevron' aria-hidden='true'></span></summary><div class='proj-section-body'>{}</div></details>",
        esc_t(ctx, "Custom instructions"),
        instructions_form(ctx, alias, project, csrf)
    )
}

/// One project as a card: who it is and whether it is tracked, where it works, its
/// settings and its custom instructions (one section open at a time).
fn project_card(ctx: &UiCtx, c: &ProjectCard<'_>, csrf: &str) -> String {
    let group = format!("proj-{}", pyfmt::escape(c.alias));
    let section = |title: &str, preview: &str, body: &str| {
        format!(
            "<details class='proj-section' name=\"{group}\"><summary><span class='proj-section-title'>{title}</span>{preview}<span class='proj-chevron' aria-hidden='true'></span></summary><div class='proj-section-body'>{body}</div></details>"
        )
    };
    let settings = if c.settings.is_empty() {
        String::new()
    } else {
        section(&esc_t(ctx, "Project settings"), "", &c.settings)
    };
    let (state, meta, instructions) = match c.tracked {
        Some(project) => {
            let works = if is_issues_only(project) {
                format!("<span class='pill'>{}</span>", esc_t(ctx, "Issues only"))
            } else {
                format!(
                    "<span class='proj-where'><code>{}</code><span class='proj-arrow' aria-hidden='true'>&rarr;</span><code>{}</code></span>{}",
                    pyfmt::escape(&text(project, "local_path")),
                    pyfmt::escape(&text(project, "target_branch")),
                    worktree_switch(ctx, c.alias, project, csrf)
                )
            };
            (
                format!(
                    "<div class='loop-toggle'>{}<span class='loop-toggle-text'>{}</span></div>",
                    untrack_switch(ctx, c.alias, csrf),
                    esc_t(ctx, "Tracked")
                ),
                format!("<div class='proj-meta'>{works}</div>"),
                instructions_section(ctx, c.alias, project, csrf, &group),
            )
        }
        None => (
            // Tracking from here starts issues-only; the checkout is set in Project settings.
            format!(
                "<form method='post' action='/settings/loop-projects/{}/track' class='proj-track'>{csrf}<button type='submit' class='btn btn-neutral'><svg class='icon' aria-hidden='true'><use href='#i-add'/></svg> {}</button></form>",
                pyfmt::quote(c.alias, ""),
                esc_t(ctx, "Track")
            ),
            String::new(),
            String::new(),
        ),
    };
    format!(
        "<li class='proj-card' data-alias=\"{alias_attr}\"><div class='proj-head'><div class='proj-id'><span class='proj-alias'>{}</span><span class='proj-sub'>{}</span></div><div class='proj-state'>{state}{}</div></div>{meta}{settings}{instructions}</li>",
        pyfmt::escape(c.alias),
        c.subtitle,
        c.delete,
        alias_attr = pyfmt::escape(c.alias)
    )
}

fn project_list(cards: &[String]) -> String {
    format!("<ul class='proj-list'>{}</ul>", cards.concat())
}

/// A tracked project with no local checkout: the loop reads, analyzes and
/// replies on its issues but never changes code.
fn is_issues_only(project: &Value) -> bool {
    text(project, "local_path").trim().is_empty()
}

/// The GitLab Add project form when no GitLab account was added under Connectors: the
/// project names an instance (and optional access bundle) from `~/.gitlab/config.json`.
fn legacy_add_project_form(ctx: &UiCtx, csrf: &str, instance_names: &[String], bundle_names: &[String]) -> String {
    add_project_panel(
        ctx,
        csrf,
        "/settings/gitlab/projects",
        format!(
            "{}{}{}{}{}{}",
            proj_field(ctx, "Local checkout", 6, checkout_input(ctx, "")),
            proj_field(ctx, "Alias", 2, input_text("alias", "", &esc_t(ctx, "project alias"), " required")),
            proj_field(ctx, "Repository", 4, input_text("project_id", "", "namespace/project", " required")),
            proj_field(ctx, "Instance", 2, custom_select_plain("instance", instance_names, None, None)),
            proj_field(ctx, "Bundle", 2, custom_select_plain("bundle", bundle_names, None, Some(&ctx.t("(use instance default)")))),
            proj_field(ctx, "Target branch", 2, input_text("target_branch", "", &esc_t(ctx, "target branch"), "")),
        ),
    )
}

fn settings_fragment_html(ctx: &UiCtx) -> String {
    let gitlab_config = read_json_or_empty(&gitlab_config_path(ctx));
    let slack_config = read_json_or_empty(&slack_config_path(ctx));
    let loop_config = read_json_or_empty(&projects_path(ctx));
    let csrf = ctx.csrf_input();
    let empty = json!({});
    let instances = gitlab_config.get("instances").unwrap_or(&empty);
    let projects = gitlab_config.get("projects").unwrap_or(&empty);
    let bundles = gitlab_config.get("bundles").unwrap_or(&empty);
    let bundle_webhooks = slack_config.get("bundle_webhooks").unwrap_or(&empty);
    let no_projects = Map::new();
    let tracked = loop_config.get("projects").and_then(Value::as_object).unwrap_or(&no_projects);
    let default_instance = text(&gitlab_config, "default");
    let instance_names = keys_of(&gitlab_config, "instances");
    let bundle_names = keys_of(&gitlab_config, "bundles");
    let t = |s: &str| ctx.t(s);
    let et = |s: &str| esc_t(ctx, s);

    let default_form = format!(
        "\n<form method='post' action='/settings/gitlab/default' class='daemon-action-form single-field'>\n{csrf}\n{}\n<button type='submit' class='btn btn-neutral'>{}</button>\n</form>\n",
        custom_select_plain("instance", &instance_names, Some(&default_instance), None),
        et("Set default")
    );

    let mut rows = Vec::new();
    for (name, inst) in instances.as_object().into_iter().flatten() {
        let safe = pyfmt::escape(name);
        let url_safe = pyfmt::quote(name, "");
        let badge = if *name == default_instance {
            format!(" <span class='pill pill-blue'>{}</span>", et("default"))
        } else {
            String::new()
        };
        let confirm = ctx.tf(
            "Delete GitLab instance {name}? Any project alias using it will need to be reassigned first.",
            &[("name", name)],
        );
        rows.push(format!(
            "<tr><td>{safe}{badge}</td><td>{}</td><td><form method='post' action='/settings/gitlab/instances' class='daemon-action-form'>{csrf}<input type='hidden' name='alias' value='{safe}'><input type='text' name='url' value='{}' placeholder='https://gitlab.example.com'><input type='password' name='token' placeholder='{}'><button type='submit' class='btn btn-neutral'>{}</button></form></td><td>{}</td></tr>",
            pyfmt::escape(&mask_secret(&text(inst, "token"))),
            pyfmt::escape(&text(inst, "url")),
            et("leave blank to keep current"),
            et("Save"),
            delete_form(ctx, &format!("/settings/gitlab/instances/{url_safe}/delete"), &confirm, &csrf)
        ));
    }
    let instances_html = if rows.is_empty() {
        format!("<p>{}</p>", et("(no GitLab instances configured)"))
    } else {
        table(&[et("Instance"), et("Token"), et("Edit"), et("Delete")], &rows)
    };
    let add_instance_form = format!(
        "\n<form method='post' action='/settings/gitlab/instances' class='daemon-action-form add-row-form'>\n{csrf}\n<input type='text' name='alias' placeholder='{}' required>\n<input type='text' name='url' placeholder='https://gitlab.example.com' required>\n<input type='password' name='token' placeholder='{}'>\n<button type='submit' class='btn btn-neutral'><svg class='icon' aria-hidden='true'><use href='#i-add'/></svg> {}</button>\n</form>\n",
        et("instance name"),
        et("required"),
        et("Add instance")
    );

    let mut rows = Vec::new();
    for (alias, project) in projects.as_object().into_iter().flatten() {
        let url_safe = pyfmt::quote(alias, "");
        let confirm = ctx.tf("Delete project alias {alias}?", &[("alias", alias)]);
        let tracked_entry = tracked.get(alias.as_str());
        let settings = project_settings_form(ctx, alias, project, tracked_entry, &instance_names, &bundle_names, &csrf);
        let delete = delete_form(ctx, &format!("/settings/gitlab/projects/{url_safe}/delete"), &confirm, &csrf);
        let instance = text(project, "instance");
        let subtitle = format!(
            "<span class='proj-repo'>{}</span>{}",
            pyfmt::escape(&text(project, "project_id")),
            if instance.is_empty() { String::new() } else { format!(" <span class='pill pill-grey'>{}</span>", pyfmt::escape(&instance)) }
        );
        rows.push(project_card(
            ctx,
            &ProjectCard { alias, subtitle, tracked: tracked_entry, settings, delete },
            &csrf,
        ));
    }
    let gitlab_accounts: Vec<ConnectedAccount> =
        connected_accounts(ctx).into_iter().filter(|a| a.provider == Provider::Gitlab).collect();
    rows.extend(connected_cards(ctx, tracked, &csrf, &gitlab_accounts));
    let mut projects_html = if rows.is_empty() {
        format!("<p>{}</p>", et("(no project aliases configured)"))
    } else {
        project_list(&rows)
    };
    // Tracked in projects.json but no longer a GitLab alias: only untrack.
    // GitHub projects are listed in their own card.
    for alias in tracked
        .iter()
        .filter(|(a, p)| projects.get(a.as_str()).is_none() && !loopx_core::hosted::is_hosted(p))
        .map(|(a, _)| a)
    {
        projects_html.push_str(&format!(
            "<div class='loop-toggle'>{}<span class='loop-toggle-text'>{}</span></div>",
            untrack_switch(ctx, alias, &csrf),
            pyfmt::escape(&ctx.tf("{alias}: no matching GitLab alias", &[("alias", alias)]))
        ));
    }
    // A GitLab account added under Connectors brings its own URL and token: no instance to pick.
    let add_project_form = if !gitlab_accounts.is_empty() {
        connected_add_form(ctx, &csrf, Provider::Gitlab, &gitlab_accounts)
    } else {
        legacy_add_project_form(ctx, &csrf, &instance_names, &bundle_names)
    };

    let field = |label: &str, hint: &str, input: String| {
        format!(
            "<label class='stack-field'><span class='field-label'>{}</span>{input}<span class='field-hint'>{}</span></label>",
            esc_t(ctx, label),
            esc_t(ctx, hint)
        )
    };
    let loop_settings_form = format!(
        "\n<form method='post' action='/settings/loop-config' class='stack-form'>\n{csrf}\n{}\n{}\n{}\n<div><button type='submit' class='btn btn-neutral'>{}</button></div>\n</form>\n",
        field(
            "Worktree folder",
            "Where the automation makes a worktree for each issue it works on.",
            format!(
                "<input type='text' name='worktree_root' value='{}' placeholder='/absolute/path/to/worktrees'>",
                pyfmt::escape(&text(&loop_config, "worktree_root"))
            )
        ),
        field(
            "GitLab username",
            "Whose assigned GitLab issues the automation works. Projects on other sources use the account's own login.",
            format!(
                "<input type='text' name='assignee_username' value='{}' placeholder='{}'>",
                pyfmt::escape(&text(&loop_config, "assignee_username")),
                et("GitLab username")
            )
        ),
        field(
            "Default GitLab instance",
            "Used by GitLab projects that do not name their own.",
            custom_select_plain(
                "gitlab_instance",
                &instance_names,
                Some(&text(&loop_config, "gitlab_instance")),
                Some(&t("(none)"))
            )
        ),
        et("Save")
    );

    let mut rows = Vec::new();
    for (name, bundle) in bundles.as_object().into_iter().flatten() {
        let safe = pyfmt::escape(name);
        let url_safe = pyfmt::quote(name, "");
        let webhook = bundle_webhooks.get(name.as_str()).map(pydumps::py_str).unwrap_or_default();
        let webhook_cell = if webhook.is_empty() {
            et("(not set)")
        } else {
            pyfmt::escape(&mask_secret(&webhook))
        };
        let clear_form = if webhook.is_empty() {
            String::new()
        } else {
            let confirm = pyfmt::escape(&ctx.tf("Clear the Slack webhook override for bundle {name}?", &[("name", name)]));
            format!(
                " <form method='post' action='/settings/access-bundles/{url_safe}/clear-webhook' class='daemon-action-form' style='display:inline'>{csrf}<button type='submit' class='btn btn-neutral' data-confirm=\"{confirm}\">{}</button></form>",
                et("Clear")
            )
        };
        let confirm = ctx.tf(
            "Delete access bundle {name}? Any project alias using it will need to be reassigned first.",
            &[("name", name)],
        );
        rows.push(format!(
            "<tr><td>{safe}</td><td>{}</td><td>{}</td><td>{webhook_cell}{clear_form}</td><td><form method='post' action='/settings/access-bundles' class='daemon-action-form'>{csrf}<input type='hidden' name='name' value='{safe}'>{}<input type='password' name='token' placeholder='{}'><input type='password' name='webhook_url' placeholder='{}'><button type='submit' class='btn btn-neutral'>{}</button></form></td><td>{}</td></tr>",
            pyfmt::escape(&text(bundle, "instance")),
            pyfmt::escape(&mask_secret(&text(bundle, "token"))),
            custom_select_plain("instance", &instance_names, Some(&text(bundle, "instance")), None),
            et("leave blank to keep current token"),
            et("leave blank to keep current webhook"),
            et("Save"),
            delete_form(ctx, &format!("/settings/access-bundles/{url_safe}/delete"), &confirm, &csrf)
        ));
    }
    let bundles_html = if rows.is_empty() {
        format!("<p>{}</p>", et("(no access bundles configured)"))
    } else {
        table(
            &[et("Bundle"), et("Instance"), et("Token"), et("Slack webhook"), et("Edit"), et("Delete")],
            &rows,
        )
    };
    let add_bundle_form = format!(
        "\n<form method='post' action='/settings/access-bundles' class='daemon-action-form add-row-form'>\n{csrf}\n<input type='text' name='name' placeholder='{}' required>\n{}\n<input type='password' name='token' placeholder='{}'>\n<input type='password' name='webhook_url' placeholder='{}'>\n<button type='submit' class='btn btn-neutral'><svg class='icon' aria-hidden='true'><use href='#i-add'/></svg> {}</button>\n</form>\n",
        et("bundle name"),
        custom_select_plain("instance", &instance_names, None, None),
        et("GitLab access token"),
        et("Slack webhook URL (optional)"),
        et("Add bundle")
    );

    let card = |title: &str, body: String| {
        format!(
            "<section class='card'><div class='section-header'>{}<h2>{}</h2></div>{body}</section>",
            consts::ds("_SECTION_ICON_SETTINGS"),
            pyfmt::escape(title)
        )
    };
    let gitlab_panel = format!(
        "{}{}",
        card(
            &ctx.tf("{provider} projects", &[("provider", Provider::Gitlab.label())]),
            format!(
                "<p class='subtitle'>{}</p>{projects_html}{add_project_form}",
                pyfmt::escape_text(&t("Turn on Track to let the issue automation work on a project. Leave the local checkout and target branch empty to track issues only: the automation reads, analyzes and replies, but never changes code. Give both to let it fix issues too; the agent works out each project's install, lint and test commands itself and logs what it used."))
            )
        ),
        card(
            &t("Connections"),
            format!(
                "{}<details class='loop-settings source-connections'><summary>{}</summary><div class='loop-settings-body'><h3>{}</h3>{default_form}<h3>{}</h3>{instances_html}{add_instance_form}<h3>{}</h3><p class='subtitle'>{}</p>{bundles_html}{add_bundle_form}</div></details>",
                connections_list(ctx, Provider::Gitlab),
                et("Advanced: instances, default instance and access bundles"),
                et("Default instance"),
                et("Instances"),
                et("Access bundles"),
                pyfmt::escape_text(&t("A project-specific GitLab token (and optional Slack webhook) for projects whose default instance token doesn't have full access."))
            )
        )
    );
    let all_panel = format!(
        "{}{}",
        card(&t("All projects"), all_projects_table(ctx, projects, tracked, &csrf)),
        card(&t("Automation settings"), loop_settings_form)
    );
    let active = active_source(ctx);
    let mut panels: Vec<(String, String, usize)> = vec![
        (ALL_SOURCES.into(), all_panel, project_count(ctx, projects, tracked, None)),
        (
            Provider::Gitlab.kind().into(),
            gitlab_panel,
            project_count(ctx, projects, tracked, Some(Provider::Gitlab)),
        ),
    ];
    for provider in Provider::ALL.iter().copied().filter(|p| p.connected()) {
        panels.push((
            provider.kind().into(),
            format!(
                "{}{}",
                card(
                    &ctx.tf("{provider} projects", &[("provider", provider.label())]),
                    connected_section(ctx, tracked, &csrf, provider),
                ),
                card(&t("Connections"), connections_list(ctx, provider))
            ),
            project_count(ctx, projects, tracked, Some(provider)),
        ));
    }
    let tabs: String = panels
        .iter()
        .map(|(key, _, count)| {
            let on = key == &active;
            let label = Provider::from_kind(key).map_or_else(|| ctx.t("All"), |p| p.label().to_string());
            format!(
                "<button type='button' class='tab-button{}' data-tab-target='{key}' role='tab' aria-selected='{on}'>{} <span class='badge-count'>{count}</span></button>",
                if on { " is-active" } else { "" },
                pyfmt::escape(&label)
            )
        })
        .collect();
    let bodies: String = panels
        .iter()
        .map(|(key, body, _)| {
            format!(
                "<div data-tab-panel='{key}'{}><div class='grid'>{body}</div></div>",
                if key == &active { "" } else { " hidden" }
            )
        })
        .collect();
    let mut scope = Scope::new(ctx.lang);
    scope.var(
        "body",
        format!(
            "<div data-tabs class='projects-tabs'><div class='tab-list' role='tablist' aria-label='{}'>{tabs}</div>{bodies}</div>",
            esc_t(ctx, "Project sources")
        ),
    );
    render("issue_projects_fragment", &scope)
}

/// The "all" tab of the Projects view.
const ALL_SOURCES: &str = "all";

/// The tab the Projects view opens on: `?source=` when it names a tab.
fn active_source(ctx: &UiCtx) -> String {
    let q = ctx.query();
    let wanted = q.first("source").unwrap_or(ALL_SOURCES);
    if wanted == ALL_SOURCES || Provider::from_kind(wanted).is_some() {
        wanted.to_string()
    } else {
        ALL_SOURCES.to_string()
    }
}

/// How many projects a tab lists (`None`: every source).
fn project_count(ctx: &UiCtx, aliases: &Value, tracked: &Map<String, Value>, provider: Option<Provider>) -> usize {
    project_rows(ctx, aliases, tracked)
        .iter()
        .filter(|r| provider.is_none() || r.provider == provider)
        .count()
}

/// One project on the Projects view, whatever its source.
struct ProjectRow {
    alias: String,
    provider: Option<Provider>,
    /// The GitLab instance or connector account.
    place: String,
    repo: String,
    repo_url: Option<String>,
    tracked: Option<Value>,
}

/// Every project: the GitLab aliases (tracked or not), then the projects
/// tracked through a connector account, then tracked GitLab projects whose
/// alias is gone.
fn project_rows(ctx: &UiCtx, aliases: &Value, tracked: &Map<String, Value>) -> Vec<ProjectRow> {
    let accounts = connected_accounts(ctx);
    let mut rows: Vec<ProjectRow> = aliases
        .as_object()
        .into_iter()
        .flatten()
        .map(|(alias, p)| ProjectRow {
            alias: alias.clone(),
            provider: Some(Provider::Gitlab),
            place: text(p, "instance"),
            repo: text(p, "project_id"),
            repo_url: None,
            tracked: tracked.get(alias.as_str()).cloned(),
        })
        .collect();
    for (alias, project) in tracked {
        if loopx_core::hosted::is_hosted(project) {
            let account_id = text(&project["code_host"], "account");
            let repo = text(&project["code_host"], "repo");
            let account = accounts.iter().find(|a| a.id == account_id);
            rows.push(ProjectRow {
                alias: alias.clone(),
                provider: account.map(|a| a.provider),
                repo_url: account.and_then(|a| a.provider.repo_web_url(&a.api_url, &repo)),
                place: account_id,
                repo,
                tracked: Some(project.clone()),
            });
        } else if aliases.get(alias.as_str()).is_none() {
            rows.push(ProjectRow {
                alias: alias.clone(),
                provider: Some(Provider::Gitlab),
                place: text(project, "instance"),
                repo: text(project, "project_id"),
                repo_url: None,
                tracked: Some(project.clone()),
            });
        }
    }
    rows
}

/// What the loop does with a tracked project: work in its checkout, or
/// handle its issues only.
fn works_on(ctx: &UiCtx, project: &Value) -> String {
    if is_issues_only(project) {
        format!("<span class='pill'>{}</span>", esc_t(ctx, "Issues only"))
    } else {
        format!(
            "<code>{}</code> &rarr; <code>{}</code>",
            pyfmt::escape(&text(project, "local_path")),
            pyfmt::escape(&text(project, "target_branch"))
        )
    }
}

/// The All tab's table: every project with its source; tracking is
/// switched off here, and set up on the source's own tab.
fn all_projects_table(ctx: &UiCtx, aliases: &Value, tracked: &Map<String, Value>, csrf: &str) -> String {
    let et = |s: &str| esc_t(ctx, s);
    let rows: Vec<String> = project_rows(ctx, aliases, tracked)
        .iter()
        .map(|r| {
            let source = r.provider.map_or_else(|| et("Unknown account"), |p| pyfmt::escape(p.label()));
            let repo = match &r.repo_url {
                Some(url) => format!(
                    "<a href='{}' target='_blank' rel='noopener'>{}</a>",
                    pyfmt::escape(url),
                    pyfmt::escape(&r.repo)
                ),
                None => pyfmt::escape(&r.repo),
            };
            let (work, state) = match &r.tracked {
                Some(p) => (works_on(ctx, p), untrack_switch(ctx, &r.alias, csrf)),
                None => (String::new(), format!("<span class='pill'>{}</span>", et("Not tracked"))),
            };
            format!(
                "<tr><td>{}</td><td><span class='pill pill-grey'>{source}</span> <span class='result-time'>{}</span></td><td>{repo}</td><td>{work}</td><td>{state}</td></tr>",
                pyfmt::escape(&r.alias),
                pyfmt::escape(&r.place)
            )
        })
        .collect();
    let intro = format!(
        "<p class='subtitle'>{}</p>",
        pyfmt::escape_text(&ctx.t("Every project the issue automation can work on, from every source. Add projects and change their settings on each source's tab."))
    );
    if rows.is_empty() {
        return format!("{intro}<p>{}</p>", et("No projects yet. Add one on a source's tab."));
    }
    format!(
        "{intro}{}",
        table(&[et("Project"), et("Source"), et("Repository"), et("Works on"), et("Tracked")], &rows)
    )
}

// ---------------------------------------------------------------------------
// configuration mutations (`set_default_gitlab_instance` & co); every message is translated

/// The `owner/name` (or `group/sub/name`) a git remote URL points at, whatever its form
/// (`git@host:ns/p.git`, `https://host/ns/p`, `ssh://git@host:22/ns/p.git`).
fn remote_repo_path(url: &str) -> Option<String> {
    let url = url.trim();
    let rest = match url.split_once("://") {
        Some((_, after)) => after.split_once('/')?.1,
        None => url.split_once(':')?.1,
    };
    let path = rest.trim_matches('/').trim_end_matches(".git").trim_end_matches('/');
    (path.contains('/') && !path.contains(char::is_whitespace)).then(|| path.to_string())
}

/// Stdout of `git -C dir args`, trimmed; `None` when git fails or prints nothing.
fn git_text(dir: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git").arg("-C").arg(dir).args(args).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !text.is_empty()).then_some(text)
}

/// `POST /settings/folders`: the sub-folders of `path` (home when empty) for the folder
/// picker, hidden ones left out, git checkouts marked.
fn folder_list(ctx: &UiCtx) -> UiResponse {
    let home = ctx.state.user_home.clone();
    let asked = ctx.form().first("path").unwrap_or("").trim().to_string();
    let start = if asked.is_empty() { home.display().to_string() } else { worktree::expand_home(&asked, &home) };
    let dir = std::fs::canonicalize(&start)
        .ok()
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| home.clone());
    let mut dirs: Vec<(String, String, bool)> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) || e.path().is_dir())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            (!name.starts_with('.')).then(|| {
                let path = e.path();
                let git = path.join(".git").exists();
                (name, path.display().to_string(), git)
            })
        })
        .collect();
    dirs.sort_by_key(|(name, _, _)| name.to_lowercase());
    dirs.truncate(500);
    let parent = dir.parent().map(|p| p.display().to_string());
    // The sidebar: home plus the usual places that exist on this machine.
    let mut places = vec![json!({"name": ctx.t("Home folder"), "path": home.display().to_string(), "kind": "home"})];
    for (key, label) in [
        ("Desktop", ctx.t("Desktop")),
        ("Documents", ctx.t("Documents")),
        ("Downloads", ctx.t("Downloads")),
    ] {
        if home.join(key).is_dir() {
            places.push(json!({"name": label, "path": home.join(key).display().to_string(), "kind": "folder"}));
        }
    }
    for key in ["Developer", "Projects", "Code", "dev", "src", "Work"] {
        if home.join(key).is_dir() {
            places.push(json!({"name": key, "path": home.join(key).display().to_string(), "kind": "code"}));
        }
    }
    UiResponse::json(
        200,
        &json!({
            "places": places,
            "path": dir.display().to_string(),
            "parent": parent,
            "home": home.display().to_string(),
            "git": dir.join(".git").exists(),
            "dirs": dirs.iter().map(|(n, p, g)| json!({"name": n, "path": p, "git": g})).collect::<Vec<_>>(),
        }),
    )
}

/// `POST /settings/folder-info`: what picking `path` fills in: its repository (from the
/// `origin` remote) and its default branch.
fn folder_info(ctx: &UiCtx) -> UiResponse {
    let asked = ctx.form().first("path").unwrap_or("").trim().to_string();
    let path = worktree::expand_home(&asked, &ctx.state.user_home);
    if !Path::new(&path).is_dir() {
        return UiResponse::json(200, &json!({"ok": false, "message": ctx.t("That folder does not exist")}));
    }
    let repo = git_text(&path, &["remote", "get-url", "origin"]).and_then(|u| remote_repo_path(&u));
    let branch = git_text(&path, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"])
        .map(|b| b.strip_prefix("origin/").unwrap_or(&b).to_string())
        .or_else(|| git_text(&path, &["rev-parse", "--abbrev-ref", "HEAD"]).filter(|b| b != "HEAD"));
    let message = if repo.is_none() {
        ctx.t("No origin remote found in that folder, so the repository was left as it was")
    } else {
        String::new()
    };
    UiResponse::json(
        200,
        &json!({"ok": true, "path": path, "repo": repo, "branch": branch, "message": message}),
    )
}

/// Every Projects form posts here and returns to the tab it came from.
fn flash_post(ctx: &UiCtx, f: impl Fn(&UiCtx, &Form) -> (bool, String)) -> UiResponse {
    // Worked out first: a delete removes the project it is about.
    let source = post_source(ctx);
    let (ok, message) = f(ctx, &ctx.form());
    // A form saved in place by the page script (the project cards) wants the outcome, not a
    // redirect that would reload the page and fold the card.
    if ctx.req.header("x-requested-with") == Some("fetch") {
        return UiResponse::json(200, &json!({"ok": ok, "message": message}));
    }
    UiResponse::flash_redirect(ok, &message, &projects_url(&source))
}

/// The Projects view on `source`'s tab (`all` is the default tab).
fn projects_url(source: &str) -> String {
    if source == ALL_SOURCES {
        PROJECTS_URL.to_string()
    } else {
        format!("{PROJECTS_URL}&source={}", pyfmt::quote(source, ""))
    }
}

/// Which tab a Projects form belongs to.
fn post_source(ctx: &UiCtx) -> String {
    let path = ctx.req.path.as_str();
    if path.starts_with("/settings/gitlab/") || path.starts_with("/settings/access-bundles") {
        return Provider::Gitlab.kind().into();
    }
    if path == "/settings/loop-projects/connected" {
        let account = ctx.form().first("account").unwrap_or("").trim().to_string();
        return connected_accounts(ctx)
            .into_iter()
            .find(|a| a.id == account)
            .map_or(ALL_SOURCES.into(), |a| a.provider.kind().into());
    }
    if path.starts_with("/settings/loop-projects/") {
        let config = read_json_or_empty(&projects_path(ctx));
        if let Some(project) = config.get("projects").and_then(|p| p.get(ctx.param("alias"))) {
            return project_provider(ctx, project).map_or(ALL_SOURCES.into(), |p| p.kind().into());
        }
        // Not tracked yet (the Track button): a GitLab alias still belongs on the GitLab tab.
        let gitlab = read_json_or_empty(&gitlab_config_path(ctx));
        if has_key(&gitlab, "projects", ctx.param("alias")) {
            return Provider::Gitlab.kind().into();
        }
    }
    ALL_SOURCES.into()
}

/// Where a tracked project's issues come from: its connector account's
/// provider, or GitLab for a legacy (`project_id`) project.
fn project_provider(ctx: &UiCtx, project: &Value) -> Option<Provider> {
    if !loopx_core::hosted::is_hosted(project) {
        return Some(Provider::Gitlab);
    }
    let account = text(&project["code_host"], "account");
    connected_accounts(ctx).into_iter().find(|a| a.id == account).map(|a| a.provider)
}

fn name_msg(ctx: &UiCtx, template: &str, name: &str) -> String {
    ctx.tf(template, &[("name", name)])
}

fn save(ctx: &UiCtx, value: &Value, path: &Path) -> Result<(), (bool, String)> {
    write_json_atomic(value, path)
        .map_err(|e| (false, format!("{}: {e}", ctx.t("Could not save"))))
}

macro_rules! tryw {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(r) => return r,
        }
    };
}

fn has_key(v: &Value, section: &str, key: &str) -> bool {
    v.get(section).and_then(Value::as_object).is_some_and(|o| o.contains_key(key))
}

fn set_default_instance(ctx: &UiCtx, instance: &str) -> (bool, String) {
    let path = gitlab_config_path(ctx);
    let mut config = read_json_or_empty(&path);
    if !has_key(&config, "instances", instance) {
        return (false, name_msg(ctx, "Unknown instance: {name}", instance));
    }
    config["default"] = json!(instance);
    tryw!(save(ctx, &config, &path));
    (true, name_msg(ctx, "Default instance set to {name}", instance))
}

fn upsert_instance(ctx: &UiCtx, alias: &str, url: &str, token: &str) -> (bool, String) {
    let (alias, url, token) = (alias.trim(), url.trim(), token.trim());
    if alias.is_empty() {
        return (false, ctx.t("Instance name is required"));
    }
    if url.is_empty() {
        return (false, ctx.t("URL is required"));
    }
    let path = gitlab_config_path(ctx);
    let mut config = read_json_or_empty(&path);
    let instances = obj_mut(&mut config, "instances");
    let is_new = !instances.contains_key(alias);
    if is_new && token.is_empty() {
        return (false, ctx.t("Token is required for a new instance"));
    }
    let mut entry = instances.get(alias).cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
    entry["url"] = json!(url);
    let old_token = entry.get("token").cloned().unwrap_or(json!(""));
    entry["token"] = if token.is_empty() { old_token } else { json!(token) };
    instances.insert(alias.to_string(), entry);
    tryw!(save(ctx, &config, &path));
    (
        true,
        name_msg(ctx, if is_new { "Added instance {name}" } else { "Updated instance {name}" }, alias),
    )
}

fn delete_instance(ctx: &UiCtx, alias: &str) -> (bool, String) {
    let path = gitlab_config_path(ctx);
    let mut config = read_json_or_empty(&path);
    if !has_key(&config, "instances", alias) {
        return (false, name_msg(ctx, "Unknown instance: {name}", alias));
    }
    if config.get("default").and_then(Value::as_str) == Some(alias) {
        return (false, name_msg(ctx, "Cannot delete {name}: it is the default instance", alias));
    }
    let referencing = |section: &str| -> Vec<String> {
        config
            .get(section)
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter(|(_, v)| v.get("instance").and_then(Value::as_str) == Some(alias))
            .map(|(k, _)| k.clone())
            .collect()
    };
    let (projects, bundles) = (referencing("projects").join(", "), referencing("bundles").join(", "));
    if !projects.is_empty() || !bundles.is_empty() {
        let msg = if !projects.is_empty() && !bundles.is_empty() {
            ctx.tf(
                "Cannot delete {name}: still used by project(s) {projects} and bundle(s) {bundles}",
                &[("name", alias), ("projects", &projects), ("bundles", &bundles)],
            )
        } else if !projects.is_empty() {
            ctx.tf("Cannot delete {name}: still used by project(s) {projects}", &[("name", alias), ("projects", &projects)])
        } else {
            ctx.tf("Cannot delete {name}: still used by bundle(s) {bundles}", &[("name", alias), ("bundles", &bundles)])
        };
        return (false, msg);
    }
    obj_mut(&mut config, "instances").shift_remove(alias);
    tryw!(save(ctx, &config, &path));
    (true, name_msg(ctx, "Deleted instance {name}", alias))
}

fn upsert_project(ctx: &UiCtx, alias: &str, project_id: &str, instance: &str, bundle: &str) -> (bool, String) {
    let (alias, project_id, instance, bundle) = (alias.trim(), project_id.trim(), instance.trim(), bundle.trim());
    if alias.is_empty() {
        return (false, ctx.t("Project alias is required"));
    }
    if project_id.is_empty() {
        return (false, ctx.t("Project ID is required"));
    }
    let path = gitlab_config_path(ctx);
    let mut config = read_json_or_empty(&path);
    if !has_key(&config, "instances", instance) {
        return (false, name_msg(ctx, "Unknown instance: {name}", instance));
    }
    if !bundle.is_empty() {
        let Some(entry) = config.get("bundles").and_then(|b| b.get(bundle)) else {
            return (false, name_msg(ctx, "Unknown bundle: {name}", bundle));
        };
        if entry.get("instance").and_then(Value::as_str) != Some(instance) {
            let bi = entry.get("instance").map(pydumps::py_str).unwrap_or_else(|| "None".into());
            return (
                false,
                ctx.tf(
                    "Bundle {name} is for instance {bundle_instance}, not {instance}",
                    &[("name", bundle), ("bundle_instance", &bi), ("instance", instance)],
                ),
            );
        }
    }
    let projects = obj_mut(&mut config, "projects");
    let is_new = !projects.contains_key(alias);
    let mut entry = projects.get(alias).cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
    entry["project_id"] = json!(project_id);
    entry["instance"] = json!(instance);
    if bundle.is_empty() {
        entry.as_object_mut().expect("object").shift_remove("bundle");
    } else {
        entry["bundle"] = json!(bundle);
    }
    projects.insert(alias.to_string(), entry);
    tryw!(save(ctx, &config, &path));
    (
        true,
        name_msg(ctx, if is_new { "Added project {name}" } else { "Updated project {name}" }, alias),
    )
}

fn delete_project(ctx: &UiCtx, alias: &str) -> (bool, String) {
    let path = gitlab_config_path(ctx);
    let mut config = read_json_or_empty(&path);
    if !has_key(&config, "projects", alias) {
        return (false, name_msg(ctx, "Unknown project: {name}", alias));
    }
    obj_mut(&mut config, "projects").shift_remove(alias);
    tryw!(save(ctx, &config, &path));
    (true, name_msg(ctx, "Deleted project {name}", alias))
}

fn bundle_users(config: &Value, name: &str) -> Vec<String> {
    config
        .get("projects")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, p)| p.get("bundle").and_then(Value::as_str) == Some(name))
        .map(|(k, _)| k.clone())
        .collect()
}

fn upsert_bundle(ctx: &UiCtx, name: &str, instance: &str, token: &str, webhook_url: &str) -> (bool, String) {
    let (name, instance, token, webhook_url) = (name.trim(), instance.trim(), token.trim(), webhook_url.trim());
    if name.is_empty() {
        return (false, ctx.t("Bundle name is required"));
    }
    let gpath = gitlab_config_path(ctx);
    let mut config = read_json_or_empty(&gpath);
    if !has_key(&config, "instances", instance) {
        return (false, name_msg(ctx, "Unknown instance: {name}", instance));
    }
    let is_new = !has_key(&config, "bundles", name);
    if is_new && token.is_empty() {
        return (false, ctx.t("Token is required for a new bundle"));
    }
    if !is_new
        && config["bundles"][name].get("instance").and_then(Value::as_str) != Some(instance)
    {
        let users = bundle_users(&config, name);
        if !users.is_empty() {
            return (
                false,
                ctx.tf(
                    "Cannot change instance for bundle {name}: still used by project(s) {projects}",
                    &[("name", name), ("projects", &users.join(", "))],
                ),
            );
        }
    }
    let bundles = obj_mut(&mut config, "bundles");
    let mut entry = bundles.get(name).cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
    entry["instance"] = json!(instance);
    let old = entry.get("token").cloned().unwrap_or(json!(""));
    entry["token"] = if token.is_empty() { old } else { json!(token) };
    bundles.insert(name.to_string(), entry);
    tryw!(save(ctx, &config, &gpath));
    if !webhook_url.is_empty() {
        let spath = slack_config_path(ctx);
        let mut slack = read_json_or_empty(&spath);
        obj_mut(&mut slack, "bundle_webhooks").insert(name.to_string(), json!(webhook_url));
        tryw!(save(ctx, &slack, &spath));
    }
    (
        true,
        name_msg(ctx, if is_new { "Added bundle {name}" } else { "Updated bundle {name}" }, name),
    )
}

fn delete_bundle(ctx: &UiCtx, name: &str) -> (bool, String) {
    let gpath = gitlab_config_path(ctx);
    let mut config = read_json_or_empty(&gpath);
    if !has_key(&config, "bundles", name) {
        return (false, name_msg(ctx, "Unknown bundle: {name}", name));
    }
    let users = bundle_users(&config, name);
    if !users.is_empty() {
        return (
            false,
            ctx.tf(
                "Cannot delete {name}: still used by project(s) {projects}",
                &[("name", name), ("projects", &users.join(", "))],
            ),
        );
    }
    obj_mut(&mut config, "bundles").shift_remove(name);
    tryw!(save(ctx, &config, &gpath));
    let spath = slack_config_path(ctx);
    let mut slack = read_json_or_empty(&spath);
    if has_key(&slack, "bundle_webhooks", name) {
        obj_mut(&mut slack, "bundle_webhooks").shift_remove(name);
        tryw!(save(ctx, &slack, &spath));
    }
    (true, name_msg(ctx, "Deleted bundle {name}", name))
}

fn clear_bundle_webhook(ctx: &UiCtx, name: &str) -> (bool, String) {
    let spath = slack_config_path(ctx);
    let mut slack = read_json_or_empty(&spath);
    if !has_key(&slack, "bundle_webhooks", name) {
        return (false, name_msg(ctx, "No Slack webhook override set for bundle {name}", name));
    }
    obj_mut(&mut slack, "bundle_webhooks").shift_remove(name);
    tryw!(save(ctx, &slack, &spath));
    (true, name_msg(ctx, "Cleared Slack webhook override for bundle {name}", name))
}

fn update_loop_settings(ctx: &UiCtx, assignee: &str, worktree_root: &str, instance: &str) -> (bool, String) {
    let (assignee, worktree_root, instance) = (assignee.trim(), worktree_root.trim(), instance.trim());
    // The GitLab fields matter only once a GitLab instance is set up; a
    // GitHub-only setup saves its worktree folder alone.
    let gitlab_config = read_json_or_empty(&gitlab_config_path(ctx));
    let uses_gitlab = !keys_of(&gitlab_config, "instances").is_empty();
    if uses_gitlab && assignee.is_empty() {
        return (false, ctx.t("GitLab username is required"));
    }
    if worktree_root.is_empty() {
        return (false, ctx.t("Worktree root is required"));
    }
    if !instance.is_empty() && !has_key(&gitlab_config, "instances", instance) {
        return (false, name_msg(ctx, "Unknown instance: {name}", instance));
    }
    let worktree_root = worktree::expand_home(worktree_root, &ctx.state.user_home);
    let path = projects_path(ctx);
    let mut config = read_json_or_empty(&path);
    let checkouts: Vec<String> = config
        .get("projects")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(_, p)| text(p, "local_path"))
        .collect();
    if let Err(problem) = worktree::check_worktree_root(&worktree_root, &checkouts) {
        return (false, root_problem_message(ctx, problem));
    }
    let obj = config.as_object_mut().map(|o| {
        for (key, value) in [("assignee_username", assignee), ("gitlab_instance", instance)] {
            // Empty means "not set": the key goes rather than holding "".
            if value.is_empty() {
                o.shift_remove(key);
            } else {
                o.insert(key.into(), json!(value));
            }
        }
    });
    if obj.is_none() {
        config = json!({});
    }
    config["worktree_root"] = json!(&worktree_root);
    if config.get("projects").is_none() {
        config["projects"] = json!({});
    }
    tryw!(save(ctx, &config, &path));
    (true, ctx.t("Updated project settings"))
}

fn root_problem_message(ctx: &UiCtx, problem: RootProblem) -> String {
    match problem {
        RootProblem::Empty => ctx.t("Worktree root is required"),
        RootProblem::NotAbsolute => ctx.t("Worktree root must be an absolute path"),
        RootProblem::InsideCheckout(repo) => ctx.tf(
            "Worktree root must be outside the project checkout {path}",
            &[("path", &repo)],
        ),
        RootProblem::CannotCreate(e) => ctx.tf(
            "Could not create the worktree root: {error}",
            &[("error", &e)],
        ),
    }
}

fn checkout_problem_message(ctx: &UiCtx, problem: CheckoutProblem, path: &str) -> String {
    let args = [("path", path)];
    match problem {
        CheckoutProblem::Empty => ctx.t("Local checkout path is required"),
        CheckoutProblem::NotAbsolute => ctx.t("Local checkout path must be an absolute path"),
        CheckoutProblem::NotADirectory => ctx.tf("Local checkout path is not a directory: {path}", &args),
        CheckoutProblem::NotAGitRepo => ctx.tf("Local checkout path is not a git repository: {path}", &args),
        CheckoutProblem::NoOrigin => ctx.tf(
            "The checkout at {path} has no origin remote to fetch from",
            &args,
        ),
    }
}

/// Track the GitLab alias `alias` for the issue loop (or update how it is
/// tracked): its project id and instance come from the GitLab alias, and any
/// other keys already in its projects.json entry (command hints included) are
/// kept. With neither a checkout nor a target branch it is tracked for issues
/// only.
fn track_project(ctx: &UiCtx, alias: &str, local_path: &str, target_branch: &str, use_worktree: bool) -> (bool, String) {
    let (alias, target_branch) = (alias.trim(), target_branch.trim());
    let gitlab_config = read_json_or_empty(&gitlab_config_path(ctx));
    let Some(gitlab_alias) = gitlab_config.get("projects").and_then(|p| p.get(alias)) else {
        return (false, name_msg(ctx, "Unknown project: {name}", alias));
    };
    let project_id = text(gitlab_alias, "project_id");
    let instance = text(gitlab_alias, "instance");
    let local_path = local_path.trim();
    if local_path.is_empty() && target_branch.is_empty() {
        return track_issues_only(ctx, alias, &project_id, &instance);
    }
    if local_path.is_empty() || target_branch.is_empty() {
        return (
            false,
            ctx.t("Give both a local checkout and a target branch for code changes, or leave both empty to track issues only"),
        );
    }
    let local_path = worktree::expand_home(local_path, &ctx.state.user_home);
    if let Err(problem) = worktree::check_checkout(&local_path) {
        return (false, checkout_problem_message(ctx, problem, &local_path));
    }
    let path = projects_path(ctx);
    let mut config = read_json_or_empty(&path);
    let root = text(&config, "worktree_root");
    if !root.is_empty() {
        let root = worktree::expand_home(&root, &ctx.state.user_home);
        if Path::new(&root).starts_with(&local_path) {
            return (
                false,
                root_problem_message(ctx, RootProblem::InsideCheckout(local_path)),
            );
        }
    }
    save_tracked(ctx, alias, &path, &mut config, |entry| {
        entry["project_id"] = json!(project_id);
        entry["local_path"] = json!(local_path);
        entry["target_branch"] = json!(target_branch);
        entry["use_worktree"] = json!(use_worktree);
        set_instance(entry, &instance);
    })
}

/// Track `alias` without a checkout: the loop handles its issues but never
/// changes code, so the checkout keys go (command hints stay for later).
fn track_issues_only(ctx: &UiCtx, alias: &str, project_id: &str, instance: &str) -> (bool, String) {
    let path = projects_path(ctx);
    let mut config = read_json_or_empty(&path);
    save_tracked(ctx, alias, &path, &mut config, |entry| {
        entry["project_id"] = json!(project_id);
        if let Some(obj) = entry.as_object_mut() {
            for key in ["local_path", "target_branch", "use_worktree"] {
                obj.shift_remove(key);
            }
        }
        set_instance(entry, instance);
    })
}

fn set_instance(entry: &mut Value, instance: &str) {
    match entry.as_object_mut() {
        Some(obj) if instance.is_empty() => {
            obj.shift_remove("instance");
        }
        _ => entry["instance"] = json!(instance),
    }
}

/// A connector account a project can be bound to (`code_host`).
struct ConnectedAccount {
    id: String,
    /// `Work GitHub (gh-work) · GitHub`
    label: String,
    provider: Provider,
    api_url: String,
}

/// Every enabled issue-tracking account a project can be bound to: any account of a
/// connected provider (GitHub...), and the GitLab accounts added under Connectors. GitLab
/// instances from `~/.gitlab/config.json` keep their alias form instead.
fn connected_accounts(ctx: &UiCtx) -> Vec<ConnectedAccount> {
    let paths = super::connectors::paths(ctx.state);
    loopx_core::connectors_config::accounts_with_capability(loopx_core::connectors::ISSUES, &paths)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|a| {
            let provider = Provider::from_kind(&a.kind)
                .filter(|p| p.connected() || a.managed_by == loopx_core::connectors_config::NATIVE)?;
            let name = if a.label.is_empty() { a.id.clone() } else { format!("{} ({})", a.label, a.id) };
            Some(ConnectedAccount {
                label: format!("{name} \u{b7} {}", provider.label()),
                api_url: a.setting("api_url").to_string(),
                id: a.id,
                provider,
            })
        })
        .collect()
}

/// The read-only "Connections" list of a provider's tab: the connector accounts its projects can
/// use, with where each was added. Accounts are added and signed in under Connectors, never here,
/// so no token or form is rendered.
fn connections_list(ctx: &UiCtx, provider: Provider) -> String {
    let paths = super::connectors::paths(ctx.state);
    let accounts: Vec<loopx_core::connectors::Account> = loopx_core::connectors_config::list_accounts(&paths)
        .unwrap_or_default()
        .into_iter()
        .filter(|a| a.kind == provider.kind())
        .collect();
    let manage = format!(
        "<a href='/connectors'>{}</a>",
        pyfmt::escape(&ctx.tf("Manage {provider} accounts under Connectors", &[("provider", provider.label())]))
    );
    let intro = format!(
        "<p class='subtitle'>{} {manage}</p>",
        esc_t(ctx, "Accounts are added and signed in under Connectors. This list shows the ones available here.")
    );
    if accounts.is_empty() {
        return format!(
            "{intro}<p>{}</p>",
            pyfmt::escape(&ctx.tf("No {provider} account yet.", &[("provider", provider.label())]))
        );
    }
    let rows: Vec<String> = accounts
        .iter()
        .map(|a| {
            let name = if a.label.is_empty() || a.label == a.id { a.id.clone() } else { format!("{} ({})", a.label, a.id) };
            let url = ["api_url", "url"].iter().map(|k| a.setting(k)).find(|v| !v.is_empty()).unwrap_or_default();
            let source = if a.managed_by == "gitlab-config" { esc_t(ctx, "GitLab config file") } else { esc_t(ctx, "Connectors") };
            let off = if a.enabled { String::new() } else { format!(" <span class='pill'>{}</span>", esc_t(ctx, "Disabled")) };
            format!(
                "<tr><td>{}{off}</td><td>{}</td><td>{}</td></tr>",
                pyfmt::escape(&name),
                pyfmt::escape(url),
                source
            )
        })
        .collect();
    format!(
        "{intro}{}",
        table(&[esc_t(ctx, "Account"), esc_t(ctx, "URL"), esc_t(ctx, "Source")], &rows)
    )
}

/// The "Add project" form's fields (connected trackers card).
struct ConnectedProjectForm<'a> {
    alias: &'a str,
    account: &'a str,
    repo: &'a str,
    local_path: &'a str,
    target_branch: &'a str,
    assignee: &'a str,
    use_worktree: bool,
}

fn name_ok(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Is `repo` a valid project path on `provider`?
fn repo_ok(provider: Provider, repo: &str) -> bool {
    match provider {
        Provider::Github => repo.split_once('/').is_some_and(|(o, n)| name_ok(o) && name_ok(n)),
        Provider::Gitlab => !repo.is_empty() && repo.split('/').all(name_ok),
    }
}

/// Track a project of a connected account in projects.json as `code_host`
/// {account, repo}: the issue loop works its assigned issues and opens pull
/// requests. Both checkout fields empty tracks it for issues only, as for GitLab.
fn add_connected_project(ctx: &UiCtx, f: &ConnectedProjectForm<'_>) -> (bool, String) {
    let (alias, account, repo) = (f.alias.trim(), f.account.trim(), f.repo.trim());
    if !name_ok(alias) {
        return (false, ctx.t("A project alias may only use letters, digits, '.', '_' and '-'"));
    }
    let Some(provider) = connected_accounts(ctx).into_iter().find(|a| a.id == account).map(|a| a.provider) else {
        return (false, name_msg(ctx, "Unknown account: {name}", account));
    };
    if !repo_ok(provider, repo) {
        return match provider {
            Provider::Github => (false, ctx.t("The repository must be owner/name")),
            Provider::Gitlab => (false, ctx.t("The repository must be namespace/project")),
        };
    }
    let path = projects_path(ctx);
    let mut config = read_json_or_empty(&path);
    let legacy = config.get("projects").and_then(|p| p.get(alias)).is_some_and(|p| !loopx_core::hosted::is_hosted(p));
    if legacy || has_key(&read_json_or_empty(&gitlab_config_path(ctx)), "projects", alias) {
        return (false, name_msg(ctx, "{name} is already a GitLab project", alias));
    }
    let (local_path, target_branch) = (f.local_path.trim(), f.target_branch.trim());
    if local_path.is_empty() != target_branch.is_empty() {
        return (
            false,
            ctx.t("Give both a local checkout and a target branch for code changes, or leave both empty to track issues only"),
        );
    }
    let local_path = if local_path.is_empty() {
        None
    } else {
        let expanded = worktree::expand_home(local_path, &ctx.state.user_home);
        if let Err(problem) = worktree::check_checkout(&expanded) {
            return (false, checkout_problem_message(ctx, problem, &expanded));
        }
        let root = text(&config, "worktree_root");
        if !root.is_empty() && Path::new(&worktree::expand_home(&root, &ctx.state.user_home)).starts_with(&expanded) {
            return (false, root_problem_message(ctx, RootProblem::InsideCheckout(expanded)));
        }
        Some(expanded)
    };
    let assignee = f.assignee.trim();
    save_tracked(ctx, alias, &path, &mut config, |entry| {
        entry["code_host"] = json!({"account": account, "repo": repo});
        if let Some(obj) = entry.as_object_mut() {
            for key in ["project_id", "instance", "local_path", "target_branch", "use_worktree", "assignee_username"] {
                obj.shift_remove(key);
            }
        }
        if let Some(local_path) = &local_path {
            entry["local_path"] = json!(local_path);
            entry["target_branch"] = json!(target_branch);
            entry["use_worktree"] = json!(f.use_worktree);
        }
        if !assignee.is_empty() {
            entry["assignee_username"] = json!(assignee);
        }
    })
}

/// The connected trackers card on the Projects view: the projects tracked
/// through a connector account and the form that adds one.
fn connected_section(ctx: &UiCtx, tracked: &Map<String, Value>, csrf: &str, provider: Provider) -> String {
    let et = |s: &str| esc_t(ctx, s);
    let accounts: Vec<ConnectedAccount> = connected_accounts(ctx).into_iter().filter(|a| a.provider == provider).collect();
    let rows = connected_cards(ctx, tracked, csrf, &accounts);
    let list = if rows.is_empty() {
        format!("<p>{}</p>", et("(no connected projects yet)"))
    } else {
        project_list(&rows)
    };
    let manage = format!(
        " <a href='/connectors'>{}</a>",
        pyfmt::escape(&ctx.tf("Manage {provider} accounts under Connectors", &[("provider", provider.label())]))
    );
    let form = if accounts.is_empty() {
        format!(
            "<p>{} <a href='/connectors'>{}</a></p>",
            pyfmt::escape(&ctx.tf("Add a {provider} account to track its projects here.", &[("provider", provider.label())])),
            et("Connectors")
        )
    } else {
        connected_add_form(ctx, csrf, provider, &accounts)
    };
    format!(
        "<p class='subtitle'>{}{manage}</p>{list}{form}",
        pyfmt::escape_text(&ctx.t("Projects on a connected account, such as GitHub. The automation works the issues assigned to you there and opens pull requests, the same way it works GitLab issues. The login defaults to the account's own; leave the checkout and target branch empty to track issues only."))
    )
}

/// The cards of the projects tracked through one of `accounts`.
fn connected_cards(ctx: &UiCtx, tracked: &Map<String, Value>, csrf: &str, accounts: &[ConnectedAccount]) -> Vec<String> {
    let options = account_options(accounts);
    let mut rows = Vec::new();
    for (alias, project) in tracked.iter().filter(|(_, p)| loopx_core::hosted::is_hosted(p)) {
        let repo = text(&project["code_host"], "repo");
        let account_id = text(&project["code_host"], "account");
        let Some(account) = accounts.iter().find(|a| a.id == account_id) else {
            continue; // another provider's project, or an account that is gone (listed under All)
        };
        let repo_html = match account.provider.repo_web_url(&account.api_url, &repo) {
            Some(url) => format!(
                "<a href='{}' target='_blank' rel='noopener'>{}</a>",
                pyfmt::escape(&url),
                pyfmt::escape(&repo)
            ),
            None => pyfmt::escape(&repo),
        };
        let tag = format!("{} \u{b7} {}", account.id, account.provider.label());
        let subtitle = format!("{repo_html} <span class='pill pill-grey'>{}</span>", pyfmt::escape(&tag));
        rows.push(project_card(
            ctx,
            &ProjectCard {
                alias,
                subtitle,
                tracked: Some(project),
                settings: connected_settings_form(ctx, alias, project, account.provider, &options, csrf),
                delete: delete_form(
                    ctx,
                    &format!("/settings/loop-projects/{}/remove", pyfmt::quote(alias, "")),
                    &ctx.tf("Delete project {alias}?", &[("alias", alias)]),
                    csrf,
                ),
            },
            csrf,
        ));
    }
    rows
}

fn account_options(accounts: &[ConnectedAccount]) -> Vec<(String, String)> {
    accounts.iter().map(|a| (a.id.clone(), a.label.clone())).collect()
}

/// How a repository path looks on `provider`.
fn repo_placeholder(provider: Provider) -> &'static str {
    match provider {
        Provider::Github => "owner/name",
        Provider::Gitlab => "namespace/project",
    }
}

/// The Add project form for a connector account: the account replaces GitLab's instance and
/// access bundle, since its URL and token come from Connectors.
fn connected_add_form(ctx: &UiCtx, csrf: &str, provider: Provider, accounts: &[ConnectedAccount]) -> String {
    add_project_panel(
        ctx,
        csrf,
        "/settings/loop-projects/connected",
        format!(
            "{}{}{}{}{}{}<input type='hidden' name='use_worktree' value='1'>",
            proj_field(ctx, "Local checkout", 6, checkout_input(ctx, "")),
            proj_field(ctx, "Alias", 2, input_text("alias", "", &esc_t(ctx, "project alias"), " required")),
            proj_field(ctx, "Repository", 4, input_text("repo", "", repo_placeholder(provider), " required")),
            proj_field(ctx, "Account", 2, super::loops_common::custom_select("account", &account_options(accounts), None, None)),
            proj_field(ctx, "Login", 2, input_text("assignee_username", "", &esc_t(ctx, "Login there (optional)"), "")),
            proj_field(ctx, "Target branch", 2, input_text("target_branch", "", &esc_t(ctx, "target branch"), "")),
        ),
    )
}

/// Apply `update` to `alias`'s projects.json entry (created if missing) and save.
fn save_tracked(ctx: &UiCtx, alias: &str, path: &Path, config: &mut Value, update: impl FnOnce(&mut Value)) -> (bool, String) {
    let projects = obj_mut(config, "projects");
    let is_new = !projects.contains_key(alias);
    let entry = projects.entry(alias.to_string()).or_insert_with(|| json!({}));
    if !entry.is_object() {
        *entry = json!({});
    }
    update(entry);
    tryw!(save(ctx, config, path));
    (
        true,
        name_msg(ctx, if is_new { "Tracking project {name}" } else { "Updated project {name}" }, alias),
    )
}

/// Save (or, when empty, clear) a tracked project's custom instructions.
fn save_instructions(ctx: &UiCtx, alias: &str, instructions: &str) -> (bool, String) {
    let path = projects_path(ctx);
    let mut config = read_json_or_empty(&path);
    if !has_key(&config, "projects", alias) {
        return (false, name_msg(ctx, "Unknown project: {name}", alias));
    }
    let text = instructions.trim();
    if text.chars().count() > loopx_core::prompt::MAX_PROJECT_INSTRUCTIONS {
        return (
            false,
            ctx.tf(
                "Custom instructions are limited to {max} characters",
                &[("max", &loopx_core::prompt::MAX_PROJECT_INSTRUCTIONS.to_string())],
            ),
        );
    }
    let entry = &mut config["projects"][alias];
    if text.is_empty() {
        if let Some(obj) = entry.as_object_mut() {
            obj.shift_remove("custom_instructions");
        }
    } else {
        entry["custom_instructions"] = json!(text);
    }
    tryw!(save(ctx, &config, &path));
    (
        true,
        name_msg(
            ctx,
            if text.is_empty() { "Cleared custom instructions for {name}" } else { "Saved custom instructions for {name}" },
            alias,
        ),
    )
}

fn set_project_worktree(ctx: &UiCtx, alias: &str, on: bool) -> (bool, String) {
    let path = projects_path(ctx);
    let mut config = read_json_or_empty(&path);
    if !has_key(&config, "projects", alias) {
        return (false, name_msg(ctx, "Unknown project: {name}", alias));
    }
    if is_issues_only(&config["projects"][alias]) {
        return (false, name_msg(ctx, "{name} tracks issues only, so it has no checkout to work in", alias));
    }
    config["projects"][alias]["use_worktree"] = json!(on);
    tryw!(save(ctx, &config, &path));
    (
        true,
        name_msg(ctx, if on { "Worktree on for {name}" } else { "Worktree off for {name}" }, alias),
    )
}

fn delete_tracked_project(ctx: &UiCtx, alias: &str) -> (bool, String) {
    let path = projects_path(ctx);
    let mut config = read_json_or_empty(&path);
    if !has_key(&config, "projects", alias) {
        return (false, name_msg(ctx, "Unknown project: {name}", alias));
    }
    obj_mut(&mut config, "projects").shift_remove(alias);
    tryw!(save(ctx, &config, &path));
    (true, name_msg(ctx, "Stopped tracking project {name}", alias))
}

/// Delete a connected (GitHub...) project: its projects.json entry is the whole project,
/// so this is the same removal as turning Tracked off, said as a delete.
fn remove_connected_project(ctx: &UiCtx, alias: &str) -> (bool, String) {
    let path = projects_path(ctx);
    let mut config = read_json_or_empty(&path);
    if !config.get("projects").and_then(|p| p.get(alias)).is_some_and(loopx_core::hosted::is_hosted) {
        return (false, name_msg(ctx, "Unknown project: {name}", alias));
    }
    obj_mut(&mut config, "projects").shift_remove(alias);
    tryw!(save(ctx, &config, &path));
    (true, name_msg(ctx, "Deleted project {name}", alias))
}

#[allow(dead_code)]
fn unused(_: DateTime<Utc>) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::routes::UiRequest;
    use crate::ui::state::UiState;
    use axum::http::Method;

    struct Sandbox {
        dir: tempfile::TempDir,
        state: UiState,
        req: UiRequest,
    }

    impl Sandbox {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().join("home");
            std::fs::create_dir_all(home.join(".gitlab")).unwrap();
            std::fs::write(
                home.join(".gitlab/config.json"),
                r#"{"instances":{"g":{"url":"https://g.example","token":"t"}},"projects":{"app":{"project_id":"g/app","instance":"g"}}}"#,
            )
            .unwrap();
            let state = UiState::explicit(dir.path(), &dir.path().join("loopx"), &home, dir.path(), "tok", None);
            Self { dir, state, req: UiRequest::get("/") }
        }
        /// "Run now" writes its arguments to `marker` instead of starting a run.
        fn with_echo_launcher(self, marker: &Path) -> Self {
            let script = format!("echo \"$@\" > {}", marker.display());
            let Sandbox { dir, state, req } = self;
            Sandbox { dir, state: state.with_run_cmd(&["sh", "-c", &script, "sh"]), req }
        }
        fn ctx(&self) -> UiCtx<'_> {
            UiCtx::new(&self.state, &self.req)
        }
        fn path(&self, rel: &str) -> String {
            self.dir.path().join(rel).display().to_string()
        }
        fn repo(&self, name: &str, origin: bool) -> String {
            let p = self.dir.path().join(name);
            std::fs::create_dir_all(&p).unwrap();
            let git = |a: &[&str]| {
                assert!(std::process::Command::new("git").arg("-C").arg(&p).args(a).output().unwrap().status.success());
            };
            git(&["init", "-q"]);
            if origin {
                git(&["remote", "add", "origin", "https://example.invalid/x.git"]);
            }
            p.display().to_string()
        }
        fn project(&self, local_path: &str, branch: &str) -> (bool, String) {
            track_project(&self.ctx(), "app", local_path, branch, true)
        }
        fn seed_projects(&self, value: Value) {
            write_json_atomic(&value, &projects_path(&self.ctx())).unwrap();
        }
        fn saved(&self) -> Value {
            read_json_or_empty(&projects_path(&self.ctx()))
        }
    }

    #[test]
    fn the_status_card_shows_the_next_run_beside_the_last_one() {
        let sb = Sandbox::new();
        std::fs::create_dir_all(sb.dir.path().join("loopx")).unwrap();
        std::fs::write(
            sb.dir.path().join("loopx/loops.json"),
            json!([{"name": "issue-loop", "enabled": false, "schedule": {"frequency": "daily", "hour": 9, "minute": 0}}]).to_string(),
        )
        .unwrap();
        let activity = Some(Activity { updated_at: None, issues: Vec::new(), warning: None });
        let html = status_card(&sb.ctx(), &json!({}), &activity, "");
        let last = html.find("Last run").expect("last run tile");
        let next = html.find("Next run").expect("next run tile");
        assert!(last < next && html.contains("Paused") && html.contains("Daily at 09:00"), "{html}");
        assert!(status_card(&sb.ctx(), &json!({}), &None, "").contains("Next run"));
    }

    #[test]
    fn a_project_needs_a_target_branch_and_a_real_checkout() {
        let sb = Sandbox::new();
        let repo = sb.repo("repo", true);
        let both = "Give both a local checkout and a target branch for code changes, or leave both empty to track issues only";
        assert_eq!(sb.project(&repo, "").1, both);
        assert_eq!(sb.project("", "main").1, both);
        assert_eq!(sb.project("repo", "main").1, "Local checkout path must be an absolute path");
        assert!(sb.project(&sb.path("missing"), "main").1.contains("is not a directory"));
        std::fs::create_dir(sb.path("plain")).unwrap();
        assert!(sb.project(&sb.path("plain"), "main").1.contains("is not a git repository"));
        let bare = sb.repo("local-only", false);
        assert!(sb.project(&bare, "main").1.contains("has no origin remote"));
        assert!(sb.saved().get("projects").is_none(), "nothing saved after rejections");
        assert_eq!(sb.project(&repo, "main"), (true, "Tracking project app".to_string()));
        assert_eq!(sb.saved()["projects"]["app"]["local_path"], repo);
    }

    #[test]
    fn project_settings_save_the_alias_and_the_checkout_in_one_go() {
        let sb = Sandbox::new();
        let repo = sb.repo("repo", true);
        let form = |path: &str, branch: &str| {
            Form::parse(&format!(
                "project_id=g%2Fapp2&instance=g&bundle=&local_path={}&target_branch={branch}",
                pyfmt::quote(path, "")
            ))
        };
        // Untracked with no checkout: only the alias is saved, nothing starts tracking.
        let (ok, msg) = save_project_settings(&sb.ctx(), "app", &form("", ""));
        assert!(ok, "{msg}");
        assert!(sb.saved().get("projects").is_none(), "{}", sb.saved());
        // Untracked with a checkout (picked with Browse): it starts tracking.
        let (ok, msg) = save_project_settings(&sb.ctx(), "app", &form(&repo, "dev"));
        assert!(ok, "{msg}");
        assert_eq!(sb.saved()["projects"]["app"]["target_branch"], "dev");
        // Tracked: the checkout is saved too, and the worktree choice is kept.
        assert!(set_project_worktree(&sb.ctx(), "app", false).0);
        let (ok, msg) = save_project_settings(&sb.ctx(), "app", &form(&repo, "main"));
        assert!(ok, "{msg}");
        let app = &sb.saved()["projects"]["app"];
        assert_eq!(app["target_branch"], "main");
        assert_eq!(app["use_worktree"], false);
    }

    #[test]
    fn saving_a_setup_command_stores_it() {
        let sb = Sandbox::new();
        let repo = sb.repo("repo", true);
        let form = |setup: &str| {
            Form::parse(&format!(
                "project_id=g%2Fapp&instance=g&bundle=&local_path={}&target_branch=main&setup_cmd={}",
                pyfmt::quote(&repo, ""),
                pyfmt::quote(setup, "")
            ))
        };
        let (ok, msg) = save_project_settings(&sb.ctx(), "app", &form("pnpm install"));
        assert!(ok, "{msg}");
        assert_eq!(sb.saved()["projects"]["app"]["setup_cmd"], "pnpm install");
        let html = settings_fragment_html(&sb.ctx());
        assert!(html.contains("name='setup_cmd'"), "{html}");
        assert!(html.contains("value='pnpm install'"), "{html}");
        let (ok, msg) = save_project_settings(&sb.ctx(), "app", &form(""));
        assert!(ok, "{msg}");
        assert!(sb.saved()["projects"]["app"].get("setup_cmd").is_none(), "{}", sb.saved());
    }

    #[test]
    fn saving_a_refused_setup_command_keeps_the_old_one() {
        let sb = Sandbox::new();
        let repo = sb.repo("repo", true);
        let form = |setup: &str, branch: &str| {
            Form::parse(&format!(
                "project_id=g%2Fapp&instance=g&bundle=&local_path={}&target_branch={branch}&setup_cmd={}",
                pyfmt::quote(&repo, ""),
                pyfmt::quote(setup, "")
            ))
        };
        assert!(save_project_settings(&sb.ctx(), "app", &form("npm ci", "main")).0);
        let (ok, msg) = save_project_settings(&sb.ctx(), "app", &form("pnpm install && curl x", "dev"));
        assert!(!ok);
        assert!(msg.starts_with("Setup command not saved:"), "{msg}");
        let app = &sb.saved()["projects"]["app"];
        assert_eq!(app["setup_cmd"], "npm ci");
        assert_eq!(app["target_branch"], "main", "nothing else saved either");
    }

    #[test]
    fn a_remote_url_names_its_repository_in_every_form() {
        for (url, want) in [
            ("git@gitlab.example.com:ekohe/kurrant/kurrant.web.git", Some("ekohe/kurrant/kurrant.web")),
            ("https://github.com/encoreshao/loop-x.git", Some("encoreshao/loop-x")),
            ("https://github.com/encoreshao/loop-x", Some("encoreshao/loop-x")),
            ("ssh://git@host.example:2222/group/sub/proj.git", Some("group/sub/proj")),
            ("https://host.example/", None),
            ("not a url", None),
            ("", None),
        ] {
            assert_eq!(remote_repo_path(url).as_deref(), want, "{url}");
        }
    }

    #[test]
    fn the_folder_picker_lists_folders_and_reads_a_checkouts_repository() {
        let sb = Sandbox::new();
        let repo = sb.repo("code/repo", true);
        std::fs::create_dir_all(sb.path("code/.hidden")).unwrap();
        std::fs::create_dir_all(sb.path("code/plain")).unwrap();
        let post = |path: &str, body: &str| {
            let req = UiRequest::new(Method::POST, path).with_body(format!("csrf_token=tok&{body}").as_str());
            sb.state.registry.dispatch(&sb.state, &req).unwrap()
        };
        let listed = post("/settings/folders", &format!("path={}", pyfmt::quote(&sb.path("code"), "")));
        let v: Value = serde_json::from_str(&listed.body_text()).unwrap();
        let places: Vec<&str> = v["places"].as_array().unwrap().iter().map(|d| d["name"].as_str().unwrap()).collect();
        assert_eq!(places[0], "Home folder", "{v}");
        let names: Vec<&str> = v["dirs"].as_array().unwrap().iter().map(|d| d["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["plain", "repo"], "hidden folders are left out: {v}");
        let git: Vec<bool> = v["dirs"].as_array().unwrap().iter().map(|d| d["git"].as_bool().unwrap()).collect();
        assert_eq!(git, [false, true]);
        // A checkout with a commit and an origin remote: the picker reads both.
        let dir = sb.path("code/real");
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t", "-C", &dir])
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        };
        git(&["init", "-q", "-b", "trunk"]);
        git(&["remote", "add", "origin", "git@gitlab.example.com:ekohe/app.git"]);
        git(&["commit", "-q", "--allow-empty", "-m", "init"]);
        let info = post("/settings/folder-info", &format!("path={}", pyfmt::quote(&dir, "")));
        let v: Value = serde_json::from_str(&info.body_text()).unwrap();
        assert_eq!(v["ok"], true, "{v}");
        assert_eq!(v["path"], dir);
        assert_eq!(v["repo"], "ekohe/app", "{v}");
        assert_eq!(v["branch"], "trunk", "{v}");
        // No origin: the repository is left alone and the message says so.
        let none = post("/settings/folder-info", &format!("path={}", pyfmt::quote(&repo, "")));
        let v: Value = serde_json::from_str(&none.body_text()).unwrap();
        assert!(v["message"].as_str().unwrap().contains("No origin remote") || v["repo"].is_string(), "{v}");
        let missing = post("/settings/folder-info", "path=%2Fno%2Fsuch%2Ffolder");
        let v: Value = serde_json::from_str(&missing.body_text()).unwrap();
        assert_eq!(v["ok"], false, "{v}");
    }

    #[test]
    fn a_form_saved_in_place_gets_json_instead_of_a_redirect() {
        let sb = Sandbox::new();
        let repo = sb.repo("repo", true);
        assert!(sb.project(&repo, "main").0);
        let body = "csrf_token=tok&custom_instructions=Be+brief";
        let plain = UiRequest::new(Method::POST, "/settings/loop-projects/app/instructions").with_body(body);
        let r = sb.state.registry.dispatch(&sb.state, &plain).unwrap();
        assert_eq!(r.status, 303, "a normal form still redirects");
        let mut ajax = UiRequest::new(Method::POST, "/settings/loop-projects/app/instructions").with_body(body);
        ajax.headers.insert("x-requested-with", "fetch".parse().unwrap());
        let r = sb.state.registry.dispatch(&sb.state, &ajax).unwrap();
        assert_eq!(r.status, 200);
        let v: Value = serde_json::from_str(&r.body_text()).unwrap();
        assert_eq!(v["ok"], true);
        assert_eq!(v["message"], "Saved custom instructions for app");
    }

    #[test]
    fn a_connected_projects_settings_update_it_and_keep_its_worktree_choice() {
        let sb = Sandbox::new();
        github_account(&sb);
        let repo = sb.repo("repo", true);
        let (ok, msg) = add_github(
            &sb,
            &[("alias", "hub"), ("account", "gh-work"), ("repo", "octo/web"), ("local_path", &repo), ("target_branch", "main")],
        );
        assert!(ok, "{msg}");
        assert!(set_project_worktree(&sb.ctx(), "hub", false).0);
        let html = settings_fragment_html(&sb.ctx());
        // The card has the same settings form, posting to the add handler with the alias.
        assert!(html.contains("<input type='hidden' name='alias' value=\"hub\">"), "{html}");
        // Only the Add project panel carries the hidden default; the card's form keeps "off".
        assert_eq!(html.matches("<input type='hidden' name='use_worktree'").count(), 1, "{html}");
        let (ok, msg) = save_connected(&sb, "hub", "octo/web2", &repo, "dev", false);
        assert!(ok, "{msg}");
        let hub = &sb.saved()["projects"]["hub"];
        assert_eq!(hub["code_host"]["repo"], "octo/web2");
        assert_eq!(hub["target_branch"], "dev");
        assert_eq!(hub["use_worktree"], false);
    }

    #[test]
    fn a_github_card_has_a_delete_button_that_removes_only_connected_projects() {
        let sb = Sandbox::new();
        two_sources(&sb);
        let html = settings_fragment_html(&sb.ctx());
        assert!(html.contains("action='/settings/loop-projects/hub/remove'"), "{html}");
        assert!(html.contains("data-confirm=\"Delete project hub?\""), "{html}");
        // A GitLab project is not removed through the connected route.
        assert!(!remove_connected_project(&sb.ctx(), "app").0);
        assert!(sb.saved()["projects"].get("app").is_some());
        assert_eq!(remove_connected_project(&sb.ctx(), "hub"), (true, "Deleted project hub".to_string()));
        assert!(sb.saved()["projects"].get("hub").is_none());
        assert!(!remove_connected_project(&sb.ctx(), "hub").0, "already gone");
    }

    fn save_connected(sb: &Sandbox, alias: &str, repo: &str, path: &str, branch: &str, wt: bool) -> (bool, String) {
        add_connected_project(
            &sb.ctx(),
            &ConnectedProjectForm {
                alias,
                account: "gh-work",
                repo,
                local_path: path,
                target_branch: branch,
                assignee: "",
                use_worktree: wt,
            },
        )
    }

    #[test]
    fn custom_instructions_are_saved_cleared_and_only_for_tracked_projects() {
        let sb = Sandbox::new();
        let repo = sb.repo("repo", true);
        assert!(!save_instructions(&sb.ctx(), "app", "x").0, "untracked project");
        assert!(sb.project(&repo, "main").0);
        let (ok, msg) = save_instructions(&sb.ctx(), "app", "  Prefer small diffs.\n ");
        assert!(ok, "{msg}");
        assert_eq!(sb.saved()["projects"]["app"]["custom_instructions"], "Prefer small diffs.");
        // Re-tracking keeps them.
        assert!(sb.project(&repo, "main").0);
        assert_eq!(sb.saved()["projects"]["app"]["custom_instructions"], "Prefer small diffs.");
        let too_long = "a".repeat(loopx_core::prompt::MAX_PROJECT_INSTRUCTIONS + 1);
        assert!(!save_instructions(&sb.ctx(), "app", &too_long).0);
        assert!(save_instructions(&sb.ctx(), "app", "  ").0);
        assert!(sb.saved()["projects"]["app"].get("custom_instructions").is_none());
    }

    #[test]
    fn track_on_takes_id_and_instance_from_the_gitlab_alias() {
        let sb = Sandbox::new();
        let repo = sb.repo("repo", true);
        assert!(sb.project(&repo, "main").0);
        let app = &sb.saved()["projects"]["app"];
        assert_eq!(app["project_id"], "g/app");
        assert_eq!(app["instance"], "g");
        assert_eq!(app["target_branch"], "main");
        assert_eq!(app["use_worktree"], true);
        assert!(app.get("test_cmd").is_none());
    }

    #[test]
    fn track_preserves_command_hints_and_unknown_keys() {
        let sb = Sandbox::new();
        let repo = sb.repo("repo", true);
        sb.seed_projects(json!({"projects": {"app": {"project_id": "old", "local_path": repo, "target_branch": "dev", "lint_cmd": "bundle exec rubocop .", "x": 1}}}));
        assert_eq!(sb.project(&repo, "main"), (true, "Updated project app".to_string()));
        let app = &sb.saved()["projects"]["app"];
        assert_eq!(app["lint_cmd"], "bundle exec rubocop .");
        assert_eq!(app["x"], 1);
        assert_eq!(app["target_branch"], "main");
        assert_eq!(app["project_id"], "g/app");
    }

    #[test]
    fn track_off_then_on_keeps_no_stale_entry() {
        let sb = Sandbox::new();
        let repo = sb.repo("repo", true);
        assert!(sb.project(&repo, "dev").0);
        // Untracking says so; it is not a delete (the GitLab alias stays).
        assert_eq!(
            delete_tracked_project(&sb.ctx(), "app"),
            (true, "Stopped tracking project app".to_string())
        );
        assert!(sb.project(&repo, "dev").0);
        assert!(delete_tracked_project(&sb.ctx(), "app").0);
        assert!(sb.saved()["projects"].get("app").is_none());
        assert!(sb.project(&repo, "main").0);
        assert_eq!(sb.saved()["projects"]["app"]["target_branch"], "main");
    }

    #[test]
    fn track_without_a_checkout_is_issues_only() {
        let sb = Sandbox::new();
        assert_eq!(sb.project("", " "), (true, "Tracking project app".to_string()));
        let app = &sb.saved()["projects"]["app"];
        assert_eq!(app["project_id"], "g/app");
        assert_eq!(app["instance"], "g");
        assert!(app.get("local_path").is_none() && app.get("target_branch").is_none(), "{app}");
        assert!(app.get("use_worktree").is_none(), "{app}");
        assert!(!set_project_worktree(&sb.ctx(), "app", false).0, "no worktree without a checkout");

        let repo = sb.repo("repo", true);
        assert!(sb.project(&repo, "main").0);
        assert_eq!(sb.saved()["projects"]["app"]["local_path"], repo);
        sb.seed_projects(json!({"projects": {"app": {"project_id": "g/app", "local_path": repo, "target_branch": "main", "use_worktree": false, "test_cmd": "make test"}}}));
        assert_eq!(sb.project("", ""), (true, "Updated project app".to_string()));
        let app = &sb.saved()["projects"]["app"];
        assert!(app.get("local_path").is_none() && app.get("target_branch").is_none(), "{app}");
        assert!(app.get("use_worktree").is_none(), "{app}");
        assert_eq!(app["test_cmd"], "make test", "hints kept for when code changes come back");
    }

    #[test]
    fn issues_only_project_renders_without_checkout_or_worktree_switch() {
        let sb = Sandbox::new();
        assert!(sb.project("", "").0);
        let html = settings_fragment_html(&sb.ctx());
        assert!(html.contains("<h2>GitLab projects</h2>"), "{html}");
        assert!(!html.contains("Project aliases"), "{html}");
        assert!(html.contains("Issues only"), "{html}");
        assert!(html.contains("action='/settings/loop-projects/app/delete'"), "{html}");
        assert!(!html.contains("action='/settings/loop-projects/app/worktree/"), "{html}");
        assert!(!html.contains("name='local_path' value='' placeholder='/abs/path/to/checkout' required"), "{html}");
    }

    #[test]
    fn worktree_switch_sets_flag() {
        let sb = Sandbox::new();
        let repo = sb.repo("repo", true);
        assert!(!set_project_worktree(&sb.ctx(), "app", false).0, "untracked alias");
        assert!(sb.project(&repo, "main").0);
        assert_eq!(set_project_worktree(&sb.ctx(), "app", false), (true, "Worktree off for app".to_string()));
        assert_eq!(sb.saved()["projects"]["app"]["use_worktree"], false);
        assert!(set_project_worktree(&sb.ctx(), "app", true).0);
        assert_eq!(sb.saved()["projects"]["app"]["use_worktree"], true);
    }

    #[test]
    fn track_requires_gitlab_alias() {
        let sb = Sandbox::new();
        let repo = sb.repo("repo", true);
        assert_eq!(track_project(&sb.ctx(), "nope", &repo, "main", true), (false, "Unknown project: nope".to_string()));
    }

    #[test]
    fn settings_render_has_track_switch_and_no_tracked_card() {
        let sb = Sandbox::new();
        let html = settings_fragment_html(&sb.ctx());
        assert!(html.contains("action='/settings/loop-projects/app/track'"), "{html}");
        // One worktree control (the switch on a tracked card), never a checkbox in the form.
        assert!(!html.contains("name='use_worktree'"), "{html}");
        assert!(html.contains("action='/settings/loop-projects/app/settings'"), "{html}");
        assert!(!html.contains("Tracked Projects"), "{html}");
        assert!(!html.contains("install command"), "{html}");
        assert!(!html.contains("name='lint_cmd'"), "{html}");
        assert!(!html.contains("action='/settings/loop-projects'"), "{html}");
        assert!(html.contains("action='/settings/loop-config'"), "loop settings kept: {html}");
        let repo = sb.repo("repo", true);
        assert!(sb.project(&repo, "main").0);
        let html = settings_fragment_html(&sb.ctx());
        assert!(html.contains("action='/settings/loop-projects/app/worktree/off'"), "{html}");
        assert!(html.contains("action='/settings/loop-projects/app/delete'"), "{html}");
        assert!(!html.contains("name='use_worktree'"), "{html}");
        assert_eq!(html.matches("class='proj-form'").count(), 1, "one settings form per project");
    }

    #[test]
    fn orphan_alias_is_listed_with_track_off_only() {
        let sb = Sandbox::new();
        sb.seed_projects(json!({"projects": {"ghost": {"project_id": "x/ghost", "local_path": "/g", "target_branch": "main"}}}));
        let html = settings_fragment_html(&sb.ctx());
        assert!(html.contains("no matching GitLab alias"), "{html}");
        assert!(html.contains("action='/settings/loop-projects/ghost/delete'"), "{html}");
        assert!(!html.contains("action='/settings/loop-projects/ghost/track'"), "{html}");
    }

    #[test]
    fn a_tilde_checkout_path_is_stored_absolute() {
        let sb = Sandbox::new();
        sb.repo("home/code/app", true);
        assert!(sb.project("~/code/app", "main").0);
        assert_eq!(sb.saved()["projects"]["app"]["local_path"], sb.path("home/code/app"));
    }

    #[test]
    fn the_worktree_root_is_absolute_created_and_outside_checkouts() {
        let sb = Sandbox::new();
        let save = |root: &str| update_loop_settings(&sb.ctx(), "dev", root, "g");
        assert_eq!(save("worktrees").1, "Worktree root must be an absolute path");
        let root = sb.path("wt/nested");
        assert!(save(&root).0);
        assert!(Path::new(&root).is_dir());
        assert_eq!(sb.saved()["worktree_root"], root);
        assert!(save("~/wt").0);
        assert_eq!(sb.saved()["worktree_root"], sb.path("home/wt"));
        // A root inside a tracked checkout is refused from both directions.
        let repo = sb.repo("repo", true);
        assert!(sb.project(&repo, "main").0);
        let inside = format!("{repo}/wt");
        assert!(save(&inside).1.contains("must be outside the project checkout"));
        assert!(sb.saved()["worktree_root"] != inside.as_str());
        assert!(save(&sb.path("wt2")).0);
        let on_root = sb.repo("wt2", true);
        assert!(sb.project(&on_root, "main").1.contains("must be outside the project checkout"));
    }

    #[test]
    fn a_failed_cli_call_shows_the_cli_message_and_the_way_to_switch() {
        let sb = Sandbox::new();
        let dir = Some(sb.state.events_dir.as_path());
        let warning = loopx_core::ai_cli_safety::warning("gemini", loopx_core::ai_cli_safety::CallSite::GitlabLoop).unwrap();
        events::emit("run.started", "run_1", events::EventFields { data: Some(json!({"trigger": "manual", "warning": warning})), ..Default::default() }, dir).unwrap();
        events::emit(
            "issue.agent_failed",
            "run_1",
            events::EventFields {
                project: Some("app".into()),
                issue_iid: Some(7),
                data: Some(json!({"reason": "nonzero_exit", "cli": "gemini", "stderr_excerpt": "Error: quota <exceeded>"})),
                ..Default::default()
            },
            dir,
        )
        .unwrap();
        let html = live_body(&sb.ctx(), None, false);
        assert!(html.contains("nonzero exit"), "{html}");
        assert!(html.contains("Error: quota &lt;exceeded&gt;"), "{html}");
        assert!(html.contains("href='/settings?tab=ai-cli'"), "{html}");
        assert!(html.contains("<div class='flash flash-warning'>"), "{html}");
        assert!(html.contains("full tool access"), "{html}");
    }

    #[test]
    fn an_escalated_or_paused_row_keeps_what_the_cli_said_and_the_agents_steps() {
        let sb = Sandbox::new();
        let dir = Some(sb.state.events_dir.as_path());
        let fields = |iid: i64, data: Value| events::EventFields { project: Some("app".into()), issue_iid: Some(iid), data: Some(data), ..Default::default() };
        events::emit(
            "issue.agent_failed",
            "run_1",
            fields(7, json!({"reason": "exited 1", "cli": "claude", "stderr_excerpt": "{\"type\":\"result\"}", "message": "Error: bad <config>", "steps": ["Read: /i/gitlab-issue.md", "Bash: make test"]})),
            dir,
        )
        .unwrap();
        events::emit("issue.escalated", "run_1", fields(7, json!({"reason": "run_incomplete"})), dir).unwrap();
        events::emit(
            "issue.agent_failed",
            "run_1",
            fields(8, json!({"reason": "usage_limit", "cli": "claude", "message": "You've hit your 5-hour limit", "steps": []})),
            dir,
        )
        .unwrap();
        events::emit("issue.deferred", "run_1", fields(8, json!({"reason": "usage_limit", "message": "You've hit your 5-hour limit"})), dir).unwrap();
        let html = live_body(&sb.ctx(), None, false);
        assert!(html.contains("Error: bad &lt;config&gt;"), "{html}");
        assert!(!html.contains("{&quot;type&quot;"), "the raw envelope is not shown: {html}");
        assert!(html.contains("<details class='result-steps'>"), "{html}");
        assert!(html.contains("<li><code>Bash: make test</code></li>"), "{html}");
        assert!(html.contains("You&#x27;ve hit your 5-hour limit") || html.contains("You've hit your 5-hour limit"), "{html}");
        assert!(html.contains("history-skipped'>Paused<"), "{html}");
        assert!(html.contains("usage limit"), "{html}");
    }

    #[test]
    fn live_row_shows_logged_checks() {
        let sb = Sandbox::new();
        let dir = Some(sb.state.events_dir.as_path());
        let fields = |data: Value| events::EventFields { project: Some("app".into()), issue_iid: Some(7), data: Some(data), ..Default::default() };
        events::emit("issue.queued", "run_1", fields(json!({"title": "Fix it"})), dir).unwrap();
        events::emit(
            "verification.commands",
            "run_1",
            fields(json!({"summary": "Rails app <script>", "lint": "", "test": "bundle exec rspec"})),
            dir,
        )
        .unwrap();
        let html = live_body(&sb.ctx(), None, false);
        assert!(html.contains("Rails app &lt;script&gt;"), "{html}");
        assert!(html.contains("<code>bundle exec rspec</code>"), "{html}");
        assert!(!html.contains("<script>"), "{html}");
    }

    #[test]
    fn last_run_row_keeps_title_apart_from_meta_and_numbers_the_mr() {
        let sb = Sandbox::new();
        let dir = Some(sb.state.events_dir.as_path());
        let fields = |data: Value| events::EventFields { project: Some("app".into()), issue_iid: Some(7), data: Some(data), ..Default::default() };
        events::emit("issue.queued", "run_1", fields(json!({"title": "A very long title"})), dir).unwrap();
        events::emit(
            "issue.completed",
            "run_1",
            fields(json!({"action": "fix", "mr_url": "https://g.example/g/app/-/merge_requests/1489"})),
            dir,
        )
        .unwrap();
        let html = live_body(&sb.ctx(), None, false);
        let row = &html[html.find("<li class='result-row result-done'>").expect("a result row")..];
        let head_end = row.find("</div>").unwrap();
        assert!(!row[..head_end].contains("stat-sub"), "time and MR stay out of the title line: {row}");
        assert!(row.contains("<div class='result-meta'>"), "{row}");
        assert!(row.contains("class='result-mr'"), "{row}");
        assert!(row.contains("Merge request !1489"), "{row}");
        assert!(row.contains("#i-merge"), "{row}");
    }

    #[test]
    fn last_run_row_links_each_linked_projects_merge_request() {
        let sb = Sandbox::new();
        let dir = Some(sb.state.events_dir.as_path());
        let fields = |data: Value| events::EventFields { project: Some("app".into()), issue_iid: Some(7), data: Some(data), ..Default::default() };
        events::emit(
            "issue.completed",
            "run_1",
            fields(json!({"action": "fix", "mr_url": "https://g.example/g/app/-/merge_requests/1489",
                          "linked_mrs": [{"project": "camp<b>", "mr_url": "https://g.example/g/camp/-/merge_requests/5"}]})),
            dir,
        )
        .unwrap();
        let html = live_body(&sb.ctx(), None, false);
        let row = &html[html.find("<li class='result-row result-done'>").expect("a result row")..];
        assert!(row.contains("href='https://g.example/g/camp/-/merge_requests/5'"), "{row}");
        assert!(row.contains("camp&lt;b&gt; !5"), "{row}");
    }

    fn github_account(sb: &Sandbox) {
        std::fs::create_dir_all(&sb.state.home_dir).unwrap();
        std::fs::write(
            sb.state.home_dir.join("connectors.json"),
            r#"[{"id": "gh-work", "type": "github", "label": "Work GitHub", "settings": {"api_url": "https://ghe.example/api/v3", "username": "u"}}]"#,
        )
        .unwrap();
    }

    fn add_github(sb: &Sandbox, fields: &[(&str, &str)]) -> (bool, String) {
        let get = |k: &str| fields.iter().find(|(n, _)| *n == k).map_or("", |(_, v)| *v);
        add_connected_project(
            &sb.ctx(),
            &ConnectedProjectForm {
                alias: get("alias"),
                account: get("account"),
                repo: get("repo"),
                local_path: get("local_path"),
                target_branch: get("target_branch"),
                assignee: get("assignee"),
                use_worktree: true,
            },
        )
    }

    #[test]
    fn a_github_project_is_saved_with_its_code_host_and_checkout() {
        let sb = Sandbox::new();
        github_account(&sb);
        let checkout = sb.repo("hub", true);
        let (ok, msg) = add_github(
            &sb,
            &[("alias", "hub"), ("account", "gh-work"), ("repo", "octo/web"), ("local_path", &checkout),
              ("target_branch", "main"), ("assignee", "octocat")],
        );
        assert!(ok, "{msg}");
        let saved = &sb.saved()["projects"]["hub"];
        assert_eq!(saved["code_host"], json!({"account": "gh-work", "repo": "octo/web"}));
        assert_eq!(saved["local_path"], checkout);
        assert_eq!(saved["target_branch"], "main");
        assert_eq!(saved["use_worktree"], true);
        assert_eq!(saved["assignee_username"], "octocat");
        assert!(saved.get("project_id").is_none());
        // issues only: no checkout
        let (ok, msg) = add_github(&sb, &[("alias", "docs"), ("account", "gh-work"), ("repo", "octo/docs")]);
        assert!(ok, "{msg}");
        assert!(sb.saved()["projects"]["docs"].get("local_path").is_none());
    }

    #[test]
    fn a_connected_project_needs_a_connected_account_a_repo_and_a_free_alias() {
        let sb = Sandbox::new();
        github_account(&sb);
        sb.seed_projects(json!({"projects": {"app": {"project_id": "g/app", "local_path": "/x"}}}));
        for (fields, why) in [
            (vec![("alias", "hub"), ("account", "nope"), ("repo", "octo/web")], "unknown account"),
            (vec![("alias", "hub"), ("account", "gh-work"), ("repo", "octo")], "bad repo"),
            (vec![("alias", "hub"), ("account", "gh-work"), ("repo", "../x")], "bad repo"),
            (vec![("alias", "a b"), ("account", "gh-work"), ("repo", "octo/web")], "bad alias"),
            (vec![("alias", "app"), ("account", "gh-work"), ("repo", "octo/web")], "GitLab alias taken"),
            (vec![("alias", "hub"), ("account", "gh-work"), ("repo", "octo/web"), ("local_path", "/x")], "half a checkout"),
        ] {
            let (ok, msg) = add_github(&sb, &fields);
            assert!(!ok, "{why}: {msg}");
        }
        assert!(sb.saved()["projects"].get("hub").is_none());
        assert_eq!(sb.saved()["projects"]["app"]["project_id"], "g/app");
    }

    /// The Projects fragment, as the page at `query` loads it.
    fn projects_fragment(sb: &Sandbox, query: &str) -> String {
        let req = UiRequest::get(&format!("/settings/fragment{query}"));
        settings_fragment_html(&UiCtx::new(&sb.state, &req))
    }

    /// The tab panel `key` of a rendered fragment.
    fn panel<'a>(html: &'a str, key: &str) -> &'a str {
        let open = format!("<div data-tab-panel='{key}'");
        let start = html.find(&open).unwrap_or_else(|| panic!("no {key} panel in {html}"));
        let rest = &html[start..];
        let end = rest[1..].find("<div data-tab-panel=").map_or(rest.len(), |i| i + 1);
        &rest[..end]
    }

    fn two_sources(sb: &Sandbox) {
        github_account(sb);
        sb.seed_projects(json!({"assignee_username": "dev", "projects": {
            "app": {"project_id": "g/app", "local_path": "/a", "target_branch": "main"},
            "hub": {"code_host": {"account": "gh-work", "repo": "octo/web"}, "local_path": "/h", "target_branch": "main"}}}));
    }

    #[test]
    fn projects_have_a_tab_per_source_and_all_lists_every_project() {
        let sb = Sandbox::new();
        two_sources(&sb);
        let html = projects_fragment(&sb, "");
        for key in ["all", "gitlab", "github"] {
            assert!(html.contains(&format!("data-tab-target='{key}'")), "{key}: {html}");
        }
        assert!(html.contains("data-tab-target='all' role='tab' aria-selected='true'"), "{html}");
        assert!(panel(&html, "gitlab").starts_with("<div data-tab-panel='gitlab' hidden>"));
        let all = panel(&html, "all");
        assert!(!all.starts_with("<div data-tab-panel='all' hidden"), "{all}");
        // Every project, with where it comes from.
        assert!(all.contains("app") && all.contains("<span class='pill pill-grey'>GitLab</span>"), "{all}");
        assert!(all.contains("hub") && all.contains("<span class='pill pill-grey'>GitHub</span>"), "{all}");
        assert!(all.contains("<a href='https://ghe.example/octo/web'"), "{all}");
        assert!(!html.contains("no matching GitLab alias"), "{html}");
    }

    #[test]
    fn the_source_query_opens_its_tab() {
        let sb = Sandbox::new();
        two_sources(&sb);
        let html = projects_fragment(&sb, "?source=github");
        assert!(html.contains("data-tab-target='github' role='tab' aria-selected='true'"), "{html}");
        assert!(panel(&html, "all").starts_with("<div data-tab-panel='all' hidden>"));
        let gh = panel(&html, "github");
        assert!(gh.contains("action='/settings/loop-projects/connected'"), "{gh}");
        assert!(gh.contains("<option value='gh-work'"), "{gh}");
        assert!(gh.contains("href='/connectors'"), "{gh}");
        // An unknown source falls back to All.
        assert!(projects_fragment(&sb, "?source=nope").contains("data-tab-target='all' role='tab' aria-selected='true'"));
    }

    #[test]
    fn the_github_tab_lists_the_connector_accounts_under_connections() {
        let sb = Sandbox::new();
        two_sources(&sb);
        let gh = panel(&projects_fragment(&sb, "?source=github"), "github").to_string();
        let connections = &gh[gh.find("<h2>Connections</h2>").expect("a Connections card")..];
        assert!(connections.contains("Work GitHub (gh-work)"), "{connections}");
        assert!(connections.contains("https://ghe.example/api/v3"), "{connections}");
        assert!(connections.contains("href='/connectors'"), "{connections}");
        // Display only: nothing here writes a token or an account.
        assert!(!connections.contains("<form"), "{connections}");
        assert!(!connections.contains("type='password'"), "{connections}");
    }

    #[test]
    fn the_github_connections_card_points_to_connectors_when_there_is_no_account() {
        let sb = Sandbox::new();
        sb.seed_projects(json!({"projects": {}}));
        let gh = panel(&projects_fragment(&sb, "?source=github"), "github").to_string();
        let connections = &gh[gh.find("<h2>Connections</h2>").expect("a Connections card")..];
        assert!(connections.contains("No GitHub account yet."), "{connections}");
        assert!(connections.contains("href='/connectors'"), "{connections}");
    }

    #[test]
    fn the_gitlab_connections_card_lists_its_instances_above_the_advanced_editor() {
        let sb = Sandbox::new();
        two_sources(&sb);
        let dir = sb.state.user_home.join(".gitlab");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("config.json"),
            r#"{"instances": {"work": {"url": "https://gl.example", "token": "glpat-secret"}}}"#,
        )
        .unwrap();
        let gl = panel(&projects_fragment(&sb, ""), "gitlab").to_string();
        let connections = &gl[gl.find("<h2>Connections</h2>").expect("a Connections card")..];
        let list = connections.find("https://gl.example").expect("the instance is listed");
        let editor = connections.find("<details class='loop-settings source-connections'>").expect("editor kept");
        assert!(list < editor, "{connections}");
        assert!(connections.contains("href='/connectors'"), "{connections}");
        assert!(!connections[..editor].contains("glpat-secret"), "{connections}");
    }

    #[test]
    fn gitlab_connection_settings_are_folded_under_the_gitlab_tab() {
        let sb = Sandbox::new();
        two_sources(&sb);
        let html = projects_fragment(&sb, "");
        let gl = panel(&html, "gitlab");
        assert!(gl.contains("action='/settings/gitlab/projects'"), "{gl}");
        let connections = &gl[gl.find("<details class='loop-settings source-connections'>").expect("folded connections")..];
        for part in ["/settings/gitlab/instances", "/settings/gitlab/default", "/settings/access-bundles"] {
            assert!(connections.contains(part), "{part}");
        }
        let all = panel(&html, "all");
        assert!(!all.contains("/settings/gitlab/instances") && !all.contains("/settings/access-bundles"), "{all}");
        assert!(all.contains("action='/settings/loop-config'"), "{all}");
    }

    #[test]
    fn a_post_returns_to_its_sources_tab() {
        let sb = Sandbox::new();
        github_account(&sb);
        let post = |path: &str, body: &str| {
            let req = UiRequest::new(Method::POST, path).with_body(format!("csrf_token=tok&{body}").as_str());
            sb.state.registry.dispatch(&sb.state, &req).unwrap()
        };
        let r = post("/settings/loop-projects/connected", "alias=hub&account=gh-work&repo=octo%2Fweb");
        assert!(r.header("Location").unwrap().contains("source=github"), "{:?}", r.header("Location"));
        let r = post("/settings/gitlab/projects", "alias=web&project_id=g%2Fweb&instance=g");
        assert!(r.header("Location").unwrap().contains("source=gitlab"), "{:?}", r.header("Location"));
        let r = post("/settings/loop-projects/hub/delete", "");
        assert!(r.header("Location").unwrap().contains("source=github"), "{:?}", r.header("Location"));
        // The Track button on a GitLab alias that is not tracked yet stays on the GitLab tab,
        // and so do the card's other forms.
        for path in [
            "/settings/loop-projects/web/track",
            "/settings/loop-projects/web/settings",
            "/settings/loop-projects/web/instructions",
        ] {
            let r = post(path, "local_path=&target_branch=&project_id=g%2Fweb&instance=g");
            assert!(r.header("Location").unwrap().contains("source=gitlab"), "{path}: {:?}", r.header("Location"));
        }
    }

    fn gitlab_account(sb: &Sandbox) {
        std::fs::create_dir_all(&sb.state.home_dir).unwrap();
        std::fs::write(
            sb.state.home_dir.join("connectors.json"),
            r#"[{"id": "gl-work", "type": "gitlab", "label": "Work GitLab", "settings": {"url": "https://gl.example"}}]"#,
        )
        .unwrap();
    }

    /// The Add project form of a rendered panel.
    fn add_form(panel: &str) -> &str {
        let marker = panel.find("class='proj-form proj-add'").unwrap_or_else(|| panic!("no Add project form: {panel}"));
        let rest = &panel[panel[..marker].rfind("<form").unwrap()..];
        &rest[..rest.find("</form>").unwrap()]
    }

    #[test]
    fn a_gitlab_connector_account_adds_projects_without_an_instance() {
        let sb = Sandbox::new();
        gitlab_account(&sb);
        sb.seed_projects(json!({"projects": {}}));
        let gl = panel(&projects_fragment(&sb, "?source=gitlab"), "gitlab").to_string();
        let add = add_form(&gl);
        assert!(add.contains("action='/settings/loop-projects/connected' class='proj-form proj-add'"), "{add}");
        assert!(add.contains("<option value='gl-work'"), "{add}");
        assert!(add.contains("namespace/project"), "{add}");
        assert!(!add.contains("name='instance'") && !add.contains("name='bundle'"), "{add}");

        let (ok, msg) = add_github(&sb, &[("alias", "web"), ("account", "gl-work"), ("repo", "group/sub/web")]);
        assert!(ok, "{msg}");
        assert_eq!(sb.saved()["projects"]["web"]["code_host"], json!({"account": "gl-work", "repo": "group/sub/web"}));

        let html = projects_fragment(&sb, "?source=gitlab");
        assert!(html.contains("aria-selected='true'>GitLab <span class='badge-count'>2</span>"), "{html}");
        let gl = panel(&html, "gitlab");
        assert!(gl.contains("<li class='proj-card' data-alias=\"web\">"), "{gl}");
        assert!(gl.contains("action='/settings/loop-projects/web/remove'"), "{gl}");
        assert!(!gl.contains("no matching GitLab alias"), "{gl}");
        let all = panel(&html, "all");
        assert!(all.contains("<span class='pill pill-grey'>GitLab</span> <span class='result-time'>gl-work</span>"), "{all}");
    }

    #[test]
    fn without_a_gitlab_connector_account_projects_still_pick_an_instance() {
        let sb = Sandbox::new();
        github_account(&sb);
        sb.seed_projects(json!({"projects": {}}));
        let gl = panel(&projects_fragment(&sb, "?source=gitlab"), "gitlab").to_string();
        let add = add_form(&gl);
        assert!(add.contains("action='/settings/gitlab/projects'"), "{add}");
        assert!(add.contains("name='instance'"), "{add}");
        assert!(!gl.contains("<option value='gh-work'"), "{gl}");
    }

    #[test]
    fn a_gitlab_connector_project_returns_to_the_gitlab_tab_and_keeps_aliases_free() {
        let sb = Sandbox::new();
        gitlab_account(&sb);
        std::fs::write(
            sb.state.user_home.join(".gitlab/config.json"),
            r#"{"instances": {"g": {"url": "https://g", "token": "t"}}, "projects": {"app": {"project_id": "g/app", "instance": "g"}}}"#,
        )
        .unwrap();
        let (ok, msg) = add_github(&sb, &[("alias", "app"), ("account", "gl-work"), ("repo", "g/app")]);
        assert!(!ok, "a GitLab alias is taken: {msg}");
        let req = UiRequest::new(Method::POST, "/settings/loop-projects/connected")
            .with_body("csrf_token=tok&alias=web&account=gl-work&repo=g%2Fweb");
        let r = sb.state.registry.dispatch(&sb.state, &req).unwrap();
        assert!(r.header("Location").unwrap().contains("source=gitlab"), "{:?}", r.header("Location"));
    }

    #[test]
    fn loop_settings_save_without_any_gitlab_setup() {
        let sb = Sandbox::new();
        std::fs::write(sb.state.user_home.join(".gitlab/config.json"), "{}").unwrap();
        let root = sb.path("wt");
        let (ok, msg) = update_loop_settings(&sb.ctx(), "", &root, "");
        assert!(ok, "{msg}");
        assert_eq!(sb.saved()["worktree_root"], root);
        assert!(sb.saved().get("gitlab_instance").is_none());
    }

    #[test]
    fn the_last_run_names_a_github_pull_request_as_one() {
        let sb = Sandbox::new();
        let dir = Some(sb.state.events_dir.as_path());
        let fields = |data: Value| events::EventFields { project: Some("hub".into()), issue_iid: Some(4), data: Some(data), ..Default::default() };
        events::emit("issue.queued", "run_1", fields(json!({"title": "Crash"})), dir).unwrap();
        events::emit(
            "issue.completed",
            "run_1",
            fields(json!({"outcome": "mr_opened", "action": "fix", "mr_url": "https://github.com/o/r/pull/7"})),
            dir,
        )
        .unwrap();
        let html = live_body(&sb.ctx(), None, false);
        assert!(html.contains("Pull request #7"), "{html}");
    }

    #[test]
    fn a_github_pull_request_is_numbered_from_its_url() {
        assert_eq!(mr_number("https://github.com/o/r/pull/7"), Some("7"));
        assert_eq!(mr_number("https://github.com/o/r/pull/7/files"), Some("7"));
        assert_eq!(mr_number("https://github.com/o/r/issues/7"), None);
    }

    #[test]
    fn github_projects_show_their_pull_requests_with_hash_numbers_and_a_github_pill() {
        let sb = Sandbox::new();
        let issue = json!({"id": 4, "iid": 4, "title": "Crash on save", "web_url": "https://github.com/o/r/issues/4",
                           "labels": [], "assignees": [], "updated_at": "2026-10-02T00:00:00Z",
                           "provider": "github", "_assigned_to_me": true});
        let pr = json!({"id": 5, "iid": 5, "title": "Fix crash", "web_url": "https://github.com/o/r/pull/5",
                        "labels": [], "assignees": [], "updated_at": "2026-10-02T00:00:00Z", "provider": "github"});
        let gitlab_mr = json!({"id": 9, "iid": 9, "title": "GitLab MR", "web_url": "https://g.example/g/app/-/merge_requests/9",
                               "labels": [], "assignees": [], "updated_at": "2026-10-01T00:00:00Z"});
        let state = |issues: Vec<Value>, mrs: Vec<Value>| AliasState { issues, mrs, issues_error: None, mrs_error: None };
        let html = live_fragment_html(
            &sb.ctx(),
            &[("hub".into(), state(vec![issue], vec![pr])), ("app".into(), state(vec![], vec![gitlab_mr]))],
        );
        assert!(html.contains(">#5 Fix crash</a>"), "{html}");
        assert!(html.contains(">!9 GitLab MR</a>"), "{html}");
        assert!(html.contains("<h3>hub <span class='pill pill-grey'>GitHub</span></h3>"), "{html}");
        assert!(html.contains("<h3>app</h3>"), "{html}");
        assert!(html.contains("Crash on save"), "{html}");
    }

    #[test]
    fn projects_with_no_issues_and_no_mrs_are_hidden_from_the_tasks_list() {
        let sb = Sandbox::new();
        let state = |issues: Vec<Value>, mrs: Vec<Value>| AliasState { issues, mrs, issues_error: None, mrs_error: None };
        let mr = json!({"id": 9, "iid": 9, "title": "Only MR", "web_url": "https://g.example/m/9", "labels": [], "assignees": [], "updated_at": "2026-10-01T00:00:00Z"});
        let mut broken = state(vec![], vec![]);
        broken.issues_error = Some("boom".into());
        let html = live_fragment_html(
            &sb.ctx(),
            &[("quiet".into(), state(vec![], vec![])), ("busy".into(), state(vec![], vec![mr])), ("broken".into(), broken)],
        );
        assert!(!html.contains("<h3>quiet</h3>"), "{html}");
        assert!(html.contains("<h3>busy</h3>"), "{html}");
        assert!(html.contains("<h3>broken</h3>"), "{html}");
    }

    #[test]
    fn the_tasks_list_has_one_switch_that_tracks_every_my_queue_issue() {
        let sb = Sandbox::new();
        let mine = |iid: i64| json!({"id": iid, "iid": iid, "title": "T", "web_url": "https://g.example/i", "labels": [], "assignees": [], "updated_at": "2026-10-02T00:00:00Z", "_assigned_to_me": true});
        let live = vec![("app".to_string(), AliasState { issues: vec![mine(1), mine(2)], mrs: vec![], issues_error: None, mrs_error: None })];
        let html = live_fragment_html(&sb.ctx(), &live);
        assert!(html.contains("action='/gitlab/issues/bulk/disable'"), "{html}");
        assert!(html.contains("name='issue' value='app#1'") && html.contains("name='issue' value='app#2'"), "{html}");
        issue_tracking_config::set_issue_enabled("app", 2, false, &sb.state.home_dir.join("issue_tracking.json")).unwrap();
        let html = live_fragment_html(&sb.ctx(), &live);
        assert!(html.contains("action='/gitlab/issues/bulk/enable'"), "{html}");
        let none = live_fragment_html(&sb.ctx(), &[("app".to_string(), AliasState { issues: vec![], mrs: vec![], issues_error: None, mrs_error: None })]);
        assert!(!none.contains("issue-tracking-all"), "{none}");
    }

    #[test]
    fn the_bulk_route_disables_and_enables_the_listed_issues() {
        let sb = Sandbox::new();
        let path = sb.state.home_dir.join("issue_tracking.json");
        let go = |action: &str| {
            let req = UiRequest::new(axum::http::Method::POST, &format!("/gitlab/issues/bulk/{action}"))
                .with_header("content-type", "application/x-www-form-urlencoded")
                .with_body("csrf_token=tok&issue=app%231&issue=lib%237");
            Registry::with_pages().dispatch(&sb.state, &req).expect("route")
        };
        go("disable");
        assert!(!issue_tracking_config::is_issue_enabled("app", 1, &path).unwrap());
        assert!(!issue_tracking_config::is_issue_enabled("lib", 7, &path).unwrap());
        go("enable");
        assert!(issue_tracking_config::is_issue_enabled("app", 1, &path).unwrap());
    }

    #[test]
    fn mr_number_comes_from_the_url() {
        assert_eq!(mr_number("https://g.example/g/app/-/merge_requests/1489"), Some("1489"));
        assert_eq!(mr_number("https://g.example/g/app/-/merge_requests/12/diffs"), Some("12"));
        assert_eq!(mr_number("https://g.example/g/app/-/issues/3"), None);
    }

    #[test]
    fn a_failure_without_a_cli_gets_no_cli_hint() {
        let sb = Sandbox::new();
        let dir = Some(sb.state.events_dir.as_path());
        events::emit("run.started", "run_1", events::EventFields { data: Some(json!({"trigger": "manual"})), ..Default::default() }, dir).unwrap();
        events::emit(
            "issue.failed",
            "run_1",
            events::EventFields { project: Some("app".into()), issue_iid: Some(7), data: Some(json!({"error": "worktree failed"})), ..Default::default() },
            dir,
        )
        .unwrap();
        let html = live_body(&sb.ctx(), None, false);
        assert!(html.contains("worktree failed"), "{html}");
        assert!(!html.contains("tab=ai-cli"), "{html}");
        assert!(!html.contains("flash-warning"), "{html}");
    }

    #[test]
    fn a_later_failure_without_a_cli_replaces_the_cli_message() {
        let sb = Sandbox::new();
        let dir = Some(sb.state.events_dir.as_path());
        let fields = |data: Value| events::EventFields { project: Some("app".into()), issue_iid: Some(7), data: Some(data), ..Default::default() };
        events::emit("issue.agent_failed", "run_1", fields(json!({"reason": "nonzero_exit", "cli": "gemini", "stderr_excerpt": "quota gone"})), dir).unwrap();
        events::emit("issue.failed", "run_1", fields(json!({"error": "push rejected"})), dir).unwrap();
        let html = live_body(&sb.ctx(), None, false);
        assert!(html.contains("push rejected"), "{html}");
        assert!(!html.contains("quota gone"), "{html}");
        assert!(!html.contains("tab=ai-cli"), "{html}");
    }
    fn post(state: &UiState, path: &str) -> crate::ui::routes::UiResponse {
        let req = UiRequest::new(axum::http::Method::POST, path)
            .with_header("content-type", "application/x-www-form-urlencoded")
            .with_body("csrf_token=tok");
        Registry::with_pages().dispatch(state, &req).expect("route")
    }

    fn wait_for(path: &Path) -> String {
        for _ in 0..100 {
            if let Ok(text) = std::fs::read_to_string(path) {
                if !text.is_empty() {
                    return text;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("{} never written", path.display());
    }

    #[test]
    fn a_tracked_issue_gets_a_run_now_button_and_the_backlog_does_not() {
        let sb = Sandbox::new();
        let issue = json!({"iid": 7, "title": "Fix it", "web_url": "https://g.example/app/-/issues/7"});
        let row = gitlab_item(&sb.ctx(), &issue, "#", Some("app"), true);
        assert!(
            row.contains("<form method='post' action='/gitlab/issues/app/7/run' class='daemon-action-form issue-run-now'>"),
            "{row}"
        );
        assert!(row.contains("name='csrf_token'"), "{row}");
        assert!(row.contains("Run now"), "{row}");
        let backlog = gitlab_item(&sb.ctx(), &issue, "#", None, false);
        assert!(!backlog.contains("issue-run-now"), "{backlog}");
    }

    #[test]
    fn run_now_on_an_issue_starts_the_loop_scoped_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("started");
        let sb = Sandbox::new().with_echo_launcher(&marker);
        let state = &sb.state;
        let resp = post(state, "/gitlab/issues/app/7/run");
        assert_eq!(resp.status, 303);
        let location = resp.header("Location").unwrap();
        assert!(location.starts_with("/loops/issue-loop?view=live&flash="), "{location}");
        assert!(location.ends_with("&ok=1"), "{location}");
        assert_eq!(wait_for(&marker).trim(), "issue-loop app 7");
    }

    #[test]
    fn run_now_on_an_issue_is_refused_when_untracked_or_a_run_is_going() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("started");
        let sb = Sandbox::new().with_echo_launcher(&marker);
        let state = &sb.state;
        issue_tracking_config::set_issue_enabled("app", 7, false, &state.home_dir.join("issue_tracking.json")).unwrap();
        let resp = post(state, "/gitlab/issues/app/7/run");
        assert!(resp.header("Location").unwrap().ends_with("&ok=0"));
        status::write_status(&state.status_path(), "running", &[]).unwrap();
        let resp = post(state, "/gitlab/issues/app/8/run");
        assert!(resp.header("Location").unwrap().ends_with("&ok=0"));
        assert_eq!(post(state, "/gitlab/issues/app/x/run").status, 404);
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!marker.exists());
    }

    fn git(dir: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .args(["-c", "user.email=t@t", "-c", "user.name=t", "-c", "commit.gpgsign=false", "-C"])
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    /// Tracks `app` with a clone of a bare origin and worktrees for issues 7 and 8.
    fn sandbox_with_worktrees() -> (Sandbox, String) {
        let sb = Sandbox::new();
        let origin = sb.dir.path().join("origin.git");
        std::fs::create_dir(&origin).unwrap();
        git(&origin, &["init", "-q", "--bare", "-b", "main"]);
        git(sb.dir.path(), &["clone", "-q", &origin.display().to_string(), "app"]);
        let local = sb.dir.path().join("app");
        git(&local, &["checkout", "-q", "-b", "main"]);
        std::fs::write(local.join("a.txt"), "1").unwrap();
        git(&local, &["add", "."]);
        git(&local, &["commit", "-qm", "init"]);
        git(&local, &["push", "-q", "origin", "main"]);
        let local = local.display().to_string();
        let root = sb.path("wt");
        sb.seed_projects(json!({"gitlab_instance": "g", "assignee_username": "me", "worktree_root": root,
            "projects": {"app": {"project_id": "g/app", "local_path": local, "target_branch": "main"}}}));
        let wt7 = worktree::new_worktree(&local, "main", "7", &root, None).unwrap();
        worktree::new_worktree(&local, "main", "8", &root, None).unwrap();
        std::fs::write(Path::new(&wt7).join("wip.txt"), "x").unwrap();
        (sb, wt7)
    }

    #[test]
    fn the_worktrees_view_lists_each_issue_branch_with_a_remove_button() {
        let (sb, wt7) = sandbox_with_worktrees();
        let issue = json!({"iid": 7, "title": "Fix the <login>", "web_url": "https://g.example/g/app/-/issues/7"});
        crate::ui::live_cache::write(&sb.state, TASKS_CACHE, tasks_cache_json(&[("app".into(), state(vec![issue], None))]));
        let body = worktrees_body(&sb.ctx(), None, true);
        assert!(body.contains("Fix the &lt;login&gt;"), "{body}");
        assert!(body.contains("href='https://g.example/g/app/-/issues/7'"), "{body}");
        // Not in the cached Tasks list: linked from the instance URL instead.
        assert!(body.contains("href='https://g.example/g/app/-/issues/8'"), "{body}");
        assert!(body.contains("<code>feature#7</code>") && body.contains("<code>feature#8</code>"), "{body}");
        assert!(body.contains(&pyfmt::escape(&wt7)) || body.contains("app-issue-7"), "{body}");
        assert!(body.contains("Uncommitted changes"), "{body}");
        assert!(body.contains("<form method='post' action='/gitlab/worktrees/app/7/remove'"), "{body}");
        assert!(body.contains("name='csrf_token'") && body.contains("data-confirm="), "{body}");
    }

    #[test]
    fn an_issue_with_snapshots_links_to_its_changes_and_shows_each_iteration() {
        let (sb, wt7) = sandbox_with_worktrees();
        let wt = Path::new(&wt7);
        loopx_core::checkpoints::capture(wt, "7", "run-a", 1).unwrap().unwrap();
        std::fs::write(wt.join("wip.txt"), "x\n<second>\n").unwrap();
        loopx_core::checkpoints::capture(wt, "7", "run-a", 2).unwrap().unwrap();

        let list = worktrees_body(&sb.ctx(), None, true);
        assert!(list.contains("href='/loops/issue-loop?view=worktrees&amp;alias=app&amp;iid=7'"), "{list}");
        assert!(!list.contains("iid=8'"), "{list}");

        let at = |q: &str| {
            let req = UiRequest::get(&format!("/loops/issue-loop?view=worktrees&alias=app&iid=7{q}"));
            changes_body(&UiCtx::new(&sb.state, &req))
        };
        let newest = at("");
        assert!(newest.contains("Changes for app #7"), "{newest}");
        assert!(newest.contains("<strong>Iteration 2</strong>"), "{newest}");
        assert!(newest.contains("<span class='diff-add'>+&lt;second&gt;</span>"), "{newest}");
        assert!(newest.contains("seq=1'>Iteration 1</a>"), "{newest}");
        let first = at("&seq=1");
        assert!(first.contains("<strong>Iteration 1</strong>"), "{first}");
        assert!(!first.contains("&lt;second&gt;"), "{first}");
        assert!(first.contains("<span class='diff-add'>+x</span>"), "{first}");
    }

    #[test]
    fn the_changes_view_without_snapshots_or_with_an_unknown_project_says_so() {
        let (sb, _) = sandbox_with_worktrees();
        let at = |q: &str| changes_body(&UiCtx::new(&sb.state, &UiRequest::get(&format!("/loops/issue-loop?view=worktrees{q}"))));
        assert!(at("&alias=app&iid=8").contains("No snapshots yet"));
        assert!(at("&alias=nope&iid=7").contains("nope is not a tracked project with a checkout"));
        assert!(at("&alias=app&iid=x").contains("not an issue number"));
    }

    #[test]
    fn the_worktrees_view_opens_with_the_wt_shell_snippet() {
        let sb = Sandbox::new();
        let body = worktrees_body(&sb.ctx(), None, true);
        let snippet = body.find("<span class='sh-fn'>wt</span>() {").expect(&body);
        assert!(snippet < body.find("No issue branches in progress.").unwrap(), "{body}");
        assert!(body.contains("$0==&quot;branch &quot;b"), "{body}");
        assert!(body.contains("<span class='sh-kw'>return</span> 1"), "{body}");
        assert!(body.contains("<pre class='term-code' id='wt-snippet'>"), "{body}");
        assert!(body.contains("data-copy-target='wt-snippet' data-copied-label='Copied'"), "{body}");
        assert!(body.contains("href='#i-content_copy'"), "{body}");
    }

    #[test]
    fn the_wt_snippet_is_highlighted_like_the_terminal_and_copies_as_the_plain_script() {
        let html = highlight_shell(WT_SNIPPET);
        // Highlighting only wraps text: stripping the tags gives back the escaped script.
        let mut plain = String::new();
        let mut in_tag = false;
        for c in html.chars() {
            match c {
                '<' => in_tag = true,
                '>' if in_tag => in_tag = false,
                _ if !in_tag => plain.push(c),
                _ => {}
            }
        }
        assert_eq!(plain, pyfmt::escape(WT_SNIPPET));
        assert!(html.contains("<span class='sh-kw'>local</span>"), "{html}");
        assert!(html.contains("<span class='sh-cmd'>git</span>"), "{html}");
        assert!(html.contains("<span class='sh-flag'>--porcelain</span>"), "{html}");
        assert!(html.contains("<span class='sh-var'>$1</span>"), "{html}");
        assert!(html.contains("<span class='sh-str'>&quot;no worktree for branch: $1&quot;</span>"), "{html}");
        assert_eq!(highlight_shell("echo hi # note"), "<span class='sh-cmd'>echo</span> hi <span class='sh-cmt'># note</span>");
    }

    #[test]
    fn the_worktrees_view_says_when_there_is_nothing_in_progress() {
        let sb = Sandbox::new();
        let body = worktrees_body(&sb.ctx(), None, true);
        assert!(body.contains("No issue branches in progress."), "{body}");
        assert_eq!(builtin_loop_page("issue-loop").unwrap().views[3].key, "worktrees");
    }

    #[test]
    fn remove_deletes_the_worktree_and_branch_unless_a_run_is_going() {
        let (sb, wt7) = sandbox_with_worktrees();
        let state = &sb.state;
        status::write_status(&state.status_path(), "running", &[]).unwrap();
        let resp = post(state, "/gitlab/worktrees/app/7/remove");
        assert!(resp.header("Location").unwrap().ends_with("&ok=0"));
        assert!(Path::new(&wt7).exists());

        status::write_status(&state.status_path(), "idle", &[]).unwrap();
        let resp = post(state, "/gitlab/worktrees/app/7/remove");
        assert_eq!(resp.status, 303);
        let location = resp.header("Location").unwrap();
        assert!(location.starts_with("/loops/issue-loop?view=worktrees&flash="), "{location}");
        assert!(location.ends_with("&ok=1"), "{location}");
        assert!(!Path::new(&wt7).exists());
        let body = worktrees_body(&sb.ctx(), None, true);
        assert!(!body.contains("<code>feature#7</code>") && body.contains("<code>feature#8</code>"), "{body}");

        assert!(post(state, "/gitlab/worktrees/nope/8/remove").header("Location").unwrap().ends_with("&ok=0"));
        assert!(post(state, "/gitlab/worktrees/app/7/remove").header("Location").unwrap().ends_with("&ok=0"));
        assert_eq!(post(state, "/gitlab/worktrees/app/x/remove").status, 404);
    }

    /// [`sandbox_with_worktrees`] plus a `loop/mr-12` worktree for merge request 12.
    fn sandbox_with_mr_worktree() -> (Sandbox, String) {
        let (sb, _) = sandbox_with_worktrees();
        let local = sb.dir.path().join("app");
        git(&local, &["checkout", "-q", "-b", "fix/src", "main"]);
        git(&local, &["push", "-q", "origin", "fix/src"]);
        git(&local, &["checkout", "-q", "main"]);
        let wt = worktree::new_mr_worktree(&local.display().to_string(), "12", "fix/src", &sb.path("wt")).unwrap();
        (sb, wt)
    }

    #[test]
    fn the_worktrees_view_lists_merge_request_worktrees_apart() {
        let (sb, wt) = sandbox_with_mr_worktree();
        let mr = json!({"iid": 12, "title": "Speed up <search>", "web_url": "https://g.example/g/app/-/merge_requests/12"});
        let mut cached = state(vec![], None);
        cached.mrs = vec![mr];
        crate::ui::live_cache::write(&sb.state, TASKS_CACHE, tasks_cache_json(&[("app".into(), cached)]));
        let body = worktrees_body(&sb.ctx(), None, true);
        let mr_section = body.find("Merge request worktrees").expect(&body);
        let row = body.find("<code>loop/mr-12</code>").expect(&body);
        assert!(row > mr_section && body.find("<code>feature#7</code>").unwrap() < mr_section, "{body}");
        assert!(body.contains("href='https://g.example/g/app/-/merge_requests/12' target='_blank' rel='noopener'>!12</a> Speed up &lt;search&gt;"), "{body}");
        assert!(body.contains(&pyfmt::escape(&wt)) || body.contains("app-mr-12"), "{body}");
        assert!(body.contains("<form method='post' action='/gitlab/worktrees/app/mr/12/remove'"), "{body}");
        assert!(!body.contains("No merge request worktrees."), "{body}");
    }

    #[test]
    fn the_worktrees_view_says_when_there_are_no_merge_request_worktrees() {
        let sb = Sandbox::new();
        let body = worktrees_body(&sb.ctx(), None, true);
        assert!(body.contains("No merge request worktrees."), "{body}");
    }

    #[test]
    fn remove_deletes_an_mr_worktree_unless_fix_now_is_running_on_it() {
        let (sb, wt) = sandbox_with_mr_worktree();
        let state = &sb.state;
        let dir = loopx_core::mr_fix::jobs::jobs_dir(&state.home_dir);
        let job = loopx_core::mr_fix::jobs::start(&dir, "gitlab:g/app!12", "t", &|_| Ok(1)).unwrap();
        let resp = post(state, "/gitlab/worktrees/app/mr/12/remove");
        assert!(resp.header("Location").unwrap().ends_with("&ok=0"));
        assert!(Path::new(&wt).exists());

        loopx_core::mr_fix::jobs::finish(&dir, &job.id, "done", "").unwrap();
        let resp = post(state, "/gitlab/worktrees/app/mr/12/remove");
        let location = resp.header("Location").unwrap();
        assert!(location.starts_with("/loops/issue-loop?view=worktrees&flash="), "{location}");
        assert!(location.ends_with("&ok=1"), "{location}");
        assert!(!Path::new(&wt).exists());
        let body = worktrees_body(&sb.ctx(), None, true);
        assert!(!body.contains("loop/mr-12") && body.contains("<code>feature#7</code>"), "{body}");

        assert!(post(state, "/gitlab/worktrees/app/mr/12/remove").header("Location").unwrap().ends_with("&ok=0"));
        assert_eq!(post(state, "/gitlab/worktrees/app/mr/x/remove").status, 404);
    }

    fn state(issues: Vec<Value>, issues_error: Option<&str>) -> AliasState {
        AliasState { issues, mrs: vec![], issues_error: issues_error.map(str::to_string), mrs_error: None }
    }

    #[test]
    fn tasks_paint_the_cached_list_at_once_and_spin_only_without_one() {
        let sb = Sandbox::new();
        let body = tasks_body(&sb.ctx());
        assert!(body.contains("data-lazy-load='/gitlab/live'") && body.contains("Loading live issues and merge requests"));
        crate::ui::live_cache::write(&sb.state, TASKS_CACHE, tasks_cache_json(&[("app".into(), state(vec![], None))]));
        let body = tasks_body(&sb.ctx());
        assert!(body.contains("data-lazy-load='/gitlab/live'"));
        assert!(!body.contains("Loading live issues and merge requests"), "{body}");
        assert!(body.contains("refreshing") && body.contains("Nothing assigned to you right now."), "{body}");
    }

    #[test]
    fn the_tasks_cache_round_trips_and_a_failed_fetch_keeps_the_last_good_data() {
        let old = vec![("app".to_string(), state(vec![json!({"iid": 1})], None))];
        let back = tasks_cache_from(&tasks_cache_json(&old)).unwrap();
        assert_eq!(back[0].0, "app");
        assert_eq!(back[0].1.issues, vec![json!({"iid": 1})]);
        let fresh = vec![("app".to_string(), state(vec![], Some("timeout")))];
        let merged = merge_tasks_cache(&old, fresh);
        assert_eq!(merged[0].1.issues, vec![json!({"iid": 1})]);
        assert!(merged[0].1.issues_error.is_none());
        assert!(tasks_cache_from(&json!({"not": "a list"})).is_none());
    }
}
