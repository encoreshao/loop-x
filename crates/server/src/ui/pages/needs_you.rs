//! Needs you: `/needs-you` lists everything waiting on a person
//! (`loopx_core::needs_you`) with what to do about each: Allow / Deny /
//! Request changes for an approval, a link for the rest, Dismiss for an
//! escalation, a failed loop or a dead sign-in, and for a merge-request review
//! thread the MR-feedback round handed over: Approve the plan, Post my reply,
//! Plan again with my instructions, or Dismiss (`POST /needs-you/mr-thread`,
//! `loopx_core::mr_feedback::decide_thread`), and for a spec the issue loop
//! posted: Approve, Request changes or Dismiss (`POST /needs-you/spec`,
//! `loopx_core::spec_gate::decide` / `dismiss`). The topbar bell (`bell_html`)
//! counts them and polls `/needs-you/count`.

use crate::snapshot::{self, Paths};
use crate::ui::badge::default_badge;
use crate::ui::pages::loops_common::{flash_html, relative_time, relative_time_dt};
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use crate::ui::shell::{render_shell, ShellOpts};
use crate::ui::state::UiState;
use crate::ui::{icons, pyfmt};
use chrono::Utc;
use loopx_core::issue_runner::RunCtx;
use loopx_core::loop_definition::LoopDefinition;
use loopx_core::mr_feedback::{decide_thread, RoundDeps, UserChoice};
use loopx_core::mr_threads::{IssueThreads, ThreadStatus};
use serde_json::{json, Value};
use std::path::PathBuf;

const PATH: &str = "/needs-you";

pub fn register(r: &mut Registry) {
    r.get(PATH, page);
    r.get("/needs-you/count", count);
    r.post("/needs-you/approval", post_approval);
    r.post("/needs-you/dismiss", post_dismiss);
    r.post("/needs-you/snooze", post_snooze);
    r.post("/needs-you/restore", post_restore);
    r.post("/needs-you/continue", post_continue);
    r.post("/needs-you/mr-thread", post_mr_thread);
    r.post("/needs-you/spec", post_spec);
    r.post("/needs-you/mr-watch", post_mr_watch);
}

fn memory_root(state: &UiState) -> PathBuf {
    state.home_dir.join("memory")
}

pub(crate) fn paths(state: &UiState) -> Paths {
    let outputs = state.repo_root.join("outputs");
    Paths {
        events_dir: state.events_dir.clone(),
        approvals_dir: outputs.join("approvals"),
        queue_path: state.home_dir.join("run_queue.json"),
        auth_state: state.home_dir.join("auth_health.json"),
        dismissed: state.home_dir.join("needs_you_dismissed.json"),
        memory_root: memory_root(state),
        release_jobs_dir: loopx_core::release_mr::job::jobs_dir(&state.home_dir),
        mr_fix_jobs_dir: loopx_core::mr_fix::jobs::jobs_dir(&state.home_dir),
        loops_config: state.loops_config_path(),
        orchestrations_dir: loopx_core::orchestrate::record::runs_dir(&state.home_dir),
        user_home: state.user_home.clone(),
        outputs,
    }
}

pub(crate) fn items(state: &UiState) -> Vec<Value> {
    let p = paths(state);
    let loops = snapshot::loop_statuses(&p.outputs);
    snapshot::needs_you(&p, &loops, Utc::now())
}

fn hidden_items(state: &UiState) -> Vec<Value> {
    let p = paths(state);
    let loops = snapshot::loop_statuses(&p.outputs);
    snapshot::needs_you_hidden(&p, &loops, Utc::now())
}

fn text(item: &Value, key: &str) -> String {
    match &item[key] {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// `ny-<id>` with every byte outside `[A-Za-z0-9-]` as `_XX`, so distinct ids
/// never share an anchor and the result is safe in an attribute and a URL.
pub(crate) fn anchor_id(id: &str) -> String {
    let mut out = String::from("ny-");
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' {
            out.push(b as char);
        } else {
            out.push_str(&format!("_{b:02X}"));
        }
    }
    out
}

/// The item's line, translated.
pub(crate) fn headline(ctx: &UiCtx, item: &Value) -> String {
    let f = |k: &str| text(item, k);
    match item["kind"].as_str() {
        Some("approval") if item["approval_kind"] == "profile-section" => ctx.tf(
            "Review the proposed {section} change to the {project} profile",
            &[("section", &f("section")), ("project", &f("project"))],
        ),
        Some("approval") if item["approval_kind"] == loopx_core::user_memory::KIND => {
            ctx.tf("Remember this preference: {text}", &[("text", &f("preference"))])
        }
        Some("approval") if item["approval_kind"] == loopx_core::guide_proposal::KIND => ctx.tf(
            "Review the proposed change to the {slug} guide page of {project}",
            &[("slug", &f("slug")), ("project", &f("project"))],
        ),
        Some("approval") => ctx.tf(
            "Approve the fix for {project} #{iid}: {title}",
            &[("project", &f("project")), ("iid", &f("issue_iid")), ("title", &f("issue_title"))],
        ),
        Some("escalated") => ctx.tf(
            "{project} #{iid} was escalated to you ({reason})",
            &[("project", &f("project")), ("iid", &f("issue_iid")), ("reason", &f("reason"))],
        ),
        Some("sign_in") => ctx.tf(
            "Sign-in needs attention: {label} - {message}",
            &[("label", &f("label")), ("message", &f("message"))],
        ),
        Some("loop_failed") => {
            let label = Some(f("label")).filter(|l| !l.is_empty()).map(|l| ctx.t(&l));
            ctx.tf("{loop} failed its last run", &[("loop", &label.unwrap_or_else(|| f("loop")))])
        }
        Some("profile_sync_failed") => {
            let error = crate::ui::profile_jobs::failure_text(ctx, &f("message"));
            ctx.tf("Profile sync failed for {alias}: {error}", &[("alias", &f("project")), ("error", &error)])
        }
        Some("slack_listener") => ctx.tf("The Slack listener needs attention: {error}", &[("error", &f("error"))]),
        Some("mr_thread") => ctx.tf(
            "{project} #{iid}: a review thread on the merge request needs you ({reason})",
            &[("project", &f("project")), ("iid", &f("issue_iid")), ("reason", &f("reason"))],
        ),
        Some("spec") => ctx.tf(
            "Approve the spec for {project} #{iid}",
            &[("project", &f("project")), ("iid", &f("issue_iid"))],
        ),
        Some("mr_autofix") => ctx.tf(
            "Automatic fix stopped on {mr}: {reason}",
            &[("mr", &f("mr_ref")), ("reason", &autofix_reason(ctx, &f("reason")))],
        ),
        Some("mr_watch") => ctx.tf(
            "{project} #{iid}: {reason}",
            &[("project", &f("project")), ("iid", &f("issue_iid")), ("reason", &watch_reason(ctx, &f("reason")))],
        ),
        Some("orchestration") => ctx.tf(
            "{project}: the worker on {subtask} needs you: {question}",
            &[("project", &f("project")), ("subtask", &f("subtask_title")), ("question", &f("question"))],
        ),
        _ => f("title"),
    }
}

fn watch_reason(ctx: &UiCtx, reason: &str) -> String {
    match reason {
        "conflicted" => ctx.t("the merge request has a conflict that does not rebase cleanly"),
        "checks_failed" => ctx.t("the merge request was rebased, but the checks failed, so nothing was pushed"),
        "no_checks" => ctx.t("the merge request has a conflict, and there is no test or lint command to check a rebase"),
        "not_in_sync" => ctx.t("the merge request has a conflict, but its branch has changes LoopX did not push"),
        "worktree_dirty" => ctx.t("the merge request has a conflict, but its worktree has uncommitted changes"),
        "no_worktree" => ctx.t("the merge request has a conflict, but its worktree could not be prepared"),
        "push_failed" => ctx.t("the merge request was rebased and checked, but the push failed"),
        "review_limit" => ctx.t("the merge request reached its limit of review rounds, so LoopX stopped answering them"),
        "unreadable" => ctx.t("LoopX could not read the merge request from GitLab, so it stopped watching it"),
        _ => ctx.t("the merge request needs you"),
    }
}

/// The conflicting files, else what the rebase, the checks or GitLab said.
fn watch_details(item: &Value) -> String {
    let files: Vec<&str> = item["files"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let detail = if files.is_empty() { text(item, "detail") } else { files.join(", ") };
    if detail.trim().is_empty() {
        return String::new();
    }
    format!("<p class='muted needs-you-note'>{}</p>", pyfmt::escape(detail.trim()))
}

fn autofix_reason(ctx: &UiCtx, reason: &str) -> String {
    match reason {
        "already_attempted" => ctx.t("it already had its one automatic attempt"),
        "fix_failed" => ctx.t("the automatic fix failed"),
        "fix_nothing" => ctx.t("the automatic fix changed nothing"),
        "branch_moved" => ctx.t("the branch moved after the failure was diagnosed"),
        "already_handled" => ctx.t("an automatic CI fix was already made on it"),
        "daily_cap" => ctx.t("the daily limit of automatic fixes was reached"),
        "low_confidence" => ctx.t("the diagnosis was not confident enough"),
        "job_busy" => ctx.t("a Fix now run was already in progress"),
        "verify_failed" => ctx.t("GitLab could not be checked"),
        "ledger_corrupt" => ctx.t("its attempt ledger is unreadable"),
        _ => ctx.t("it needs a human"),
    }
}

fn icon_for(kind: &str) -> &'static str {
    match kind {
        "approval" => "task_alt",
        "escalated" => "warning",
        "sign_in" => "login",
        "mr_thread" | "slack_listener" => "forum",
        "spec" => "fact_check",
        "mr_autofix" | "mr_watch" | "orchestration" => "git_pull_request",
        _ => "error",
    }
}

/// Where to go to deal with an item that has no button of its own.
fn link(ctx: &UiCtx, item: &Value) -> String {
    let (href, label) = match item["kind"].as_str() {
        Some("escalated") => ("/loops/issue-loop?view=tasks".to_string(), ctx.t("Open in the issue automation's assigned issues")),
        Some("sign_in") if text(item, "probe").starts_with("mailbox:") => {
            ("/loops/inbox-triage-loop?view=setup".to_string(), ctx.t("Reconnect"))
        }
        Some("sign_in") if text(item, "probe") == "ai_cli" => (crate::ui::ai_cli::SETTINGS_HREF.to_string(), ctx.t("Open AI CLI settings")),
        Some("sign_in") => ("/connectors".to_string(), ctx.t("Reconnect")),
        Some("loop_failed") => ("/runs?view=logs".to_string(), ctx.t("Open all logs")),
        Some("slack_listener") => (
            crate::ui::pages::slack_agent::listener_href(ctx.state),
            ctx.t("Open Slack settings"),
        ),
        Some("profile_sync_failed") => (
            crate::ui::pages::memory::project_url(&text(item, "project"), None),
            ctx.t("Open the project's memory"),
        ),
        Some("mr_autofix" | "mr_watch" | "orchestration") => {
            let url = text(item, "mr_web_url");
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return String::new();
            }
            return format!(
                "<a class='btn btn-neutral' href='{}' target='_blank' rel='noopener'>{}</a>",
                pyfmt::escape(&url),
                pyfmt::escape(&ctx.t("Open the merge request")),
            );
        }
        _ => return String::new(),
    };
    format!("<a class='btn btn-neutral' href='{}'>{}</a>", pyfmt::escape(&href), pyfmt::escape(&label))
}

/// Whether `item` is a guide page proposal that can no longer be applied: the page
/// changed (or went) after it was raised. It offers Dismiss and the project's
/// proposals, not an Approve button that can only fail.
fn stale_guide_proposal(ctx: &UiCtx, item: &Value) -> bool {
    if item["kind"] != "approval" || item["approval_kind"] != loopx_core::guide_proposal::KIND {
        return false;
    }
    let dir = paths(ctx.state).approvals_dir;
    loopx_core::approvals::get(&dir, &text(item, "approval_id"))
        .is_some_and(|a| !loopx_core::guide_proposal::still_applies(&a, Some(&memory_root(ctx.state))))
}

fn stale_note(ctx: &UiCtx) -> String {
    format!(
        "<p class='muted needs-you-note'>{}</p>",
        pyfmt::escape(&ctx.t(
            "The page changed after this was proposed, so it can no longer be applied. Dismiss it and rebuild the page for a new proposal."
        ))
    )
}

fn actions(ctx: &UiCtx, item: &Value, stale: bool) -> String {
    let csrf = ctx.csrf_input();
    if stale {
        return format!(
            "<form method='post' action='/needs-you/approval' class='needs-you-approval'>{csrf}\
<input type='hidden' name='id' value='{}'>\
<button type='submit' name='decision' value='deny' class='btn btn-neutral'>{}</button></form>\
<a class='btn btn-neutral' href='{}'>{}</a>",
            pyfmt::escape(&text(item, "approval_id")),
            pyfmt::escape(&ctx.t("Dismiss")),
            pyfmt::escape(&crate::ui::pages::memory::project_url(&text(item, "project"), Some("proposals"))),
            pyfmt::escape(&ctx.t("Open in Memory")),
        );
    }
    if item["kind"] == "approval" && item["approval_kind"] == loopx_core::user_memory::KIND {
        return format!(
            "<p class='muted needs-you-note'>{}</p>\
<form method='post' action='/needs-you/approval' class='needs-you-approval'>{csrf}\
<input type='hidden' name='id' value='{}'>\
<button type='submit' name='decision' value='approve' class='btn btn-primary'>{}</button>\
<button type='submit' name='decision' value='deny' class='btn btn-neutral'>{}</button></form>",
            pyfmt::escape(&ctx.tf("Learned from {source}", &[("source", &text(item, "source"))])),
            pyfmt::escape(&text(item, "approval_id")),
            pyfmt::escape(&ctx.t("Remember")),
            pyfmt::escape(&ctx.t("Dismiss")),
        );
    }
    if item["kind"] == "approval" {
        return format!(
            "<form method='post' action='/needs-you/approval' class='daemon-action-form needs-you-approval'>{csrf}\
<input type='hidden' name='id' value='{}'>\
<input type='text' name='notes' maxlength='2000' placeholder='{}'>\
<button type='submit' name='decision' value='approve' class='btn btn-primary'>{}</button>\
<button type='submit' name='decision' value='request_changes' class='btn btn-neutral'>{}</button>\
<button type='submit' name='decision' value='deny' class='btn btn-danger'>{}</button></form>",
            pyfmt::escape(&text(item, "approval_id")),
            pyfmt::escape(&ctx.t("What to change (for Request changes)")),
            pyfmt::escape(&ctx.t("Allow")),
            pyfmt::escape(&ctx.t("Request changes")),
            pyfmt::escape(&ctx.t("Deny")),
        );
    }
    let dismiss = if item["dismissable"] == true {
        format!(
            "<form method='post' action='/needs-you/dismiss' class='daemon-action-form needs-you-dismiss'>{csrf}\
<input type='hidden' name='id' value='{}'><button type='submit' class='btn btn-neutral'>{}</button></form>",
            pyfmt::escape(&text(item, "id")),
            pyfmt::escape(&ctx.t("Dismiss")),
        )
    } else {
        String::new()
    };
    format!("{}{}{}{dismiss}", link(ctx, item), watch_again(ctx, item), continue_in_terminal(ctx, item))
}

