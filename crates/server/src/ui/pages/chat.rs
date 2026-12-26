//! The Dashboard hub (`/`): the chat page (view `overview`), the Activity view,
//! their fragments, every `/activity/*` POST, `/chat-docs/<name>` and the chat
//! engine glue (`POST /activity/chat`, `GET /activity/chat-stream`).
//!
//! Python: `_overview_body`, `_activity_body`, `render_activity_messages_fragment`,
//! `render_chat_history_fragment`, `chat_tool_chips_html`, `chat_pending_card_html`
//! and the `/activity/*` branches of `DashboardHandler`. The engine itself
//! (prompts, command, stream parsing, jobs) lives in `loopx_core::chat`.

use crate::ui::badge::{self, default_badge};
use crate::ui::{ai_cli, hub, icons};
use crate::ui::i18n::{self, Lang};
use crate::ui::markdown;
use crate::ui::pages::loops_common::{
    aware, flash_html, relative_time,
};
use crate::ui::pyfmt;
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use crate::ui::state::UiState;
use crate::ui::template::{Scope, Template};
use crate::ui::{consts, csrf};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use loopx_core::chat::{self, ChatCommand, ChatJobs, ChatRuntime};
use loopx_core::chat_tools::automation;
use loopx_core::chat_tools::{self, Env as ToolsEnv};
use loopx_core::messages::MessageStore;
use loopx_core::{ai_cli_config, pydumps, run_history, status as core_status, topics};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

pub fn register(r: &mut Registry) {
    r.get("/", dashboard);
    r.get("/activity/messages/fragment", messages_fragment_route);
    r.get("/activity/sessions/fragment", sessions_fragment_route);
    r.get("/chat-docs/:name", chat_doc);
    r.post("/activity/messages", post_message);
    r.post("/activity/messages/:timestamp/delete", post_delete_message);
    r.post("/activity/sessions/:id/delete", post_delete_session);
    r.post("/activity/sessions/:id/move", post_move_session);
    r.post("/activity/folders", post_create_folder);
    r.post("/activity/folders/:id/rename", post_rename_folder);
    r.post("/activity/folders/:id/delete", post_delete_folder);
    r.post("/activity/new-chat", post_new_chat);
    r.get("/activity/chat/card", get_card);
    r.post("/activity/chat/approve", post_approve);
    r.post("/activity/chat/reject", post_reject);
    r.post("/activity/chat", post_chat);
    r.post("/activity/chat/stop", post_stop);
}

// ----- shared state -----

/// The in-memory reply jobs (`_CHAT_JOBS`), shared by every request.
pub fn jobs() -> &'static ChatJobs {
    static JOBS: OnceLock<ChatJobs> = OnceLock::new();
    JOBS.get_or_init(ChatJobs::new)
}

fn store(state: &UiState) -> MessageStore {
    MessageStore::for_root(&state.repo_root)
}

fn tools_env(state: &UiState) -> ToolsEnv {
    crate::chat_tool::tools_env(state)
}

fn epoch(state: &UiState) -> f64 {
    state.now().timestamp_micros() as f64 / 1_000_000.0
}

fn t(lang: Lang, text: &str) -> String {
    i18n::t(lang, text, &[])
}

fn esc_t(lang: Lang, text: &str) -> String {
    pyfmt::escape(&t(lang, text))
}

fn csrf_input(state: &UiState) -> String {
    csrf::input_html(&state.csrf_token)
}

fn prefixes(state: &UiState) -> markdown::GitlabPrefixes {
    crate::ui::gitlab::issue_url_prefixes(state)
}

// ----- tool chips and approval cards -----

/// Each chat tool's chip label (English; translated where shown). The live
/// chips (`shell::chat_tool_chips_js`) and the stored ones share this table.
pub const TOOL_LABELS: &[(&str, &str)] = &[
    ("automation.list", "Listing automations"),
    ("automation.create", "Creating automation"),
    ("automation.update", "Changing automation"),
    ("gitlab.read_issue", "Reading issue"),
    ("gitlab.list_issues", "Listing issues"),
    ("gitlab.list_users", "Listing users"),
    ("gitlab.comment", "Commenting on issue"),
    ("gitlab.create_issue", "Creating issue"),
    ("github.read_issue", "Reading issue"),
    ("github.read_pr", "Reading pull request"),
    ("github.comment", "Commenting"),
    ("rss.read_feed", "Reading feed"),
    ("calendar.list_events", "Reading calendar"),
    ("calendar.free_busy", "Reading calendar"),
    ("mail.search", "Searching mail"),
    ("mail.read", "Reading email"),
    ("mail.send", "Sending email"),
    ("calendar.create_event", "Creating event"),
    ("docs.save", "Saving document"),
    ("project_profile.read", "Reading project profile"),
    ("web.search", "Searching the web"),
    ("gdocs.list_templates", "Listing templates"),
    ("gsheets.list_templates", "Listing templates"),
    ("gdocs.template_info", "Reading template"),
    ("gsheets.template_info", "Reading template"),
    ("gdocs.read", "Reading document"),
    ("gsheets.read", "Reading spreadsheet"),
    ("gdocs.create", "Creating document"),
    ("gdocs.create_from_template", "Creating document"),
    ("gsheets.create", "Creating spreadsheet"),
    ("gsheets.create_from_template", "Creating spreadsheet"),
    ("gdocs.edit", "Editing document"),
    ("gsheets.edit", "Editing spreadsheet"),
    ("slides.edit_deck", "Editing presentation"),
    ("slides.list_templates", "Listing templates"),
    ("slides.template_info", "Reading template"),
    ("slides.create_deck", "Creating presentation"),
    ("slides.review_deck", "Reviewing presentation"),
    ("project_profile.add_wiki", "Saving wiki page"),
    ("office.rename_colleague", "Renaming colleague"),
    ("timer.remind", "Setting reminder"),
    ("timer.list", "Listing reminders"),
    ("timer.cancel", "Cancelling reminder"),
    ("creator.list_sources", "Listing sources"),
    ("creator.list_videos", "Listing videos"),
    ("creator.start_scout", "Starting scout"),
    ("creator.generate", "Making video"),
    ("orchestrate.start", "Starting orchestration"),
    ("orchestrate.status", "Checking orchestration"),
    ("orchestrate.list", "Listing orchestrations"),
    ("orchestrate.approve", "Approving plan"),
    ("orchestrate.stop", "Stopping orchestration"),
    ("orchestrate.resume", "Resuming orchestration"),
];

/// `tool_label`: the translated label, or the tool name when it has none.
pub fn tool_label(lang: Lang, name: &str) -> String {
    match TOOL_LABELS.iter().find(|(n, _)| *n == name) {
        Some((_, label)) => t(lang, label),
        None => name.to_string(),
    }
}

/// `chat_pending_card_html`.
pub fn pending_card_html(lang: Lang, pending_id: &str, session: &str, record: &Value) -> String {
    let tool_name = text_of(record.get("tool"));
    let tool = pyfmt::escape(&tool_name);
    let summary = match record.get("summary") {
        Some(v) if loopx_core::loops_config::py_truthy(v) => pydumps::py_str(v),
        _ => String::new(),
    };
    let summary_html = if summary.is_empty() {
        String::new()
    } else {
        format!("<div class='pending-card-summary'>{}</div>", pyfmt::escape(&summary))
    };
    // What approving a `creator.generate` card claims, stated on the card itself:
    // the rights flag in its arguments was set by the model, not by the user.
    let summary_html = if tool_name == "creator.generate" {
        format!(
            "{summary_html}<div class='pending-card-summary'>{}</div>",
            esc_t(lang, "Approving confirms you own this video or have permission to reuse it.")
        )
    } else {
        summary_html
    };
    let args = pyfmt::escape(
        &serde_json::to_string_pretty(record.get("args").unwrap_or(&json!({})))
            .unwrap_or_default(),
    );
    format!(
        "<div class='pending-card' data-pending-id=\"{}\" data-pending-session=\"{}\">\
         <div class='pending-card-head'><svg class='icon' aria-hidden='true'><use href='#i-schedule'/></svg>\
         <span>{}</span></div>\
         <div class='pending-card-tool'>{tool}</div>{summary_html}\
         <pre class='pending-card-args'>{args}</pre>\
         <div class='pending-card-actions'>\
         <button type='button' class='btn btn-primary' data-pending-approve>\
         <svg class='icon' aria-hidden='true'><use href='#i-check'/></svg>{}</button>\
         <button type='button' class='btn btn-neutral' data-pending-reject>\
         <svg class='icon' aria-hidden='true'><use href='#i-close'/></svg>{}</button>\
         </div>\
         <div class='pending-card-status' aria-live='polite'></div>\
         </div>",
        pyfmt::escape(pending_id),
        pyfmt::escape(session),
        esc_t(lang, "Waiting for your approval"),
        esc_t(lang, "Approve"),
        esc_t(lang, "Reject"),
    )
}

/// The card of a stored action: an `automation.*` one says everything it will do
/// and has its own buttons, any other is [`pending_card_html`].
pub fn pending_card(state: &UiState, lang: Lang, pending_id: &str, session: &str, record: &Value) -> String {
    let tool = record.get("tool").and_then(Value::as_str).unwrap_or("");
    let facts = record
        .get("args")
        .and_then(Value::as_object)
        .filter(|_| automation::ALWAYS_REVIEW.contains(&tool))
        .and_then(|args| automation::facts(&tools_env(state), tool, args, &|text, vars| i18n::t(lang, text, vars)));
    let Some(facts) = facts else {
        return pending_card_html(lang, pending_id, session, record);
    };
    let new = tool == automation::CREATE;
    let rows: String = facts
        .facts
        .iter()
        .map(|f| {
            let old = f.old.as_ref().map_or_else(String::new, |o| format!("<del>{}</del> ", pyfmt::escape(o)));
            format!("<dt>{}</dt><dd>{old}{}</dd>", pyfmt::escape(&f.name), pyfmt::escape(&f.value))
        })
        .collect();
    let notes: String = facts
        .notes
        .iter()
        .map(|n| format!("<p class='auto-card-note'>{}{}</p>", icons::icon("warning"), pyfmt::escape(n)))
        .collect();
    let (title, yes) = if new { (t(lang, "New automation"), t(lang, "Turn on")) } else { (t(lang, "Change this automation"), t(lang, "Save changes")) };
    let try_it = if new {
        format!("<button type='button' class='btn btn-neutral' data-pending-try>{}{}</button>", icons::icon("bolt"), esc_t(lang, "Try it now"))
    } else {
        String::new()
    };
    let (id, session) = (pyfmt::escape(pending_id), pyfmt::escape(session));
    format!(
        "<div class='pending-card auto-card' data-pending-id=\"{id}\" data-pending-session=\"{session}\">\
<div class='pending-card-head'>{}<span>{}</span></div><div class='auto-card-title'>{}</div><dl class='auto-facts'>{rows}</dl>{notes}\
<div class='pending-card-actions'><button type='button' class='btn btn-primary' data-pending-approve>{}{}</button>{try_it}\
<a class='btn btn-neutral' href='/loops?draft={id}&amp;session={session}'>{}{}</a>\
<button type='button' class='btn btn-neutral' data-pending-reject>{}{}</button></div>\
<div class='pending-card-status' aria-live='polite'></div></div>",
        icons::icon("schedule"),
        pyfmt::escape(&title),
        pyfmt::escape(&facts.label),
        icons::icon("check"),
        pyfmt::escape(&yes),
        icons::icon("edit"),
        esc_t(lang, "Edit"),
        icons::icon("close"),
        esc_t(lang, "Reject"),
    )
}

