//! The release MR panel on the MR Review page's Merge requests view: pick a tracked
//! project and two branches, and an agent writes the MR (see
//! docs/superpowers/specs/2026-11-10-release-mr-panel-design.md).

use crate::ui::markdown::render_markdown;
use crate::ui::pyfmt::escape as h;
use crate::ui::pages::loops_common::flash_html;
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use loopx_core::config::Config;
use loopx_core::release_mr::api::{GitlabApi, ReleaseApi};
use loopx_core::agents::sealed::SealedHooks;
use loopx_core::release_mr::job::{self, ChatTurn, Mode, ReleaseJob};
use loopx_core::release_mr::run as runner;
use serde_json::Value;
use std::path::PathBuf;

const BACK: &str = "/loops/mr-review-loop?view=release";

pub fn register(r: &mut Registry) {
    r.get("/loops/mr-review-loop/release/branches", branches);
    r.get("/loops/mr-review-loop/release/progress", progress_fragment);
    r.post("/loops/mr-review-loop/release/markdown", markdown_preview);
    r.post("/loops/mr-review-loop/release/start", start);
    r.post("/loops/mr-review-loop/release/confirm", confirm);
    r.post("/loops/mr-review-loop/release/discard", discard);
    r.post("/loops/mr-review-loop/release/stop", stop);
    r.post("/loops/mr-review-loop/release/refine", refine);
    r.post("/loops/mr-review-loop/release/publish", publish);
}

// ---- projects and the real GitLab ---------------------------------------------------------------

/// `(alias, project entry)` for every tracked project, in the config's order.
fn tracked(ctx: &UiCtx) -> Vec<(String, Value)> {
    let Ok(config) = Config::load(&ctx.state.home_dir.join("projects.json")) else {
        return Vec::new();
    };
    config.aliases().unwrap_or_default().into_iter().filter_map(|a| config.project(&a).ok().map(|p| (a, p))).collect()
}

fn project_of(ctx: &UiCtx, alias: &str) -> Option<Value> {
    tracked(ctx).into_iter().find(|(a, _)| a == alias).map(|(_, p)| p)
}

fn project_id(project: &Value) -> String {
    project.get("project_id").and_then(Value::as_str).unwrap_or_default().to_string()
}

/// The real GitLab for a tracked project.
fn real_api(ctx: &UiCtx, project: &Value) -> Result<GitlabApi, String> {
    let path = ctx.state.user_home.join(".gitlab").join("config.json");
    let config: Value = std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    GitlabApi::for_project(&config, project)
}

fn jobs_dir(ctx: &UiCtx) -> PathBuf {
    job::jobs_dir(&ctx.state.home_dir)
}

fn cli_ready(ctx: &UiCtx) -> bool {
    let cli = loopx_core::ai_cli_config::get_selected_cli(&ctx.state.home_dir.join("ai_cli.json"));
    super::settings::general::cli_available(ctx, &[cli.as_str()]).get(&cli).copied().flatten().unwrap_or(true)
}

fn fail(ctx: &UiCtx, msg: &str) -> UiResponse {
    let _ = ctx;
    UiResponse::flash_redirect(false, msg, BACK)
}

// ---- the branch fragment ---------------------------------------------------------------------------

fn rel_error(msg: &str) -> UiResponse {
    UiResponse::html(format!("<div class='rel-error' role='alert'>{}</div>", h(msg)))
}

fn select(ctx: &UiCtx, name: &str, label: &str, options: &[String], chosen: &str) -> String {
    let opts: String = options
        .iter()
        .map(|b| format!("<option value='{0}'{1}>{0}</option>", h(b), if b == chosen { " selected" } else { "" }))
        .collect();
    format!("<label class='rel-field'><span>{}</span><select name='{name}' class='rel-input'>{opts}</select></label>", h(&ctx.t(label)))
}

fn branches(ctx: &UiCtx) -> UiResponse {
    let alias = ctx.query().first("alias").unwrap_or_default().to_string();
    match project_of(ctx, &alias) {
        None => rel_error(&ctx.t("Unknown project")),
        Some(p) => match real_api(ctx, &p) {
            Ok(api) => branches_with(ctx, &api),
            Err(e) => rel_error(&ctx.tf("Could not load branches: {detail}", &[("detail", &e)])),
        },
    }
}

/// The branch pair a release usually wants: `staging` into `main` (else `master`).
fn default_pair(names: &[String], configured: &str, default_branch: &str) -> (String, String) {
    let has = |n: &str| names.iter().any(|x| x == n);
    let source = ["staging", configured, "develop"].iter().find(|c| !c.is_empty() && has(c)).map(|s| s.to_string()).or_else(|| names.first().cloned()).unwrap_or_default();
    let target = ["main", "master", default_branch]
        .iter()
        .find(|c| !c.is_empty() && has(c) && **c != source)
        .map(|s| s.to_string())
        .or_else(|| names.iter().find(|n| **n != source).cloned())
        .unwrap_or_default();
    (source, target)
}

fn branches_with(ctx: &UiCtx, api: &dyn ReleaseApi) -> UiResponse {
    let alias = ctx.query().first("alias").unwrap_or_default().to_string();
    let Some(project) = project_of(ctx, &alias) else {
        return rel_error(&ctx.t("Unknown project"));
    };
    let id = project_id(&project);
    let names = match api.branches(&id) {
        Ok(n) => n,
        Err(e) => return rel_error(&ctx.tf("Could not load branches: {detail}", &[("detail", &e)])),
    };
    let default_branch = api.default_branch(&id).unwrap_or_default();
    let configured = project.get("target_branch").and_then(Value::as_str).unwrap_or_default();
    let (source, target) = default_pair(&names, configured, &default_branch);
    UiResponse::html(format!(
        "{}<span class='rel-arrow' aria-hidden='true'>\u{2192}</span>{}",
        select(ctx, "source", "Merge from", &names, &source),
        select(ctx, "target", "Into", &names, &target)
    ))
}

// ---- start ---------------------------------------------------------------------------------------------

fn start(ctx: &UiCtx) -> UiResponse {
    let alias = ctx.form().first("alias").unwrap_or_default().to_string();
    let Some(project) = project_of(ctx, &alias) else {
        return fail(ctx, &ctx.t("Unknown project"));
    };
    let api = match real_api(ctx, &project) {
        Ok(a) => a,
        Err(e) => return fail(ctx, &ctx.tf("Could not start the job: {detail}", &[("detail", &e)])),
    };
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "loopx".to_string());
    // The job id is only known after `job::start` writes the record, which hands it to the spawn.
    start_with(ctx, &api, &|log| {
        let id = log.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
        job::spawn_runner(log, &exe, &id)
    })
}

fn start_with(ctx: &UiCtx, api: &dyn ReleaseApi, spawn: &job::Spawn<'_>) -> UiResponse {
    let form = ctx.form();
    let alias = form.first("alias").unwrap_or_default().to_string();
    let (source, target) = (form.first("source").unwrap_or_default().trim().to_string(), form.first("target").unwrap_or_default().trim().to_string());
    let Some(project) = project_of(ctx, &alias) else {
        return fail(ctx, &ctx.t("Unknown project"));
    };
    let mode = match form.first("mode") {
        Some("create") => Mode::Create,
        Some("preview") => Mode::Preview,
        _ => return fail(ctx, &ctx.t("Choose Create MR or Preview first")),
    };
    if source.is_empty() || target.is_empty() || source == target {
        return fail(ctx, &ctx.t("Pick two different branches that exist in the project"));
    }
    if !ctx.state.spawn_processes {
        return fail(ctx, &ctx.t("This server does not start agent jobs"));
    }
    if !cli_ready(ctx) {
        return fail(ctx, &ctx.t("No AI CLI is available. Install and sign in to your AI CLI in Settings to create release merge requests."));
    }
    let id = project_id(&project);
    match api.branches(&id) {
        Ok(names) if names.contains(&source) && names.contains(&target) => {}
        Ok(_) => return fail(ctx, &ctx.t("Pick two different branches that exist in the project")),
        Err(e) => return fail(ctx, &ctx.tf("Could not load branches: {detail}", &[("detail", &e)])),
    }
    match api.open_mr(&id, &source, &target) {
        Ok(Some(url)) => return fail(ctx, &ctx.tf("A merge request for these branches is already open: {url}", &[("url", &url)])),
        Ok(None) => {}
        Err(e) => return fail(ctx, &ctx.tf("Could not start the job: {detail}", &[("detail", &e)])),
    }
    match job::start(&jobs_dir(ctx), &alias, &id, &source, &target, mode, spawn) {
        Ok(_) => UiResponse::flash_redirect(true, &ctx.t("Release merge request started - the agent is reading the changes"), BACK),
        Err(e) => fail(ctx, &ctx.tf("Could not start the job: {detail}", &[("detail", &e)])),
    }
}

// ---- confirm and discard --------------------------------------------------------------------------