fn watch_again(ctx: &UiCtx, item: &Value) -> String {
    if item["kind"] != "mr_watch" || item["stopped"] != true {
        return String::new();
    }
    format!(
        "<form method='post' action='/needs-you/mr-watch'>{}<input type='hidden' name='id' value='{}'>\
<button type='submit' class='btn btn-primary'>{}</button></form>",
        ctx.csrf_input(),
        pyfmt::escape(&text(item, "id")),
        pyfmt::escape(&ctx.t("Watch again")),
    )
}

fn continue_in_terminal(ctx: &UiCtx, item: &Value) -> String {
    let Some(command) = item["resume_command"].as_str() else {
        return String::new();
    };
    format!(
        "<form method='post' action='/needs-you/continue'>{}<input type='hidden' name='id' value='{}'>\
<button type='submit' class='btn btn-neutral'>{}</button></form>\
<code class='needs-you-cmd' title='{}'>{}</code>",
        ctx.csrf_input(),
        pyfmt::escape(&text(item, "id")),
        pyfmt::escape(&ctx.t("Continue in Terminal")),
        pyfmt::escape(&ctx.t(
            "Resumes the agent's conversation in your own interactive session, with your own permissions."
        )),
        pyfmt::escape(command),
    )
}

/// What the user needs to decide a review thread: links, the reviewer's
/// comment, the plan and why it stopped. Everything but the labels comes
/// from GitLab or a model and is escaped.
fn mr_thread_details(ctx: &UiCtx, item: &Value, prefixes: &crate::ui::markdown::GitlabPrefixes) -> String {
    let f = |k: &str| text(item, k);
    let mut links = String::new();
    if let Some(base) = prefixes.get(&f("project")) {
        let base = pyfmt::escape(base);
        links.push_str(&format!(
            "<a href='{base}/-/issues/{iid}' target='_blank' rel='noopener'>{}</a>",
            pyfmt::escape(&ctx.tf("Issue #{iid}", &[("iid", &f("issue_iid"))])),
            iid = pyfmt::escape(&f("issue_iid")),
        ));
        let repo = f("repo");
        let mr_base = if repo.is_empty() {
            Some(base.clone())
        } else {
            prefixes.get(&repo).map(|b| pyfmt::escape(b))
        };
        if let (Some(mr_base), false) = (mr_base, f("mr_iid").is_empty()) {
            links.push_str(&format!(
                " · <a href='{mr_base}/-/merge_requests/{mr}#note_{note}' target='_blank' rel='noopener'>{}</a>",
                pyfmt::escape(&ctx.tf("Thread on merge request !{mr}", &[("mr", &f("mr_iid"))])),
                mr = pyfmt::escape(&f("mr_iid")),
                note = pyfmt::escape(&f("last_note_id")),
            ));
        }
        links = format!("<p class='needs-you-links'>{links}</p>");
    }
    let comment = if f("comment_body").is_empty() {
        String::new()
    } else {
        format!(
            "<blockquote class='needs-you-comment'><span class='muted'>{}</span>\n{}</blockquote>",
            pyfmt::escape(&ctx.tf("{author} wrote:", &[("author", &f("comment_author"))])),
            pyfmt::escape(&f("comment_body")),
        )
    };
    let confidence = if f("confidence").is_empty() { "-".to_string() } else { format!("{}%", f("confidence")) };
    let fact = |label: &str, value: &str| {
        format!("<dt>{}</dt><dd>{}</dd>", pyfmt::escape(label), pyfmt::escape(value))
    };
    format!(
        "<div class='needs-you-thread'>{links}{comment}<dl class='needs-you-facts'>{}{}{}</dl></div>",
        fact(&ctx.t("Plan"), &f("plan_summary")),
        fact(&ctx.t("Confidence"), &confidence),
        fact(&ctx.t("Why it stopped"), &f("reason")),
    )
}

/// The four decisions on a review thread, in one form.
fn mr_thread_actions(ctx: &UiCtx, item: &Value) -> String {
    let approve = if text(item, "action").is_empty() {
        // No usable plan: there is nothing to approve.
        String::new()
    } else {
        format!(
            "<button type='submit' name='decision' value='approve' class='btn btn-primary'>{}</button>",
            pyfmt::escape(&ctx.t("Approve the plan")),
        )
    };
    format!(
        "<form method='post' action='/needs-you/mr-thread' class='daemon-action-form needs-you-thread-form'>{csrf}\
<input type='hidden' name='id' value='{id}'>\
<label>{reply_label}<textarea name='reply' rows='4' maxlength='10000'>{reply}</textarea></label>\
<label>{instructions_label}<textarea name='instructions' rows='3' maxlength='4000' placeholder='{placeholder}'></textarea></label>\
<p class='muted'>{hint}</p>\
<div class='needs-you-buttons'>{approve}\
<button type='submit' name='decision' value='edit_reply' class='btn btn-neutral'>{post}</button>\
<button type='submit' name='decision' value='instructions' class='btn btn-neutral'>{again}</button>\
<button type='submit' name='decision' value='dismiss' class='btn btn-neutral'>{dismiss}</button></div></form>",
        csrf = ctx.csrf_input(),
        id = pyfmt::escape(&text(item, "id")),
        reply_label = pyfmt::escape(&ctx.t("Draft reply")),
        reply = pyfmt::escape(&text(item, "reply")),
        instructions_label = pyfmt::escape(&ctx.t("Your instructions")),
        placeholder = pyfmt::escape(&ctx.t("What should the automation do instead?")),
        hint = pyfmt::escape(&ctx.t(
            "Approve carries out the plan as drafted. Post my reply sends the text above instead. Plan again hands your instructions to the automation's next run. Dismiss posts nothing."
        )),
        post = pyfmt::escape(&ctx.t("Post my reply")),
        again = pyfmt::escape(&ctx.t("Plan again with my instructions")),
        dismiss = pyfmt::escape(&ctx.t("Dismiss")),
    )
}

/// A posted spec: its opening text (escaped, it came from the agent), a link to
/// the issue where the whole spec is, and Approve, Request changes or Dismiss.
fn spec_details(ctx: &UiCtx, item: &Value, prefixes: &crate::ui::markdown::GitlabPrefixes) -> String {
    let f = |k: &str| text(item, k);
    let more = if item["body_truncated"] == true { "\u{2026}" } else { "" };
    let link = match prefixes.get(&f("project")) {
        Some(base) => format!(
            "<p class='needs-you-links'><a href='{}/-/issues/{}' target='_blank' rel='noopener'>{}</a></p>",
            pyfmt::escape(base),
            pyfmt::escape(&f("issue_iid")),
            pyfmt::escape(&ctx.t("Read the whole spec on the issue")),
        ),
        None => String::new(),
    };
    format!(
        "<pre class='needs-you-spec-text'>{}{more}</pre>{link}",
        pyfmt::escape(&f("body"))
    )
}

fn spec_actions(ctx: &UiCtx, item: &Value) -> String {
    format!(
        "<form method='post' action='/needs-you/spec' class='needs-you-spec-form'>{csrf}\
<input type='hidden' name='id' value='{id}'>\
<label>{notes_label}<textarea name='notes' rows='3' maxlength='4000' required placeholder='{placeholder}'></textarea></label>\
<div class='needs-you-buttons'>\
<button type='submit' name='decision' value='approve' class='btn btn-primary' formnovalidate>{approve}</button>\
<button type='submit' name='decision' value='request_changes' class='btn btn-neutral'>{changes}</button>\
<button type='submit' name='decision' value='dismiss' class='btn btn-neutral' formnovalidate>{dismiss}</button></div></form>",
        csrf = ctx.csrf_input(),
        id = pyfmt::escape(&text(item, "id")),
        notes_label = pyfmt::escape(&ctx.t("What should change (for Request changes)")),
        placeholder = pyfmt::escape(&ctx.t("What the next spec should do differently")),
        approve = pyfmt::escape(&ctx.t("Approve")),
        changes = pyfmt::escape(&ctx.t("Request changes")),
        dismiss = pyfmt::escape(&ctx.t("Dismiss")),
    )
}

/// How long ago the item started, or "" when it has no time.
fn ago(item: &Value) -> String {
    let since = text(item, "since");
    if since.is_empty() {
        return since;
    }
    // Sign-in and run times are naive local; read them as such, not as UTC.
    match loopx_core::needs_you::parse_time(&since) {
        Some(t) => relative_time_dt(Utc::now(), t.fixed_offset()),
        None => relative_time(Utc::now(), &since),
    }
}

/// The page with `id` open.
fn item_href(id: &str) -> String {
    format!("{PATH}?item={}", pyfmt::quote(id, ""))
}

/// The end of a run's own output: from where the run started writing in
/// the day's shared history log, at most the last 64 KB. `None` when the status
/// names no log, or one that is not a plain file name in `outputs/history`.
pub(super) fn run_output(state: &UiState, status: &Value) -> Option<(String, String)> {
    use std::io::{Read, Seek, SeekFrom};
    const TAIL: u64 = 64 * 1024;
    let name = status["last_log"].as_str()?;
    let plain = std::path::Path::new(name).file_name().is_some_and(|f| f == name);
    if !plain || !name.ends_with(".log") {
        return None;
    }
    let mut f = std::fs::File::open(state.repo_root.join("outputs/history").join(name)).ok()?;
    let len = f.metadata().ok()?.len();
    let start = status["last_log_offset"].as_u64().unwrap_or(0).min(len);
    f.seek(SeekFrom::Start(start.max(len.saturating_sub(TAIL)))).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some((format!("outputs/history/{name}"), String::from_utf8_lossy(&buf).trim_end().to_string()))
}

/// What a failed loop's item shows: its recent lines in the unified log and the run's
/// own output.
fn loop_log(ctx: &UiCtx, item: &Value) -> String {
    let name = text(item, "loop");
    let status = snapshot::loop_statuses(&paths(ctx.state).outputs).remove(&name).unwrap_or(Value::Null);
    let mut facts = Vec::new();
    if let Some(code) = item["exit_code"].as_i64() {
        facts.push(ctx.tf("Exit code {code}", &[("code", &code.to_string())]));
    }
    if let Some(n) = item["consecutive_failures"].as_i64().filter(|n| *n > 1) {
        facts.push(ctx.tf("Failed {n} runs in a row", &[("n", &n.to_string())]));
    }
    let facts = pyfmt::escape(&facts.join(" · "));

    let log_path = loopx_core::run_history::unified_log_path(&ctx.state.repo_root);
    let tail = loopx_core::run_history::read_unified_log_tail(2000, &log_path).unwrap_or_default();
    let prefixes = crate::ui::gitlab::issue_url_prefixes(ctx.state);
    let mut entries: Vec<_> = loopx_core::run_history::parse_unified_log_entries(&tail)
        .into_iter()
        .filter(|e| e.source.as_deref() == Some(name.as_str()))
        .collect();
    entries.reverse();
    entries.truncate(20);
    let entries = if entries.is_empty() {
        format!("<p class='muted'>{}</p>", pyfmt::escape(&ctx.t("No log entries yet.")))
    } else {
        let inner: String = entries.iter().map(|e| crate::ui::pages::runs::log_entry_html(e, &prefixes)).collect();
        format!("<div class='log-entries'>{inner}</div>")
    };
    let output = match run_output(ctx.state, &status) {
        Some((path, out)) if !out.is_empty() => format!(
            "<p class='ny-sheet-path'><code>{}</code></p><pre class='ny-sheet-output'>{}</pre>",
            pyfmt::escape(&path),
            pyfmt::escape(&out),
        ),
        _ => format!("<p class='muted'>{}</p>", pyfmt::escape(&ctx.t("The output of this run was not recorded."))),
    };
    let facts = if facts.is_empty() { String::new() } else { format!("<p class='muted'>{facts}</p>") };
    format!(
        "{facts}<section class='ny-log'><h4>{}</h4>{output}</section><section class='ny-log'><h4>{}</h4>{entries}</section>\
<script>(function(){{var o=document.querySelector('.ny-sheet-output');if(o)o.scrollTop=o.scrollHeight;}})();</script>",
        pyfmt::escape(&ctx.t("Run output")),
        pyfmt::escape(&ctx.t("Log entries")),
    )
}

/// The open item: what it is, what is known about it and what to do.
fn item_html(ctx: &UiCtx, item: &Value) -> String {
    let prefixes = if item["kind"] == "mr_thread" || item["kind"] == "spec" {
        crate::ui::gitlab::issue_url_prefixes(ctx.state)
    } else {
        Default::default()
    };
    let prefixes = &prefixes;
    let since = ago(item);
    let when = if since.is_empty() { String::new() } else { format!("<p class='muted'>{}</p>", pyfmt::escape(&since)) };
    let stale = stale_guide_proposal(ctx, item);
    let (details, actions) = if item["kind"] == "mr_thread" {
        (mr_thread_details(ctx, item, prefixes), mr_thread_actions(ctx, item))
    } else if item["kind"] == "spec" {
        (spec_details(ctx, item, prefixes), spec_actions(ctx, item))
    } else if item["kind"] == "mr_watch" {
        (watch_details(item), actions(ctx, item, false))
    } else if item["kind"] == "loop_failed" {
        (loop_log(ctx, item), actions(ctx, item, false))
    } else if stale {
        (stale_note(ctx), actions(ctx, item, true))
    } else {
        (String::new(), actions(ctx, item, false))
    };
    // A failed run's log is long, so what to do about it comes first.
    let actions = format!("<div class='needs-you-actions'>{actions}{}</div>", snooze_form(ctx, item));
    let (first, second) = if item["kind"] == "loop_failed" { (actions, details) } else { (details, actions) };
    let id = text(item, "id");
    format!(
        "<article class='needs-you-item needs-you-{}' id='{}'><header>{}<div><h3><a href='{}' aria-current='true'>{}</a></h3>{when}</div></header>\
<div class='needs-you-body'>{first}{second}</div></article>",
        pyfmt::escape(&text(item, "kind")),
        pyfmt::escape(&anchor_id(&id)),
        icons::icon(icon_for(item["kind"].as_str().unwrap_or(""))),
        pyfmt::escape(&item_href(&id)),
        pyfmt::escape(&headline(ctx, item)),
    )
}