/// The card on its own, for a reply that is still streaming.
fn get_card(ctx: &UiCtx) -> UiResponse {
    let q = ctx.query();
    let (id, session) = (q.first("id").unwrap_or(""), q.first("session").unwrap_or(""));
    match chat_tools::pending::lookup(&tools_env(ctx.state), id, session, Some(epoch(ctx.state))) {
        Some(record) => UiResponse::html(pending_card(ctx.state, ctx.lang, id, session, &record.to_value())),
        None => UiResponse::not_found(ctx.lang),
    }
}

fn text_of(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(v) => pydumps::py_str(v),
    }
}

/// The tail of a chip's class attribute plus the data attributes the page
/// script opens the file preview panel from; empty unless a Google file tool's
/// entry carries a well-formed `file_ref` (older messages have none).
fn file_ref_attrs(name: &str, file_ref: Option<&Value>) -> String {
    let Some(r) = file_ref
        .filter(|_| chat::is_google_file_tool(name))
        .and_then(chat_tools::valid_file_ref)
    else {
        return String::new();
    };
    let field = |k: &str| pyfmt::escape(r[k].as_str().unwrap_or(""));
    format!(
        " tool-chip-file\" data-file-kind=\"{}\" data-file-account=\"{}\" data-file-id=\"{}\" \
         role=\"button\" tabindex=\"0",
        field("kind"),
        field("account"),
        field("file")
    )
}

/// `chat_tool_chips_html`: chips for a stored loop message's `tools` list.
pub fn tool_chips_html(
    state: &UiState,
    lang: Lang,
    tools: Option<&Value>,
    session: Option<&str>,
) -> String {
    let Some(Value::Array(tools)) = tools.filter(|t| t.as_array().is_some_and(|a| !a.is_empty()))
    else {
        return String::new();
    };
    let (mut chips, mut cards) = (String::new(), String::new());
    for tool in tools {
        let Value::Object(tool) = tool else { continue };
        let kind = match tool.get("ok") {
            Some(Value::Bool(true)) => "ok",
            Some(Value::Bool(false)) => "err",
            _ => "run",
        };
        let summary = match tool.get("summary") {
            Some(v) if loopx_core::loops_config::py_truthy(v) => format!(
                " \u{b7} {}",
                pyfmt::escape(&chat::short_tool_ref(&pydumps::py_str(v)))
            ),
            _ => String::new(),
        };
        let icon = match kind {
            "ok" => "check_circle",
            "err" => "error",
            _ => "autorenew",
        };
        let icon_svg = icons::icon_with(icon, "tool-chip-icon");
        let name = text_of(tool.get("name"));
        chips.push_str(&format!(
            "<span class=\"tool-chip tool-chip-{kind}{}\">\
             {icon_svg}\
             <span class=\"tool-chip-text\">{}{summary}</span></span>",
            file_ref_attrs(&name, tool.get("file_ref")),
            pyfmt::escape(&tool_label(lang, &name))
        ));
        if let (Some(session), Some(Value::Object(stored))) =
            (session.filter(|s| !s.is_empty()), tool.get("pending"))
        {
            if let Some(Value::String(pid)) = stored.get("pending_id") {
                if let Some(record) =
                    chat_tools::pending::lookup(&tools_env(state), pid, session, Some(epoch(state)))
                {
                    cards.push_str(&pending_card(state, lang, pid, session, &record.to_value()));
                }
            }
        }
    }
    if chips.is_empty() {
        return String::new();
    }
    format!("<div class=\"tool-chips\">{chips}</div>{cards}")
}

// ----- messages fragment -----

fn message_date(ts: &str) -> Option<NaiveDate> {
    if ts.is_empty() {
        return None;
    }
    aware(ts).map(|d| d.date_naive())
}

/// `_day_separator_label`.
fn day_separator_label(day: NaiveDate, today: NaiveDate) -> String {
    let delta = (today - day).num_days();
    if delta == 0 {
        "Today".to_string()
    } else if delta == 1 {
        "Yesterday".to_string()
    } else if day.year() == today.year() {
        day.format("%b %-d").to_string()
    } else {
        day.format("%b %-d, %Y").to_string()
    }
}

/// `render_activity_messages_fragment`. `session_id` `None` is the current
/// session; `Some("")` a new chat with no messages yet.
pub fn messages_fragment(state: &UiState, lang: Lang, session_id: Option<&str>) -> String {
    let store = store(state);
    let session = match session_id {
        Some(s) => s.to_string(),
        None => store.current_chat_session_id().unwrap_or_default(),
    };
    let messages = store.chat_session_messages(&session);
    let csrf_input = csrf_input(state);
    let now: DateTime<Utc> = state.now();
    let today = now.date_naive();
    let prefixes = prefixes(state);
    let brand = consts::ds("_MESSAGE_BRAND_ICON");

    let mut rows = String::new();
    let mut last_day: Option<NaiveDate> = None;
    let mut last_sender: Option<bool> = None;
    for m in &messages {
        let is_user = m.get("from").and_then(Value::as_str) == Some("user");
        let text = text_of_default(m.get("text"));
        let timestamp = text_of_default(m.get("timestamp"));
        let relative = relative_time(now, &timestamp);
        let ts_quoted = pyfmt::quote(&timestamp, "");
        let delete_confirm = pyfmt::escape(&t(lang, "Delete this message?"));

        let day = message_date(&timestamp);
        if let Some(d) = day {
            if Some(d) != last_day {
                rows.push_str(&format!(
                    "<li class='message-day-sep'><span>{}</span></li>",
                    pyfmt::escape(&day_separator_label(d, today))
                ));
                last_day = Some(d);
                last_sender = None;
            }
        }
        let mut row_classes = format!(
            "message-row {}",
            if is_user { "message-row-user" } else { "message-row-loop" }
        );
        if last_sender == Some(is_user) {
            row_classes.push_str(" message-row-consecutive");
        }
        last_sender = Some(is_user);

        let who = if is_user {
            format!("<span class='k'>{}</span>", esc_t(lang, "You"))
        } else {
            format!("<span class='k' aria-label='LoopX'>{brand}</span>")
        };
        let edit = if is_user {
            format!(
                "<button type='button' class='message-action-btn' data-edit-message aria-label='{}' title='{}'>\
                 <svg class='icon' aria-hidden='true'><use href='#i-edit'/></svg></button>",
                esc_t(lang, "Edit message"),
                esc_t(lang, "Edit")
            )
        } else {
            String::new()
        };
        let chips = if is_user {
            String::new()
        } else {
            tool_chips_html(state, lang, m.get("tools"), Some(&session))
        };
        rows.push_str(&format!(
            "<li class='{row_classes}'>\
             <div class='message-body'>\
             <div class='message-bubble {}'>\
             <div class='message-meta'>{who}<span class='message-time'>{}</span></div>\
             {chips}\
             <div class='message-text markdown' data-raw=\"{}\">{}</div>\
             </div>\
             <div class='message-actions'>\
             <button type='button' class='message-action-btn' data-copy-message aria-label='{}' title='{}'>\
             <svg class='icon' aria-hidden='true'><use href='#i-content_copy'/></svg></button>\
             {edit}\
             <form method='post' action='/activity/messages/{ts_quoted}/delete' class='message-delete-form'>\
             {csrf_input}\
             <button type='submit' class='message-action-btn' aria-label='{}' title='{}' data-confirm=\"{delete_confirm}\">\
             <svg class='icon' aria-hidden='true'><use href='#i-delete'/></svg></button>\
             </form>\
             </div>\
             </div>\
             </li>",
            if is_user { "message-bubble-user" } else { "message-bubble-loop" },
            pyfmt::escape(&relative),
            pyfmt::escape(&text),
            markdown::render_markdown(&text, &prefixes),
            esc_t(lang, "Copy message"),
            esc_t(lang, "Copy"),
            esc_t(lang, "Delete message"),
            esc_t(lang, "Delete"),
        ));
    }
    if rows.is_empty() {
        format!("<p>{}</p>", esc_t(lang, "(no messages yet)"))
    } else {
        format!("<ul class='message-list'>{rows}</ul>")
    }
}

/// `str(m.get(key, ""))`.
fn text_of_default(v: Option<&Value>) -> String {
    text_of(v)
}

// ----- history drawer -----

fn history_group(last_at: &str, today: NaiveDate) -> &'static str {
    let Some(day) = message_date(last_at) else {
        return "Older";
    };
    let age = (today - day).num_days();
    match age {
        a if a <= 0 => "Today",
        1 => "Yesterday",
        2..=7 => "Previous 7 days",
        8..=30 => "Previous 30 days",
        _ => "Older",
    }
}