fn confirm(ctx: &UiCtx) -> UiResponse {
    let id = ctx.form().first("job").unwrap_or_default().to_string();
    let Some(rec) = job::get(&jobs_dir(ctx), &id) else {
        return fail(ctx, &ctx.t("This preview is no longer available"));
    };
    let Some(project) = project_of(ctx, &rec.alias) else {
        return fail(ctx, &ctx.t("Unknown project"));
    };
    match real_api(ctx, &project) {
        Ok(api) => confirm_with(ctx, &api),
        Err(e) => fail(ctx, &ctx.tf("Could not create the merge request: {detail}", &[("detail", &e)])),
    }
}

fn confirm_with(ctx: &UiCtx, api: &dyn ReleaseApi) -> UiResponse {
    let form = ctx.form();
    let (id, title, description) = (form.first("job").unwrap_or_default(), form.first("title").unwrap_or_default(), form.first("description").unwrap_or_default());
    match runner::confirm(api, &jobs_dir(ctx), id, title, description) {
        Ok(url) => UiResponse::flash_redirect(true, &ctx.tf("Merge request created: {url}", &[("url", &url)]), BACK),
        Err(e) => fail(ctx, &e.to_string()),
    }
}

fn discard(ctx: &UiCtx) -> UiResponse {
    let id = ctx.form().first("job").unwrap_or_default().to_string();
    let dir = jobs_dir(ctx);
    match job::get(&dir, &id) {
        Some(j) if j.state == "ready" => {
            let _ = job::update(&dir, &id, |j| {
                j.state = "discarded".into();
                j.summary = "Discarded".into();
            });
            UiResponse::flash_redirect(true, &ctx.t("Preview discarded"), BACK)
        }
        _ => fail(ctx, &ctx.t("This preview is no longer available")),
    }
}

fn stop(ctx: &UiCtx) -> UiResponse {
    let id = ctx.form().first("job").unwrap_or_default().to_string();
    if job::stop(&jobs_dir(ctx), &id) {
        UiResponse::flash_redirect(true, &ctx.t("Release MR stopped"), BACK)
    } else {
        fail(ctx, &ctx.t("This release MR is not running"))
    }
}

// ---- revising through the chat -------------------------------------------------------------------

fn refine(ctx: &UiCtx) -> UiResponse {
    refine_with(ctx, &SealedHooks::default())
}

fn refine_with(ctx: &UiCtx, hooks: &SealedHooks<'_>) -> UiResponse {
    let err = |msg: String| UiResponse::json(200, &serde_json::json!({"ok": false, "error": msg}));
    if !ctx.state.spawn_processes {
        return err(ctx.t("This server does not start agent jobs"));
    }
    if !cli_ready(ctx) {
        return err(ctx.t("No AI CLI is available. Install and sign in to your AI CLI in Settings to create release merge requests."));
    }
    let form = ctx.form();
    let (id, request) = (form.first("job").unwrap_or_default(), form.first("request").unwrap_or_default());
    let base = form.first("description").map(|d| (form.first("title").unwrap_or_default(), d));
    match loopx_core::release_mr::refine::refine(&jobs_dir(ctx), id, request, base, hooks) {
        Ok(j) => UiResponse::json(
            200,
            &serde_json::json!({
                "ok": true,
                "title": j.title,
                "description": j.description,
                "html": markdown_html(&j.description),
                "turn": j.chat.last().map(|t| chat_turn(ctx, t)).unwrap_or_default(),
                "unpublished": j.unpublished,
            }),
        ),
        Err(e) => err(e.to_string()),
    }
}

fn publish(ctx: &UiCtx) -> UiResponse {
    let id = ctx.form().first("job").unwrap_or_default().to_string();
    let Some(rec) = job::get(&jobs_dir(ctx), &id) else {
        return fail(ctx, &ctx.t("This release MR is no longer available"));
    };
    let Some(project) = project_of(ctx, &rec.alias) else {
        return fail(ctx, &ctx.t("Unknown project"));
    };
    match real_api(ctx, &project) {
        Ok(api) => publish_with(ctx, &api),
        Err(e) => fail(ctx, &ctx.tf("Could not update the merge request: {detail}", &[("detail", &e)])),
    }
}

fn publish_with(ctx: &UiCtx, api: &dyn ReleaseApi) -> UiResponse {
    let id = ctx.form().first("job").unwrap_or_default().to_string();
    match runner::publish(api, &jobs_dir(ctx), &id) {
        Ok(url) => UiResponse::flash_redirect(true, &ctx.tf("Merge request updated: {url}", &[("url", &url)]), &format!("{BACK}&job={id}")),
        Err(e) => fail(ctx, &ctx.tf("Could not update the merge request: {detail}", &[("detail", &e.to_string())])),
    }
}

fn chat_turn(ctx: &UiCtx, t: &ChatTurn) -> String {
    let note = if t.note.is_empty() { ctx.t("Description updated.") } else { t.note.clone() };
    format!("<div class='rel-turn'><p class='rel-ask'>{}</p><p class='rel-answer'>{}</p></div>", h(&t.request), h(&note))
}

/// The chat under a generated description: earlier requests and a box to ask for the next change.
fn chat_box(ctx: &UiCtx, j: &ReleaseJob) -> String {
    let turns: String = j.chat.iter().map(|t| chat_turn(ctx, t)).collect();
    format!(
        "<section class='rel-chat' aria-label='{label}'><div class='rel-chat-log' aria-live='polite'>{turns}</div>\
<form class='rel-chat-form' data-url='/loops/mr-review-loop/release/refine' data-busy='{busy}' data-failed='{failed}'>{csrf}<input type='hidden' name='job' value='{id}'>\
<textarea name='request' class='rel-chat-input' rows='1' maxlength='2000' placeholder='{ph}' aria-label='{label}'></textarea>\
<button type='submit' class='btn btn-primary rel-chat-send'>{send}</button></form></section>",
        label = h(&ctx.t("Ask for a change to the description")),
        ph = h(&ctx.t("Ask for a change, e.g. make it shorter or merge the first two areas")),
        busy = h(&ctx.t("Rewriting the description\u{2026}")),
        failed = h(&ctx.t("Could not reach the server")),
        send = h(&ctx.t("Send")),
        csrf = ctx.csrf_input(),
        id = h(&j.id),
    )
}

fn can_chat(j: &ReleaseJob) -> bool {
    !j.description.is_empty() && (j.state == "ready" || (j.state == "created" && j.mr_url.starts_with("http")))
}

// ---- the panel -----------------------------------------------------------------------------------------

fn state_pill(ctx: &UiCtx, state: &str) -> String {
    let (kind, label) = match state {
        "created" => ("done", "Created"),
        "uptodate" => ("done", "Up to date"),
        "failed" => ("failed", "Failed"),
        "ready" => ("skipped", "Ready to review"),
        "expired" => ("skipped", "Expired"),
        "discarded" => ("skipped", "Discarded"),
        "stopped" => ("skipped", "Stopped"),
        _ => ("skipped", "Running\u{2026}"),
    };
    format!("<span class='pill history-pill history-{kind}'>{}</span>", h(&ctx.t(label)))
}

/// When the job started, in this machine's local time, as a `<time>` element.
fn when(j: &ReleaseJob) -> String {
    match chrono::DateTime::parse_from_rfc3339(&j.started_at) {
        Ok(t) => format!("<time class='rel-when' datetime='{}'>{}</time>", h(&j.started_at), t.with_timezone(&chrono::Local).format("%b %-d, %Y %H:%M")),
        Err(_) => String::new(),
    }
}

/// One line about what a job came to: the MR title, the failure reason, or "nothing new".
fn brief(ctx: &UiCtx, j: &ReleaseJob) -> String {
    match j.state.as_str() {
        "uptodate" => ctx.t("Nothing new to release"),
        "running" => ctx.t("Running\u{2026}"),
        "failed" => j.summary.clone(),
        _ if !j.title.is_empty() => j.title.clone(),
        _ => j.summary.clone(),
    }
}

/// An older job in the "Recent" list: when, project, branches, status, a short brief and a way to read more.
fn job_row(ctx: &UiCtx, j: &ReleaseJob) -> String {
    let more = if j.state != "running" {
        format!("<a class='rel-view' href='{BACK}&amp;job={}'>{}</a>", h(&j.id), h(&ctx.t("View details")))
    } else {
        String::new()
    };
    let link = if j.state == "created" && j.mr_url.starts_with("http") {
        format!("<a class='rel-mr' href='{}' target='_blank' rel='noopener'>{}</a>", h(&j.mr_url), h(&ctx.t("Open merge request")))
    } else {
        String::new()
    };
    let brief = brief(ctx, j);
    format!(
        "<li class='rel-job'>{when}<span class='rel-job-project'>{alias}</span><code>{} \u{2192} {}</code>{pill}<span class='rel-reason' title='{brief}'>{brief}</span>{link}{more}</li>",
        h(&j.source), h(&j.target), when = when(j), alias = h(&j.alias), pill = state_pill(ctx, &j.state), brief = h(&brief),
    )
}