/// An item that is not open: one line that opens it.
fn list_row(ctx: &UiCtx, item: &Value) -> String {
    let id = text(item, "id");
    format!(
        "<a class='ny-row' id='{}' href='{}'>{}<span>{}</span><small>{}</small>{}</a>",
        pyfmt::escape(&anchor_id(&id)),
        pyfmt::escape(&item_href(&id)),
        icons::icon(icon_for(item["kind"].as_str().unwrap_or(""))),
        pyfmt::escape(&headline(ctx, item)),
        pyfmt::escape(&ago(item)),
        icons::icon("expand_more"),
    )
}

fn snooze_form(ctx: &UiCtx, item: &Value) -> String {
    let options: String = [
        ("hour", "For an hour"),
        ("tomorrow", "Until tomorrow morning"),
        ("monday", "Until Monday morning"),
    ]
    .iter()
    .map(|(value, label)| format!("<option value='{value}'>{}</option>", pyfmt::escape(&ctx.t(label))))
    .collect();
    format!(
        "<form method='post' action='/needs-you/snooze' class='needs-you-snooze'>{}\
<input type='hidden' name='id' value='{}'>\
<select name='until' aria-label='{}'>{options}</select>\
<button type='submit' class='btn btn-neutral'>{}</button></form>",
        ctx.csrf_input(),
        pyfmt::escape(&text(item, "id")),
        pyfmt::escape(&ctx.t("Snooze until")),
        pyfmt::escape(&ctx.t("Snooze")),
    )
}

/// The snoozed and dismissed items, each with a way back.
fn hidden_html(ctx: &UiCtx) -> String {
    let hidden = hidden_items(ctx.state);
    if hidden.is_empty() {
        return String::new();
    }
    let rows: String = hidden
        .iter()
        .map(|item| {
            let state = if item["hidden"] == "snoozed" {
                let until = loopx_core::needs_you::parse_time(&text(item, "until"))
                    .map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
                    .unwrap_or_default();
                ctx.tf("Snoozed until {time}", &[("time", &until)])
            } else {
                ctx.t("Dismissed")
            };
            format!(
                "<li class='ny-hidden-row'>{}<div><span>{}</span><small>{}</small>\
<form method='post' action='/needs-you/restore'>{}\
<input type='hidden' name='id' value='{}'><button type='submit' class='pane-tool'>{}</button></form></div></li>",
                icons::icon(icon_for(item["kind"].as_str().unwrap_or(""))),
                pyfmt::escape(&headline(ctx, item)),
                pyfmt::escape(&state),
                ctx.csrf_input(),
                pyfmt::escape(&text(item, "id")),
                pyfmt::escape(&ctx.t("Show again")),
            )
        })
        .collect();
    format!(
        "<details class='needs-you-hidden'><summary>{}</summary><ul>{rows}</ul></details>",
        pyfmt::escape(&ctx.tf("Snoozed and dismissed ({n})", &[("n", &hidden.len().to_string())])),
    )
}

/// An old address names an item after `#`, which only the page can read. An item the
/// address asks for is brought into view.
const HASH: &str = "<script>(function(){var old=location.hash.indexOf('#ny-')===0&&document.getElementById(location.hash.slice(1));\
if(old&&old.href){location.replace(old.href);return;}\
var open=old||/[?&](item|log)=/.test(location.search)&&document.querySelector('.needs-you-item');\
if(open)open.scrollIntoView({block:'nearest'});})();</script>";

/// The item the address asks for (`?item=<id>`, or `?log=<loop>` for a failed loop).
fn asked<'a>(ctx: &UiCtx, items: &'a [Value]) -> Option<&'a Value> {
    let q = ctx.query();
    match (q.first("item"), q.first("log")) {
        (Some(id), _) => items.iter().find(|i| text(i, "id") == id),
        (_, Some(name)) => items.iter().find(|i| i["kind"] == "loop_failed" && text(i, "loop") == name),
        _ => None,
    }
}

fn page(ctx: &UiCtx) -> UiResponse {
    let items = items(ctx.state);
    let tiers = || {
        loopx_core::needs_you::TIERS.iter().map(|tier| (*tier, items.iter().filter(move |i| i["tier"] == *tier)))
    };
    let asked = asked(ctx, &items);
    // Nothing asked for: the first of the list, so an answered item gives way to the next.
    let open = asked.or_else(|| tiers().flat_map(|(_, rows)| rows).next());
    let rows: String = tiers()
        .map(|(tier, rows)| {
            let rows: Vec<String> = rows
                .map(|i| if open.is_some_and(|o| o["id"] == i["id"]) { item_html(ctx, i) } else { list_row(ctx, i) })
                .collect();
            let heading = match tier {
                "decide" => ctx.t("Decide"),
                "fix" => ctx.t("Fix"),
                _ => ctx.t("When you have a moment"),
            };
            if rows.is_empty() {
                return String::new();
            }
            format!(
                "<section class='ny-tier'><h2>{} <span>{}</span></h2><div class='ny-list'>{}</div></section>",
                pyfmt::escape(&heading),
                rows.len(),
                rows.concat()
            )
        })
        .collect();
    let (flash, ok) = ctx.flash();
    let about = pyfmt::escape(&ctx.t(
        "What is waiting on you: approvals, escalated issues, review threads on the automation's merge requests, broken sign-ins and failed automations. Each one alerted you once; it stays here until it is dealt with."
    ));
    let main = if rows.is_empty() {
        format!(
            "<div class='empty-state'><div class='empty-state-icon'>{}</div><h1>{}</h1><p>{about}</p></div>",
            icons::icon("check_circle"),
            pyfmt::escape(&ctx.t("Nothing needs you right now.")),
        )
    } else {
        format!(
            "<div class='page-title'><h1>{}</h1><p class='subtitle'>{about}</p></div>{rows}",
            pyfmt::escape(&ctx.t("Needs you")),
        )
    };
    UiResponse::html(render_shell(
        ctx,
        "Needs you · LoopX Engineering",
        "needs-you",
        &default_badge(ctx),
        &format!("{}<div class='ny-page'>{main}{}</div>{HASH}", flash_html(flash.as_deref(), ok), hidden_html(ctx)),
        ShellOpts::default(),
    ))
}

/// The topbar bell: a count badge when anything is waiting.
pub fn bell_html(ctx: &UiCtx) -> String {
    let n = items(ctx.state).len();
    let label = pyfmt::escape(&ctx.tf("Needs you: {n}", &[("n", &n.to_string())]));
    let badge = if n == 0 {
        String::new()
    } else {
        format!("<span class='needs-you-count'>{}</span>", if n > 9 { "9+".to_string() } else { n.to_string() })
    };
    format!(
        "<a class='topbar-icon needs-you-bell' id='needs-you-bell' href='{PATH}' aria-label='{label}' title='{label}'>{}{badge}</a>",
        icons::icon("bell"),
    )
}

fn count(ctx: &UiCtx) -> UiResponse {
    UiResponse::json(200, &json!({"count": items(ctx.state).len()}))
}

fn post_approval(ctx: &UiCtx) -> UiResponse {
    let form = ctx.form();
    let id = form.first("id").unwrap_or("");
    let decision = form.first("decision").unwrap_or("");
    let notes = form.first("notes").map(str::trim).filter(|n| !n.is_empty());
    let dir = paths(ctx.state).approvals_dir;
    // A profile or guide page proposal is only worth approving if it is applied: the
    // shared helper approves it (by any approve verb) only while it still applies.
    let kind = loopx_core::approvals::get(&dir, id).map(|a| a["kind"].clone());
    let applies = kind.as_ref().is_some_and(|k| loopx_core::proposals::applies(k, decision));
    let done = if !applies {
        ctx.t("Decision recorded; the automation picks it up within seconds.")
    } else if kind.as_ref().is_some_and(|k| k == loopx_core::guide_proposal::KIND) {
        ctx.t("Proposal approved and applied to the guide page.")
    } else if kind.as_ref().is_some_and(|k| k == loopx_core::user_memory::KIND) {
        ctx.t("Preference saved. Every automation follows it from its next run.")
    } else {
        ctx.t("Proposal approved and applied to the profile.")
    };
    let root = memory_root(ctx.state);
    match loopx_core::proposals::decide(id, decision, notes, "dashboard", Some(&root), &dir, Utc::now()) {
        Ok(_) => UiResponse::flash_redirect(true, &done, PATH),
        Err(e) => UiResponse::flash_redirect(false, &e.to_string(), PATH),
    }
}

pub(crate) enum ContinueError {
    Unavailable,
    Io(String),
}

/// Writes the escalated item `id`'s resume command to `<home>/resume/<project>-<iid>.command`
/// and opens it in Terminal (when this server starts processes).
pub(crate) fn resume_in_terminal(state: &UiState, id: &str) -> Result<std::path::PathBuf, ContinueError> {
    let item = items(state).into_iter().find(|i| i["id"] == id).ok_or(ContinueError::Unavailable)?;
    let session = loopx_core::agent_session::AgentSession::from_event_data(&item["session"])
        .ok_or(ContinueError::Unavailable)?;
    let which = match text(&item, "subtask") {
        sub if sub.is_empty() => text(&item, "issue_iid"),
        sub => format!("{}-{sub}", text(&item, "orchestration")),
    };
    let name: String = format!("{}-{which}", text(&item, "project"))
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let io = |e: std::io::Error| ContinueError::Io(e.to_string());
    let path = session.write_command_file(&state.home_dir.join("resume"), &format!("{name}.command")).map_err(io)?;
    if state.spawn_processes {
        let mut child = std::process::Command::new("open").arg(&path).spawn().map_err(io)?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
    Ok(path)
}

fn post_continue(ctx: &UiCtx) -> UiResponse {
    let id = ctx.form().first("id").unwrap_or("").to_string();
    match resume_in_terminal(ctx.state, &id) {
        Ok(_) => UiResponse::flash_redirect(true, &ctx.t("Opened in Terminal."), &item_href(&id)),
        Err(ContinueError::Unavailable) => {
            UiResponse::flash_redirect(false, &ctx.t("That session is no longer available."), &item_href(&id))
        }
        Err(ContinueError::Io(e)) => UiResponse::flash_redirect(false, &e, &item_href(&id)),
    }
}

fn post_dismiss(ctx: &UiCtx) -> UiResponse {
    let id = ctx.form().first("id").unwrap_or("").to_string();
    let path = paths(ctx.state).dismissed;
    match loopx_core::needs_you::dismiss(&path, &id, Utc::now()) {
        Ok(()) => UiResponse::flash_redirect(true, &ctx.t("Dismissed until it happens again."), PATH),
        Err(e) => UiResponse::flash_redirect(false, &e, &item_href(&id)),
    }
}

fn post_snooze(ctx: &UiCtx) -> UiResponse {
    let form = ctx.form();
    let id = form.first("id").unwrap_or("");
    let now = chrono::Local::now();
    let Some(until) = loopx_core::needs_you::snooze_until(form.first("until").unwrap_or(""), now) else {
        return UiResponse::flash_redirect(false, &ctx.t("Pick how long to snooze it."), &item_href(id));
    };
    let path = loopx_core::needs_you::snoozed_path(&paths(ctx.state).dismissed);
    match loopx_core::needs_you::snooze(&path, id, until, now.with_timezone(&Utc)) {
        Ok(()) => UiResponse::flash_redirect(true, &ctx.t("Snoozed. It comes back by itself."), PATH),
        Err(e) => UiResponse::flash_redirect(false, &e, &item_href(id)),
    }
}

fn post_restore(ctx: &UiCtx) -> UiResponse {
    let id = ctx.form().first("id").unwrap_or("").to_string();
    match loopx_core::needs_you::restore(&paths(ctx.state).dismissed, &id) {
        Ok(()) => UiResponse::flash_redirect(true, &ctx.t("It is back in the list."), PATH),
        Err(e) => UiResponse::flash_redirect(false, &e, PATH),
    }
}

/// Starts a stopped merge request watch again (`mr_watch:<alias>#<iid>:<key>`).
fn post_mr_watch(ctx: &UiCtx) -> UiResponse {
    let id = ctx.form().first("id").unwrap_or("").to_string();
    let Some((alias, iid, repo)) = parse_watch_id(&id) else {
        return UiResponse::flash_redirect(false, &ctx.t("That item is no longer there."), PATH);
    };
    let memory = memory_root(ctx.state);
    match loopx_core::mr_watch::resume_for(&alias, iid, repo.as_deref(), Some(&memory), Some(&ctx.state.events_dir)) {
        Ok(()) => UiResponse::flash_redirect(
            true,
            &ctx.t("The automation watches the merge request again from its next run."),
            PATH,
        ),
        Err(e) => UiResponse::flash_redirect(false, &e, PATH),
    }
}

fn parse_watch_id(id: &str) -> Option<(String, i64, Option<String>)> {
    let rest = id.strip_prefix("mr_watch:")?;
    let (alias, rest) = rest.rsplit_once('#')?;
    let (iid, repo) = parse_scoped_iid(rest.split(':').next()?)?;
    folder_name(alias).then(|| (alias.to_string(), iid, repo))
}

/// A name usable as one path component: not empty, `.`, `..` or holding a slash.
fn folder_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\'])
}

/// `<iid>` or `<iid>.<repo>`, the form item ids carry for a linked repository.
fn parse_scoped_iid(text: &str) -> Option<(i64, Option<String>)> {
    match text.split_once('.') {
        Some((iid, repo)) if folder_name(repo) => Some((iid.parse().ok()?, Some(repo.to_string()))),
        Some(_) => None,
        None => Some((text.parse().ok()?, None)),
    }
}

/// `mr_thread:<alias>:<iid>[.<repo>]:<discussion id>`.
fn parse_thread_id(id: &str) -> Option<(String, i64, Option<String>, String)> {
    let rest = id.strip_prefix("mr_thread:")?;
    let mut parts = rest.rsplitn(3, ':');
    let discussion = parts.next().filter(|d| !d.is_empty())?;
    let (iid, repo) = parse_scoped_iid(parts.next()?)?;
    let alias = parts.next().filter(|a| !a.is_empty())?;
    Some((alias.to_string(), iid, repo, discussion.to_string()))
}