/// One chat in the history list: the link, its time, delete, and (for chats that have a
/// record) a drag handle for filing it in a folder.
fn session_row_html(
    state: &UiState,
    lang: Lang,
    s: &loopx_core::messages::SessionInfo,
    active: Option<&str>,
    viewing_input: &str,
    folders: &[loopx_core::messages::FolderInfo],
) -> String {
    let now = state.now();
    let csrf_input = csrf_input(state);
    let is_active = Some(s.id.as_str()) == active;
    let active_cls = if is_active { " is-active" } else { "" };
    let current = if is_active { " aria-current='page'" } else { "" };
    let draggable = if s.id == loopx_core::messages::LEGACY_CHAT_SESSION_ID {
        String::new()
    } else {
        format!(" draggable='true' data-session-id='{}'", pyfmt::escape(&s.id))
    };
    let quoted = pyfmt::quote(&s.id, "");
    let href = format!("/?session={quoted}");
    let move_form = if draggable.is_empty() || folders.is_empty() {
        String::new()
    } else {
        let mut options = format!(
            "<option value=''{}>{}</option>",
            if s.folder.is_none() { " selected" } else { "" },
            esc_t(lang, "No folder")
        );
        for f in folders {
            options.push_str(&format!(
                "<option value='{}'{}>{}</option>",
                pyfmt::escape(&f.id),
                if s.folder.as_deref() == Some(f.id.as_str()) { " selected" } else { "" },
                pyfmt::escape(&f.name)
            ));
        }
        let label = pyfmt::escape(&i18n::t(lang, "Move chat {title} to a folder", &[("title", &s.title)]));
        format!(
            "<form method='post' action='/activity/sessions/{}/move' class='chat-history-move-form' data-history-form>\
             {csrf_input}{viewing_input}\
             <span class='message-action-btn chat-history-move-btn' title='{}'>\
             <svg class='icon' aria-hidden='true'><use href='#i-folder'/></svg>\
             <select name='folder' data-move-select aria-label='{label}'>{options}</select></span>\
             </form>",
            pyfmt::escape(&quoted),
            esc_t(lang, "Move to folder"),
        )
    };
    let confirm = pyfmt::escape(&i18n::t(
        lang,
        "Delete the chat \u{201c}{title}\u{201d}? Its messages will be removed.",
        &[("title", &s.title)],
    ));
    format!(
        "<div class='chat-history-row'{draggable}>\
         <a class='chat-history-item{active_cls}' href='{}'{current} draggable='false'>\
         <span class='chat-history-title'>{}</span>\
         <span class='chat-history-time'>{}</span>\
         </a>\
         {move_form}\
         <form method='post' action='/activity/sessions/{}/delete' class='chat-history-delete-form'>\
         {csrf_input}{viewing_input}\
         <button type='submit' class='message-action-btn' aria-label='{}'\
         \u{20}title='{}' data-confirm=\"{confirm}\">\
         <svg class='icon' aria-hidden='true'><use href='#i-delete'/></svg></button>\
         </form>\
         </div>",
        pyfmt::escape(&href),
        pyfmt::escape(&s.title),
        pyfmt::escape(&relative_time(now, &s.last_at)),
        pyfmt::escape(&quoted),
        pyfmt::escape(&i18n::t(lang, "Delete chat {title}", &[("title", &s.title)])),
        esc_t(lang, "Delete chat"),
    )
}

/// The "New folder" button and its inline name form.
fn new_folder_html(state: &UiState, lang: Lang, viewing_input: &str) -> String {
    format!(
        "<div class='chat-history-toolbar'>\
         <button type='button' class='chat-folder-new-btn' data-folder-new>\
         <svg class='icon' aria-hidden='true'><use href='#i-folder'/></svg>{new_folder}</button>\
         <form method='post' action='/activity/folders' class='chat-folder-form' data-history-form hidden>\
         {csrf}{viewing_input}\
         <input type='text' name='name' class='chat-folder-input' maxlength='40' required \
         autocomplete='off' placeholder='{placeholder}' aria-label='{placeholder}'>\
         <button type='submit' class='chat-folder-save'>{create}</button>\
         <button type='button' class='chat-folder-cancel' data-folder-cancel>{cancel}</button>\
         </form></div>",
        csrf = csrf_input(state),
        new_folder = esc_t(lang, "New folder"),
        placeholder = esc_t(lang, "Folder name"),
        create = esc_t(lang, "Create"),
        cancel = esc_t(lang, "Cancel"),
    )
}

/// One folder: its header (rename, delete) and the chats filed in it. Dropping a chat on
/// the section files it here.
fn folder_html(
    state: &UiState,
    lang: Lang,
    folder: &loopx_core::messages::FolderInfo,
    members: &[&loopx_core::messages::SessionInfo],
    active: Option<&str>,
    viewing_input: &str,
    folders: &[loopx_core::messages::FolderInfo],
) -> String {
    let csrf = csrf_input(state);
    let id = pyfmt::escape(&folder.id);
    let name = pyfmt::escape(&folder.name);
    let rows: String = if members.is_empty() {
        format!("<p class='chat-folder-empty'>{}</p>", esc_t(lang, "Drag chats here"))
    } else {
        members
            .iter()
            .map(|s| session_row_html(state, lang, s, active, viewing_input, folders))
            .collect()
    };
    format!(
        "<section class='chat-folder' data-folder-id='{id}'>\
         <div class='chat-folder-head'>\
         <svg class='icon chat-folder-icon' aria-hidden='true'><use href='#i-folder'/></svg>\
         <span class='chat-folder-name'>{name}</span>\
         <span class='chat-folder-count'>{count}</span>\
         <button type='button' class='message-action-btn' data-folder-rename aria-label='{rename}' title='{rename}'>\
         <svg class='icon' aria-hidden='true'><use href='#i-edit'/></svg></button>\
         <form method='post' action='/activity/folders/{id}/delete' class='chat-folder-delete-form' data-history-form>\
         {csrf}{viewing_input}\
         <button type='submit' class='message-action-btn' aria-label='{delete}' title='{delete}'>\
         <svg class='icon' aria-hidden='true'><use href='#i-delete'/></svg></button></form>\
         </div>\
         <form method='post' action='/activity/folders/{id}/rename' class='chat-folder-form chat-folder-rename' data-history-form hidden>\
         {csrf}{viewing_input}\
         <input type='text' name='name' class='chat-folder-input' maxlength='40' required \
         autocomplete='off' value='{name}' aria-label='{rename}'>\
         <button type='submit' class='chat-folder-save'>{save}</button>\
         <button type='button' class='chat-folder-cancel' data-folder-cancel>{cancel}</button>\
         </form>\
         {rows}</section>",
        count = members.len(),
        rename = esc_t(lang, "Rename folder"),
        delete = esc_t(lang, "Delete folder"),
        save = esc_t(lang, "Save"),
        cancel = esc_t(lang, "Cancel"),
    )
}

/// `render_chat_history_fragment`: folders first, then the unfiled chats by date.
pub fn history_fragment(state: &UiState, lang: Lang, active: Option<&str>) -> String {
    let store = store(state);
    let sessions = store.list_chat_sessions();
    let folders = store.list_chat_folders();
    let today = state.now().date_naive();
    let viewing_input = format!(
        "<input type='hidden' name='viewing' value='{}'>",
        pyfmt::escape(active.unwrap_or(""))
    );
    let mut parts = format!(
        "<div class='chat-history-root' data-active='{}'>{}{}",
        pyfmt::escape(active.unwrap_or("")),
        csrf_input(state),
        new_folder_html(state, lang, &viewing_input)
    );
    if sessions.is_empty() && folders.is_empty() {
        parts.push_str(&format!("<p class='chat-history-empty'>{}</p></div>", esc_t(lang, "No chats yet")));
        return parts;
    }
    for folder in &folders {
        let members: Vec<_> = sessions
            .iter()
            .filter(|s| s.folder.as_deref() == Some(folder.id.as_str()))
            .collect();
        parts.push_str(&folder_html(state, lang, folder, &members, active, &viewing_input, &folders));
    }
    parts.push_str("<div class='chat-history-ungrouped' data-folder-id=''>");
    let unfiled: Vec<_> = sessions.iter().filter(|s| s.folder.is_none()).collect();
    for group in ["Today", "Yesterday", "Previous 7 days", "Previous 30 days", "Older"] {
        let members: Vec<_> = unfiled
            .iter()
            .filter(|s| history_group(&s.last_at, today) == group)
            .collect();
        if members.is_empty() {
            continue;
        }
        parts.push_str(&format!("<h3 class='chat-history-group'>{}</h3>", esc_t(lang, group)));
        for s in members {
            parts.push_str(&session_row_html(state, lang, s, active, &viewing_input, &folders));
        }
    }
    parts.push_str("</div></div>");
    parts
}

// ----- the overview (chat) body -----

/// (icon, label, hint, prompt) - the rows of the composer's "+" menu.
const SUGGESTIONS: [(&str, &str, &str, &str); 6] = [
    ("monitoring", "Automation status", "See what the automation is doing", "What is the automation doing right now?"),
    ("history", "Latest run", "Summarize the last issue run", "Summarize the latest issue automation run."),
    ("bolt", "Run an issue", "Paste a GitLab or GitHub link", "Run this issue now (GitLab or GitHub link): "),
    (
        "email",
        "Inbox triage",
        "Check for anything urgent",
        "Summarize my latest inbox triage - anything urgent?",
    ),
    (
        "search",
        "Find videos",
        "Discover worthwhile videos to turn into shorts",
        "Use video-scout to find worthwhile videos about: ",
    ),
    (
        "video",
        "Make a short video",
        "Turn a scouted or pasted video into a bilingual short",
        "Make a short video from the top pick of my latest video scout, or from this link: ",
    ),
];

const LIVE_LOOPS: [(&str, &str, &str); 2] = [
    ("meeting-prep-loop", "Meeting Prep", "calendar_month"),
    ("inbox-triage-loop", "Inbox Triage", "mail"),
];

/// `_overview_live_links_html`.
/// The composer's model picker for the selected CLI; the page script keeps the
/// pick in localStorage and sends it with each message (see `loopxChatModel`).
fn model_picker_html(state: &UiState, lang: Lang) -> String {
    let cli = chat::chat_cli(&ai_cli_config::get_selected_cli(&state.ai_cli_config_path()));
    let mut options = vec![(String::new(), t(lang, "Default"))];
    options.extend(loopx_core::models::chat_choices(cli, &state.user_home));
    options.push(("__custom".into(), t(lang, "Custom…")));
    let option_tags: String = options
        .iter()
        .map(|(v, l)| format!("<option value='{}'>{}</option>", pyfmt::escape(v), pyfmt::escape(l)))
        .collect();
    format!(
        "<div class='chat-model-picker' data-chat-model data-cli='{cli}'>\
         <select class='chat-model-select' aria-label='{model}' title='{model}'>{option_tags}</select>\
         <input type='text' class='chat-model-custom' maxlength='100' spellcheck='false' autocomplete='off' placeholder='{name}' aria-label='{name}' hidden></div>",
        model = esc_t(lang, "Model"),
        name = esc_t(lang, "Model name"),
    )
}

fn live_links_html(state: &UiState, lang: Lang) -> String {
    let Ok(loops) = loopx_core::loops_config::list_loops(
        &state.loops_config_path(),
        Some(&state.loops_template_path()),
    ) else {
        return String::new();
    };
    let enabled: Vec<&str> = loops
        .iter()
        .filter(|l| l.is_object() && l.get("enabled").is_some_and(loopx_core::loops_config::py_truthy))
        .filter_map(|l| l.get("name").and_then(Value::as_str))
        .collect();
    LIVE_LOOPS
        .iter()
        .filter(|(name, _, _)| enabled.contains(name))
        .map(|(name, label, icon)| {
            format!(
                "<a class='btn btn-neutral chat-link-pill' href='/loops/{name}'>\
                 {}\
                 {}</a>",
                icons::icon(icon),
                pyfmt::escape(&i18n::t(lang, "Live {loop}", &[("loop", &t(lang, label))]))
            )
        })
        .collect()
}