/// The newest job as a progress block, while it matters: running or waiting for review,
/// or finished within the last day. `None` for old, expired and discarded jobs.
fn showing(j: &ReleaseJob) -> bool {
    let recent = chrono::DateTime::parse_from_rfc3339(&j.started_at).map(|t| (chrono::Utc::now() - t.to_utc()).num_hours() < job::READY_TTL_HOURS).unwrap_or(false);
    match j.state.as_str() {
        "running" | "ready" => true,
        "created" | "failed" | "uptodate" => recent,
        _ => false,
    }
}

/// Every step of the job with where it is: the whole run is visible at a glance.
fn progress_block(ctx: &UiCtx, j: &ReleaseJob) -> String {
    let labels = job::step_labels(j.mode);
    let finished = matches!(j.state.as_str(), "ready" | "created");
    let uptodate = j.state == "uptodate";
    let steps: String = labels
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let (class, mark) = if finished || i < j.step || (uptodate && i < 2) {
                ("is-done", "<span class='rel-mark'>\u{2713}</span>".to_string())
            } else if i == j.step && j.state == "running" {
                ("is-active", "<span class='rel-mark'><span class='rel-spin'></span></span>".to_string())
            } else if i == j.step && j.state == "failed" {
                ("is-failed", "<span class='rel-mark'>!</span>".to_string())
            } else {
                ("is-todo", "<span class='rel-mark'></span>".to_string())
            };
            let detail = if i == j.step && j.state == "running" && !j.detail.is_empty() { format!("<span class='rel-step-detail'>{}</span>", h(&j.detail)) } else { String::new() };
            format!("<li class='rel-step {class}'>{mark}<span class='rel-step-name'>{}</span>{detail}</li>", h(&ctx.t(label)))
        })
        .collect();
    let (title, extra) = match j.state.as_str() {
        "running" => (
            ctx.t("Writing your release MR"),
            format!(
                "<form method='post' action='/loops/mr-review-loop/release/stop' class='rel-stop'>{}<input type='hidden' name='job' value='{}'><button type='submit' class='btn btn-neutral'>{}</button></form>",
                ctx.csrf_input(), h(&j.id), h(&ctx.t("Stop"))
            ),
        ),
        "ready" => (ctx.t("Preview ready"), format!("<a class='btn btn-primary' href='{BACK}'>{}</a>", h(&ctx.t("Review")))),
        "created" if j.mr_url.starts_with("http") => (ctx.t("Merge request created"), format!("<a class='btn btn-primary' href='{}' target='_blank' rel='noopener'>{}</a>", h(&j.mr_url), h(&ctx.t("Open merge request")))),
        "created" => (ctx.t("Merge request created"), String::new()),
        "uptodate" => (ctx.t("Already up to date"), format!("<p class='rel-reason'>{}</p>", h(&ctx.t("The target already has every commit of the source, so there is nothing to release.")))),
        _ => (ctx.t("Could not create the release MR"), format!("<p class='rel-error' role='alert'>{}</p>", h(&j.summary))),
    };
    format!(
        "<div class='rel-run' data-state='{state}'><div class='rel-run-head'><strong>{title}</strong><code>{} \u{b7} {} \u{2192} {}</code></div><ol class='rel-steps'>{steps}</ol>{extra}</div>",
        h(&j.alias), h(&j.source), h(&j.target), state = h(&j.state), title = h(&title),
    )
}

/// The progress block of the newest job for exactly this project and branch pair, or nothing.
fn pair_block(ctx: &UiCtx, jobs: &[ReleaseJob], alias: &str, source: &str, target: &str) -> String {
    jobs.iter()
        .find(|j| j.alias == alias && j.source == source && j.target == target)
        .filter(|j| showing(j))
        .map(|j| progress_block(ctx, j))
        .unwrap_or_default()
}

/// `GET .../release/progress?alias=&source=&target=`: what the page shows under the picker.
fn progress_fragment(ctx: &UiCtx) -> UiResponse {
    let q = ctx.query();
    let (alias, source, target) = (q.first("alias").unwrap_or_default(), q.first("source").unwrap_or_default(), q.first("target").unwrap_or_default());
    if alias.is_empty() || source.is_empty() || target.is_empty() {
        return UiResponse::html(String::new());
    }
    UiResponse::html(pair_block(ctx, &job::list(&jobs_dir(ctx)), alias, source, target))
}

/// Markdown to HTML for the review sheet's preview; `@name` becomes a mention chip.
fn markdown_html(text: &str) -> String {
    let rendered = render_markdown(text, &std::collections::BTreeMap::new());
    let mention = regex::Regex::new(r"(^|[\s(>])@([A-Za-z0-9][A-Za-z0-9_.-]*)").expect("mention regex");
    mention.replace_all(&rendered, "$1<span class='rel-mention'>@$2</span>").into_owned()
}

fn markdown_preview(ctx: &UiCtx) -> UiResponse {
    let form = ctx.form();
    let text: String = form.first("text").unwrap_or_default().chars().take(100_000).collect();
    UiResponse::html(markdown_html(&text))
}

/// The project the release is for, by its full GitLab path, so it is never mistaken for another.
fn project_label(j: &ReleaseJob) -> String {
    let path = if j.project.is_empty() { &j.alias } else { &j.project };
    format!("<span class='rel-project' title='{}'>{}</span> \u{b7} ", h(&j.alias), h(path))
}

fn sheet(ctx: &UiCtx, j: &ReleaseJob) -> String {
    let csrf = ctx.csrf_input();
    format!(
        "<aside class='rel-sheet' role='dialog' aria-label='{label}'>\
<div class='rel-sheet-head'><div class='rel-sheet-heading'><h3>{label}</h3><p class='rel-meta'>{project}<code>{src} \u{2192} {dst}</code> \u{b7} {hint}</p></div>\
<div class='rel-actions rel-sheet-actions'><button type='submit' form='rel-confirm' class='btn btn-primary'>{create}</button>\
<button type='submit' form='rel-discard' class='btn btn-neutral'>{discard}</button>\
<a class='btn btn-neutral' href='{BACK}&amp;sheet=0'>{close}</a></div></div>\
<form id='rel-confirm' method='post' action='/loops/mr-review-loop/release/confirm' class='rel-sheet-form'>{csrf}<input type='hidden' name='job' value='{id}'>\
<label class='rel-field'><span>{title_l}</span><input type='text' name='title' class='rel-input rel-title' value='{title}' maxlength='255'></label>\
<div class='rel-field rel-grow'><div class='rel-desc-head'><span>{desc_l}</span>\
<div class='rel-seg' role='group'><button type='button' data-mode='preview' class='on'>{preview_l}</button><button type='button' data-mode='edit'>{edit_l}</button></div></div>\
<div class='rel-desc is-preview'><div class='rel-preview markdown' data-md-url='/loops/mr-review-loop/release/markdown'>{rendered}</div>\
<textarea name='description' class='rel-text' spellcheck='false'>{desc}</textarea></div></div></form>{chat}\
<form id='rel-discard' method='post' action='/loops/mr-review-loop/release/discard'>{csrf}<input type='hidden' name='job' value='{id}'></form></aside>",
        label = h(&ctx.t("Review the release MR")),
        hint = h(&ctx.t("The merge request is created with exactly this text.")),
        src = h(&j.source), dst = h(&j.target), id = h(&j.id), project = project_label(j),
        title_l = h(&ctx.t("Title")), title = h(&j.title),
        desc_l = h(&ctx.t("Description")), desc = h(&j.description), rendered = markdown_html(&j.description),
        preview_l = h(&ctx.t("Preview")), edit_l = h(&ctx.t("Edit")),
        create = h(&ctx.t("Create MR")), discard = h(&ctx.t("Discard")), close = h(&ctx.t("Close")),
        chat = chat_box(ctx, j),
    )
}

/// A finished job's text, read-only: when it was made, its title and the rendered description.
fn view_sheet(ctx: &UiCtx, j: &ReleaseJob) -> String {
    format!(
        "<aside class='rel-sheet' role='dialog' aria-label='{label}'>\
<div class='rel-sheet-head'><div class='rel-sheet-heading'><h3 class='rel-sheet-title'>{title}</h3><p class='rel-meta'>{project}<code>{src} \u{2192} {dst}</code> \u{b7} {when}</p></div>\
<div class='rel-actions rel-sheet-actions'>{update}<a class='btn btn-neutral' href='{BACK}&amp;sheet=0'>{close}</a></div></div>\
<div class='rel-desc is-preview rel-grow'><div class='rel-preview markdown'>{rendered}</div></div>{chat}</aside>",
        label = h(&ctx.t("Release MR text")),
        title = h(&if j.title.is_empty() { brief(ctx, j) } else { j.title.clone() }),
        src = h(&j.source), dst = h(&j.target), project = project_label(j), when = when(j),
        rendered = if j.description.is_empty() {
            let note = if j.state == "uptodate" { ctx.t("The target already has every commit of the source, so there is nothing to release.") } else { j.summary.clone() };
            format!("<p>{}</p>", h(&note))
        } else {
            markdown_html(&j.description)
        },
        close = h(&ctx.t("Close")),
        chat = if can_chat(j) { chat_box(ctx, j) } else { String::new() },
        update = if can_chat(j) {
            format!(
                "<form method='post' action='/loops/mr-review-loop/release/publish' class='rel-publish'{hidden}>{}<input type='hidden' name='job' value='{}'><button type='submit' class='btn btn-primary'>{}</button></form>",
                ctx.csrf_input(), h(&j.id), h(&ctx.t("Update merge request")),
                hidden = if j.unpublished { "" } else { " hidden" },
            )
        } else {
            String::new()
        },
    )
}