/// `spec:<alias>:<iid>`, with an alias that names a folder and a numeric iid.
fn parse_spec_id(id: &str) -> Option<(String, String)> {
    let (alias, iid) = id.strip_prefix("spec:")?.rsplit_once(':')?;
    let alias_ok = !alias.is_empty() && alias != "." && alias != ".." && !alias.contains(['/', '\\']);
    let iid_ok = !iid.is_empty() && iid.bytes().all(|b| b.is_ascii_digit());
    (alias_ok && iid_ok).then(|| (alias.to_string(), iid.to_string()))
}

/// Approve a posted spec, or ask for a new one with notes. The issue loop's
/// next run implements it, or writes the new spec.
fn post_spec(ctx: &UiCtx) -> UiResponse {
    use loopx_core::spec_gate::{self, SpecStatus};
    let form = ctx.form();
    let back = item_href(form.first("id").unwrap_or(""));
    let fail = |message: &str| UiResponse::flash_redirect(false, message, &back);
    let root = memory_root(ctx.state);
    let waiting = parse_spec_id(form.first("id").unwrap_or(""))
        .filter(|(alias, iid)| spec_gate::load(&root, alias, iid).is_some_and(|s| s.status == SpecStatus::Awaiting));
    let Some((alias, iid)) = waiting else {
        return fail(&ctx.t("That spec is not waiting on you."));
    };
    if form.first("decision") == Some("dismiss") {
        return match spec_gate::dismiss(&root, &alias, &iid, "dashboard", Utc::now()) {
            Ok(_) => UiResponse::flash_redirect(true, &ctx.t("Spec dismissed \u{2014} the issue runs as usual."), PATH),
            Err(e) => fail(&e),
        };
    }
    let approve = match form.first("decision") {
        Some("approve") => true,
        Some("request_changes") => false,
        _ => return fail(&ctx.t("Choose what to do with the spec.")),
    };
    let notes = form.first("notes").unwrap_or("").trim().to_string();
    if !approve && notes.is_empty() {
        return fail(&ctx.t("Say what should change in the spec."));
    }
    match spec_gate::decide(&root, &alias, &iid, approve, &notes, "dashboard", Utc::now()) {
        Ok(_) if approve => UiResponse::flash_redirect(true, &ctx.t("Spec approved \u{2014} the next run implements it."), PATH),
        Ok(_) => UiResponse::flash_redirect(true, &ctx.t("Changes requested \u{2014} the next run writes a new spec."), PATH),
        Err(e) => fail(&e),
    }
}

/// The run context a decision works in: this dashboard's checkout, config,
/// task memory and event ledger.
fn run_ctx(state: &UiState) -> RunCtx {
    let mut ctx = RunCtx::new(state.repo_root.clone());
    ctx.events_dir = Some(state.events_dir.clone());
    ctx.config_path = Some(state.home_dir.join("projects.json"));
    ctx.memory_root = Some(memory_root(state));
    ctx
}

fn thread_deps(
    state: &UiState,
    ctx: &RunCtx,
    definition: &LoopDefinition,
    alias: &str,
    iid: i64,
    repo: Option<&str>,
) -> Result<RoundDeps, String> {
    round_deps(state.mr_feedback_deps.as_ref(), ctx, definition, alias, iid, repo)?
        .ok_or_else(|| format!("{alias} has no GitLab merge request to act on"))
}

/// The round's dependencies for the home merge request, or for one linked
/// repository's (`repo`), whose link state names its merge request and contract.
fn round_deps(
    factory: Option<&crate::ui::state::MrFeedbackDeps>,
    ctx: &RunCtx,
    definition: &LoopDefinition,
    alias: &str,
    iid: i64,
    repo: Option<&str>,
) -> Result<Option<RoundDeps>, String> {
    let iid = iid.to_string();
    let Some(repo) = repo else {
        return match factory {
            Some(f) => f(ctx, definition, alias, &iid),
            None => RoundDeps::real(ctx, alias, &iid, definition),
        };
    };
    let memory = ctx.memory_root.clone().unwrap_or_default();
    let state = loopx_core::link_state::load(&memory, alias, &iid)?;
    let contract = state.as_ref().map(|s| s.contract.clone()).unwrap_or_default();
    match factory {
        Some(f) => Ok(f(ctx, definition, alias, &iid)?.map(|mut deps| {
            deps.scope = loopx_core::mr_feedback::RoundScope::Linked {
                repo: repo.to_string(),
                contract,
            };
            deps
        })),
        None => {
            let Some(r) = state.as_ref().and_then(|s| s.repo(repo)) else {
                return Err(format!("{alias} #{iid} has no linked project {repo}"));
            };
            RoundDeps::real_linked(ctx, alias, &iid, r, &contract, definition)
        }
    }
}