/// `_overview_body`.
fn overview_body(ctx: &UiCtx, flash: Option<&str>, flash_ok: bool, session: Option<&str>) -> String {
    let state = ctx.state;
    let lang = ctx.lang;
    let store = store(state);
    let status = core_status::read_status(&state.status_path());
    let mut viewing = match session {
        Some(s) => {
            if store.chat_session_exists(s) {
                s.to_string()
            } else {
                String::new()
            }
        }
        None => store.current_chat_session_id().unwrap_or_default(),
    };
    let is_empty = store.chat_session_messages(&viewing).is_empty();
    if is_empty {
        viewing = String::new();
    }
    let messages_html = format!(
        "<div id='activity-message-list'>{}</div>",
        messages_fragment(state, lang, Some(&viewing))
    );
    let history_html = history_fragment(state, lang, (!viewing.is_empty()).then_some(viewing.as_str()));
    let csrf = csrf_input(state);
    let session_input = format!(
        "<input type='hidden' name='session' value='{}'>",
        pyfmt::escape(&viewing)
    );

    let mut announce = i18n::t(
        lang,
        "Issue automation: {state}",
        &[("state", &badge::state_label(lang, &status))],
    );
    if let Some(updated) = status.get("updated_at").filter(|v| loopx_core::loops_config::py_truthy(v)) {
        announce.push_str(" \u{b7} ");
        announce.push_str(&i18n::t(
            lang,
            "updated {when}",
            &[("when", &relative_time(state.now(), &pydumps::py_str(updated)))],
        ));
    }
    let suggestions: String = SUGGESTIONS
        .iter()
        .map(|(icon, label, hint, prompt)| {
            format!(
                "<button type='button' class='chat-menu-item' role='menuitem' data-chat-suggestion=\"{}\">\
                 {}<span class='chat-menu-label'>{}</span><span class='chat-menu-hint'>{}</span></button>",
                pyfmt::escape(prompt),
                icons::icon(icon),
                pyfmt::escape(&t(lang, label)),
                pyfmt::escape(&t(lang, hint))
            )
        })
        .collect();
    let hero_title = i18n::t(
        lang,
        "Into the {loop}",
        &[("loop", "<span class='chat-hero-accent'>Loop</span>")],
    );

    let mut scope = Scope::new(lang);
    scope
        .set("' is-empty' if is_empty else ''", if is_empty { " is-empty" } else { "" })
        .var("csrf_input", csrf)
        .var("history_html", history_html)
        .var("flash_html", flash_html(flash, flash_ok))
        .var("ai_cli_notes_html", ai_cli::chat_notes_html(state, lang))
        .var("announce_text", announce)
        .var("hero_title_html", hero_title)
        .var("messages_html", messages_html)
        .var("session_input", session_input)
        .var("suggestions_html", suggestions)
        .var("model_picker_html", model_picker_html(state, lang))
        .var("menu_label", pyfmt::escape(&t(lang, "More actions")))
        .set("_overview_live_links_html()", live_links_html(state, lang));
    Template::named("chat_overview_body")
        .render(&scope)
        .expect("chat overview template")
}

// ----- the activity body -----

/// `get_configured_topics`: `[]` when topics.json is missing or malformed.
pub(crate) fn configured_topics(state: &UiState) -> Vec<Value> {
    topics::load(&state.home_dir.join("topics.json")).unwrap_or_default()
}

/// `_topic_monitor_progress_text`.
pub(crate) fn topic_progress_text(lang: Lang, topic_status: &serde_json::Map<String, Value>, topics: &[Value]) -> String {
    for (name, entry) in topic_status {
        if entry.get("state").and_then(Value::as_str) == Some("running") {
            let label = topics
                .iter()
                .find(|t| t.get("name").and_then(Value::as_str) == Some(name))
                .map_or_else(|| name.clone(), |t| match t.get("label") {
                    Some(l) => pydumps::py_str(l),
                    None => name.clone(),
                });
            let step_label = match entry.get("current_step").filter(|v| loopx_core::loops_config::py_truthy(v)) {
                Some(step) => {
                    let step = pydumps::py_str(step);
                    let mapped = consts::value("dashboard_server", "_STEP_LABELS")
                        .and_then(|m| m.get(&step))
                        .and_then(Value::as_str)
                        .unwrap_or(&step)
                        .to_string();
                    t(lang, &mapped)
                }
                None => t(lang, "Starting up"),
            };
            return format!("{step_label} \u{2014} {label}");
        }
    }
    t(lang, "Idle")
}

/// `_topic_latest_data_html`.
pub fn topic_latest_data_html(state: &UiState, lang: Lang, topics: &[Value]) -> String {
    if topics.is_empty() {
        let link = format!(
            "<a href='/loops/topic-loop?view=topics'>{}</a>",
            esc_t(lang, "Topic Settings")
        );
        return format!(
            "<p>{}</p>",
            i18n::t(lang, "No topics configured yet. Add one on the {link} page.", &[("link", &link)])
        );
    }
    let history_dir = state.repo_root.join("outputs").join("topic-monitor").join("history");
    let prefixes = prefixes(state);
    let expand = consts::ds("_EXPAND_ICON");
    let mut blocks = String::new();
    for topic in topics {
        let name = topic.get("name").map(pydumps::py_str).unwrap_or_default();
        let label = topic.get("label").map_or_else(|| name.clone(), pydumps::py_str);
        let names = run_history::list_topic_history(Some(&name), &history_dir);
        let Some(latest) = names.first() else {
            blocks.push_str(&format!(
                "<div class='topic-latest-item'><h3>{}</h3>\
                 <p class='topic-latest-overview'>{}</p></div>",
                pyfmt::escape(&label),
                esc_t(lang, "(no data yet)")
            ));
            continue;
        };
        let content = run_history::read_history_file(latest, &history_dir).unwrap_or_default();
        let overview = run_history::extract_history_overview(&content, 240);
        let tags: String = run_history::topic_history_tags(latest, &content)
            .iter()
            .map(|tag| format!("<span class='pill pill-grey'>{}</span>", pyfmt::escape(tag)))
            .collect();
        let when = relative_time(state.now(), &format!("{}T00:00:00Z", &latest[..10]));
        blocks.push_str(&format!(
            "<div class='topic-latest-item'>\
             <div class='topic-latest-summary' tabindex='0' role='button' aria-expanded='false' \
             onclick=\"this.classList.toggle('is-expanded'); \
             this.setAttribute('aria-expanded', this.classList.contains('is-expanded'))\" \
             onkeydown=\"if (event.key === 'Enter' || event.key === ' ') {{ \
             event.preventDefault(); this.click(); }}\">\
             <h3>{} {expand}\
             <span class='topic-last-run'>{}</span></h3>\
             <p class='topic-latest-overview'>{}</p>\
             <span class='pill-row'>{tags}</span>\
             </div>\
             <div class='topic-latest-detail'>\
             <div class='markdown'>{}</div>\
             </div>\
             </div>",
            pyfmt::escape(&label),
            pyfmt::escape(&i18n::t(lang, "latest {when}", &[("when", &when)])),
            pyfmt::escape(&overview),
            markdown::render_markdown(&content, &prefixes),
        ));
    }
    blocks
}

/// `_today_log_tail`.
fn today_log_tail(state: &UiState, lines: usize) -> Option<String> {
    let today = match state.fixed_now {
        Some(n) => n.format("%Y-%m-%d").to_string(),
        None => chrono::Local::now().format("%Y-%m-%d").to_string(),
    };
    let path = state.repo_root.join("outputs").join("history").join(format!("{today}.log"));
    let content = std::fs::read(&path).ok()?;
    let content = String::from_utf8_lossy(&content).into_owned();
    let all = pyfmt::splitlines(&content);
    let start = all.len().saturating_sub(lines);
    Some(all[start..].join("\n"))
}

/// `_activity_body`.
fn activity_body(ctx: &UiCtx, flash: Option<&str>, flash_ok: bool) -> String {
    let state = ctx.state;
    let lang = ctx.lang;
    let review = std::fs::read(state.repo_root.join("outputs").join("daily-review.md"))
        .map_or_else(|_| "No run yet.".to_string(), |b| String::from_utf8_lossy(&b).into_owned());
    let log_tail = today_log_tail(state, 30).filter(|s| !s.is_empty());
    let (progress_html, loops_html) = super::activity::activity_top_html(ctx, log_tail.as_deref());
    let topics = configured_topics(state);

    let mut scope = Scope::new(lang);
    scope
        .var(
            "activity_subtitle",
            pyfmt::escape_with(
                &t(lang, "The latest progress first, then where every automation stands, then the most recent reports."),
                false,
            ),
        )
        .var("flash_html", flash_html(flash, flash_ok))
        .var("progress_html", progress_html)
        .var("loops_html", loops_html)
        .set("render_markdown(review)", markdown::render_markdown(&review, &prefixes(state)))
        .set(
            "_topic_latest_data_html(topics)",
            topic_latest_data_html(state, lang, &topics),
        );
    Template::named("chat_activity_body")
        .render(&scope)
        .expect("chat activity template")
}

// ----- routes: pages and fragments -----

fn dashboard(ctx: &UiCtx) -> UiResponse {
    match super::office::landing(ctx) {
        super::office::Landing::Office => return UiResponse::redirect(302, "/office"),
        super::office::Landing::Choose => return super::office::chooser_response(ctx),
        super::office::Landing::Dashboard => {}
    }
    let q = ctx.query();
    let (flash, ok) = ctx.flash();
    let hub = hub::hub_by_key("overview").expect("overview hub");
    let view = hub::resolve_view(&hub, q.first("view")).key.clone();
    let body = if view == "activity" {
        activity_body(ctx, flash.as_deref(), ok)
    } else {
        overview_body(ctx, flash.as_deref(), ok, q.first("session"))
    };
    let mut resp = UiResponse::html(hub::render_hub_page(
        ctx,
        &hub,
        Some(&view),
        &body,
        &default_badge(ctx),
    ));
    resp.headers.extend(super::office::dashboard_cookie_header(ctx));
    resp
}

fn messages_fragment_route(ctx: &UiCtx) -> UiResponse {
    let q = ctx.query();
    UiResponse::html(messages_fragment(ctx.state, ctx.lang, q.first("session")))
}