/// The page's behaviour: load the branches of the chosen project, keep the choice for this tab, write the
/// "merging X into Y" line and show the progress of the selected project and branch pair. Progress is asked
/// for again only while that job is running; once it is done nothing refreshes. The sheet's Preview/Edit
/// switch renders the description through the server so it matches the rest of the dashboard.
const FORM_SCRIPT: &str = "<script>(function(){var a=document.getElementById('rel-alias'),b=document.getElementById('rel-branches'),r=document.getElementById('rel-route'),pb=document.getElementById('rel-progress');if(a&&b){var seq=0,pseq=0,timer=null,K='rel-pick';function sel(n){return b.querySelector('[name='+n+']')}function save(){try{var s=sel('source'),t=sel('target');sessionStorage.setItem(K,JSON.stringify({a:a.value,s:s&&s.value,t:t&&t.value}))}catch(e){}}function saved(){try{return JSON.parse(sessionStorage.getItem(K)||'null')}catch(e){return null}}function route(){var s=sel('source'),t=sel('target');if(!r)return;r.classList.toggle('is-loading',b.getAttribute('aria-busy')==='true');if(b.getAttribute('aria-busy')==='true'){r.textContent=r.dataset.loading||'';return}r.textContent=s&&t?(r.dataset.pre||'')+' '+s.value+' '+(r.dataset.mid||'')+' '+t.value+(/^(master|main|production|prod)$/i.test(t.value)?' (production)':t.value==='staging'?' (staging)':''):''}function pick(el,v){if(el&&v){for(var i=0;i<el.options.length;i++){if(el.options[i].value===v){el.value=v}}}}function progress(){clearTimeout(timer);var s=sel('source'),t=sel('target');if(!pb||!a.value||!s||!t){if(pb)pb.innerHTML='';return}var n=++pseq;fetch('/loops/mr-review-loop/release/progress?alias='+encodeURIComponent(a.value)+'&source='+encodeURIComponent(s.value)+'&target='+encodeURIComponent(t.value),{credentials:'same-origin'}).then(function(x){return x.text()}).then(function(h){if(n!==pseq)return;pb.innerHTML=h;if(h.indexOf(\"data-state='running'\")>-1)timer=setTimeout(progress,2000)}).catch(function(){timer=setTimeout(progress,5000)})}function load(keep){var n=++seq;if(!a.value){b.innerHTML='';b.removeAttribute('aria-busy');route();progress();return}var tp=document.getElementById('rel-branches-loading');if(tp){b.innerHTML=tp.innerHTML}b.setAttribute('aria-busy','true');route();fetch('/loops/mr-review-loop/release/branches?alias='+encodeURIComponent(a.value),{credentials:'same-origin'}).then(function(x){return x.text()}).then(function(h){if(n!==seq)return;b.innerHTML=h;b.removeAttribute('aria-busy');var p=saved();if(keep&&p&&p.a===a.value){pick(sel('source'),p.s);pick(sel('target'),p.t)}route();save();progress()}).catch(function(){if(n!==seq)return;b.removeAttribute('aria-busy');route()})}a.addEventListener('change',function(){load(false)});b.addEventListener('change',function(){route();save();progress()});var p0=saved();if(p0){pick(a,p0.a)}load(true)}var d=document.querySelector('.rel-desc');if(d){var box=d.querySelector('.rel-preview'),ta=d.querySelector('textarea'),seg=d.parentNode.querySelectorAll('.rel-seg button'),tok=document.querySelector('#rel-confirm [name=csrf_token]');function mode(m){d.classList.toggle('is-preview',m==='preview');for(var i=0;i<seg.length;i++){seg[i].classList.toggle('on',seg[i].dataset.mode===m)}}for(var i=0;i<seg.length;i++){seg[i].addEventListener('click',function(){var m=this.dataset.mode;if(m==='edit'){mode('edit');ta.focus();return}fetch(box.dataset.mdUrl,{method:'POST',credentials:'same-origin',headers:{'Content-Type':'application/x-www-form-urlencoded'},body:'csrf_token='+encodeURIComponent(tok?tok.value:'')+'&text='+encodeURIComponent(ta.value)}).then(function(x){return x.text()}).then(function(h){box.innerHTML=h;mode('preview')}).catch(function(){mode('preview')})})}}})();</script>";

/// The sheet's chat: Enter sends, the description is rewritten on the server and the sheet shows the new
/// text in place (the editable fields too, so Create MR uses it); a revised created MR offers Update.
const CHAT_SCRIPT: &str = "<script>(function(){var f=document.querySelector('.rel-chat-form');if(!f)return;var log=f.parentNode.querySelector('.rel-chat-log'),ta=f.querySelector('textarea'),btn=f.querySelector('button'),sheet=f.closest('.rel-sheet'),c=document.getElementById('rel-confirm');function grow(){ta.style.height='';ta.style.height=Math.min(Math.max(ta.scrollHeight,40),160)+'px'}function end(){log.scrollTop=log.scrollHeight}end();ta.addEventListener('input',grow);ta.addEventListener('keydown',function(e){if(e.key==='Enter'&&!e.shiftKey&&!e.isComposing){e.preventDefault();f.requestSubmit()}});f.addEventListener('submit',function(e){e.preventDefault();var q=ta.value.trim();if(!q||btn.disabled)return;var body=new URLSearchParams(new FormData(f));if(c){body.set('title',c.querySelector('[name=title]').value);body.set('description',c.querySelector('[name=description]').value)}var turn=document.createElement('div'),ask=document.createElement('p'),ans=document.createElement('p'),sp=document.createElement('span');turn.className='rel-turn';ask.className='rel-ask';ask.textContent=q;ans.className='rel-answer is-busy';sp.className='rel-spin';ans.appendChild(sp);ans.appendChild(document.createTextNode(f.dataset.busy));turn.appendChild(ask);turn.appendChild(ans);log.appendChild(turn);end();btn.disabled=true;ta.disabled=true;function failed(m){ans.className='rel-answer is-error';ans.textContent=m||f.dataset.failed}fetch(f.dataset.url,{method:'POST',credentials:'same-origin',headers:{'Content-Type':'application/x-www-form-urlencoded'},body:body.toString()}).then(function(x){return x.json()}).then(function(r){if(!r.ok){failed(r.error);return}turn.outerHTML=r.turn;ta.value='';var pv=sheet.querySelector('.rel-preview');if(pv)pv.innerHTML=r.html;if(c){c.querySelector('[name=title]').value=r.title;c.querySelector('[name=description]').value=r.description}var h=sheet.querySelector('.rel-sheet-title');if(h)h.textContent=r.title;var u=sheet.querySelector('.rel-publish');if(u&&r.unpublished)u.hidden=false}).catch(function(){failed()}).then(function(){btn.disabled=false;ta.disabled=false;grow();ta.focus();end()})})})();</script>";

/// The Release MR view: the Create a release MR card (and, when one is waiting, the review sheet).
pub fn view_body(ctx: &UiCtx, flash: Option<&str>, ok: bool) -> String {
    format!("{}{}{}{}", flash_html(flash, ok), panel(ctx), recent_panel(ctx), overlays(ctx))
}