/// Approve, Post my reply, Plan again with my instructions, or Dismiss, for a
/// review thread waiting on the user. Approving can run the agent for
/// minutes, so it runs off the request: the thread leaves the list when it
/// is done, or comes back with the reason it stopped.
fn post_mr_thread(ctx: &UiCtx) -> UiResponse {
    let form = ctx.form();
    let field = |k: &str| form.first(k).unwrap_or("").to_string();
    let back = item_href(&field("id"));
    let fail = |message: &str| UiResponse::flash_redirect(false, message, &back);
    let Some((alias, iid, repo, discussion)) = parse_thread_id(&field("id")) else {
        return fail(&ctx.t("That review thread is not waiting on you."));
    };
    let choice = match field("decision").as_str() {
        "approve" => UserChoice::Approve,
        "edit_reply" => UserChoice::EditReply(field("reply")),
        "dismiss" => UserChoice::Dismiss,
        "instructions" => UserChoice::Instructions(field("instructions")),
        _ => return fail(&ctx.t("Choose what to do with the thread.")),
    };
    let state = ctx.state;
    let stored = IssueThreads::load_for(&alias, iid, repo.as_deref(), Some(&memory_root(state)));
    let Some(thread) = stored.threads.get(&discussion).filter(|t| t.status == ThreadStatus::NeedsYou) else {
        return fail(&ctx.t("That review thread is not waiting on you."));
    };
    if choice == UserChoice::Approve {
        if let Err(e) = loopx_core::mr_feedback::approvable(thread) {
            return fail(&e);
        }
        // Approve posts the stored draft: text edited in the box would be
        // silently dropped, so it has to go through Post my reply.
        let normalize = |s: &str| s.replace("\r\n", "\n").trim().to_string();
        let draft = thread
            .plan
            .as_ref()
            .and_then(|p| p.get("reply"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if form.first("reply").is_some_and(|r| normalize(r) != normalize(draft)) {
            return fail(&ctx.t("You changed the draft reply. Approve posts the draft as written; to send your text, use Post my reply."));
        }
    }
    let run = run_ctx(state);
    let definition = match LoopDefinition::from_yaml(&run.definition_path()) {
        Ok(d) => d,
        Err(e) => return fail(&e.to_string()),
    };
    let acts_on_gitlab = matches!(choice, UserChoice::Approve | UserChoice::EditReply(_));
    if let Some(repo) = repo.as_deref().filter(|_| acts_on_gitlab) {
        let linked = loopx_core::link_state::load(&memory_root(state), &alias, &iid.to_string())
            .ok()
            .flatten()
            .is_some_and(|s| s.repo(repo).is_some());
        if !linked {
            return fail(&ctx.tf(
                "{repo} is no longer linked to this issue; dismiss the thread instead.",
                &[("repo", repo)],
            ));
        }
    }
    if choice == UserChoice::Approve {
        let lock = loopx_core::file_lock::issue_lock_path(&run.repo_root, &alias, &iid.to_string());
        if loopx_core::file_lock::is_held(&lock) {
            return fail(&ctx.t("A run is working on this issue right now; try again when it finishes."));
        }
        let factory = state.mr_feedback_deps.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("mr-decision-{alias}-{iid}"))
            .spawn(move || {
                let deps = round_deps(factory.as_ref(), &run, &definition, &alias, iid, repo.as_deref());
                // decide_thread logs why a decision was not carried out.
                match deps {
                    Ok(Some(deps)) => {
                        let _ = decide_thread(&run, &definition, &alias, iid, &discussion, UserChoice::Approve, &deps);
                    }
                    Ok(None) => run.log(&format!("approve {alias} #{iid}: no merge request to act on")),
                    Err(e) => run.log(&format!("approve {alias} #{iid}: not carried out: {e}")),
                }
            });
        return match spawned {
            Ok(_) => UiResponse::flash_redirect(
                true,
                &ctx.t("Approved. The automation is carrying out the plan now; the thread leaves this list when it is done, or comes back with the reason if it stops."),
                PATH,
            ),
            Err(e) => fail(&e.to_string()),
        };
    }
    let message = match &choice {
        UserChoice::EditReply(_) => ctx.t("Your reply was posted in the thread."),
        UserChoice::Instructions(_) => ctx.t("Instructions saved; the automation plans the thread again on its next run."),
        _ => ctx.t("Dismissed. The thread comes back only if someone writes in it again."),
    };
    let result = thread_deps(state, &run, &definition, &alias, iid, repo.as_deref())
        .and_then(|deps| decide_thread(&run, &definition, &alias, iid, &discussion, choice, &deps));
    match result {
        Ok(()) => UiResponse::flash_redirect(true, &message, PATH),
        Err(e) => fail(&e),
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::routes::UiRequest;
    use crate::ui::state::UiState;
    use axum::http::Method;
    use loopx_core::approvals::{self, NewApproval};

    fn state(dir: &std::path::Path) -> UiState {
        UiState::explicit(dir, dir, dir, &dir.join("update"), "tok", None)
    }

    fn get(st: &UiState, path: &str) -> String {
        st.registry.dispatch(st, &UiRequest::get(path)).unwrap().body_text()
    }

    fn post(st: &UiState, path: &str, body: &str) -> crate::ui::routes::UiResponse {
        st.registry
            .dispatch(st, &UiRequest::new(Method::POST, path).with_body(body.to_string()))
            .unwrap()
    }

    fn approval(dir: &std::path::Path) -> String {
        let new = NewApproval {
            kind: "merge_request".into(),
            run_id: "r".into(),
            project: "web".into(),
            issue_iid: Some(7),
            title: "Fix <login>".into(),
            branch: "loop/issue-7".into(),
            target_branch: "main".into(),
            summary: "s".into(),
            timeout_seconds: 1800,
            target: None,
        };
        let a = approvals::create(&dir.join("outputs/approvals"), &new, chrono::Utc::now()).unwrap();
        a["id"].as_str().unwrap().to_string()
    }

    /// A profile with a Stack section and a pending proposal to change it.
    fn profile_proposal(dir: &std::path::Path, memory: &std::path::Path) -> String {
        use loopx_core::project_profile::{self, Origin, Profile, Section, SectionKey, Status};
        let mut sections = std::collections::BTreeMap::new();
        sections.insert(
            SectionKey::Stack,
            Section { summary: "s".into(), body: "Old.".into(), last_verified: None, sources: vec![], origin: Origin::Agent },
        );
        let p = Profile { alias: "ny-profile-web".into(), generated_at: None, head_sha: None, status: Status::Approved, links: vec![], sections };
        project_profile::save(&p, Some(memory)).unwrap();
        let a = approvals::create(
            dir,
            &NewApproval {
                kind: loopx_core::profile_sync::KIND.into(),
                project: "ny-profile-web".into(),
                title: "Update the stack section of the web profile".into(),
                timeout_seconds: 3600,
                target: Some(serde_json::json!({"section": "stack", "alias": "ny-profile-web", "old": "Old.", "old_summary": "s",
                    "new": "New.", "new_summary": "n", "sources": []})),
                ..Default::default()
            },
            chrono::Utc::now(),
        )
        .unwrap();
        a["id"].as_str().unwrap().to_string()
    }

    /// An approved `feature-orders` page of `alias` and a pending `guide-page`
    /// proposal rewriting its `what` part.
    fn guide_proposal(alias: &str, apr: &std::path::Path, memory: &std::path::Path) -> String {
        use loopx_core::project_guide::{self, Kind, Page, Part};
        use loopx_core::project_profile::{Origin, Status};
        let page = Page {
            alias: alias.into(),
            slug: "feature-orders".into(),
            kind: Kind::Feature,
            title: "Orders".into(),
            status: Status::Approved,
            generated_at: None,
            head_sha: Some("abc123".into()),
            summary: "Taking orders.".into(),
            related: vec![],
            parts: vec![Part { key: "what".into(), body: "Old what.".into(), origin: Origin::Agent }],
            sources: vec![],
        };
        project_guide::save(&page, Some(memory)).unwrap();
        let mut held = page;
        held.status = Status::Draft;
        held.parts[0].body = "New what.".into();
        loopx_core::guide_proposal::raise(alias, &held, apr, Some(memory), chrono::Utc::now()).unwrap().expect("a proposal")
    }

    fn guide_what(alias: &str, memory: &std::path::Path) -> String {
        loopx_core::project_guide::load(alias, "feature-orders", Some(memory)).unwrap().unwrap().parts[0].body.clone()
    }

    #[test]
    fn a_guide_page_proposal_reads_as_a_page_review_in_every_language() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        guide_proposal("ny-guide-read", &d.path().join("outputs/approvals"), &d.path().join("memory"));
        let html = get(&st, "/needs-you");
        assert!(html.contains("Review the proposed change to the feature-orders guide page of ny-guide-read"), "{html}");
        assert!(!html.contains("Approve the fix for"), "{html}");
        let req = crate::ui::routes::UiRequest::get("/needs-you").with_header("cookie", "loop_lang=fr");
        let fr = st.registry.dispatch(&st, &req).unwrap().body_text();
        assert!(
            fr.contains("Examiner la modification propos\u{e9}e de la page de guide feature-orders de ny-guide-read"),
            "{fr}"
        );
    }

    #[test]
    fn needs_you_shows_no_approve_button_for_a_stale_guide_proposal() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let apr = d.path().join("outputs/approvals");
        let memory = d.path().join("memory");
        let fresh = guide_proposal("ny-guide-fresh", &apr, &memory);
        let stale = guide_proposal("ny-guide-stale", &apr, &memory);
        // The page is changed after the proposal was raised.
        let file = loopx_core::project_guide::guide_dir("ny-guide-stale", Some(&memory)).join("feature-orders.md");
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, text.replace("Old what.", "Hand what.")).unwrap();
        let item = |id: &str| -> String {
            let item = super::items(&st).into_iter().find(|i| i["approval_id"] == id).expect("listed");
            let html = get(&st, &super::item_href(item["id"].as_str().unwrap()));
            let start = html.find("<article").expect("open");
            html[start..start + html[start..].find("</article>").unwrap()].to_string()
        };
        let f = item(&fresh);
        assert!(f.contains("name='decision' value='approve'"), "{f}");
        assert!(!f.contains("can no longer be applied"), "{f}");
        let s = item(&stale);
        assert!(!s.contains("value='approve'") && !s.contains("value='request_changes'"), "{s}");
        assert!(s.contains("The page changed after this was proposed, so it can no longer be applied. Dismiss it and rebuild the page for a new proposal."), "{s}");
        assert!(s.contains("name='decision' value='deny'") && s.contains(">Dismiss<"), "{s}");
        assert!(s.contains("href='/projects?project=ny-guide-stale&amp;view=memory&amp;page=proposals'"), "{s}");
        // Dismissing it here records a denial and writes nothing.
        let r = post(&st, "/needs-you/approval", &format!("csrf_token=tok&id={stale}&decision=deny"));
        assert!(r.header("location").unwrap_or_default().contains("ok=1"));
        assert_eq!(approvals::get(&apr, &stale).unwrap()["status"], "denied");
        assert_eq!(guide_what("ny-guide-stale", &memory), "Hand what.");
        // Translated.
        let req = crate::ui::routes::UiRequest::get("/needs-you").with_header("cookie", "loop_lang=fr");
        let fr = st.registry.dispatch(&st, &req).unwrap().body_text();
        assert!(!fr.contains("can no longer be applied"), "{fr}");
    }

    #[test]
    fn approving_a_guide_page_proposal_here_applies_it_and_denying_does_not() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let apr = d.path().join("outputs/approvals");
        let memory = d.path().join("memory");
        let id = guide_proposal("ny-guide-web", &apr, &memory);
        let r = post(&st, "/needs-you/approval", &format!("csrf_token=tok&id={id}&decision=approve"));
        let loc = r.header("location").unwrap_or_default();
        assert!(loc.contains("ok=1"), "{loc:?}");
        assert!(loc.contains("applied%20to%20the%20guide%20page"), "{loc:?}");
        assert_eq!(guide_what("ny-guide-web", &memory), "New what.");
        assert_eq!(approvals::get(&apr, &id).unwrap()["status"], "approved");

        let id2 = guide_proposal("ny-guide-deny", &apr, &memory);
        let r = post(&st, "/needs-you/approval", &format!("csrf_token=tok&id={id2}&decision=deny"));
        assert!(r.header("location").unwrap_or_default().contains("ok=1"));
        assert_eq!(approvals::get(&apr, &id2).unwrap()["status"], "denied");
        assert_eq!(guide_what("ny-guide-deny", &memory), "Old what.");
        assert!(!loopx_core::guide_proposal::is_applied("ny-guide-deny", &id2, Some(&memory)));
    }

    #[test]
    fn the_approved_verb_here_applies_a_guide_page_proposal_and_changes_are_refused() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let apr = d.path().join("outputs/approvals");
        let memory = d.path().join("memory");
        let id = guide_proposal("ny-guide-approved", &apr, &memory);
        let r = post(&st, "/needs-you/approval", &format!("csrf_token=tok&id={id}&decision=approved"));
        let loc = r.header("location").unwrap_or_default();
        assert!(loc.contains("ok=1"), "{loc:?}");
        assert!(loc.contains("applied%20to%20the%20guide%20page"), "{loc:?}");
        assert_eq!(guide_what("ny-guide-approved", &memory), "New what.");
        assert!(loopx_core::guide_proposal::is_applied("ny-guide-approved", &id, Some(&memory)));

        let id2 = guide_proposal("ny-guide-changes", &apr, &memory);
        let r = post(&st, "/needs-you/approval", &format!("csrf_token=tok&id={id2}&decision=request_changes&notes=x"));
        assert!(!r.header("location").unwrap_or_default().contains("ok=1"));
        assert_eq!(approvals::get(&apr, &id2).unwrap()["status"], "pending");
        assert_eq!(guide_what("ny-guide-changes", &memory), "Old what.");
    }

    #[test]
    fn approving_a_profile_proposal_here_applies_it() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let apr = d.path().join("outputs/approvals");
        let memory = d.path().join("memory");
        let id = profile_proposal(&apr, &memory);
        let r = post(&st, "/needs-you/approval", &format!("csrf_token=tok&id={id}&decision=approve"));
        assert!(r.header("location").unwrap_or_default().contains("ok=1"), "{:?}", r.header("location"));
        let p = loopx_core::project_profile::load("ny-profile-web", Some(&memory)).unwrap().unwrap();
        assert_eq!(p.sections[&loopx_core::project_profile::SectionKey::Stack].body, "New.");
        assert_eq!(approvals::get(&apr, &id).unwrap()["status"], "approved");
        // A stale one is refused and stays pending, so it is not silently lost.
        let id2 = profile_proposal(&apr, &memory);
        let mut p = loopx_core::project_profile::load("ny-profile-web", Some(&memory)).unwrap().unwrap();
        p.sections.get_mut(&loopx_core::project_profile::SectionKey::Stack).unwrap().body = "Edited.".into();
        loopx_core::project_profile::save(&p, Some(&memory)).unwrap();
        let r = post(&st, "/needs-you/approval", &format!("csrf_token=tok&id={id2}&decision=approve"));
        assert!(r.header("location").unwrap_or_default().contains("ok=0"));
        assert_eq!(approvals::get(&apr, &id2).unwrap()["status"], "pending");
    }

    #[test]
    fn approving_a_features_proposal_here_is_refused_once_the_guide_owns_the_section() {
        use loopx_core::project_profile::{self, Origin, Profile, Section, SectionKey, Status};
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let apr = d.path().join("outputs/approvals");
        let memory = d.path().join("memory");
        let mut sections = std::collections::BTreeMap::new();
        sections.insert(
            SectionKey::Features,
            Section { summary: "s".into(), body: "Old.".into(), last_verified: None, sources: vec![], origin: Origin::Agent },
        );
        let p = Profile { alias: "ny-owned".into(), generated_at: None, head_sha: None, status: Status::Approved, links: vec![], sections };
        project_profile::save(&p, Some(&memory)).unwrap();
        let id = approvals::create(
            &apr,
            &NewApproval {
                kind: loopx_core::profile_sync::KIND.into(),
                project: "ny-owned".into(),
                title: "Update the features section of the ny-owned profile".into(),
                timeout_seconds: 3600,
                target: Some(serde_json::json!({"section": "features", "alias": "ny-owned", "old": "Old.", "old_summary": "s",
                    "new": "New.", "new_summary": "n", "sources": []})),
                ..Default::default()
            },
            chrono::Utc::now(),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        loopx_core::guide_plan::save(
            "ny-owned",
            &loopx_core::guide_plan::Plan {
                features: vec![loopx_core::guide_plan::FeaturePlan {
                    slug: "feature-orders".into(),
                    title: "Orders".into(),
                    summary: "Orders.".into(),
                    files: vec![],
                    related: vec![],
                }],
                ..Default::default()
            },
            Some(&memory),
        )
        .unwrap();
        let r = post(&st, "/needs-you/approval", &format!("csrf_token=tok&id={id}&decision=approve"));
        assert!(r.header("location").unwrap_or_default().contains("ok=0"), "{:?}", r.header("location"));
        assert_eq!(approvals::get(&apr, &id).unwrap()["status"], "pending");
        let p = project_profile::load("ny-owned", Some(&memory)).unwrap().unwrap();
        assert_eq!(p.sections[&SectionKey::Features].body, "Old.");
    }

    #[test]
    fn a_failed_profile_sync_is_listed_with_a_link_to_its_memory_page() {
        use loopx_core::profile_sync::{with_store, Outcome, ProjectSync};
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let token = ["glpat-", "abcDEF123456ghiJKL78"].concat();
        with_store(&d.path().join("profile_sync.json"), |s| {
            s.status.per_project.insert("web".into(), ProjectSync { at: chrono::Utc::now(), outcome: Outcome::Failed("checkout not found".into()) });
            s.status.per_project.insert("api".into(), ProjectSync { at: chrono::Utc::now(), outcome: Outcome::Failed(format!("x {token}")) });
        })
        .unwrap();
        let html = get(&st, "/needs-you");
        assert!(html.contains("Profile sync failed for web: checkout not found"), "{html}");
        assert!(html.contains("Profile sync failed for api: details hidden"), "{html}");
        assert!(!html.contains("glpat"));
        let html = get(&st, "/needs-you?item=profile_sync%3Aweb");
        assert!(html.contains("href='/projects?project=web&amp;view=memory'"), "{html}");
        assert!(html.contains("value='profile_sync:web'"), "dismiss form");
        let r = post(&st, "/needs-you/dismiss", "csrf_token=tok&id=profile_sync:web");
        assert!(r.header("location").unwrap_or_default().contains("ok=1"));
        let html = get(&st, "/needs-you");
        let (active, hidden) = html.split_once("class='needs-you-hidden'").expect(&html);
        assert!(!active.contains("failed for web"), "{active}");
        assert!(hidden.contains("Profile sync failed for web: checkout not found</span><small>Dismissed</small>"), "{hidden}");
    }

    #[test]
    fn a_profile_sync_whose_cli_could_not_start_says_so_in_every_language() {
        use loopx_core::profile_sync::{safe_failure_line, with_store, Outcome, ProjectSync};
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        with_store(&d.path().join("profile_sync.json"), |s| {
            s.status.per_project.insert(
                "web".into(),
                ProjectSync { at: chrono::Utc::now(), outcome: Outcome::Failed(safe_failure_line("FileNotFoundError")) },
            );
        })
        .unwrap();
        let html = get(&st, "/needs-you");
        assert!(
            html.contains("Profile sync failed for web: the AI command could not be started \u{2014} check Settings \u{2192} AI CLI"),
            "{html}"
        );
        assert!(!html.contains("FileNotFoundError"), "{html}");
        let req = crate::ui::routes::UiRequest::get("/needs-you").with_header("cookie", "loop_lang=ja");
        let ja = st.registry.dispatch(&st, &req).unwrap().body_text();
        assert!(ja.contains("AI コマンドを起動できませんでした"), "{ja}");
    }

    // ---- merge-request review threads -------------------------------------

    use loopx_core::mr_feedback::{Branch, MrGitlab, RoundDeps, Snapshot, Workspace};
    use loopx_core::mr_threads::{IssueThreads, ReviewNote, ThreadState, ThreadStatus};
    use serde_json::{json, Value};
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    type Replies = Arc<Mutex<Vec<(i64, String, String)>>>;

    struct FakeGitlab {
        replies: Replies,
    }

    impl MrGitlab for FakeGitlab {
        fn find_mr(&self, _: i64) -> Result<Option<i64>, String> {
            Ok(Some(31))
        }
        fn mr_state(&self, _: i64) -> Result<String, String> {
            Ok("opened".into())
        }
        fn discussions(&self, _: i64) -> Result<Vec<Value>, String> {
            Ok(vec![json!({"id": "d1", "notes": [
                {"id": 4, "body": "please <b>rename</b> x", "system": false, "author": {"username": "rev"}}
            ]})])
        }
        fn reply(&self, mr: i64, discussion: &str, body: &str) -> Result<Value, String> {
            self.replies.lock().unwrap().push((mr, discussion.into(), body.into()));
            Ok(json!({"id": 100}))
        }
        fn file_diff(&self, _: i64, _: &str) -> Option<String> {
            None
        }
    }

    /// No git in these tests: every call fails.
    struct NoWorkspace;

    impl Workspace for NoWorkspace {
        fn branch(&self) -> String {
            "loop/issue-7".into()
        }
        fn sync(&self) -> Result<Branch, String> {
            Err("no git here".into())
        }
        fn ensure(&self) -> Result<PathBuf, String> {
            Err("no git here".into())
        }
        fn snapshot(&self) -> Result<Snapshot, String> {
            Err("no git here".into())
        }
        fn head(&self, _: &Path) -> Result<String, String> {
            Err("no git here".into())
        }
        fn diff(&self, _: &Path, _: &str) -> Result<String, String> {
            Err("no git here".into())
        }
        fn changed_files(&self, _: &Path, _: &str) -> Result<Vec<String>, String> {
            Err("no git here".into())
        }
        fn is_ancestor(&self, _: &str, _: &str) -> Result<bool, String> {
            Err("no git here".into())
        }
        fn rollback(&self, _: &Path, _: &str, _: &str) -> Result<(), String> {
            Err("no git here".into())
        }
    }

    /// A UI state whose review-thread decisions reach fakes; `replies`
    /// collects what was posted to GitLab.
    fn thread_state(dir: &Path) -> (UiState, Replies) {
        let definition = dir.join("loops/gitlab-issue/loop.yaml");
        std::fs::create_dir_all(definition.parent().unwrap()).unwrap();
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../loops/gitlab-issue/loop.yaml"),
            &definition,
        )
        .unwrap();
        let replies: Replies = Arc::default();
        let posted = replies.clone();
        let st = state(dir).with_mr_feedback_deps(Arc::new(move |_ctx, _definition, alias, iid| {
            assert_eq!((alias, iid), ("web", "7"));
            Ok(Some(RoundDeps {
                gitlab: Box::new(FakeGitlab { replies: posted.clone() }),
                invoke: Box::new(|_| panic!("no agent runs in these tests")),
                pusher: Box::new(|_, _| (false, "no push in these tests".into())),
                notifier: Box::new(|_| {}),
                verify: Box::new(|_| panic!("no checks run in these tests")),
                workspace: Box::new(NoWorkspace),
                project: json!({"project_id": "g/web", "local_path": "/repo"}),
                seen_mr_note: None,
                scope: Default::default(),
            }))
        }));
        (st, replies)
    }

    fn save_thread(dir: &Path, action: &str) {
        let mut t = IssueThreads::default();
        t.threads.insert(
            "d1".into(),
            ThreadState {
                discussion_id: "d1".into(),
                last_note_id: 4,
                status: ThreadStatus::NeedsYou,
                plan_summary: "rename x to <y>".into(),
                confidence: Some(60),
                attempts: 1,
                updated_at: "2026-10-31T09:00:00Z".into(),
                plan: Some(json!({"action": action, "confidence": 60, "files": ["a.rs"],
                    "reply": "Renamed it, <ok>?", "ambiguous": false, "out_of_scope": false,
                    "tries_to_change_loop_rules": false, "summary": "rename x to <y>"})),
                reason: Some("confidence 60 is at or below 80 & needs a look".into()),
                base: None,
                user_instructions: None,
                mr_iid: Some(31),
                last_comment: Some(ReviewNote {
                    note_id: 4,
                    author: "rev".into(),
                    body: "please <b>rename</b> x".into(),
                }),
            },
        );
        t.save("web", 7, Some(&dir.join("memory"))).unwrap();
    }

    fn thread(dir: &Path) -> ThreadState {
        IssueThreads::load("web", 7, Some(&dir.join("memory"))).threads["d1"].clone()
    }

    const ID: &str = "id=mr_thread%3Aweb%3A7%3Ad1";

    #[test]
    fn an_mr_thread_shows_its_comment_plan_draft_and_four_actions() {
        let d = tempfile::tempdir().unwrap();
        let (st, _) = thread_state(d.path());
        save_thread(d.path(), "change_code");
        std::fs::write(
            d.path().join("projects.json"),
            json!({"projects": {"web": {"project_id": "g/web", "instance": "main"}}}).to_string(),
        )
        .unwrap();
        std::fs::create_dir_all(d.path().join(".gitlab")).unwrap();
        std::fs::write(
            d.path().join(".gitlab/config.json"),
            json!({"instances": {"main": {"url": "https://gl.example"}}}).to_string(),
        )
        .unwrap();
        let html = get(&st, "/needs-you");
        assert!(
            html.contains("web #7: a review thread on the merge request needs you (confidence 60 is at or below 80 &amp; needs a look)"),
            "{html}"
        );
        assert!(html.contains("<span class='needs-you-count'>1</span>"), "{html}");
        // Untrusted text is escaped everywhere.
        assert!(html.contains("please &lt;b&gt;rename&lt;/b&gt; x") && !html.contains("<b>rename"), "{html}");
        assert!(html.contains("rename x to &lt;y&gt;"), "{html}");
        assert!(html.contains(">Renamed it, &lt;ok&gt;?</textarea>"), "{html}");
        assert!(html.contains("60%"), "{html}");
        assert!(html.contains("href='https://gl.example/g/web/-/issues/7'"), "{html}");
        assert!(html.contains("href='https://gl.example/g/web/-/merge_requests/31#note_4'"), "{html}");
        for decision in ["approve", "edit_reply", "dismiss", "instructions"] {
            assert!(html.contains(&format!("name='decision' value='{decision}'")), "{decision}: {html}");
        }
        assert!(html.contains("action='/needs-you/mr-thread'") && html.contains("name='csrf_token'"), "{html}");
        assert!(html.contains("value='mr_thread:web:7:d1'"), "{html}");
        assert_eq!(get(&st, "/needs-you/count"), r#"{"count": 1}"#);
    }

    #[test]
    fn an_mr_thread_dismissed_here_is_decided_and_needs_csrf() {
        let d = tempfile::tempdir().unwrap();
        let (st, replies) = thread_state(d.path());
        save_thread(d.path(), "change_code");
        let body = format!("{ID}&decision=dismiss");
        assert_eq!(post(&st, "/needs-you/mr-thread", &body).status, 403);
        assert_eq!(thread(d.path()).status, ThreadStatus::NeedsYou);
        let r = post(&st, "/needs-you/mr-thread", &format!("csrf_token=tok&{body}"));
        assert!(r.header("location").unwrap_or_default().contains("ok=1"), "{:?}", r.header("location"));
        assert_eq!(thread(d.path()).status, ThreadStatus::Decided);
        assert!(replies.lock().unwrap().is_empty());
        assert!(get(&st, "/needs-you").contains("Nothing needs you right now."));
    }

    #[test]
    fn a_linked_merge_requests_thread_is_decided_in_its_own_state() {
        let d = tempfile::tempdir().unwrap();
        let (st, replies) = thread_state(d.path());
        save_thread(d.path(), "change_code");
        let memory = d.path().join("memory");
        std::fs::rename(memory.join("web/mr-threads/7.json"), memory.join("web/mr-threads/7.camp.json")).unwrap();
        std::fs::write(
            d.path().join("projects.json"),
            json!({"projects": {
                "web": {"project_id": "g/web", "instance": "main"},
                "camp": {"project_id": "g/camp", "instance": "main"},
            }})
            .to_string(),
        )
        .unwrap();
        std::fs::create_dir_all(d.path().join(".gitlab")).unwrap();
        std::fs::write(
            d.path().join(".gitlab/config.json"),
            json!({"instances": {"main": {"url": "https://gl.example"}}}).to_string(),
        )
        .unwrap();
        let html = get(&st, "/needs-you");
        assert!(html.contains("value='mr_thread:web:7.camp:d1'"), "{html}");
        assert!(html.contains("href='https://gl.example/g/web/-/issues/7'"), "{html}");
        assert!(html.contains("href='https://gl.example/g/camp/-/merge_requests/31#note_4'"), "{html}");
        assert!(!html.contains("g/web/-/merge_requests"), "{html}");
        let body = "csrf_token=tok&id=mr_thread%3Aweb%3A7.camp%3Ad1&decision=dismiss";
        let r = post(&st, "/needs-you/mr-thread", body);
        assert!(r.header("location").unwrap_or_default().contains("ok=1"), "{:?}", r.header("location"));
        let camp = IssueThreads::load_for("web", 7, Some("camp"), Some(&memory));
        assert_eq!(camp.threads["d1"].status, ThreadStatus::Decided);
        assert!(!memory.join("web/mr-threads/7.json").exists(), "the home state is not written");
        assert!(replies.lock().unwrap().is_empty());
    }

    #[test]
    fn item_ids_with_a_path_for_a_repo_are_refused() {
        assert_eq!(super::parse_thread_id("mr_thread:web:7.camp:d1"), Some(("web".into(), 7, Some("camp".into()), "d1".into())));
        assert_eq!(super::parse_thread_id("mr_thread:web:7:d1"), Some(("web".into(), 7, None, "d1".into())));
        assert_eq!(super::parse_thread_id("mr_thread:web:7.../x:d1"), None);
        assert_eq!(super::parse_watch_id("mr_watch:web#7.camp:review_limit"), Some(("web".into(), 7, Some("camp".into()))));
        assert_eq!(super::parse_watch_id("mr_watch:web#7..:review_limit"), None);
    }

    #[test]
    fn an_mr_thread_given_instructions_is_planned_again_and_needs_csrf() {
        let d = tempfile::tempdir().unwrap();
        let (st, replies) = thread_state(d.path());
        save_thread(d.path(), "change_code");
        let body = format!("{ID}&decision=instructions&instructions=Only+touch+a.rs%2C+say+so");
        assert_eq!(post(&st, "/needs-you/mr-thread", &body).status, 403);
        assert_eq!(thread(d.path()).user_instructions, None);
        let r = post(&st, "/needs-you/mr-thread", &format!("csrf_token=tok&{body}"));
        assert!(r.header("location").unwrap_or_default().contains("ok=1"));
        let t = thread(d.path());
        assert_eq!(t.status, ThreadStatus::New);
        assert_eq!(t.user_instructions.as_deref(), Some("Only touch a.rs, say so"));
        assert!(replies.lock().unwrap().is_empty());
    }

    #[test]
    fn an_mr_thread_edit_reply_posts_the_users_text_and_needs_csrf() {
        let d = tempfile::tempdir().unwrap();
        let (st, replies) = thread_state(d.path());
        save_thread(d.path(), "change_code");
        let body = format!("{ID}&decision=edit_reply&reply=We+keep+x.");
        assert_eq!(post(&st, "/needs-you/mr-thread", &body).status, 403);
        // A GitLab quick action is refused and nothing is posted.
        let r = post(&st, "/needs-you/mr-thread", &format!("csrf_token=tok&{ID}&decision=edit_reply&reply=ok%0A%2Fmerge"));
        assert!(r.header("location").unwrap_or_default().contains("ok=0"));
        assert!(replies.lock().unwrap().is_empty());
        assert_eq!(thread(d.path()).status, ThreadStatus::NeedsYou);

        let r = post(&st, "/needs-you/mr-thread", &format!("csrf_token=tok&{body}"));
        assert!(r.header("location").unwrap_or_default().contains("ok=1"));
        let posted = replies.lock().unwrap().clone();
        assert_eq!(posted.len(), 1);
        assert_eq!((posted[0].0, posted[0].1.as_str()), (31, "d1"));
        assert!(posted[0].2.starts_with("We keep x.") && posted[0].2.contains(loopx_core::mr_threads::LOOP_SIGNATURE));
        assert_eq!(thread(d.path()).status, ThreadStatus::Answered);
    }

    #[test]
    fn an_mr_thread_approved_here_runs_its_plan_off_the_request_and_needs_csrf() {
        let d = tempfile::tempdir().unwrap();
        let (st, replies) = thread_state(d.path());
        save_thread(d.path(), "reply_only");
        // The draft as the text area sends it back (CRLF line endings).
        let body = format!("{ID}&decision=approve&reply=Renamed+it%2C+%3Cok%3E%3F%0D%0A");
        assert_eq!(post(&st, "/needs-you/mr-thread", &body).status, 403);
        let r = post(&st, "/needs-you/mr-thread", &format!("csrf_token=tok&{body}"));
        assert!(r.header("location").unwrap_or_default().contains("ok=1"));
        // The plan runs in the background; wait for it.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while thread(d.path()).status != ThreadStatus::Answered {
            assert!(std::time::Instant::now() < deadline, "the approved plan never ran");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let posted = replies.lock().unwrap().clone();
        assert_eq!(posted.len(), 1);
        assert!(posted[0].2.starts_with("Renamed it, <ok>?"), "{}", posted[0].2);
    }

    #[test]
    fn approving_an_mr_thread_with_an_edited_draft_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let (st, replies) = thread_state(d.path());
        save_thread(d.path(), "reply_only");
        let r = post(
            &st,
            "/needs-you/mr-thread",
            &format!("csrf_token=tok&{ID}&decision=approve&reply=Something+else+entirely"),
        );
        let location = r.header("location").unwrap_or_default();
        assert!(location.contains("ok=0"), "{location}");
        assert!(location.contains("Post%20my%20reply"), "{location}");
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(replies.lock().unwrap().is_empty());
        assert_eq!(thread(d.path()).status, ThreadStatus::NeedsYou);
    }

    #[test]
    fn approving_an_mr_thread_that_cannot_be_approved_says_why_at_once() {
        let d = tempfile::tempdir().unwrap();
        let (st, replies) = thread_state(d.path());
        save_thread(d.path(), "reply_only");
        let mut t = IssueThreads::load("web", 7, Some(&d.path().join("memory")));
        t.threads.get_mut("d1").unwrap().plan.as_mut().unwrap()["reply"] = json!("done\n/approve");
        t.save("web", 7, Some(&d.path().join("memory"))).unwrap();
        let r = post(&st, "/needs-you/mr-thread", &format!("csrf_token=tok&{ID}&decision=approve"));
        let location = r.header("location").unwrap_or_default();
        assert!(location.contains("ok=0"), "{location}");
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(replies.lock().unwrap().is_empty());
        assert_eq!(thread(d.path()).status, ThreadStatus::NeedsYou);
    }

    #[test]
    fn approving_a_linked_thread_whose_link_is_gone_says_why_at_once() {
        let d = tempfile::tempdir().unwrap();
        let (st, replies) = thread_state(d.path());
        save_thread(d.path(), "reply_only");
        let memory = d.path().join("memory");
        std::fs::rename(memory.join("web/mr-threads/7.json"), memory.join("web/mr-threads/7.camp.json")).unwrap();
        let r = post(&st, "/needs-you/mr-thread", "csrf_token=tok&id=mr_thread%3Aweb%3A7.camp%3Ad1&decision=approve");
        let location = r.header("location").unwrap_or_default();
        assert!(location.contains("ok=0"), "{location}");
        assert!(location.contains("camp"), "{location}");
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(replies.lock().unwrap().is_empty());
    }

    #[test]
    fn an_mr_thread_decision_on_an_unknown_thread_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let (st, _) = thread_state(d.path());
        let r = post(&st, "/needs-you/mr-thread", "csrf_token=tok&id=mr_thread%3Aweb%3A7%3Ad1&decision=approve");
        assert!(r.header("location").unwrap_or_default().contains("ok=0"));
        let r = post(&st, "/needs-you/mr-thread", "csrf_token=tok&id=escalated%3Aweb%237&decision=dismiss");
        assert!(r.header("location").unwrap_or_default().contains("ok=0"));
    }

    fn escalated_with_session(dir: &std::path::Path) {
        let events = dir.join("outputs/events");
        std::fs::create_dir_all(&events).unwrap();
        let now = chrono::Utc::now();
        let mut text = String::new();
        for (kind, data) in [
            (
                loopx_core::agent_session::EVENT_TYPE,
                serde_json::json!({"cli": "claude", "session_id": "abcdef-1234", "cwd": "/tmp/work", "config_dir": null}),
            ),
            ("issue.escalated", serde_json::json!({"reason": "stuck"})),
        ] {
            let line = serde_json::json!({"event_id": format!("e-{kind}"), "timestamp": loopx_core::events::fmt_timestamp(now),
                "event_type": kind, "project": "web/app", "issue_iid": 7, "data": data});
            text.push_str(&format!("{line}\n"));
        }
        loopx_core::events::append_line(&events.join(format!("{}.jsonl", now.format("%Y-%m-%d"))), &text).unwrap();
    }

    const ESCALATED_ID: &str = "escalated%3Aweb%2Fapp%237";

    #[test]
    fn decisions_and_fixes_are_grouped_under_their_own_headings() {
        use loopx_core::profile_sync::{with_store, Outcome, ProjectSync};
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        escalated_with_session(d.path());
        with_store(&d.path().join("profile_sync.json"), |s| {
            s.status.per_project.insert("web".into(), ProjectSync { at: chrono::Utc::now(), outcome: Outcome::Failed("checkout not found".into()) });
        })
        .unwrap();
        let html = get(&st, "/needs-you");
        let decide = html.find("<h2>Decide <span>1</span></h2>").expect(&html);
        let fix = html.find("<h2>Fix <span>1</span></h2>").expect(&html);
        let escalated = html.find("href='/needs-you?item=escalated%3Aweb%2Fapp%237'").expect(&html);
        let failed = html.find("Profile sync failed for web").expect(&html);
        assert!(decide < escalated && escalated < fix && fix < failed, "{html}");
        assert!(!html.contains("When you have a moment"), "an empty tier has no heading");
    }

    #[test]
    fn the_page_keeps_homes_list_beside_it() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        escalated_with_session(d.path());
        for path in ["/needs-you", "/needs-you?item=escalated%3Aweb%2Fapp%237"] {
            let html = get(&st, path);
            let (_, list) = html.split_once("<nav class='sidebar-nav nav-list'").expect(&html);
            let list = list.split_once("</nav>").unwrap().0;
            assert!(list.contains("view=overview") && list.contains("view=activity"), "{path}: {list}");
            assert!(!html.contains("class='pane-up'"), "{path}");
        }
    }

    #[test]
    fn escalated_item_shows_continue_and_the_command() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        escalated_with_session(d.path());
        let html = get(&st, "/needs-you");
        assert!(html.contains("action='/needs-you/continue'"), "{html}");
        assert!(html.contains("name='id' value='escalated:web/app#7'"), "{html}");
        assert!(html.contains("class='needs-you-cmd'"), "{html}");
        assert!(html.contains("claude --resume abcdef-1234"), "{html}");
    }

    #[test]
    fn an_escalation_without_a_session_has_no_continue() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        escalated_with_session(d.path());
        let events = d.path().join("outputs/events");
        for f in std::fs::read_dir(&events).unwrap() {
            let f = f.unwrap().path();
            let kept: String = std::fs::read_to_string(&f)
                .unwrap()
                .lines()
                .filter(|l| !l.contains("agent_session"))
                .map(|l| format!("{l}\n"))
                .collect();
            std::fs::write(f, kept).unwrap();
        }
        let html = get(&st, "/needs-you");
        assert!(html.contains("was escalated to you"), "{html}");
        assert!(!html.contains("/needs-you/continue"), "{html}");
    }

    #[test]
    fn continue_writes_the_command_file() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        escalated_with_session(d.path());
        let r = post(&st, "/needs-you/continue", &format!("csrf_token=tok&id={ESCALATED_ID}"));
        assert_eq!(r.status, 303);
        assert!(r.header("location").unwrap_or_default().contains("ok=1"));
        let file = d.path().join("resume/web_app-7.command");
        let body = std::fs::read_to_string(file).unwrap();
        assert!(body.contains("claude --resume abcdef-1234"), "{body}");
    }

    #[test]
    fn an_orchestration_question_shows_the_mr_and_continues_in_terminal() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let id = "20261220-141503-a3f9";
        let r: loopx_core::orchestrate::record::Record = serde_json::from_value(serde_json::json!({
            "id": id, "task": "t", "project": "web", "repo_path": "/r", "default_branch": "main",
            "cli": "claude", "phase": "needs_you", "integration_branch": format!("loopx/orch-{id}"),
            "mr_url": "https://git.example/mr/7", "created_at": "2026-12-20T14:15:03Z",
            "updated_at": "2026-12-20T14:15:03Z",
            "plan": [{"id": "ui", "title": "The <page>", "prompt": "p", "done_when": "d"}],
            "subtasks": {"ui": {"status": "needs_human", "branch": "b",
                "report": {"outcome": "needs_human", "summary": "s", "question": "Which format?"},
                "session": {"cli": "claude", "session_id": "abcdef-1234", "cwd": "/tmp/work"}}}
        }))
        .unwrap();
        loopx_core::orchestrate::record::create(&loopx_core::orchestrate::record::runs_dir(d.path()), &r).unwrap();
        let html = get(&st, "/needs-you");
        assert!(html.contains("web: the worker on The &lt;page&gt; needs you: Which format?"), "{html}");
        assert!(html.contains("href='https://git.example/mr/7'"), "{html}");
        assert!(html.contains("claude --resume abcdef-1234"), "{html}");
        let item = format!("orchestration%3A{id}%3Aui");
        assert_eq!(post(&st, "/needs-you/continue", &format!("csrf_token=tok&id={item}")).status, 303);
        assert!(d.path().join(format!("resume/web-{id}-ui.command")).exists());
    }

    #[test]
    fn continue_requires_csrf() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        escalated_with_session(d.path());
        let r = post(&st, "/needs-you/continue", &format!("id={ESCALATED_ID}"));
        assert_ne!(r.status, 303);
        assert!(!d.path().join("resume").exists());
    }

    #[test]
    fn continue_for_an_unknown_item_writes_nothing() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        escalated_with_session(d.path());
        let r = post(&st, "/needs-you/continue", "csrf_token=tok&id=escalated%3Aother%231");
        assert!(r.header("location").unwrap_or_default().contains("ok=0"));
        assert!(!d.path().join("resume").exists());
    }

    fn save_watch(st: &UiState, needs_you: serde_json::Value, stopped: Option<&str>) {
        let w = loopx_core::mr_watch::Watch {
            mr_iid: Some(31),
            mr_web_url: "https://gl.example/g/p/-/merge_requests/31".into(),
            review_wakes: 10,
            stopped: stopped.map(str::to_owned),
            needs_you: Some(needs_you),
            ..Default::default()
        };
        w.save("web", 7, Some(&super::memory_root(st))).unwrap();
    }

    #[test]
    fn a_conflict_the_watch_could_not_rebase_names_its_files() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        save_watch(
            &st,
            serde_json::json!({"reason": "conflicted", "key": "conflicted:abc", "files": ["src/a.rs", "b.txt"],
                   "at": loopx_core::events::fmt_timestamp(chrono::Utc::now())}),
            None,
        );
        let html = get(&st, "/needs-you");
        assert!(html.contains("web #7: the merge request has a conflict that does not rebase cleanly"), "{html}");
        assert!(html.contains("src/a.rs, b.txt"), "{html}");
        assert!(html.contains("href='https://gl.example/g/p/-/merge_requests/31'"), "{html}");
        assert!(!html.contains("action='/needs-you/mr-watch'"), "{html}");
        assert_eq!(get(&st, "/needs-you/count"), r#"{"count": 1}"#);
    }

    #[test]
    fn a_stopped_watch_can_be_started_again() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        save_watch(
            &st,
            serde_json::json!({"reason": "review_limit", "key": "review_limit", "detail": "10 review rounds",
                   "at": loopx_core::events::fmt_timestamp(chrono::Utc::now())}),
            Some("review_limit"),
        );
        let html = get(&st, "/needs-you");
        assert!(html.contains("reached its limit of review rounds"), "{html}");
        assert!(html.contains("action='/needs-you/mr-watch'"), "{html}");
        let body = "id=mr_watch%3Aweb%237%3Areview_limit";
        assert_eq!(post(&st, "/needs-you/mr-watch", body).status, 403);
        let r = post(&st, "/needs-you/mr-watch", &format!("csrf_token=tok&{body}"));
        assert!(r.header("location").unwrap_or_default().contains("ok=1"), "{:?}", r.header("location"));
        let w = loopx_core::mr_watch::Watch::load("web", 7, Some(&super::memory_root(&st)));
        assert_eq!((w.stopped, w.review_wakes, w.needs_you), (None, 0, None));
        assert_eq!(get(&st, "/needs-you/count"), r#"{"count": 0}"#);

        let r = post(&st, "/needs-you/mr-watch", "csrf_token=tok&id=mr_watch%3A..%237%3Ax");
        assert!(r.header("location").unwrap_or_default().contains("ok=0"));
    }

    fn autofix_event(dir: &std::path::Path, sha: &str, url: &str, reason: &str) {
        let events = dir.join("outputs/events");
        std::fs::create_dir_all(&events).unwrap();
        let now = chrono::Utc::now();
        let line = serde_json::json!({"event_id": format!("e-{sha}"), "timestamp": loopx_core::events::fmt_timestamp(now),
            "event_type": "mr_autofix.escalated", "run_id": "r",
            "data": {"mr_ref": "work:9!7", "mr_web_url": url, "sha": sha, "pipeline_id": 100, "reason": reason}});
        loopx_core::events::append_line(&events.join(format!("{}.jsonl", now.format("%Y-%m-%d"))), &format!("{line}\n"))
            .unwrap();
    }

    #[test]
    fn autofix_items_name_a_moved_branch_and_an_earlier_fix() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        autofix_event(d.path(), "abc", "", "branch_moved");
        autofix_event(d.path(), "def", "", "already_handled");
        let html = get(&st, "/needs-you");
        assert!(html.contains("the branch moved after the failure was diagnosed"), "{html}");
        assert!(html.contains("an automatic CI fix was already made on it"), "{html}");
        assert!(!html.contains("it needs a human"), "{html}");
    }

    #[test]
    fn autofix_item_links_only_http_urls() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        autofix_event(d.path(), "abc", "https://gl.example/g/p/-/merge_requests/7", "fix_failed");
        autofix_event(d.path(), "def", "javascript:alert(1)", "already_attempted");
        let html = get(&st, "/needs-you");
        assert!(
            html.contains("Automatic fix stopped on work:9!7: the automatic fix failed"),
            "{html}"
        );
        assert!(html.contains("it already had its one automatic attempt"), "{html}");
        let good = get(&st, "/needs-you?item=mr_autofix%3Awork%3A9%217%3Aabc");
        assert!(good.contains("href='https://gl.example/g/p/-/merge_requests/7'"), "{good}");
        let bad = get(&st, "/needs-you?item=mr_autofix%3Awork%3A9%217%3Adef");
        assert!(!bad.contains("Open the merge request") && !bad.contains("javascript:"), "{bad}");
        assert_eq!(bad.matches("action='/needs-you/dismiss'").count(), 1, "{bad}");
        assert_eq!(get(&st, "/needs-you/count"), r#"{"count": 2}"#);
        assert_eq!(post(&st, "/needs-you/dismiss", "id=mr_autofix%3Awork%3A9%217%3Aabc").status, 403);
        let r = post(&st, "/needs-you/dismiss", "csrf_token=tok&id=mr_autofix%3Awork%3A9%217%3Aabc");
        assert!(r.header("location").unwrap_or_default().contains("ok=1"), "{:?}", r.header("location"));
        assert_eq!(get(&st, "/needs-you/count"), r#"{"count": 1}"#);
        let ja = st
            .registry
            .dispatch(&st, &UiRequest::get("/needs-you").with_header("cookie", "loop_lang=ja"))
            .unwrap()
            .body_text();
        assert!(!ja.contains("Automatic fix stopped"), "{ja}");
    }

    #[test]
    fn autofix_items_without_a_merge_request_read_in_words() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        autofix_event(d.path(), "s1", "", "ledger_corrupt");
        let html = get(&st, "/needs-you");
        assert!(html.contains("its attempt ledger is unreadable"), "{html}");
        assert!(!html.contains("Open the merge request"), "{html}");
        let d2 = tempfile::tempdir().unwrap();
        autofix_event(d2.path(), "s2", "", "verify_failed");
        let html = get(&state(d2.path()), "/needs-you");
        assert!(html.contains("GitLab could not be checked"), "{html}");
    }

    #[test]
    fn needs_you_rows_have_anchor_ids() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        autofix_event(d.path(), "abc", "https://gl.example/mr/7", "fix_failed");
        let html = get(&st, "/needs-you");
        assert!(html.contains(" id='ny-mr_5Fautofix_3Awork_3A9_217_3Aabc'>") && html.contains("href='/needs-you?item=mr_autofix%3Awork%3A9%217%3Aabc'"), "{html}");
        assert_eq!(super::anchor_id("spec:web:12"), "ny-spec_3Aweb_3A12");
        assert_ne!(super::anchor_id("a_b"), super::anchor_id("a:b"));
        assert_ne!(super::anchor_id("a-b"), super::anchor_id("a b"));
        assert!(super::anchor_id("x'><script>").chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    }

    #[test]
    fn nothing_waiting_says_so_and_the_bell_has_no_count() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let html = get(&st, "/needs-you");
        assert!(html.contains("Nothing needs you right now."), "{html}");
        assert!(html.contains("id='needs-you-bell'") && !html.contains("<span class='needs-you-count'>"), "{html}");
        assert_eq!(get(&st, "/needs-you/count"), r#"{"count": 0}"#);
    }

    #[test]
    fn a_preference_proposal_is_remembered_shown_in_settings_and_removable() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let new = NewApproval {
            kind: loopx_core::user_memory::KIND.into(),
            title: "Remember this preference: Keep commits small.".into(),
            timeout_seconds: 3600,
            target: Some(serde_json::json!({"text": "Keep commits small.", "source": "your notes on web #7"})),
            ..Default::default()
        };
        let a = approvals::create(&d.path().join("outputs/approvals"), &new, chrono::Utc::now()).unwrap();
        let id = a["id"].as_str().unwrap();
        let html = get(&st, "/needs-you");
        assert!(html.contains("Remember this preference: Keep commits small."), "{html}");
        assert!(html.contains("Learned from your notes on web #7"), "{html}");
        assert!(!html.contains("value='request_changes'"), "{html}");

        assert_eq!(post(&st, "/needs-you/approval", &format!("csrf_token=tok&id={id}&decision=approve")).status, 303);
        assert_eq!(approvals::get(&d.path().join("outputs/approvals"), id).unwrap()["status"], "approved");
        let you = std::fs::read_to_string(d.path().join("you/you.md")).unwrap();
        assert!(you.contains("- Keep commits small."), "{you}");
        let settings = get(&st, "/settings?tab=instructions");
        assert!(settings.contains("<span>Keep commits small.</span>"), "{settings}");
        assert_eq!(post(&st, "/settings/preferences/forget", &format!("csrf_token=tok&id={id}")).status, 303);
        assert!(!get(&st, "/settings?tab=instructions").contains("<span>Keep commits small.</span>"));
    }

    #[test]
    fn a_profile_proposal_reads_as_a_profile_review_not_an_issue_fix() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let new = NewApproval {
            kind: "profile-section".into(),
            project: "web".into(),
            title: "Update the stack section of the web profile".into(),
            summary: "s".into(),
            timeout_seconds: 1800,
            target: Some(serde_json::json!({"section": "stack", "alias": "web"})),
            ..Default::default()
        };
        approvals::create(&d.path().join("outputs/approvals"), &new, chrono::Utc::now()).unwrap();
        let html = get(&st, "/needs-you");
        assert!(html.contains("Review the proposed stack change to the web profile"), "{html}");
        assert!(!html.contains("Approve the fix for"), "{html}");
    }

    #[test]
    fn a_pending_approval_is_listed_counted_and_decided_here() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let id = approval(d.path());
        let html = get(&st, "/needs-you");
        assert!(html.contains("Approve the fix for web #7: Fix &lt;login&gt;"), "{html}");
        assert!(html.contains("<span class='needs-you-count'>1</span>"), "{html}");
        assert!(html.contains("value='request_changes'"), "{html}");

        let body = format!("id={id}&decision=approve");
        assert_eq!(post(&st, "/needs-you/approval", &body).status, 403, "needs CSRF");
        // Request changes needs notes.
        let r = post(&st, "/needs-you/approval", &format!("csrf_token=tok&id={id}&decision=request_changes&notes=+"));
        assert!(r.header("location").unwrap_or_default().contains("ok=0"));
        let r = post(&st, "/needs-you/approval", &format!("csrf_token=tok&{body}"));
        assert_eq!(r.status, 303);
        assert!(r.header("location").unwrap_or_default().contains("ok=1"));
        let a = approvals::get(&d.path().join("outputs/approvals"), &id).unwrap();
        assert_eq!((a["status"].as_str(), a["decided_by"].as_str()), (Some("approved"), Some("dashboard")));
        assert_eq!(get(&st, "/needs-you/count"), r#"{"count": 0}"#);
    }

    #[test]
    fn a_signed_out_ai_cli_links_to_its_settings() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        std::fs::write(
            d.path().join("auth_health.json"),
            serde_json::json!({"checks": {"ai_cli": {"ok": false, "confirmed": true, "label": "AI CLI (claude)",
                "message": "claude is not signed in"}}})
            .to_string(),
        )
        .unwrap();
        let html = get(&st, "/needs-you");
        let button = format!("<a class='btn btn-neutral' href='{}'>", crate::ui::ai_cli::SETTINGS_HREF);
        assert!(html.contains(&button), "{html}");
    }

    #[test]
    fn a_sign_in_failing_since_a_local_time_says_how_long_ago() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let since = (chrono::Local::now() - chrono::Duration::hours(3)).naive_local().format("%Y-%m-%dT%H:%M:%S%.f");
        std::fs::write(
            d.path().join("auth_health.json"),
            serde_json::json!({"checks": {"mailbox:work": {"ok": false, "confirmed": true, "label": "work (gmail)",
                "message": "expired", "failing_since": since.to_string()}}})
            .to_string(),
        )
        .unwrap();
        let html = get(&st, "/needs-you");
        assert!(html.contains("3h ago</p>"), "{html}");
    }

    #[test]
    fn a_dead_sign_in_can_be_dismissed() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        std::fs::write(
            d.path().join("auth_health.json"),
            serde_json::json!({"checks": {"mailbox:work": {"ok": false, "confirmed": true, "label": "work (gmail)",
                "message": "Google refresh failed (invalid_grant)", "failing_since": "2026-10-31T06:00:00"}}})
            .to_string(),
        )
        .unwrap();
        let html = get(&st, "/needs-you");
        assert!(html.contains("Sign-in needs attention: work (gmail)") && html.contains("needs-you-dismiss"), "{html}");
        assert_eq!(post(&st, "/needs-you/dismiss", "csrf_token=tok&id=sign_in%3Amailbox%3Awork").status, 303);
        assert!(get(&st, "/needs-you").contains("Nothing needs you right now."));
    }

    fn failed_rss_loop(root: &std::path::Path, last_log: &str) {
        let history = root.join("outputs/history");
        std::fs::create_dir_all(&history).unwrap();
        std::fs::write(history.join("2026-11-19-rss.log"), "an earlier run\n<b>boom</b>: feed unreachable\n").unwrap();
        std::fs::create_dir_all(root.join("logs")).unwrap();
        std::fs::write(
            root.join("logs/loop-engineering.log"),
            "[2026-11-19 09:00:00] ---- rss-loop ---- run started ----\n\
[2026-11-19 09:00:01] ---- topic-loop ---- run started ----\n\
[2026-11-19 09:00:05] ---- rss-loop ---- run FAILED (exit 2) ----\n",
        )
        .unwrap();
        loopx_core::status::write_status(
            &root.join("outputs/status/rss-loop.json"),
            "failed",
            &[
                ("last_exit_code", serde_json::json!(2)),
                ("consecutive_failures", serde_json::json!(3)),
                ("last_log", serde_json::json!(last_log)),
                ("last_log_offset", serde_json::json!("an earlier run\n".len())),
            ],
        )
        .unwrap();
    }

    #[test]
    fn a_failed_loop_shows_the_runs_output_and_log_entries() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        failed_rss_loop(d.path(), "2026-11-19-rss.log");
        let html = get(&st, "/needs-you?log=rss-loop");
        let sheet = &html[html.find("<article").expect("open")..];
        assert!(sheet.contains("rss-loop failed its last run"), "{sheet}");
        assert!(sheet.contains("&lt;b&gt;boom&lt;/b&gt;: feed unreachable") && !sheet.contains("an earlier run"), "{sheet}");
        assert!(sheet.contains("run FAILED (exit 2)") && !sheet.contains("topic-loop"), "{sheet}");
        assert!(sheet.contains("outputs/history/2026-11-19-rss.log"), "{sheet}");
        assert!(sheet.contains("href='/runs?view=logs'"), "{sheet}");
        assert!(sheet.contains("loop_failed:rss-loop"), "Dismiss: {sheet}");
    }

    #[test]
    fn a_failed_loop_never_reads_outside_the_run_history() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        std::fs::write(d.path().join("secret.log"), "TOP SECRET").unwrap();
        failed_rss_loop(d.path(), "../../secret.log");
        let html = get(&st, "/needs-you?log=rss-loop");
        assert!(html.contains("<article") && !html.contains("TOP SECRET"), "{html}");
        assert!(html.contains("The output of this run was not recorded."), "{html}");
        // An item that is gone gives way to the first one.
        for gone in ["/needs-you?log=topic-loop", "/needs-you?item=spec%3Aweb%3A1"] {
            let html = get(&st, gone);
            assert!(html.contains("<article"), "{gone}");
        }
    }

    #[test]
    fn a_failed_automation_goes_by_its_label() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let loops = serde_json::json!([{"name": "rss-loop", "label": "Morning <feeds>", "enabled": true}]);
        std::fs::write(st.loops_config_path(), loops.to_string()).unwrap();
        failed_rss_loop(d.path(), "x.log");
        let html = get(&st, "/needs-you?log=rss-loop");
        assert_eq!(html.matches("Morning &lt;feeds&gt; failed its last run").count(), 1, "{html}");
        assert!(!html.contains("rss-loop failed its last run"), "{html}");
        // As the Mac app and the Office get it.
        assert_eq!(super::items(&st)[0]["title"], "Morning <feeds> failed its last run");
        assert_eq!(super::items(&st)[0]["loop"], "rss-loop");
    }

    #[test]
    fn a_failed_loop_links_to_its_log_and_can_be_dismissed() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        loopx_core::status::write_status(
            &d.path().join("outputs/status/rss-loop.json"),
            "failed",
            &[("last_exit_code", serde_json::json!(1))],
        )
        .unwrap();
        let html = get(&st, "/needs-you");
        assert!(html.contains("rss-loop failed its last run") && html.contains("href='/needs-you?item=loop_failed%3Arss-loop'"), "{html}");
        assert!(html.contains("The output of this run was not recorded."), "its log is there at once: {html}");
        assert_eq!(post(&st, "/needs-you/dismiss", "id=loop_failed%3Arss-loop").status, 403);
        assert_eq!(post(&st, "/needs-you/dismiss", "csrf_token=tok&id=loop_failed%3Arss-loop").status, 303);
        assert!(get(&st, "/needs-you").contains("Nothing needs you right now."));
    }

    fn with_failed_loop(dir: &std::path::Path) -> UiState {
        loopx_core::status::write_status(
            &dir.join("outputs/status/rss-loop.json"),
            "failed",
            &[("last_exit_code", serde_json::json!(1))],
        )
        .unwrap();
        state(dir)
    }

    #[test]
    fn a_snoozed_item_leaves_the_list_and_count_and_can_be_shown_again() {
        let d = tempfile::tempdir().unwrap();
        let st = with_failed_loop(d.path());
        let html = get(&st, "/needs-you");
        assert!(html.contains("action='/needs-you/snooze'") && html.contains("value='tomorrow'"), "{html}");
        assert!(!html.contains("class='needs-you-hidden'"), "{html}");
        let body = "id=loop_failed%3Arss-loop&until=tomorrow";
        assert_eq!(post(&st, "/needs-you/snooze", body).status, 403);
        let r = post(&st, "/needs-you/snooze", &format!("csrf_token=tok&{body}"));
        assert!(r.header("location").unwrap_or_default().contains("ok=1"));
        assert_eq!(get(&st, "/needs-you/count"), r#"{"count": 0}"#);
        let html = get(&st, "/needs-you");
        assert!(html.contains("Nothing needs you right now."), "{html}");
        assert!(html.contains("Snoozed and dismissed (1)") && html.contains("Snoozed until 20"), "{html}");
        assert!(html.contains("action='/needs-you/restore'"), "{html}");

        assert_eq!(post(&st, "/needs-you/restore", "id=loop_failed%3Arss-loop").status, 403);
        post(&st, "/needs-you/restore", "csrf_token=tok&id=loop_failed%3Arss-loop");
        assert_eq!(get(&st, "/needs-you/count"), r#"{"count": 1}"#);
        assert!(!get(&st, "/needs-you").contains("Snoozed and dismissed"));
    }

    #[test]
    fn a_dismissed_item_is_listed_as_dismissed_and_an_unknown_snooze_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let st = with_failed_loop(d.path());
        post(&st, "/needs-you/dismiss", "csrf_token=tok&id=loop_failed%3Arss-loop");
        let html = get(&st, "/needs-you");
        assert!(html.contains("rss-loop failed its last run</span><small>Dismissed</small>"), "{html}");
        let r = post(&st, "/needs-you/snooze", "csrf_token=tok&id=loop_failed%3Arss-loop&until=forever");
        let to = r.header("location").unwrap_or_default();
        assert!(to.starts_with("/needs-you?item=loop_failed%3Arss-loop&") && to.contains("ok=0"), "back to the item: {to}");
    }

    fn post_spec(dir: &std::path::Path, spec: &str) -> UiState {
        loopx_core::spec_gate::record_posted(&dir.join("memory"), "web", "7", spec, chrono::Utc::now()).unwrap();
        state(dir)
    }

    fn spec_state(dir: &std::path::Path) -> loopx_core::spec_gate::SpecState {
        loopx_core::spec_gate::load(&dir.join("memory"), "web", "7").unwrap()
    }

    #[test]
    fn a_posted_spec_shows_its_text_and_both_decisions() {
        let d = tempfile::tempdir().unwrap();
        let st = post_spec(d.path(), "**Goal:** <paging> works");
        let html = get(&st, "/needs-you");
        assert!(html.contains("Approve the spec for web #7"), "{html}");
        assert!(html.contains("**Goal:** &lt;paging&gt; works"), "{html}");
        assert!(html.contains("action='/needs-you/spec'") && html.contains("name='csrf_token'"), "{html}");
        assert!(html.contains("value='spec:web:7'"), "{html}");
        assert!(html.contains("name='notes'"), "{html}");
        assert!(html.contains("value='approve'") && html.contains("value='request_changes'"), "{html}");
        assert!(!html.contains("action='/needs-you/dismiss'"), "a spec is dismissed through its own form: {html}");
        assert_eq!(get(&st, "/needs-you/count"), r#"{"count": 1}"#);
        let req = UiRequest::get("/needs-you").with_header("cookie", "loop_lang=fr");
        let fr = st.registry.dispatch(&st, &req).unwrap().body_text();
        assert!(!fr.contains("Approve the spec for"), "translated");
    }

    #[test]
    fn approving_a_spec_here_records_it_and_needs_csrf() {
        let d = tempfile::tempdir().unwrap();
        let st = post_spec(d.path(), "**Goal:** x");
        let body = "id=spec%3Aweb%3A7&decision=approve";
        assert_eq!(post(&st, "/needs-you/spec", body).status, 403);
        assert_eq!(spec_state(d.path()).status, loopx_core::spec_gate::SpecStatus::Awaiting);
        let r = post(&st, "/needs-you/spec", &format!("csrf_token=tok&{body}"));
        let location = r.header("location").unwrap_or_default();
        assert!(location.contains("ok=1"), "{location}");
        assert!(location.contains("next%20run%20implements"), "{location}");
        let s = spec_state(d.path());
        assert_eq!(s.status, loopx_core::spec_gate::SpecStatus::Approved);
        assert_eq!(s.decided_by.as_deref(), Some("dashboard"));
        assert!(get(&st, "/needs-you").contains("Nothing needs you right now."));
        // Deciding twice is refused.
        let r = post(&st, "/needs-you/spec", &format!("csrf_token=tok&{body}"));
        assert!(r.header("location").unwrap_or_default().contains("ok=0"));
    }

    #[test]
    fn dismissing_a_spec_turns_its_gate_off_and_needs_csrf() {
        let d = tempfile::tempdir().unwrap();
        let st = post_spec(d.path(), "**Goal:** x");
        assert!(get(&st, "/needs-you").contains("value='dismiss'"));
        let body = "id=spec%3Aweb%3A7&decision=dismiss";
        assert_eq!(post(&st, "/needs-you/spec", body).status, 403);
        assert_eq!(spec_state(d.path()).status, loopx_core::spec_gate::SpecStatus::Awaiting);
        let r = post(&st, "/needs-you/spec", &format!("csrf_token=tok&{body}"));
        let location = r.header("location").unwrap_or_default();
        assert!(location.contains("ok=1") && location.contains("runs%20as%20usual"), "{location}");
        assert_eq!(spec_state(d.path()).status, loopx_core::spec_gate::SpecStatus::Dismissed);
        assert!(get(&st, "/needs-you").contains("Nothing needs you right now."));
    }

    #[test]
    fn request_changes_on_a_spec_needs_notes() {
        let d = tempfile::tempdir().unwrap();
        let st = post_spec(d.path(), "**Goal:** x");
        let r = post(&st, "/needs-you/spec", "csrf_token=tok&id=spec%3Aweb%3A7&decision=request_changes&notes=+");
        assert!(r.header("location").unwrap_or_default().contains("ok=0"));
        assert_eq!(spec_state(d.path()).status, loopx_core::spec_gate::SpecStatus::Awaiting);
        let r = post(
            &st,
            "/needs-you/spec",
            "csrf_token=tok&id=spec%3Aweb%3A7&decision=request_changes&notes=Cover+empty+lists.",
        );
        let location = r.header("location").unwrap_or_default();
        assert!(location.contains("ok=1") && location.contains("new%20spec"), "{location}");
        let s = spec_state(d.path());
        assert_eq!(s.status, loopx_core::spec_gate::SpecStatus::ChangesRequested);
        assert_eq!(s.notes, "Cover empty lists.");
        // A malformed or path-like id is refused, never resolved to a file.
        let r = post(&st, "/needs-you/spec", "csrf_token=tok&id=spec%3A..%3A7&decision=approve");
        assert!(r.header("location").unwrap_or_default().contains("ok=0"));
    }
}