fn sessions_fragment_route(ctx: &UiCtx) -> UiResponse {
    let q = ctx.query();
    UiResponse::html(history_fragment(ctx.state, ctx.lang, q.first("session")))
}

fn chat_doc(ctx: &UiCtx) -> UiResponse {
    let name = ctx.param("name");
    let env = tools_env(ctx.state);
    let Some(content) = chat_tools::documents::read_doc(&env, name) else {
        return UiResponse::not_found(ctx.lang);
    };
    if ctx.query().all("fragment").iter().any(|v| v == "1")
        || ctx.req.query.split('&').any(|p| p == "fragment=1")
    {
        return UiResponse::html(format!(
            "<div class='markdown'>{}</div>",
            markdown::render_markdown(&content, &prefixes(ctx.state))
        ));
    }
    let mut resp = UiResponse::text(200, content);
    resp.headers = vec![
        ("Content-Type".into(), "text/markdown; charset=utf-8".into()),
        (
            "Content-Disposition".into(),
            format!("attachment; filename=\"{name}\""),
        ),
        ("X-Content-Type-Options".into(), "nosniff".into()),
    ];
    resp
}

// ----- routes: POST -----

/// `urllib.parse.parse_qs(body, keep_blank_values=True)`: first value per key.
fn form_keep_blank(body: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(body).into_owned();
    let mut out: Vec<(String, String)> = Vec::new();
    for pair in text.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let k = pyfmt::unquote(&k.replace('+', " "));
        let v = pyfmt::unquote(&v.replace('+', " "));
        if !out.iter().any(|(n, _)| *n == k) {
            out.push((k, v));
        }
    }
    out
}

fn field<'a>(form: &'a [(String, String)], name: &str) -> Option<&'a str> {
    form.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

/// Stores a message the user posted and grants the Google file ids in it to
/// its chat session, before any agent runs. This is the only place grants
/// are recorded: ids in tool output, replies or documents never get here.
fn send_user_message(state: &UiState, text: &str, session: Option<&str>) -> Option<String> {
    let session_id = store(state).send_chat_message(text, session)?;
    let _ = loopx_core::file_grants::record_user_message(
        &loopx_core::file_grants::dir(&state.home_dir),
        &session_id,
        text,
    );
    Some(session_id)
}

fn post_message(ctx: &UiCtx) -> UiResponse {
    let form = form_keep_blank(&ctx.req.body);
    let text = field(&form, "text").unwrap_or("");
    match send_user_message(ctx.state, text, field(&form, "session")) {
        Some(session) => UiResponse::flash_redirect(
            true,
            &ctx.t("Message sent"),
            &format!("/?session={}", pyfmt::quote(&session, "")),
        ),
        None => UiResponse::flash_redirect(false, &ctx.t("Message is required"), "/"),
    }
}

fn post_delete_message(ctx: &UiCtx) -> UiResponse {
    let timestamp = ctx.param("timestamp");
    let store = store(ctx.state);
    let target = store
        .read_messages()
        .into_iter()
        .find(|m| m.get("timestamp").and_then(Value::as_str) == Some(timestamp));
    let ok = store.delete_message(timestamp);
    let message = if ok { ctx.t("Message deleted") } else { ctx.t("Message not found") };
    let location = match target {
        Some(m) => {
            let sid = m
                .get("session")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(loopx_core::messages::LEGACY_CHAT_SESSION_ID);
            format!("/?session={}", pyfmt::quote(sid, ""))
        }
        None => "/".to_string(),
    };
    UiResponse::flash_redirect(ok, &message, &location)
}

/// Deletes a chat session and the file grants its messages made.
fn delete_session(state: &UiState, session_id: &str) -> bool {
    let ok = store(state).delete_chat_session(session_id);
    if ok {
        loopx_core::file_grants::forget(&loopx_core::file_grants::dir(&state.home_dir), session_id);
    }
    ok
}

fn post_delete_session(ctx: &UiCtx) -> UiResponse {
    let session_id = ctx.param("id");
    let form = form_keep_blank(&ctx.req.body);
    let viewing = field(&form, "viewing").unwrap_or("");
    // parse_qs without keep_blank in Python: a blank `viewing` is "".
    let ok = delete_session(ctx.state, session_id);
    let message = if ok { ctx.t("Chat deleted") } else { ctx.t("Chat not found") };
    let location = if !viewing.is_empty() && viewing != session_id {
        format!("/?session={}&history=1", pyfmt::quote(viewing, ""))
    } else {
        "/?history=1".to_string()
    };
    UiResponse::flash_redirect(ok, &message, &location)
}

/// Where a folder action lands without JavaScript: the history drawer, on the chat being viewed.
fn history_location(form: &[(String, String)]) -> String {
    match field(form, "viewing").filter(|v| !v.is_empty()) {
        Some(v) => format!("/?session={}&history=1", pyfmt::quote(v, "")),
        None => "/?history=1".to_string(),
    }
}

/// The drawer's script posts with `X-Requested-With: fetch` and only needs the verdict;
/// a plain form post gets the redirect back to the drawer.
fn history_done(ctx: &UiCtx, ok: bool, form: &[(String, String)]) -> UiResponse {
    if ctx.req.header("x-requested-with") == Some("fetch") {
        return UiResponse::json(if ok { 200 } else { 400 }, &json!({"ok": ok}));
    }
    UiResponse::redirect(303, &history_location(form))
}

fn post_create_folder(ctx: &UiCtx) -> UiResponse {
    let form = form_keep_blank(&ctx.req.body);
    let ok = store(ctx.state).create_chat_folder(field(&form, "name").unwrap_or("")).is_some();
    history_done(ctx, ok, &form)
}

fn post_rename_folder(ctx: &UiCtx) -> UiResponse {
    let form = form_keep_blank(&ctx.req.body);
    let ok = store(ctx.state).rename_chat_folder(ctx.param("id"), field(&form, "name").unwrap_or(""));
    history_done(ctx, ok, &form)
}

fn post_delete_folder(ctx: &UiCtx) -> UiResponse {
    let form = form_keep_blank(&ctx.req.body);
    let ok = store(ctx.state).delete_chat_folder(ctx.param("id"));
    history_done(ctx, ok, &form)
}

/// Files a chat in `folder`; a blank `folder` takes it out of its folder.
fn post_move_session(ctx: &UiCtx) -> UiResponse {
    let form = form_keep_blank(&ctx.req.body);
    let folder = field(&form, "folder").filter(|f| !f.is_empty());
    let ok = store(ctx.state).move_chat_session(ctx.param("id"), folder);
    history_done(ctx, ok, &form)
}

fn post_new_chat(ctx: &UiCtx) -> UiResponse {
    store(ctx.state).start_new_chat_session();
    UiResponse::redirect(303, "/")
}

fn pending_form(ctx: &UiCtx) -> (String, String) {
    let form = form_keep_blank(&ctx.req.body);
    (
        field(&form, "id").unwrap_or("").to_string(),
        field(&form, "session").unwrap_or("").to_string(),
    )
}

/// The `tools` entry stored with an approved Google file write's follow-up
/// message, so its chip can reopen the file in the preview panel after a
/// reload. `None` (the message stays as before) for every other tool.
fn approval_tools(tool: &str, summary: &str, result: &Value) -> Option<Value> {
    if !chat::is_google_file_tool(tool) || result.get("error").is_some() {
        return None;
    }
    let file_ref = result
        .pointer("/result/file_ref")
        .and_then(chat_tools::valid_file_ref)?;
    Some(json!([{"name": tool, "summary": summary, "ok": true, "file_ref": file_ref}]))
}

/// The chat message stored after an approved write ran: the failure, or
/// "Approved and done" plus any replace ops that matched nothing and any
/// warning (a copy whose fill failed), so a no-op never reads as success.
fn approval_text(lang: Lang, tool: &str, summary: &str, result: &Value) -> String {
    if let Some(error) = result.get("error") {
        return i18n::t(lang, "{tool} failed: {error}", &[("tool", tool), ("error", &pydumps::py_str(error))]);
    }
    // A Creator write only starts a background job; it is not done yet.
    let mut text = if chat_tools::creator::ALWAYS_REVIEW.contains(&tool)
        || chat_tools::orchestrate::ALWAYS_REVIEW.contains(&tool)
    {
        i18n::t(lang, "Approved, job started: {tool} {summary}", &[("tool", tool), ("summary", summary)])
    } else {
        i18n::t(lang, "Approved and done: {tool} {summary}", &[("tool", tool), ("summary", summary)])
    };
    if let Some(url) = result.pointer("/result/web_url").and_then(Value::as_str) {
        text.push(' ');
        text.push_str(url);
    }
    let finds: Vec<String> = result
        .pointer("/result/unmatched")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|f| format!("\"{}\"", pydumps::py_str(f)))
        .collect();
    if !finds.is_empty() {
        text.push(' ');
        text.push_str(&i18n::t(lang, "Nothing matched, so nothing changed for: {finds}", &[("finds", &finds.join(", "))]));
    }
    if let Some(warning) = result.pointer("/result/warning").and_then(Value::as_str) {
        text.push(' ');
        text.push_str(&i18n::t(lang, "Warning: {warning}", &[("warning", warning)]));
    }
    text
}

/// What the user chose on a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Approve,
    /// Save a new automation turned off and run it once.
    Try,
}

/// `automation.create` with [`Choice::Try`].
fn try_automation(state: &UiState, env: &ToolsEnv, args: &Value) -> Value {
    let empty = serde_json::Map::new();
    match automation::create_as(env, args.as_object().unwrap_or(&empty), false) {
        Ok(name) => {
            let _ = super::runs::trigger_named(state, &name);
            json!({"tool": automation::CREATE, "result": {"name": name, "web_url": format!("/loops/{name}")}})
        }
        Err(e) => json!({"error": e}),
    }
}

/// The message after an `automation.*` card was approved.
fn automation_text(state: &UiState, lang: Lang, tool: &str, choice: Choice, result: &Value) -> Option<String> {
    let name = result.pointer("/result/name").and_then(Value::as_str)?;
    let entry = automation::store(&tools_env(state)).get(name)?;
    let label = entry.get("label").and_then(Value::as_str).unwrap_or(name).replace(['[', ']'], "");
    let vars = [("name", format!("[{label}](/loops/{name})"))];
    let vars: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (*k, v.as_str())).collect();
    Some(match (tool, choice) {
        (_, Choice::Try) => i18n::t(lang, "{name} is saved and turned off, and a trial run has started. If you like the result, turn it on there.", &vars),
        (automation::UPDATE, _) => i18n::t(lang, "Saved the changes to {name}.", &vars),
        _ => i18n::t(lang, "{name} is on.", &vars),
    })
}