/// The Create a release MR card.
pub fn panel(ctx: &UiCtx) -> String {
    let projects = tracked(ctx);
    let heading = format!(
        "<div class='section-header'><h2>{}</h2></div><p class='section-subtitle'>{}</p>",
        h(&ctx.t("Create a release MR")),
        h(&ctx.t("Compare two branches and an agent writes the merge request: a short title, a clear summary by feature, and the right people tagged."))
    );
    if projects.is_empty() {
        return format!("<section class='card rel-card'>{heading}<p class='rel-empty'>{}</p></section>", h(&ctx.t("No tracked projects yet. Add one on the Issues page, in Projects.")));
    }
    let options: String = projects.iter().map(|(a, _)| format!("<option value='{0}'>{0}</option>", h(a))).collect();
    let ready = cli_ready(ctx);
    let disabled = if ready { "" } else { " disabled" };
    let reason = if ready { String::new() } else { format!("<p class='rel-empty' role='note'>{}</p>", h(&ctx.t("No AI CLI is available. Install and sign in to your AI CLI in Settings to create release merge requests."))) };
    format!(
        "<section class='card rel-card'>{heading}\
<form method='post' action='/loops/mr-review-loop/release/start' class='rel-form'>{csrf}\
<div class='rel-row'><label class='rel-field'><span>{project}</span><select name='alias' id='rel-alias' class='rel-input'>{options}</select></label>\
<div id='rel-branches' class='rel-branches' aria-busy='true'>{loading_branches}</div></div>\
<template id='rel-branches-loading'>{loading_branches}</template>\
<p class='rel-route' id='rel-route' data-pre='{pre}' data-mid='{mid}' data-loading='{loading}' aria-live='polite'></p>\
<div class='rel-actions'><button type='submit' name='mode' value='create' class='btn btn-primary'{disabled}>{create}</button>\
<button type='submit' name='mode' value='preview' class='btn btn-neutral'{disabled}>{preview}</button></div>\
<p class='rel-hint'>{hint}</p></form>{reason}\
<div id='rel-progress' aria-live='polite'></div></section>",
        csrf = ctx.csrf_input(),
        project = h(&ctx.t("Project")),
        create = h(&ctx.t("Create MR")),
        preview = h(&ctx.t("Preview first")),
        pre = h(&ctx.t("Merging")),
        mid = h(&ctx.t("into")),
        loading = h(&ctx.t("Loading branches\u{2026}")),
        loading_branches = format!(
            "{}<span class='rel-arrow' aria-hidden='true'>\u{2192}</span>{}",
            select(ctx, "source", "Merge from", &["staging".to_string()], "staging"),
            select(ctx, "target", "Into", &["main".to_string()], "main")
        ),
        hint = h(&ctx.t("Create MR opens the merge request right away. Preview first lets you edit the title and description before anything is created.")),
    )
}

/// The Recent release merge requests card: its own section below the create card, empty when there are none.
pub fn recent_panel(ctx: &UiCtx) -> String {
    if tracked(ctx).is_empty() {
        return String::new();
    }
    let rows: String = job::list(&jobs_dir(ctx)).iter().take(5).map(|j| job_row(ctx, j)).collect();
    if rows.is_empty() {
        return String::new();
    }
    format!("<section class='card rel-card'><div class='section-header'><h2>{}</h2></div><ul class='rel-jobs'>{rows}</ul></section>", h(&ctx.t("Recent release merge requests")))
}