/// `_chat_approve`.
pub fn chat_approve(state: &UiState, lang: Lang, pending_id: &str, session: &str, choice: Choice) -> Value {
    let env = tools_env(state).with_session(session);
    if choice == Choice::Try {
        let waiting = chat_tools::pending::lookup(&env, pending_id, session, Some(epoch(state)));
        if waiting.is_some_and(|r| r.tool != automation::CREATE) {
            return json!({"ok": false, "error": t(lang, "Unknown action.")});
        }
    }
    let expired = || json!({"ok": false, "error": t(lang, "This action expired or was already handled.")});
    let Some(record) = chat_tools::pending::claim(&env, pending_id, session, Some(epoch(state))) else {
        return expired();
    };
    let is_write = chat_tools::tool_mode(&record.tool) == Some(chat_tools::Mode::Write);
    if !is_write || !record.args.is_object() {
        return json!({"ok": false, "error": t(lang, "Unknown action.")});
    }
    let result = match choice {
        Choice::Approve => chat_tools::execute_tool(&env, &record.tool, &record.args),
        Choice::Try => try_automation(state, &env, &record.args),
    };
    let failed = result.get("error").is_some();
    let text = Some(&record.tool)
        .filter(|tool| !failed && automation::ALWAYS_REVIEW.contains(&tool.as_str()))
        .and_then(|tool| automation_text(state, lang, tool, choice, &result))
        .unwrap_or_else(|| approval_text(lang, &record.tool, &record.summary, &result));
    let body = if failed {
        format!("error: {}", pydumps::py_str(&result["error"]))
    } else {
        "ok".to_string()
    };
    chat::append_unified_log(
        &state.repo_root,
        "chat-tool",
        &format!("approve {}", record.tool),
        Some(&body),
    );
    let tools = approval_tools(&record.tool, &record.summary, &result);
    store(state).append_message("loop", &text, Some(session), tools.as_ref());
    if failed {
        json!({"ok": false, "error": text, "result": result})
    } else {
        json!({"ok": true, "result": result})
    }
}

/// Discards a pending approval card; `false` when it expired or was already handled.
pub fn chat_reject(state: &UiState, pending_id: &str, session: &str) -> bool {
    chat_tools::pending::discard(&tools_env(state), pending_id, session)
}

fn post_approve(ctx: &UiCtx) -> UiResponse {
    let (id, session) = pending_form(ctx);
    let choice = if ctx.form().first("choice") == Some("try") { Choice::Try } else { Choice::Approve };
    UiResponse::json(200, &chat_approve(ctx.state, ctx.lang, &id, &session, choice))
}

fn post_reject(ctx: &UiCtx) -> UiResponse {
    let (id, session) = pending_form(ctx);
    let result = if chat_reject(ctx.state, &id, &session) {
        json!({"ok": true})
    } else {
        json!({"ok": false, "error": ctx.t("This action expired or was already handled.")})
    };
    UiResponse::json(200, &result)
}

/// The runtime a reply thread needs, wired from the server state.
pub fn chat_runtime(state: &UiState) -> ChatRuntime {
    let env = tools_env(state);
    let now_fixed = state.fixed_now;
    let mut command = ChatCommand::from_env();
    command.cli =
        chat::chat_cli(&ai_cli_config::get_selected_cli(&state.ai_cli_config_path())).to_string();
    ChatRuntime {
        repo_root: state.repo_root.clone(),
        store: store(state),
        command,
        jobs: jobs().clone(),
        tools_description: Arc::new(chat_tools::describe_all),
        pending_lookup: Arc::new(move |id, session| {
            let now = now_fixed.map(|n| n.timestamp_micros() as f64 / 1_000_000.0);
            chat_tools::pending::lookup(&env, id, session, now).map(|p| p.to_value())
        }),
        env: Vec::new(),
    }
}

/// The page-context pair `(label, path)` for a known nav key (`build_chat_prompt`).
fn page_context(page: Option<&str>) -> Option<(String, String)> {
    let key = crate::ui::nav::nav_key(page?);
    consts::list("dashboard_server", "_NAV_ITEMS").iter().find_map(|item| {
        let a = item.as_array()?;
        (a.first()?.as_str()? == key).then(|| {
            (
                a.get(2).and_then(Value::as_str).unwrap_or("").to_string(),
                a.get(1).and_then(Value::as_str).unwrap_or("").to_string(),
            )
        })
    })
}

/// The picked model name when it was picked for `cli` and is safe to pass on.
fn chosen_model(cli: &str, model: Option<(&str, &str)>) -> Option<String> {
    model
        .filter(|(for_cli, name)| *for_cli == cli && loopx_core::models::is_valid_name(name))
        .map(|(_, name)| name.to_string())
}

/// Starts an assistant reply for `text`: stores the message, spawns the reply thread and returns
/// `(reply_key, session_id)`. `Err` carries the user-facing message for a blank text.
/// `model` is `(cli, name)`: a name picked for another CLI than the selected one is dropped.
pub fn start_reply(
    state: &UiState,
    lang: Lang,
    text: &str,
    session: Option<&str>,
    page: Option<&str>,
    model: Option<(&str, &str)>,
) -> Result<(String, String), String> {
    let store = store(state);
    let Some(session_id) = send_user_message(state, text, session) else {
        return Err(t(lang, "Message is required"));
    };
    let all = store.chat_session_messages(&session_id);
    let upto = all.len().saturating_sub(1);
    let start = upto.saturating_sub(chat::CHAT_MESSAGE_HISTORY_LIMIT);
    let recent = &all[start..upto];
    chat::append_unified_log(&state.repo_root, "chat-assistant", "question", Some(text.trim()));
    let mut rt = chat_runtime(state);
    rt.command.model = chosen_model(&rt.command.cli, model);
    let reply_key = rt.jobs.create();
    let context = page_context(page.filter(|p| !p.is_empty()));
    let prompt = chat::build_chat_prompt(
        text.trim(),
        recent,
        context.as_ref().map(|(a, b)| (a.as_str(), b.as_str())),
    );
    let (key, sid) = (reply_key.clone(), session_id.clone());
    let spawned = std::thread::Builder::new()
        .name("chat-reply".into())
        .spawn(move || chat::run_chat_job(&rt, &key, &prompt, &sid));
    if let Err(e) = spawned {
        jobs().finish(
            &reply_key,
            Some(i18n::t(lang, "Could not start assistant thread: {error}", &[("error", &e.to_string())])),
            None,
        );
    }
    Ok((reply_key, session_id))
}

fn post_chat(ctx: &UiCtx) -> UiResponse {
    let form = form_keep_blank(&ctx.req.body);
    let model = field(&form, "model_cli").zip(field(&form, "model"));
    match start_reply(ctx.state, ctx.lang, field(&form, "text").unwrap_or(""), field(&form, "session"), field(&form, "page"), model) {
        Ok((reply_key, session)) => UiResponse::json(200, &json!({"reply_key": reply_key, "session": session})),
        Err(message) => UiResponse::json(400, &json!({"error": message})),
    }
}

/// `POST /activity/chat/stop`: kills the reply's CLI and everything it started.
fn post_stop(ctx: &UiCtx) -> UiResponse {
    let form = form_keep_blank(&ctx.req.body);
    let stopped = jobs().cancel(field(&form, "reply_key").unwrap_or(""));
    UiResponse::json(200, &json!({"ok": stopped}))
}

// ----- the SSE stream -----

/// `GET /activity/chat-stream?reply_key=K` as a streaming response; the caller
/// (`glue::try_serve`) hands the raw query string. Frames are produced by a
/// blocking thread and forwarded as they appear, so text reaches the browser
/// while the reply is still being written.
pub fn chat_stream_response(query: &str) -> axum::http::Response<axum::body::Body> {
    use axum::body::Body;
    use bytes::Bytes;
    let key = pyfmt::Form::parse(query)
        .first("reply_key")
        .unwrap_or("")
        .to_string();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Result<Bytes, std::io::Error>>();
    std::thread::spawn(move || {
        let Some(mut stream) = jobs().stream(&key) else {
            let _ = tx.send(Ok(Bytes::from(chat::sse_frame(
                "error",
                &json!("Unknown or expired reply_key"),
            ))));
            return;
        };
        while let Some(batch) = stream.next_batch(std::time::Duration::from_secs(
            chat::STREAM_IDLE_TIMEOUT_SECONDS,
        )) {
            for item in &batch {
                let frame = match item {
                    chat::StreamItem::Done { error: Some(e), .. } if e.is_empty() => chat::sse_frame(
                        "done",
                        &json!(match item {
                            chat::StreamItem::Done { final_text, .. } =>
                                final_text.clone().unwrap_or_default(),
                            _ => String::new(),
                        }),
                    ),
                    other => chat::stream_item_frame(other),
                };
                if tx.send(Ok(Bytes::from(frame))).is_err() {
                    return; // the client went away; the job keeps running
                }
            }
        }
    });
    let body = Body::from_stream(tokio_stream::wrappers::UnboundedReceiverStream::new(rx));
    axum::http::Response::builder()
        .status(200)
        .header("Content-Type", "text/event-stream")
        .header("Cache-Control", "no-store")
        .header("X-Accel-Buffering", "no")
        .body(body)
        .expect("valid response")
}