/// The review sheet and the page script: placed after the cards so the shared card spacing never touches them.
pub fn overlays(ctx: &UiCtx) -> String {
    if tracked(ctx).is_empty() {
        return String::new();
    }
    let jobs = job::list(&jobs_dir(ctx));
    let asked = ctx.query().first("job").and_then(|id| jobs.iter().find(|j| j.id == id));
    let sheet_html = match asked {
        Some(j) if j.state == "ready" => sheet(ctx, j),
        Some(j) if j.state != "running" => view_sheet(ctx, j),
        _ if ctx.query().first("sheet") == Some("0") => String::new(),
        _ => jobs.iter().find(|j| j.state == "ready").map(|j| sheet(ctx, j)).unwrap_or_default(),
    };
    format!("{sheet_html}{FORM_SCRIPT}{CHAT_SCRIPT}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::routes::UiRequest;
    use crate::ui::state::UiState;
    use axum::http::Method;
    use loopx_core::release_mr::api::{CommitInfo, Member, MrInfo, NewMr};
    use std::cell::RefCell;

    #[derive(Default)]
    struct Fake {
        branches: Vec<String>,
        default_branch: String,
        open_mr: Option<String>,
        created: RefCell<Vec<NewMr>>,
        updated: RefCell<Vec<(u64, String, String)>>,
        heads: std::collections::HashMap<String, String>,
    }
    impl ReleaseApi for Fake {
        fn branches(&self, _: &str) -> Result<Vec<String>, String> {
            Ok(self.branches.clone())
        }
        fn default_branch(&self, _: &str) -> Result<String, String> {
            Ok(self.default_branch.clone())
        }
        fn branch_head(&self, _: &str, b: &str) -> Result<String, String> {
            Ok(self.heads.get(b).cloned().unwrap_or_else(|| format!("head-of-{b}")))
        }
        fn compare(&self, _: &str, _: &str, _: &str) -> Result<Vec<CommitInfo>, String> {
            Ok(vec![])
        }
        fn open_mr(&self, _: &str, _: &str, _: &str) -> Result<Option<String>, String> {
            Ok(self.open_mr.clone())
        }
        fn commit_mr(&self, _: &str, _: &str, _: &str) -> Result<Option<MrInfo>, String> {
            Ok(None)
        }
        fn members(&self, _: &str) -> Result<Vec<Member>, String> {
            Ok(vec![])
        }
        fn current_username(&self) -> Result<String, String> {
            Ok(String::new())
        }
        fn create_mr(&self, _: &str, mr: &NewMr) -> Result<String, String> {
            self.created.borrow_mut().push(mr.clone());
            Ok("https://g/app/-/merge_requests/10".into())
        }
        fn update_mr(&self, _: &str, iid: u64, title: &str, description: &str) -> Result<(), String> {
            self.updated.borrow_mut().push((iid, title.into(), description.into()));
            Ok(())
        }
    }

    fn fake() -> Fake {
        Fake { branches: vec!["master".into(), "staging".into(), "develop".into()], default_branch: "master".into(), ..Fake::default() }
    }

    fn state(dir: &std::path::Path) -> UiState {
        let mut s = UiState::explicit(dir, dir, dir, &dir.join("update"), "tok", None);
        s.spawn_processes = true;
        s
    }

    fn seed_projects(dir: &std::path::Path) {
        std::fs::write(
            dir.join("projects.json"),
            r#"{"gitlab_instance":"g","projects":{"app":{"project_id":"g/app","target_branch":"staging","local_path":"/w/app"},
               "docs":{"project_id":"g/docs","local_path":""}}}"#,
        )
        .unwrap();
    }

    fn post_ctx<'a>(st: &'a UiState, req: &'a UiRequest) -> UiCtx<'a> {
        UiCtx::new(st, req)
    }

    fn form_req(path: &str, body: &str) -> UiRequest {
        UiRequest::new(Method::POST, path).with_body(body)
    }

    fn jobs(dir: &std::path::Path) -> Vec<ReleaseJob> {
        job::list(&job::jobs_dir(dir))
    }

    fn location(r: &UiResponse) -> String {
        r.header("Location").unwrap().to_string()
    }

    #[test]
    fn the_release_panel_lists_only_tracked_projects_and_has_both_buttons() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let st = state(d.path());
        let req = UiRequest::get(BACK);
        let html = panel(&UiCtx::new(&st, &req));
        assert!(html.contains("<option value='app'>app</option>") && html.contains("<option value='docs'>docs</option>"), "{html}");
        assert!(!html.contains("value='other'"));
        assert!(html.contains("name='mode' value='create'") && html.contains("name='mode' value='preview'"), "{html}");
        assert!(html.contains("Create MR") && html.contains("Preview first"));
        assert!(html.contains("action='/loops/mr-review-loop/release/start'") && html.contains("name='csrf_token'"));
        assert!(overlays(&UiCtx::new(&st, &req)).contains("/loops/mr-review-loop/release/branches"), "the branch selects load lazily");
    }

    #[test]
    fn the_panel_explains_when_no_project_is_tracked() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        let req = UiRequest::get(BACK);
        let html = panel(&UiCtx::new(&st, &req));
        assert!(html.contains("No tracked projects yet"), "{html}");
        assert!(!html.contains("name='mode'"), "no buttons without a project");
    }

    #[test]
    fn buttons_are_disabled_with_a_reason_when_no_ai_cli_is_available() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let mut st = state(d.path());
        st.cli_pinned = Some(vec![]);
        let req = UiRequest::get(BACK);
        let html = panel(&UiCtx::new(&st, &req));
        assert!(html.contains("disabled") && html.contains("No AI CLI is available"), "{html}");
    }

    fn branch_fragment(d: &std::path::Path, api: &Fake) -> String {
        let st = state(d);
        let req = UiRequest::get("/loops/mr-review-loop/release/branches?alias=app");
        branches_with(&UiCtx::new(&st, &req), api).body_text()
    }

    #[test]
    fn the_branch_fragment_defaults_to_staging_into_main_else_master() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let html = branch_fragment(d.path(), &fake());
        assert!(html.contains("<select name='source'") && html.contains("<select name='target'"), "{html}");
        assert!(html.contains("<option value='staging' selected>"), "{html}");
        assert!(html.contains("<option value='master' selected>"), "{html}");
        assert!(html.contains("rel-arrow"), "the two selects read as from -> into: {html}");
        let st = state(d.path());
        let bad = branches_with(&UiCtx::new(&st, &UiRequest::get("/loops/mr-review-loop/release/branches?alias=nope")), &fake());
        assert!(bad.body_text().contains("Unknown project"));
    }

    #[test]
    fn the_target_prefers_main_then_master_and_never_equals_the_source() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        // Both exist: main wins even when GitLab's default branch is something else.
        let mut api = fake();
        api.branches = vec!["develop".into(), "main".into(), "master".into(), "staging".into()];
        api.default_branch = "develop".into();
        assert!(branch_fragment(d.path(), &api).contains("<option value='main' selected>"));
        // Only main.
        api.branches = vec!["develop".into(), "main".into(), "staging".into()];
        let html = branch_fragment(d.path(), &api);
        assert!(html.contains("<option value='main' selected>") && html.contains("<option value='staging' selected>"), "{html}");
        // No staging: the source falls back to the project's branch, then develop, and is never the target.
        api.branches = vec!["develop".into(), "master".into()];
        let html = branch_fragment(d.path(), &api);
        assert!(html.contains("<option value='develop' selected>") && html.contains("<option value='master' selected>"), "{html}");
        // GitLab's default branch is staging and there is no master/main: the target is not the source.
        api.branches = vec!["staging".into(), "release".into()];
        api.default_branch = "staging".into();
        let html = branch_fragment(d.path(), &api);
        assert_eq!(html.matches("selected>").count(), 2);
        assert!(html.contains("<option value='staging' selected>") && html.contains("<option value='release' selected>"), "{html}");
    }

    #[test]
    fn start_rejects_an_untracked_alias_equal_branches_and_unknown_branches() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let st = state(d.path());
        let spawn = |_: &std::path::Path| Ok(std::process::id() as i64);
        for body in [
            "csrf_token=tok&alias=nope&source=staging&target=master&mode=create",
            "csrf_token=tok&alias=app&source=staging&target=staging&mode=create",
            "csrf_token=tok&alias=app&source=ghost&target=master&mode=create",
            "csrf_token=tok&alias=app&source=staging&target=master&mode=zzz",
            "csrf_token=tok&alias=app&source=&target=master&mode=create",
        ] {
            let req = form_req("/loops/mr-review-loop/release/start", body);
            let r = start_with(&post_ctx(&st, &req), &fake(), &spawn);
            assert!(location(&r).contains("ok=0"), "{body}: {}", location(&r));
        }
        assert!(jobs(d.path()).is_empty(), "no job for any rejected request");
    }

    #[test]
    fn start_refuses_when_a_release_mr_is_already_open_and_links_it() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let st = state(d.path());
        let mut api = fake();
        api.open_mr = Some("https://g/app/-/merge_requests/3".into());
        let req = form_req("/loops/mr-review-loop/release/start", "csrf_token=tok&alias=app&source=staging&target=master&mode=create");
        let r = start_with(&post_ctx(&st, &req), &api, &|_: &std::path::Path| Ok(1));
        let loc = location(&r);
        assert!(loc.contains("ok=0") && loc.contains("merge_requests%2F3"), "{loc}");
        assert!(jobs(d.path()).is_empty());
    }

    #[test]
    fn start_spawns_a_job_through_the_spawn_seam_and_a_second_start_is_refused() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let st = state(d.path());
        let spawn = |_: &std::path::Path| Ok(std::process::id() as i64);
        let req = form_req("/loops/mr-review-loop/release/start", "csrf_token=tok&alias=app&source=staging&target=master&mode=preview");
        assert!(location(&start_with(&post_ctx(&st, &req), &fake(), &spawn)).contains("ok=1"));
        let all = jobs(d.path());
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].project.as_str(), all[0].mode, all[0].state.as_str()), ("g/app", Mode::Preview, "running"));
        assert!(location(&start_with(&post_ctx(&st, &req), &fake(), &spawn)).contains("ok=0"));
        assert_eq!(jobs(d.path()).len(), 1);
    }

    #[test]
    fn release_posts_require_the_csrf_token() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let st = state(d.path());
        for path in ["start", "confirm", "discard"] {
            let r = st.registry.dispatch(&st, &UiRequest::new(Method::POST, &format!("/loops/mr-review-loop/release/{path}")).with_body("alias=app")).unwrap();
            assert_eq!(r.status, 403, "{path}");
        }
    }

    fn ready_job(dir: &std::path::Path) -> String {
        let jd = job::jobs_dir(dir);
        let j = job::start(&jd, "app", "g/app", "staging", "master", Mode::Preview, &|_: &std::path::Path| Ok(std::process::id() as i64)).unwrap();
        job::update(&jd, &j.id, |j| {
            j.state = "ready".into();
            j.title = "Release: order <export>".into();
            j.description = "## What's in this release\n\n- **Order export**: CSV.".into();
            j.source_head = "head-of-staging".into();
            j.target_head = "head-of-master".into();
        })
        .unwrap();
        j.id
    }

    #[test]
    fn a_ready_job_renders_an_editable_sheet_with_create_and_discard() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let id = ready_job(d.path());
        let st = state(d.path());
        let req = UiRequest::get(BACK);
        let html = overlays(&UiCtx::new(&st, &req));
        assert!(html.contains("class='rel-sheet'"), "{html}");
        assert!(html.contains("<input type='text' name='title' class='rel-input rel-title' value='Release: order &lt;export&gt;'"), "{html}");
        assert!(html.contains("<textarea name='description'") && html.contains("Order export"), "{html}");
        assert!(html.contains("action='/loops/mr-review-loop/release/confirm'") && html.contains("action='/loops/mr-review-loop/release/discard'"));
        assert!(html.contains(&format!("name='job' value='{id}'")));
    }

    #[test]
    fn the_sheet_can_be_closed_without_discarding_and_reopened_from_the_ready_block() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        ready_job(d.path());
        let st = state(d.path());
        let open = overlays(&UiCtx::new(&st, &UiRequest::get(BACK)));
        assert!(open.contains("class='rel-sheet'") && open.contains("href='/loops/mr-review-loop?view=release&amp;sheet=0'"), "{open}");
        let closed_req = UiRequest::get("/loops/mr-review-loop?view=release&sheet=0");
        assert!(!overlays(&UiCtx::new(&st, &closed_req)).contains("class='rel-sheet'"));
        let panel_html = progress_for(&st);
        assert!(panel_html.contains("Preview ready") && panel_html.contains(">Review</a>"), "a short Review button: {panel_html}");
        assert!(panel_html.contains("href='/loops/mr-review-loop?view=release'") && !panel_html.contains("Review and create"), "{panel_html}");
    }

    /// What the page shows under the picker for staging -> master of `app`.
    fn progress_for(st: &UiState) -> String {
        st.registry.dispatch(st, &UiRequest::get("/loops/mr-review-loop/release/progress?alias=app&source=staging&target=master")).unwrap().body_text()
    }

    fn running_job(dir: &std::path::Path, mode: Mode) -> (std::path::PathBuf, String) {
        let jd = job::jobs_dir(dir);
        let j = job::start(&jd, "app", "g/app", "staging", "master", mode, &|_: &std::path::Path| Ok(std::process::id() as i64)).unwrap();
        (jd, j.id)
    }

    #[test]
    fn a_running_job_shows_every_step_with_the_current_one_and_its_detail() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let (jd, id) = running_job(d.path(), Mode::Preview);
        job::set_step(&jd, &id, 2, "42 changes found").unwrap();
        let st = state(d.path());
        let html = progress_for(&st);
        assert!(html.contains("data-state='running'"), "{html}");
        for step in ["Checking the branches", "Reading the changes", "Matching contributors", "Writing the summary", "Preparing the preview"] {
            assert!(html.contains(step), "{step}: {html}");
        }
        assert_eq!(html.matches("is-done").count(), 2, "{html}");
        assert_eq!(html.matches("is-active").count(), 1, "{html}");
        assert_eq!(html.matches("is-todo").count(), 2, "{html}");
        assert!(html.contains("42 changes found") && html.contains("staging \u{2192} master"), "{html}");
        let create = running_job_label(d.path());
        assert!(create.contains("Creating the merge request") || html.contains("Preparing the preview"));
    }

    fn running_job_label(_d: &std::path::Path) -> String {
        job::step_labels(Mode::Create)[4].to_string()
    }

    #[test]
    fn the_progress_fragment_is_for_the_selected_pair_and_the_page_never_forces_a_reload() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let st = state(d.path());
        let get = |q: &str| st.registry.dispatch(&st, &UiRequest::get(&format!("/loops/mr-review-loop/release/progress?{q}"))).unwrap().body_text();
        let pair = "alias=app&source=staging&target=master";
        assert_eq!(get(pair), "", "no job for the pair yet");
        let (jd, id) = running_job(d.path(), Mode::Create);
        assert_eq!(get("alias=app&source=develop&target=master"), "", "another pair has nothing to show");
        assert_eq!(get("alias=other&source=staging&target=master"), "");
        assert_eq!(get("alias=app"), "", "no pair, no block");
        let before = get(pair);
        assert!(before.contains("data-state='running'"), "{before}");
        job::set_step(&jd, &id, 3, "2 people to tag").unwrap();
        let during = get(pair);
        assert_ne!(during, before);
        assert!(during.contains("2 people to tag"), "{during}");
        job::update(&jd, &id, |j| {
            j.state = "failed".into();
            j.summary = "Nothing to <release>".into();
        })
        .unwrap();
        let failed = get(pair);
        assert!(failed.contains("data-state='failed'") && failed.contains("Nothing to &lt;release&gt;") && failed.contains("is-failed"), "{failed}");
        let script = overlays(&UiCtx::new(&st, &UiRequest::get(BACK)));
        assert!(script.contains("/loops/mr-review-loop/release/progress"), "the page asks for the selected pair's progress");
        assert!(!script.contains("location.reload"), "the page never reloads itself");
        assert!(script.contains("data-state='running'"), "it keeps asking only while the job is running");
    }

    #[test]
    fn a_created_job_shows_a_success_block_with_the_mr_link_and_older_ones_list_below() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let jd = job::jobs_dir(d.path());
        let spawn = |_: &std::path::Path| Ok(std::process::id() as i64);
        let a = job::start(&jd, "app", "g/app", "develop", "master", Mode::Create, &spawn).unwrap();
        job::update(&jd, &a.id, |j| {
            j.state = "failed".into();
            j.summary = "Nothing to <release>".into();
            j.started_at = (chrono::Utc::now() - chrono::Duration::hours(3)).to_rfc3339();
        })
        .unwrap();
        let b = job::start(&jd, "app", "g/app", "staging", "master", Mode::Create, &spawn).unwrap();
        job::update(&jd, &b.id, |j| {
            j.state = "created".into();
            j.step = job::STEP_COUNT;
            j.mr_url = "https://g/app/-/merge_requests/10".into();
        })
        .unwrap();
        let st = state(d.path());
        let block = progress_for(&st);
        assert!(block.contains("data-state='created'") && block.contains("href='https://g/app/-/merge_requests/10'"), "{block}");
        assert_eq!(block.matches("is-done").count(), 5, "{block}");
        let html = recent_panel(&UiCtx::new(&st, &UiRequest::get(BACK)));
        assert!(html.contains("Nothing to &lt;release&gt;") && html.contains("develop"), "the older failure is in the recent list: {html}");
    }

    #[test]
    fn the_panel_is_the_release_mr_view_and_not_on_live_or_merge_requests() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        std::fs::write(d.path().join("loops.json"), r#"[{"name": "mr-review-loop", "label": "MR Review", "enabled": true}]"#).unwrap();
        let st = state(d.path());
        let page = |q: &str| st.registry.dispatch(&st, &UiRequest::get(&format!("/loops/mr-review-loop{q}"))).unwrap().body_text();
        let release = page("?view=release");
        assert!(release.contains("Create a release MR") && release.contains("Release MR"), "{release}");
        assert!(release.contains("href='/loops/mr-review-loop?view=release'") || release.contains("view=release"), "the tab exists");
        assert!(!page("").contains("Create a release MR"), "not on Live");
        assert!(!page("?view=mrs").contains("Create a release MR"), "not on Merge requests");
        assert!(!release.contains("auto-refreshes every"), "the release view does not auto-refresh: it would wipe the selection");
    }

    #[test]
    fn the_sheet_offers_a_rendered_markdown_preview_and_stays_editable() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        ready_job(d.path());
        let st = state(d.path());
        let html = overlays(&UiCtx::new(&st, &UiRequest::get(BACK)));
        assert!(html.contains("class='rel-seg'") && html.contains(">Preview</button>") && html.contains(">Edit</button>"), "{html}");
        assert!(html.contains("class='rel-preview markdown'") && html.contains("data-md-url='/loops/mr-review-loop/release/markdown'"), "{html}");
        assert!(html.contains("<textarea name='description'"), "the raw text is still editable: {html}");
        assert!(html.contains("rel-desc is-preview"), "the sheet opens on the rendered view: {html}");
    }

    #[test]
    fn the_markdown_route_renders_the_description_safely_and_needs_the_csrf_token() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let st = state(d.path());
        let body = "csrf_token=tok&text=%23%23%23+Faster+CI%0AThe+suite+runs+in+parallel.%0A-+one+thing%0A-+another%0A_By+%40ann%2C+Bo_%0A%0A**bold**+%3Cscript%3Ealert(1)%3C%2Fscript%3E";
        let r = st.registry.dispatch(&st, &UiRequest::new(Method::POST, "/loops/mr-review-loop/release/markdown").with_body(body)).unwrap();
        let html = r.body_text();
        assert_eq!(r.status, 200, "{html}");
        assert!(html.contains("<h3") && html.contains("Faster CI") && html.contains("<li>one thing</li>") && html.contains("<strong>bold</strong>"), "{html}");
        assert!(html.contains("<em>") && html.contains("<span class='rel-mention'>@ann</span>"), "{html}");
        assert!(!html.contains("<script>"), "{html}");
        let denied = st.registry.dispatch(&st, &UiRequest::new(Method::POST, "/loops/mr-review-loop/release/markdown").with_body("text=hi")).unwrap();
        assert_eq!(denied.status, 403);
    }

    #[test]
    fn confirm_creates_via_the_api_seam_with_the_edited_text_and_discard_removes_the_sheet() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let id = ready_job(d.path());
        let st = state(d.path());
        let api = fake();
        let body = format!("csrf_token=tok&job={id}&title=Release%3A+edited&description=my+words");
        let req = form_req("/loops/mr-review-loop/release/confirm", &body);
        let r = confirm_with(&post_ctx(&st, &req), &api);
        assert!(location(&r).contains("ok=1"), "{}", location(&r));
        assert_eq!(api.created.borrow()[0].title, "Release: edited");
        assert_eq!(api.created.borrow()[0].description, "my words");
        // A moved branch is refused and nothing more is created.
        let id2 = ready_job(d.path());
        let mut moved = fake();
        moved.heads.insert("staging".into(), "pushed".into());
        let req = form_req("/loops/mr-review-loop/release/confirm", &format!("csrf_token=tok&job={id2}&title=T&description=d"));
        assert!(location(&confirm_with(&post_ctx(&st, &req), &moved)).contains("ok=0"));
        assert!(moved.created.borrow().is_empty());
        // Discard.
        let req = form_req("/loops/mr-review-loop/release/discard", &format!("csrf_token=tok&job={id2}"));
        let r = st.registry.dispatch(&st, &req).unwrap();
        assert!(location(&r).contains("ok=1"));
        assert_eq!(job::get(&job::jobs_dir(d.path()), &id2).unwrap().state, "discarded");
    }

    #[test]
    fn a_running_job_has_a_stop_button_and_stopping_it_settles_the_job() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let (jd, id) = running_job(d.path(), Mode::Create);
        let st = state(d.path());
        let html = progress_for(&st);
        assert!(html.contains("action='/loops/mr-review-loop/release/stop'") && html.contains(&format!("name='job' value='{id}'")) && html.contains(">Stop</button>"), "{html}");
        let denied = st.registry.dispatch(&st, &UiRequest::new(Method::POST, "/loops/mr-review-loop/release/stop").with_body(format!("job={id}"))).unwrap();
        assert_eq!(denied.status, 403);
        let req = form_req("/loops/mr-review-loop/release/stop", &format!("csrf_token=tok&job={id}"));
        let r = st.registry.dispatch(&st, &req).unwrap();
        assert!(location(&r).contains("ok=1"), "{}", location(&r));
        assert_eq!(job::get(&jd, &id).unwrap().state, "stopped");
        assert!(!progress_for(&st).contains("/release/stop"), "a stopped job has no stop button");
        let again = st.registry.dispatch(&st, &form_req("/loops/mr-review-loop/release/stop", &format!("csrf_token=tok&job={id}"))).unwrap();
        assert!(location(&again).contains("ok=0"));
    }

    #[test]
    fn recent_releases_show_when_they_were_made_and_can_be_opened_read_only() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let id = ready_job(d.path());
        let jd = job::jobs_dir(d.path());
        job::update(&jd, &id, |j| {
            j.state = "discarded".into();
            j.started_at = "2026-11-10T06:32:00+00:00".into();
        })
        .unwrap();
        let st = state(d.path());
        let page = recent_panel(&UiCtx::new(&st, &UiRequest::get(BACK)));
        assert!(page.contains("<time class='rel-when' datetime='2026-11-10T06:32:00+00:00'>"), "{page}");
        assert!(page.contains(&format!("href='/loops/mr-review-loop?view=release&amp;job={id}'")) && page.contains(">View details</a>"), "{page}");
        let open = overlays(&UiCtx::new(&st, &UiRequest::get(&format!("{BACK}&job={id}"))));
        assert!(open.contains("class='rel-sheet'") && open.contains("Release: order &lt;export&gt;") && open.contains("Order export"), "{open}");
        assert!(!open.contains("<textarea") && !open.contains("/release/confirm"), "read-only: {open}");
    }

    #[test]
    fn a_created_release_links_to_its_merge_request_in_the_recent_list() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let id = ready_job(d.path());
        let jd = job::jobs_dir(d.path());
        job::update(&jd, &id, |j| {
            j.state = "created".into();
            j.mr_url = "https://g/app/-/merge_requests/10".into();
        })
        .unwrap();
        let st = state(d.path());
        let page = recent_panel(&UiCtx::new(&st, &UiRequest::get(BACK)));
        assert!(page.contains("class='rel-mr' href='https://g/app/-/merge_requests/10' target='_blank' rel='noopener'>Open merge request</a>"), "{page}");
        job::update(&jd, &id, |j| j.mr_url = "javascript:alert(1)".into()).unwrap();
        let page = recent_panel(&UiCtx::new(&st, &UiRequest::get(BACK)));
        assert!(!page.contains("javascript:"), "only http links: {page}");
    }

    #[test]
    fn an_up_to_date_job_is_done_not_an_error_and_has_details() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let id = ready_job(d.path());
        let jd = job::jobs_dir(d.path());
        job::update(&jd, &id, |j| {
            j.state = "uptodate".into();
            j.title.clear();
            j.description.clear();
            j.summary = "Already up to date".into();
        })
        .unwrap();
        let st = state(d.path());
        let page = recent_panel(&UiCtx::new(&st, &UiRequest::get(BACK)));
        assert!(page.contains("history-done'>Up to date"), "{page}");
        assert!(page.contains("Nothing new to release") && page.contains(">View details</a>"), "{page}");
        let jobs = job::list(&jd);
        let block = pair_block(&UiCtx::new(&st, &UiRequest::get(BACK)), &jobs, "app", "staging", "master");
        assert!(!block.contains("rel-error") && !block.contains("Could not create"), "{block}");
        let open = overlays(&UiCtx::new(&st, &UiRequest::get(&format!("{BACK}&job={id}"))));
        assert!(open.contains("nothing to release"), "{open}");
    }

    #[test]
    fn the_branch_selects_show_staging_into_main_while_the_real_branches_load() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let st = state(d.path());
        let html = panel(&UiCtx::new(&st, &UiRequest::get(BACK)));
        assert!(html.contains("id='rel-branches' class='rel-branches' aria-busy='true'"), "{html}");
        assert!(html.contains("<option value='staging' selected>") && html.contains("<option value='main' selected>"), "{html}");
        assert!(html.contains("<template id='rel-branches-loading'>") && html.contains("data-loading='Loading branches"), "{html}");
        assert!(overlays(&UiCtx::new(&st, &UiRequest::get(BACK))).contains("rel-branches-loading"), "a project switch shows the placeholder again");
    }

    #[test]
    fn both_sheets_name_the_project_by_its_full_path() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let id = ready_job(d.path());
        let st = state(d.path());
        let ready = overlays(&UiCtx::new(&st, &UiRequest::get(BACK)));
        assert!(ready.contains("<span class='rel-project' title='app'>g/app</span>"), "{ready}");
        job::update(&job::jobs_dir(d.path()), &id, |j| j.state = "discarded".into()).unwrap();
        let view = overlays(&UiCtx::new(&st, &UiRequest::get(&format!("{BACK}&job={id}"))));
        assert!(view.contains("<span class='rel-project' title='app'>g/app</span>"), "{view}");
    }

    fn agent_hooks_reply(reply: &str, f: impl FnOnce(&SealedHooks<'_>)) {
        let out = serde_json::json!({"result": reply, "response": reply}).to_string();
        let runner = move |_: &[String], _: &str, _: f64, _: &std::path::Path| {
            Ok(loopx_core::proc::ProcOutput { code: Some(0), stdout: out.clone(), stderr: String::new(), timed_out: false })
        };
        let cli = || "claude".to_string();
        f(&SealedHooks { runner: Some(&runner), cli_fn: Some(&cli), command_fn: None, model: None })
    }

    const REVISION: &str = r###"{"title":"Release: order export","description":"## Highlights\n\n- **Order export**: CSV.","note":"Added a heading."}"###;

    #[test]
    fn a_ready_sheet_has_a_chat_that_rewrites_the_description_from_the_edited_text() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let id = ready_job(d.path());
        let st = state(d.path());
        let html = overlays(&UiCtx::new(&st, &UiRequest::get(BACK)));
        assert!(html.contains("class='rel-chat-form' data-url='/loops/mr-review-loop/release/refine'") && html.contains("<textarea name='request'"), "{html}");
        let body = format!("csrf_token=tok&job={id}&request=add+a+heading&title=Release%3A+x&description=edited+by+hand");
        let req = form_req("/loops/mr-review-loop/release/refine", &body);
        let mut r = None;
        agent_hooks_reply(REVISION, |h| r = Some(refine_with(&post_ctx(&st, &req), h)));
        let v: Value = serde_json::from_str(&r.unwrap().body_text()).unwrap();
        assert_eq!(v["ok"], true, "{v}");
        assert_eq!(v["title"], "Release: order export");
        assert!(v["html"].as_str().unwrap().contains("<h2") && v["turn"].as_str().unwrap().contains("add a heading"), "{v}");
        let again = overlays(&UiCtx::new(&st, &UiRequest::get(BACK)));
        assert!(again.contains("<p class='rel-ask'>add a heading</p><p class='rel-answer'>Added a heading.</p>"), "the chat is kept: {again}");
        assert!(again.contains("Release: order export"), "{again}");
        let denied = st.registry.dispatch(&st, &UiRequest::new(Method::POST, "/loops/mr-review-loop/release/refine").with_body(format!("job={id}&request=x"))).unwrap();
        assert_eq!(denied.status, 403);
    }

    #[test]
    fn a_failed_revision_reports_the_reason_and_keeps_the_text() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let id = ready_job(d.path());
        let st = state(d.path());
        let req = form_req("/loops/mr-review-loop/release/refine", &format!("csrf_token=tok&job={id}&request=shorter"));
        let mut r = None;
        agent_hooks_reply("not json", |h| r = Some(refine_with(&post_ctx(&st, &req), h)));
        let v: Value = serde_json::from_str(&r.unwrap().body_text()).unwrap();
        assert_eq!(v["ok"], false);
        assert!(v["error"].as_str().unwrap().contains("not a valid revision"), "{v}");
        assert_eq!(job::get(&job::jobs_dir(d.path()), &id).unwrap().title, "Release: order <export>");
    }

    #[test]
    fn a_revised_created_mr_offers_update_and_publishing_sends_it_to_gitlab() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let id = ready_job(d.path());
        let jd = job::jobs_dir(d.path());
        job::update(&jd, &id, |j| {
            j.state = "created".into();
            j.mr_url = "https://g/app/-/merge_requests/10".into();
        })
        .unwrap();
        let st = state(d.path());
        let view = overlays(&UiCtx::new(&st, &UiRequest::get(&format!("{BACK}&job={id}"))));
        assert!(view.contains("class='rel-chat-form'") && view.contains("class='rel-publish' hidden"), "{view}");
        let req = form_req("/loops/mr-review-loop/release/refine", &format!("csrf_token=tok&job={id}&request=add+a+heading"));
        agent_hooks_reply(REVISION, |h| {
            let v: Value = serde_json::from_str(&refine_with(&post_ctx(&st, &req), h).body_text()).unwrap();
            assert_eq!(v["unpublished"], true, "{v}");
        });
        let view = overlays(&UiCtx::new(&st, &UiRequest::get(&format!("{BACK}&job={id}"))));
        assert!(view.contains("class='rel-publish'>") && view.contains(">Update merge request</button>"), "{view}");
        let api = fake();
        let req = form_req("/loops/mr-review-loop/release/publish", &format!("csrf_token=tok&job={id}"));
        assert!(location(&publish_with(&post_ctx(&st, &req), &api)).contains("ok=1"));
        assert_eq!(api.updated.borrow()[0].0, 10);
        assert!(api.updated.borrow()[0].2.contains("## Highlights"));
        assert!(!job::get(&jd, &id).unwrap().unpublished);
        let denied = st.registry.dispatch(&st, &UiRequest::new(Method::POST, "/loops/mr-review-loop/release/publish").with_body(format!("job={id}"))).unwrap();
        assert_eq!(denied.status, 403);
    }

    #[test]
    fn finished_jobs_without_an_mr_have_no_chat() {
        let d = tempfile::tempdir().unwrap();
        seed_projects(d.path());
        let id = ready_job(d.path());
        job::update(&job::jobs_dir(d.path()), &id, |j| j.state = "discarded".into()).unwrap();
        let st = state(d.path());
        let view = overlays(&UiCtx::new(&st, &UiRequest::get(&format!("{BACK}&job={id}"))));
        assert!(!view.contains("class='rel-chat-form'") && !view.contains("class='rel-publish'"), "{view}");
    }
}