/// Unused import guard for helpers other modules may want.
#[allow(dead_code)]
fn _paths(_: PathBuf) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::routes::UiRequest;

    #[test]
    fn a_model_is_kept_only_for_the_cli_it_was_picked_for() {
        assert_eq!(chosen_model("codex", Some(("codex", "gpt-5.5"))).as_deref(), Some("gpt-5.5"));
        assert_eq!(chosen_model("claude", Some(("codex", "gpt-5.5"))), None);
        assert_eq!(chosen_model("claude", Some(("claude", "--dangerously"))), None);
        assert_eq!(chosen_model("claude", None), None);
    }

    #[test]
    fn the_model_picker_reads_codex_models_from_the_pages_own_home() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join(".codex")).unwrap();
        std::fs::write(
            d.path().join(".codex/models_cache.json"),
            r#"{"models": [{"slug": "test-only-model", "display_name": "Test Only", "visibility": "list"}]}"#,
        )
        .unwrap();
        let state = UiState::explicit(d.path(), d.path(), d.path(), d.path(), "tok", None);
        ai_cli_config::set_selected_cli("codex", &state.ai_cli_config_path()).unwrap();
        let html = model_picker_html(&state, Lang::En);
        assert!(html.contains("<option value='test-only-model'>Test Only</option>"), "{html}");
    }

    #[test]
    fn the_composer_offers_default_the_cli_models_and_custom() {
        let dir = tempfile::tempdir().unwrap();
        let state = UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
        let html = model_picker_html(&state, Lang::En);
        assert!(html.contains("data-cli='claude'"));
        let values: Vec<&str> = html.split("<option value='").skip(1).map(|o| &o[..o.find('\'').unwrap()]).collect();
        assert_eq!(values, ["", "sonnet", "opus", "haiku", "__custom"]);
    }

    #[test]
    fn every_chat_tool_has_a_chip_label() {
        let missing: Vec<&str> = loopx_core::chat_tools::tools()
            .iter()
            .map(|t| t.name)
            .filter(|n| !TOOL_LABELS.iter().any(|(name, _)| name == n))
            .collect();
        assert!(missing.is_empty(), "the chat would show these raw names: {missing:?}");
    }

    #[test]
    fn google_file_tools_have_translated_labels() {
        for (name, en, ja) in [
            ("gdocs.read", "Reading document", "ドキュメントを読み取り中"),
            ("gsheets.read", "Reading spreadsheet", "スプレッドシートを読み取り中"),
            ("gdocs.create_from_template", "Creating document", "ドキュメントを作成中"),
            ("gsheets.edit", "Editing spreadsheet", "スプレッドシートを編集中"),
            ("slides.edit_deck", "Editing presentation", "プレゼンテーションを編集中"),
            ("gsheets.list_templates", "Listing templates", "テンプレートを一覧表示中"),
        ] {
            assert_eq!(tool_label(Lang::En, name), en);
            assert_eq!(tool_label(Lang::Ja, name), ja);
        }
    }

    fn chips(tools: Value) -> String {
        tool_chips_html(&UiState::for_tests(), Lang::En, Some(&tools), None)
    }

    #[test]
    fn a_tool_entry_without_a_file_ref_renders_exactly_as_before() {
        let html = chips(json!([{"name": "gdocs.read", "summary": "x", "ok": true}]));
        assert_eq!(
            html,
            format!(
                "<div class=\"tool-chips\"><span class=\"tool-chip tool-chip-ok\">{}\
                 <span class=\"tool-chip-text\">Reading document \u{b7} x</span></span></div>",
                icons::icon_with("check_circle", "tool-chip-icon")
            )
        );
    }

    #[test]
    fn a_google_file_entry_carries_its_file_ref_as_data_attributes() {
        let html = chips(json!([{"name": "gsheets.create", "summary": "", "ok": true,
            "file_ref": {"kind": "sheet", "account": "gs", "file": "1Ab-c_D"}}]));
        assert!(
            html.contains(
                "<span class=\"tool-chip tool-chip-ok tool-chip-file\" data-file-kind=\"sheet\" \
                 data-file-account=\"gs\" data-file-id=\"1Ab-c_D\" role=\"button\" tabindex=\"0\""
            ),
            "{html}"
        );
    }

    #[test]
    fn a_bad_or_foreign_file_ref_is_not_rendered() {
        for tools in [
            json!([{"name": "mail.read", "ok": true,
                    "file_ref": {"kind": "doc", "account": "gd", "file": "abc"}}]),
            json!([{"name": "gdocs.read", "ok": true,
                    "file_ref": {"kind": "doc", "account": "gd", "file": "a\"><script>"}}]),
            json!([{"name": "gdocs.read", "ok": true, "file_ref": "doc"}]),
        ] {
            let html = chips(tools.clone());
            assert!(!html.contains("data-file-") && !html.contains("<script>"), "{tools}: {html}");
        }
    }

    #[test]
    fn an_approved_google_write_is_stored_with_its_file_ref() {
        let result = json!({"tool": "gdocs.create", "result": {"file_id": "d1",
            "file_ref": {"kind": "doc", "account": "gd", "file": "d1"}}});
        assert_eq!(
            approval_tools("gdocs.create", "Plan", &result),
            Some(json!([{"name": "gdocs.create", "summary": "Plan", "ok": true,
                "file_ref": {"kind": "doc", "account": "gd", "file": "d1"}}]))
        );
        let plain = json!({"tool": "mail.send", "result": {"file_ref": {"kind": "doc", "account": "gd", "file": "d1"}}});
        assert_eq!(approval_tools("mail.send", "", &plain), None);
        assert_eq!(approval_tools("gdocs.create", "", &json!({"error": "x"})), None);
    }

    #[test]
    fn the_approval_message_names_finds_that_matched_nothing_and_warnings() {
        let done = json!({"tool": "gdocs.edit", "result": {"applied": 2,
            "occurrences_changed": [1, 0], "unmatched": ["Q3 total"]}});
        let text = approval_text(Lang::En, "gdocs.edit", "d1", &done);
        assert!(text.starts_with("Approved and done: gdocs.edit d1"), "{text}");
        assert!(text.contains("Nothing matched, so nothing changed for: \"Q3 total\""), "{text}");
        let ja = approval_text(Lang::Ja, "gdocs.edit", "d1", &done);
        assert!(!ja.contains("Nothing matched") && ja.contains("Q3 total"), "{ja}");

        let warned = json!({"tool": "gdocs.create_from_template", "result": {"file_id": "n",
            "warning": "The document was created but its text could not be filled: boom"}});
        let text = approval_text(Lang::En, "gdocs.create_from_template", "Acme", &warned);
        assert!(text.contains("Warning: The document was created but its text could not be filled: boom"), "{text}");
        let fr = approval_text(Lang::Fr, "gdocs.create_from_template", "Acme", &warned);
        assert!(!fr.contains("Warning:") && fr.contains("boom"), "{fr}");

        let clean = json!({"tool": "gdocs.edit", "result": {"applied": 1, "unmatched": []}});
        assert_eq!(approval_text(Lang::En, "gdocs.edit", "d1", &clean), "Approved and done: gdocs.edit d1");
        let failed = json!({"error": "nope"});
        assert_eq!(approval_text(Lang::En, "gdocs.edit", "d1", &failed), "gdocs.edit failed: nope");

        let created = json!({"result": {"iid": 31, "web_url": "https://gitlab.example.com/g/p/-/issues/31"}});
        assert_eq!(
            approval_text(Lang::En, "gitlab.create_issue", "g/p", &created),
            "Approved and done: gitlab.create_issue g/p https://gitlab.example.com/g/p/-/issues/31"
        );
    }

    #[test]
    fn the_chat_page_has_the_file_preview_panel() {
        let html = overview_for("claude", None);
        assert!(html.contains("id='file-panel'"), "{html}");
        assert!(html.contains("data-file-tabs") && html.contains("data-file-close"), "{html}");
        assert!(html.contains("data-file-body"), "{html}");
    }

    #[test]
    fn the_creator_generate_card_states_what_approving_confirms() {
        let note = "Approving confirms you own this video or have permission to reuse it.";
        let record = json!({"tool": "creator.generate", "summary": "https://example.com/v",
                            "args": {"url": "https://example.com/v", "rights_confirmed": true}});
        let html = pending_card_html(Lang::En, "p1", "s1", &record);
        assert!(html.contains(note), "{html}");
        let ja = pending_card_html(Lang::Ja, "p1", "s1", &record);
        assert!(!ja.contains(note), "{ja}");
        assert!(ja.contains(&pyfmt::escape(&t(Lang::Ja, note))), "{ja}");
        let other = json!({"tool": "mail.send", "summary": "x", "args": {}});
        assert!(!pending_card_html(Lang::En, "p1", "s1", &other).contains(note));
        let scout = json!({"tool": "creator.start_scout", "summary": "x", "args": {}});
        assert!(!pending_card_html(Lang::En, "p1", "s1", &scout).contains(note));
    }

    #[test]
    fn an_approved_creator_job_says_started_not_done() {
        let ok = json!({"tool": "creator.generate", "result": {"job_id": "j", "state": "running"}});
        for tool in ["creator.generate", "creator.start_scout"] {
            let text = approval_text(Lang::En, tool, "s", &ok);
            assert_eq!(text, format!("Approved, job started: {tool} s"));
            assert!(!text.contains("done"), "{text}");
            let fr = approval_text(Lang::Fr, tool, "s", &ok);
            assert!(!fr.starts_with("Approved"), "{fr}");
        }
        let failed = json!({"error": "nope"});
        assert_eq!(
            approval_text(Lang::En, "creator.generate", "s", &failed),
            "creator.generate failed: nope"
        );
    }

    #[test]
    fn creator_tools_have_translated_labels() {
        for (name, en) in [
            ("creator.list_sources", "Listing sources"),
            ("creator.list_videos", "Listing videos"),
            ("creator.start_scout", "Starting scout"),
            ("creator.generate", "Making video"),
        ] {
            assert_eq!(tool_label(Lang::En, name), en);
            for lang in [Lang::Ja, Lang::Zh, Lang::Fr] {
                assert_ne!(tool_label(lang, name), en, "{name} {lang:?}");
            }
        }
    }

    #[test]
    fn suggestions_include_find_and_make_video() {
        let html = overview_for("claude", None);
        assert_eq!(html.matches("data-chat-suggestion=").count(), 6, "{html}");
        assert!(html.contains("Find videos") && html.contains("Make a short video"), "{html}");
        assert!(html.contains("Use video-scout to find worthwhile videos about: "), "{html}");
        assert!(html.contains("Make a short video from the top pick of my latest video scout, or from this link: "), "{html}");
        assert!(html.contains("#i-video") && html.contains("#i-search"), "{html}");
        let ja = overview_for("claude", Some("ja"));
        assert!(!ja.contains(">Find videos<") && !ja.contains(">Make a short video<"), "{ja}");
    }

    #[test]
    fn approving_a_creator_write_honours_the_spawn_gate() {
        let dir = tempfile::tempdir().unwrap();
        let state = UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
        assert!(!state.spawn_processes);
        assert!(tools_env(&state).creator_spawn.is_none());
        assert_eq!(tools_env(&state).user_home, state.user_home);
        let env = tools_env(&state).with_session("s1");
        let proposed = chat_tools::run(
            &env,
            "creator.generate",
            r#"{"url": "https://example.com/v", "rights_confirmed": true}"#,
            "s1",
        );
        assert_eq!(proposed["status"], "pending_approval", "{proposed}");
        let out = chat_approve(&state, Lang::En, proposed["id"].as_str().unwrap(), "s1", Choice::Approve);
        assert_eq!(out["ok"], false, "{out}");
        assert!(out["error"].as_str().unwrap().contains("does not start agent jobs"), "{out}");
        assert!(!loopx_core::creator::jobs::jobs_dir(&state.home_dir).exists());

        let mut live = state;
        live.spawn_processes = true;
        assert!(tools_env(&live).creator_spawn.is_some());
    }

    const FILE_ID: &str = "1AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";

    #[test]
    fn a_user_message_grants_its_file_ids_to_its_session_only() {
        let dir = tempfile::tempdir().unwrap();
        let state = UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
        let url = format!("look at https://docs.google.com/document/d/{FILE_ID}/edit");
        let sid = send_user_message(&state, &url, None).unwrap();
        let grants = loopx_core::file_grants::dir(&state.home_dir);
        assert!(loopx_core::file_grants::granted(&grants, &sid, FILE_ID));
        assert!(!loopx_core::file_grants::granted(&grants, "other", FILE_ID));
    }

    #[test]
    fn deleting_a_chat_drops_its_file_grants() {
        let dir = tempfile::tempdir().unwrap();
        let state = UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
        let url = format!("look at https://docs.google.com/document/d/{FILE_ID}/edit");
        let sid = send_user_message(&state, &url, None).unwrap();
        let grants = loopx_core::file_grants::dir(&state.home_dir);
        assert!(grants.join(format!("{sid}.json")).exists());
        assert!(delete_session(&state, &sid));
        assert!(!grants.join(format!("{sid}.json")).exists());
        assert!(!loopx_core::file_grants::granted(&grants, &sid, FILE_ID));
        assert!(!delete_session(&state, &sid));
    }

    #[test]
    fn assistant_and_tool_output_never_grant_ids() {
        let dir = tempfile::tempdir().unwrap();
        let state = UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
        let sid = send_user_message(&state, "hello", None).unwrap();
        let hostile = format!("open https://docs.google.com/spreadsheets/d/{FILE_ID}/edit");
        // How the chat stores a reply (which carries tool results), and a stored
        // document that contains a link.
        store(&state).append_message("assistant", &hostile, Some(&sid), Some(&json!([{"result": hostile}])));
        let env = tools_env(&state);
        let saved = loopx_core::chat_tools::run(
            &env,
            "docs.save",
            &json!({"title": "notes", "content": hostile}).to_string(),
            &sid,
        );
        assert!(saved.get("error").is_none(), "{saved}");
        let grants = loopx_core::file_grants::dir(&state.home_dir);
        assert!(!loopx_core::file_grants::granted(&grants, &sid, FILE_ID));
    }

    fn overview_for(cli: &str, lang_cookie: Option<&str>) -> String {
        let dir = tempfile::tempdir().unwrap();
        let state = UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
        std::fs::write(state.ai_cli_config_path(), format!(r#"{{"cli": "{cli}"}}"#)).unwrap();
        let mut req = UiRequest::get("/");
        if let Some(lang) = lang_cookie {
            req = req.with_header("cookie", &format!("loop_lang={lang}"));
        }
        overview_body(&UiCtx::new(&state, &req), None, false, None)
    }

    #[test]
    fn stop_cancels_a_live_reply_and_reports_an_unknown_one() {
        let dir = tempfile::tempdir().unwrap();
        let state = UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
        let key = jobs().create();
        let stop = |key: &str| {
            let req = UiRequest::new(axum::http::Method::POST, "/activity/chat/stop")
                .with_body(format!("reply_key={key}"));
            post_stop(&UiCtx::new(&state, &req))
        };
        assert!(String::from_utf8_lossy(&stop(&key).body).contains("true"));
        assert!(jobs().is_cancelled(&key));
        assert!(String::from_utf8_lossy(&stop("nope").body).contains("false"));
    }

    #[test]
    fn the_chat_runtime_uses_the_cli_in_the_states_own_config() {
        for (text, want) in [
            (r#"{"cli": "gemini"}"#, "gemini"),
            (r#"{"cli": "nonsense"}"#, "claude"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let state =
                UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
            std::fs::write(state.ai_cli_config_path(), text).unwrap();
            assert_eq!(chat_runtime(&state).command.cli, want, "{text}");
        }
    }

    #[test]
    fn an_unrestricted_cli_gets_a_warning_banner_and_a_locked_one_none() {
        let gemini = overview_for("gemini", None);
        let warning = loopx_core::ai_cli_safety::warning("gemini", loopx_core::ai_cli_safety::CallSite::Chat).unwrap();
        assert!(gemini.contains("flash flash-warning"), "{gemini}");
        assert!(gemini.contains(&pyfmt::escape(warning)), "{gemini}");
        assert!(gemini.contains("href='/settings?tab=ai-cli'"), "{gemini}");
        assert!(!overview_for("codex", None).contains("~/.codex/sessions"));
        let claude = overview_for("claude", None);
        assert!(!claude.contains("flash-warning"), "{claude}");
    }

    #[test]
    fn a_single_reply_cli_says_its_reply_arrives_in_one_piece() {
        assert!(overview_for("gemini", None).contains("Gemini CLI replies in one piece"));
        assert!(overview_for("codex", None).contains("Codex CLI replies in one piece"));
        for streaming in ["claude", "kimi", "cursor"] {
            assert!(!overview_for(streaming, None).contains("replies in one piece"), "{streaming}");
        }
    }

    #[test]
    fn the_chat_banner_is_translated() {
        let fr = overview_for("kimi", Some("fr"));
        assert!(fr.contains("flash-warning"), "{fr}");
        assert!(!fr.contains("cannot be limited to a fixed set of tools"), "{fr}");
    }

    fn history_state() -> (tempfile::TempDir, UiState) {
        let dir = tempfile::tempdir().unwrap();
        let state = UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
        (dir, state)
    }

    /// A POST through the registry, so the route's CSRF check and URL params apply.
    fn post_to(state: &UiState, path: &str, body: &str, fetch: bool) -> UiResponse {
        let mut registry = Registry::default();
        register(&mut registry);
        let mut req = UiRequest::new(axum::http::Method::POST, path)
            .with_body(format!("csrf_token=tok&{body}"))
            .with_header("content-type", "application/x-www-form-urlencoded");
        if fetch {
            req = req.with_header("x-requested-with", "fetch");
        }
        registry.dispatch(state, &req).expect("route is registered")
    }

    #[test]
    fn the_history_offers_new_folder_even_with_no_chats() {
        let (_d, state) = history_state();
        let html = history_fragment(&state, Lang::En, None);
        assert!(html.contains("data-folder-new"));
        assert!(html.contains("action='/activity/folders'"));
        assert!(html.contains("No chats yet"));
    }

    #[test]
    fn a_filed_chat_shows_in_its_folder_and_not_in_the_date_groups() {
        let (_d, state) = history_state();
        let store = store(&state);
        let id = store.send_chat_message("quarterly numbers", None).unwrap();
        let other = store.send_chat_message("unrelated", Some("")).unwrap();
        let folder = store.create_chat_folder("Finance").unwrap();
        assert!(store.move_chat_session(&id, Some(&folder)));
        let html = history_fragment(&state, Lang::En, None);
        let (folders, ungrouped) = html.split_once("chat-history-ungrouped").unwrap();
        assert!(folders.contains("Finance") && folders.contains("quarterly numbers"));
        assert!(!ungrouped.contains("quarterly numbers"));
        assert!(ungrouped.contains("unrelated"));
        assert!(html.contains(&format!("data-session-id='{id}'")) && html.contains(&other));
    }

    #[test]
    fn an_empty_folder_invites_a_drop_and_a_legacy_chat_is_not_draggable() {
        let (_d, state) = history_state();
        store(&state).create_chat_folder("Ideas");
        assert!(history_fragment(&state, Lang::En, None).contains("Drag chats here"));
        std::fs::create_dir_all(state.repo_root.join("outputs")).unwrap();
        std::fs::write(
            state.repo_root.join("outputs").join("messages.json"),
            r#"[{"from":"user","text":"old","timestamp":"2026-01-01T00:00:00+00:00"}]"#,
        )
        .unwrap();
        let html = history_fragment(&state, Lang::En, None);
        assert!(html.contains("old") || html.contains("Earlier messages"));
        assert!(!html.contains("data-session-id='earlier'"));
    }

    #[test]
    fn folder_posts_create_rename_move_and_delete() {
        let (_d, state) = history_state();
        let store = store(&state);
        let id = store.send_chat_message("hello", None).unwrap();
        post_to(&state, "/activity/folders", "name=Work", true);
        let folder = store.list_chat_folders()[0].id.clone();
        let r = post_to(&state, &format!("/activity/folders/{folder}/rename"), "name=Clients", true);
        assert_eq!(r.status, 200);
        assert_eq!(store.list_chat_folders()[0].name, "Clients");
        post_to(&state, &format!("/activity/sessions/{id}/move"), &format!("folder={folder}"), true);
        assert_eq!(store.list_chat_sessions()[0].folder.as_deref(), Some(folder.as_str()));
        post_to(&state, &format!("/activity/sessions/{id}/move"), "folder=", true);
        assert_eq!(store.list_chat_sessions()[0].folder, None);
        post_to(&state, &format!("/activity/folders/{folder}/delete"), "", true);
        assert!(store.list_chat_folders().is_empty());
    }

    #[test]
    fn folder_posts_need_the_csrf_token() {
        let (_d, state) = history_state();
        let mut registry = Registry::default();
        register(&mut registry);
        let req = UiRequest::new(axum::http::Method::POST, "/activity/folders")
            .with_body("name=Work".to_string())
            .with_header("content-type", "application/x-www-form-urlencoded");
        assert_eq!(registry.dispatch(&state, &req).unwrap().status, 403);
        assert!(store(&state).list_chat_folders().is_empty());
    }

    #[test]
    fn a_failed_folder_post_says_so_and_a_plain_post_redirects_to_the_drawer() {
        let (_d, state) = history_state();
        assert_eq!(post_to(&state, "/activity/folders", "name=%20", true).status, 400);
        let r = post_to(&state, "/activity/folders", "name=Work&viewing=abc", false);
        assert_eq!(r.status, 303);
        assert!(r.headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("location") && v == "/?session=abc&history=1"));
    }

    #[test]
    fn each_movable_chat_has_a_move_to_folder_menu_once_a_folder_exists() {
        let (_d, state) = history_state();
        let store = store(&state);
        let id = store.send_chat_message("hello", None).unwrap();
        assert!(!history_fragment(&state, Lang::En, None).contains("data-move-select"));
        let f = store.create_chat_folder("Work").unwrap();
        let html = history_fragment(&state, Lang::En, None);
        assert!(html.contains(&format!("action='/activity/sessions/{id}/move'")));
        assert!(html.contains("<option value='' selected>No folder</option>"));
        assert!(html.contains(&format!("<option value='{f}'>Work</option>")));
        store.move_chat_session(&id, Some(&f));
        let html = history_fragment(&state, Lang::En, None);
        assert!(html.contains(&format!("<option value='{f}' selected>Work</option>")));
        assert!(html.contains("<option value=''>No folder</option>"));
    }
}
