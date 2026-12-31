//! The loops catalog (`/loops`), the generic per-loop page (`/loops/<name>`: views
//! live, content, people, history, settings) for every registered loop other than the
//! three built-in hub loops, a run's report (`/loops/<name>/history/<file>`) and the
//! POSTs that belong to those pages (run-now, settings, notify).

use super::connectors as conn;
use super::loops_common::{
    aware, custom_select, flash_html, is_pinned, pin_button_html, relative_time, render_loop_page, run_now_action_html,
};
use crate::ui::badge::{default_badge, status_badge_markup};
use crate::ui::consts;
use crate::ui::hub::{self, Hub};
use crate::ui::i18n::Lang;
use crate::ui::markdown::{render_markdown, GitlabPrefixes};
use crate::ui::pyfmt::{self, escape as h};
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use crate::ui::shell::{render_shell, ShellOpts};
use crate::ui::state::UiState;
use chrono::{DateTime, Datelike, Duration, FixedOffset, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use loopx_core::connectors::{self as connectors, Account, Field};
use loopx_core::connectors_config as cc;
use loopx_core::custom_loops::is_custom_entry;
use loopx_core::loops_config::{self, py_truthy};
use loopx_core::pydumps::py_str;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub fn register(r: &mut Registry) {
    r.get("/loops", catalog_page);
    r.get("/loops/:name", loop_page);
    r.get("/loops/:name/history/:file", history_file);
    r.post("/loops/:name/history/:file/delete", delete_history_run);
    r.post("/loops/:name/history/clear", clear_history);
    r.post("/loops/:name/settings", settings);
    r.post("/loops/:name/notify", notify);
    r.post("/loops/:name/pin", pin);
    r.post("/loops/:name/meeting-notes", save_meeting_notes);
}

const MEETING_LOOP: &str = "meeting-prep-loop";

fn meeting_notes_path(state: &UiState) -> PathBuf {
    output_dir(state, MEETING_LOOP).join("meeting-notes.json")
}

fn notes_url(view: &str, key: &str, edit: bool) -> String {
    let tab = if view == "content" { "view=content&" } else { "" };
    let edit = if edit { "&edit=1" } else { "" };
    format!("{}?{tab}notes={}{edit}", loop_location(MEETING_LOOP), pyfmt::quote(key, ""))
}

fn notes_text(notes: &Map<String, Value>, key: &str) -> String {
    notes.get(key).map(|n| gs(n, "text", "")).filter(|t| !t.trim().is_empty()).unwrap_or_default()
}

/// Gemini notes Doc of each finished meeting, by meeting key, from the
/// Content records Meeting Prep keeps for them.
fn gemini_links(records: &[Value]) -> std::collections::HashMap<String, String> {
    records
        .iter()
        .filter_map(|r| {
            let (key, url) = (gs(r, "item_key", ""), gs(r, "url", ""));
            (key.starts_with("notes:") && is_http(&url)).then(|| (key.replacen("notes:", "cal:", 1), url))
        })
        .collect()
}

fn gemini_button(ctx: &UiCtx, url: &str) -> String {
    let label = h(&ctx.t("Gemini notes"));
    format!(
        "<a class='meeting-notes-btn meeting-gemini-btn' href='{}' target='_blank' rel='noopener' title='{label}' aria-label='{label}'>{}</a>",
        h(url),
        crate::ui::icons::icon("open_in_new")
    )
}

/// The icon buttons of one meeting: its Gemini notes Doc, if any, and its notes in the side sheet.
fn meeting_notes_button(
    ctx: &UiCtx,
    notes: &Map<String, Value>,
    links: &std::collections::HashMap<String, String>,
    key: &str,
    view: &str,
) -> String {
    if key.is_empty() {
        return String::new();
    }
    let has = !notes_text(notes, key).is_empty();
    let (icon, label, class) = if has {
        ("description", ctx.t("View notes"), " has-notes")
    } else {
        ("edit_note", ctx.t("Add notes"), "")
    };
    format!(
        "{}<a class='meeting-notes-btn{class}' href='{}' title='{label}' aria-label='{label}'>{}</a>",
        links.get(key).map(|u| gemini_button(ctx, u)).unwrap_or_default(),
        h(&notes_url(view, key, !has)),
        crate::ui::icons::icon(icon),
        label = h(&label)
    )
}

/// The meeting's title and start, from today's list or the saved briefs.
fn meeting_heading(state: &UiState, key: &str) -> Option<(String, String)> {
    let dir = output_dir(state, MEETING_LOOP);
    let today = read_json_obj(&dir.join("today.json")).unwrap_or_default();
    let from_today = obj_list(today.get("meetings"))
        .into_iter()
        .find(|m| gs(m, "key", "") == key)
        .map(|m| (gs(m, "title", ""), gs(m, "start", "")));
    let found = from_today.or_else(|| {
        loopx_core::content_archive::load(&dir.join("content.json"))
            .iter()
            .find(|r| gs(r, "item_key", "") == key)
            .map(|r| (gs(r, "label", ""), r.pointer("/data/event/start").map(py_str).unwrap_or_default()))
    })?;
    let when = aware(&found.1).map(|s| local_fmt(&s, "%Y-%m-%d %H:%M")).unwrap_or_default();
    Some((found.0, when))
}

/// The right-hand sheet for `?notes=KEY`: the notes rendered as Markdown, or the
/// editor with `&edit=1` (or when there are none yet).
fn meeting_notes_sheet(ctx: &UiCtx, view: &str) -> String {
    let q = ctx.query();
    let Some(key) = q.first("notes").filter(|k| !k.is_empty()) else {
        return String::new();
    };
    let notes = read_json_obj(&meeting_notes_path(ctx.state)).unwrap_or_default();
    let text = notes_text(&notes, key);
    let Some((title, when)) = meeting_heading(ctx.state, key).or_else(|| (!text.is_empty()).then(Default::default)) else {
        return String::new();
    };
    let title = if title.is_empty() { ctx.t("Meeting notes") } else { title };
    let close_href = if view == "content" { format!("{}?view=content", loop_location(MEETING_LOOP)) } else { loop_location(MEETING_LOOP) };
    let editing = q.first("edit") == Some("1") || text.is_empty();
    let csrf = ctx.csrf_input();
    let hidden = format!(
        "<input type='hidden' name='key' value='{}'><input type='hidden' name='view' value='{}'>",
        h(key),
        h(view)
    );
    let icon_link = |href: &str, icon: &str, label: &str| {
        format!(
            "<a class='ny-sheet-close' href='{}' title='{label}' aria-label='{label}'>{}</a>",
            h(href),
            crate::ui::icons::icon(icon),
            label = h(label)
        )
    };
    let close = icon_link(&close_href, "close", &ctx.t("Close"));
    let gemini = gemini_links(&loopx_core::content_archive::load(&output_dir(ctx.state, MEETING_LOOP).join("content.json")))
        .get(key)
        .map(|u| gemini_button(ctx, u))
        .unwrap_or_default();
    let (actions, body, hold) = if editing {
        let cancel = if text.is_empty() { close_href.clone() } else { notes_url(view, key, false) };
        (
            close,
            format!(
                "<form method='post' action='/loops/{MEETING_LOOP}/meeting-notes' class='meeting-notes-form'>{csrf}{hidden}\
<textarea name='text' aria-label='{}' placeholder='{}' autofocus>{}</textarea>\
<div class='meeting-notes-foot'><button type='submit' class='btn btn-primary'>{}</button>\
<a class='btn btn-neutral' href='{}'>{}</a><span class='muted'>{}</span></div></form>",
                h(&ctx.t("Meeting notes")),
                h(&ctx.t("Notes, decisions, action items. Markdown works.")),
                h(&text),
                h(&ctx.t("Save notes")),
                h(&cancel),
                h(&ctx.t("Cancel")),
                h(&ctx.t("Markdown supported"))
            ),
            " data-hold-refresh",
        )
    } else {
        let delete_label = h(&ctx.t("Delete notes"));
        (
            format!(
                "{}<form method='post' action='/loops/{MEETING_LOOP}/meeting-notes' class='meeting-notes-delete'>{csrf}{hidden}\
<input type='hidden' name='text' value=''><button type='submit' class='ny-sheet-close' title='{delete_label}' aria-label='{delete_label}'>{}</button></form>{close}",
                icon_link(&notes_url(view, key, true), "edit", &ctx.t("Edit notes")),
                crate::ui::icons::icon("delete")
            ),
            format!("<div class='markdown meeting-notes-body'>{}</div>", render_markdown(&text, &GitlabPrefixes::new())),
            "",
        )
    };
    format!(
        "<a class='ny-sheet-backdrop' href='{back}' aria-label='{close_label}' tabindex='-1'></a>\
<aside class='ny-sheet meeting-notes-sheet' role='dialog' aria-modal='true' aria-labelledby='meeting-notes-title'{hold}>\
<header class='ny-sheet-head'><div><h2 id='meeting-notes-title'>{}</h2><p class='muted'>{}</p></div>\
<div class='meeting-notes-actions'>{gemini}{actions}</div></header>{body}</aside>\
<script>document.addEventListener('keydown',function(e){{if(e.key==='Escape')location.href='{back}';}});</script>",
        h(&title),
        h(&when),
        back = h(&close_href),
        close_label = h(&ctx.t("Close"))
    )
}

fn save_meeting_notes(ctx: &UiCtx) -> UiResponse {
    let form = ctx.form();
    let view = if form.first("view") == Some("content") { "content" } else { "live" };
    let mut back = loop_location(MEETING_LOOP);
    if view == "content" {
        back.push_str("?view=content");
    }
    let key = form.first("key").unwrap_or_default();
    if ctx.param("name") != MEETING_LOOP || key.is_empty() || key.len() > 512 {
        return UiResponse::flash_redirect(false, &ctx.t("Unknown meeting"), &back);
    }
    let text: String = form.first("text").unwrap_or_default().replace("\r\n", "\n").chars().take(100_000).collect();
    let path = meeting_notes_path(ctx.state);
    let mut notes = read_json_obj(&path).unwrap_or_default();
    let deleting = text.trim().is_empty();
    if deleting {
        notes.remove(key);
    } else {
        notes.insert(key.to_string(), json!({"text": text.trim_end(), "updated_at": ctx.state.now().to_rfc3339()}));
    }
    let bytes = serde_json::to_vec_pretty(&Value::Object(notes)).unwrap_or_default();
    let saved = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|_| loopx_core::file_lock::write_atomic(&path, &bytes));
    match saved {
        Ok(()) if deleting => UiResponse::flash_redirect(true, &ctx.t("Notes deleted"), &back),
        Ok(()) => UiResponse::flash_redirect(true, &ctx.t("Notes saved"), &notes_url(view, key, false)),
        Err(e) => UiResponse::flash_redirect(false, &ctx.tf("Couldn't save the notes: {error}", &[("error", &e.to_string())]), &back),
    }
}

pub(crate) const BUILTIN: [&str; 3] = ["issue-loop", "topic-loop", "inbox-triage-loop"];

fn is_builtin(name: &str) -> bool {
    BUILTIN.contains(&name)
}

// ---- registry access -------------------------------------------------------------------

pub(crate) fn list_loops(state: &UiState) -> Option<Vec<Value>> {
    loops_config::list_loops(&state.loops_config_path(), Some(&state.loops_template_path())).ok()
}

fn get_loop(state: &UiState, name: &str) -> Option<Value> {
    loops_config::get_loop(name, &state.loops_config_path(), Some(&state.loops_template_path())).ok()
}

fn field_str(v: &Value, key: &str) -> String {
    v.get(key).map(py_str).unwrap_or_default()
}

fn truthy_key(v: &Value, key: &str) -> bool {
    v.get(key).is_some_and(py_truthy)
}

/// `_plugin_settings_fields`: only `bin.loop_plugins.<module>` entry points count.
fn plugin_settings_fields(entry_point: Option<&Value>) -> &'static [Field] {
    use loopx_core::loop_plugins as lp;
    let Some(Value::String(ep)) = entry_point else {
        return &[];
    };
    let Some(module) = ep.strip_prefix("bin.loop_plugins.") else {
        return &[];
    };
    if module.is_empty() || !module.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
        return &[];
    }
    match module {
        "calendar_prep" => &lp::calendar_prep::SETTINGS_FIELDS,
        "linkedin_autopilot" => &lp::linkedin_autopilot::SETTINGS_FIELDS,
        "release_notes" => &lp::release_notes::SETTINGS_FIELDS,
        "rss_watch" => &lp::rss_watch::SETTINGS_FIELDS,
        "stale_sweeper" => &lp::stale_sweeper::SETTINGS_FIELDS,
        _ => &[],
    }
}

fn loop_settings_fields(loop_: Option<&Value>) -> &'static [Field] {
    plugin_settings_fields(loop_.and_then(|l| l.get("entry_point")))
}

/// The page of any registered loop, built in or plugin.
pub fn page_of(name: &str, loop_: &Value) -> Hub {
    hub::builtin_loop_page(name).unwrap_or_else(|| generic_page(name, loop_))
}

fn generic_page(name: &str, loop_: &Value) -> Hub {
    hub::generic_loop_page(name, Some(loop_), is_custom_entry(loop_) || !loop_settings_fields(Some(loop_)).is_empty())
}

fn output_dir(state: &UiState, name: &str) -> PathBuf {
    state.repo_root.join("outputs").join("loops").join(name)
}

fn read_json_obj(path: &Path) -> Option<Map<String, Value>> {
    match serde_json::from_str::<Value>(&std::fs::read_to_string(path).ok()?).ok()? {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

fn read_status(state: &UiState, name: &str) -> Value {
    loopx_core::status::read_status(&state.status_path_for_loop(name))
}

fn local_fmt(dt: &DateTime<FixedOffset>, fmt: &str) -> String {
    dt.with_timezone(&Local).format(fmt).to_string()
}

fn local_today(state: &UiState) -> NaiveDate {
    state.now().with_timezone(&Local).date_naive()
}

fn gs(v: &Value, key: &str, default: &str) -> String {
    v.get(key).map_or_else(|| default.to_string(), py_str)
}

fn obj_list(v: Option<&Value>) -> Vec<&Value> {
    match v {
        Some(Value::Array(a)) => a.iter().collect(),
        _ => Vec::new(),
    }
}

fn is_http(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
        None => String::new(),
    }
}

// ---- the Live view -----------------------------------------------------------------------

/// The status card's "Next run" tile as (value, schedule summary); `None` for a loop not in the registry.
pub(crate) fn next_run_tile(ctx: &UiCtx, name: &str) -> Option<(String, String)> {
    let loop_ = list_loops(ctx.state)?
        .into_iter()
        .find(|l| l.get("name").and_then(Value::as_str) == Some(name))?;
    let summary = schedule_summary(ctx, &loop_);
    if !loop_.get("enabled").is_none_or(py_truthy) {
        return Some((ctx.t("Paused"), summary));
    }
    if loopx_core::event_triggers::subscription_for(name, &ctx.state.repo_root).is_some() {
        return Some((ctx.t("On event"), summary));
    }
    let state = loopx_core::loop_scheduler::read_state(&ctx.state.home_dir.join("loop_scheduler_state.json"));
    let now = ctx.state.now().with_timezone(&Local).naive_local();
    if loopx_core::loop_scheduler::is_due(&loop_, &state, now) {
        return Some((ctx.t("Due now"), summary));
    }
    let next = loopx_core::scheduler_health::next_due(&loop_, None, &state, now)
        .map_or_else(|| "\u{2014}".to_string(), |t| t.format("%Y-%m-%d %H:%M").to_string());
    Some((next, summary))
}

fn status_card(ctx: &UiCtx, name: &str, status: &Value, last: Option<&Map<String, Value>>) -> String {
    let safe_name = h(name);
    let quoted = pyfmt::quote(name, "/");
    let running = status.get("state").and_then(Value::as_str) == Some("running");
    let run_now = if running {
        String::new()
    } else {
        run_now_action_html(ctx, &format!("/loops/{safe_name}/run-now"), &ctx.csrf_input(), None)
    };
    // A trial run starts turned off, so its page is where it gets turned on.
    let switch = get_loop(ctx.state, name)
        .filter(is_custom_entry)
        .map(|l| toggle_html(ctx, &l, &ctx.csrf_input(), &loop_location(name), true))
        .unwrap_or_default();
    let run_now = if switch.is_empty() { run_now } else { format!("<div class='auto-actions'>{switch}{run_now}</div>") };
    let head = format!(
        "<div class='status-head'><div class='section-header'><h2>{}</h2>{}</div>{run_now}</div>",
        h(&ctx.t("Status")),
        status_badge_markup(ctx.lang, status)
    );
    let next = next_run_tile(ctx, name).map(|(value, sub)| (String::new(), ctx.t("Next run"), value, sub));
    let body = match last {
        None => format!(
            "<p class='section-subtitle'>{}</p>{}",
            h(&ctx.t("No runs recorded yet.")),
            stat_tiles_html(next.as_slice())
        ),
        Some(last) => {
            let empty = Map::new();
            let counts = match last.get("counts") {
                Some(Value::Object(m)) => m,
                _ => &empty,
            };
            let finished_raw = last.get("finished_at").map(py_str).unwrap_or_default();
            let finished = aware(&finished_raw);
            let when = match &finished {
                Some(f) => local_fmt(f, "%Y-%m-%d %H:%M"),
                None => finished_raw.clone(),
            };
            let ago = finished
                .as_ref()
                .map(|f| relative_time(ctx.state.now(), &f.to_rfc3339()))
                .unwrap_or_default();
            let mut tiles: Vec<(String, String, String, String)> =
                vec![(String::new(), ctx.t("Last run"), when, ago)];
            tiles.extend(next);
            for (key, label) in [("done", "Done"), ("skipped", "Skipped"), ("failed", "Failed")] {
                let value = counts.get(key).map_or_else(|| "0".to_string(), py_str);
                tiles.push((key.to_string(), ctx.t(label), value, String::new()));
            }
            stat_tiles_html(&tiles)
        }
    };
    format!(
        "<section class='card'>{head}{body}<p class='status-link'><a href='/loops/{quoted}?view=history'>{}</a></p></section>",
        h(&ctx.t("View run history"))
    )
}

/// `(kind, label, value, sub)` tiles; empty when there are none.
fn stat_tiles_html(tiles: &[(String, String, String, String)]) -> String {
    if tiles.is_empty() {
        return String::new();
    }
    let inner: String = tiles
        .iter()
        .map(|(kind, label, value, sub)| {
            format!(
                "<div class='stat-tile{}'><span class='stat-label'>{}</span><span class='stat-value'>{}</span>{}</div>",
                if kind.is_empty() { String::new() } else { format!(" stat-{kind}") },
                h(label),
                h(value),
                if sub.is_empty() { String::new() } else { format!("<span class='stat-sub'>{}</span>", h(sub)) }
            )
        })
        .collect();
    format!("<div class='stat-tiles'>{inner}</div>")
}

fn latest_results_card(ctx: &UiCtx, last: Option<&Map<String, Value>>) -> String {
    let outcomes: Vec<&Value> = last
        .map(|l| obj_list(l.get("outcomes")).into_iter().filter(|o| o.is_object()).collect())
        .unwrap_or_default();
    let head = format!("<div class='section-header'><h2>{}</h2></div>", h(&ctx.t("Latest results")));
    if outcomes.is_empty() {
        return format!(
            "<section class='card'>{head}<p class='section-subtitle'>{}</p></section>",
            h(&ctx.t("Nothing saved yet. Results appear here after the next run."))
        );
    }
    let mut rows = String::new();
    for o in outcomes.iter().take(3) {
        let status = field_str(o, "status");
        let url = if truthy_key(o, "url") { field_str(o, "url") } else { String::new() };
        let label = if truthy_key(o, "label") { field_str(o, "label") } else { gs(o, "item_key", "") };
        let mut title = h(&label);
        if is_http(&url) {
            title = format!("<a href='{}' target='_blank' rel='noopener'>{title}</a>", h(&url));
        }
        let summary = if truthy_key(o, "summary") {
            format!("<p class='result-summary'>{}</p>", h(&field_str(o, "summary")))
        } else {
            String::new()
        };
        let kind = if matches!(status.as_str(), "done" | "skipped" | "failed") { status.as_str() } else { "skipped" };
        let shown = if status.is_empty() { String::new() } else { ctx.t(&capitalize(&status)) };
        rows.push_str(&format!(
            "<li class='result-row'><div class='result-head'><span class='result-title'>{title}</span>\
<span class='pill history-pill history-{kind}'>{}</span></div>{summary}</li>",
            h(&shown)
        ));
    }
    format!("<section class='card'>{head}<ul class='result-list'>{rows}</ul></section>")
}

fn duration_label(ctx: &UiCtx, minutes: i64) -> String {
    let minutes = minutes.max(0);
    if minutes < 60 {
        return ctx.tf("{minutes} min", &[("minutes", &minutes.to_string())]);
    }
    ctx.tf(
        "{hours} h {minutes} min",
        &[("hours", &(minutes / 60).to_string()), ("minutes", &(minutes % 60).to_string())],
    )
}

fn meetings_today_card(ctx: &UiCtx, name: &str) -> String {
    let now = ctx.state.now();
    let dir = output_dir(ctx.state, name);
    let heading = ctx.t("Today's meetings");
    let head = format!("<div class='section-header'><h2>{}</h2></div>", h(&heading));
    let today = local_today(ctx.state).format("%Y-%m-%d").to_string();
    let data = read_json_obj(&dir.join("today.json"));
    let mut meetings: Vec<(&Value, DateTime<FixedOffset>)> = Vec::new();
    let mut updated: Option<DateTime<FixedOffset>> = None;
    if let Some(d) = &data {
        if d.get("date").and_then(Value::as_str) == Some(today.as_str()) {
            for m in obj_list(d.get("meetings")) {
                if m.is_object() {
                    if let Some(s) = aware(&gs(m, "start", "None")) {
                        meetings.push((m, s));
                    }
                }
            }
            meetings.sort_by_key(|(_, s)| *s);
            updated = d.get("generated_at").and_then(|g| aware(&py_str(g)));
        }
    }
    if meetings.is_empty() {
        return format!(
            "<section class='card'>{head}<p>{}</p></section>",
            h(&ctx.t("No meetings recorded for today yet."))
        );
    }
    let briefs = read_json_obj(&dir.join("briefs.json")).unwrap_or_default();
    let notes = read_json_obj(&meeting_notes_path(ctx.state)).unwrap_or_default();
    let links = gemini_links(&loopx_core::content_archive::load(&dir.join("content.json")));
    let mut rows = String::new();
    for (m, start) in &meetings {
        let end = m.get("end").and_then(|e| aware(&py_str(e)));
        let end_or_start = end.unwrap_or(*start);
        let state = if now >= end_or_start.with_timezone(&Utc) {
            "past"
        } else if now >= start.with_timezone(&Utc) {
            "ongoing"
        } else {
            "upcoming"
        };
        let span = format!(
            "{}{}",
            local_fmt(start, "%H:%M"),
            end.map(|e| format!("\u{2013}{}", local_fmt(&e, "%H:%M"))).unwrap_or_default()
        );
        let when = if state == "upcoming" {
            let mins = ((start.with_timezone(&Utc) - now).num_milliseconds() as f64 / 60000.0).round_ties_even() as i64;
            ctx.tf("in {duration}", &[("duration", &duration_label(ctx, mins))])
        } else if state == "ongoing" && end.is_some() {
            let mins = ((end_or_start.with_timezone(&Utc) - now).num_milliseconds() as f64 / 60000.0).round_ties_even() as i64;
            ctx.tf("ends in {duration}", &[("duration", &duration_label(ctx, mins))])
        } else {
            String::new()
        };
        let mut title = h(&if truthy_key(m, "title") { field_str(m, "title") } else { ctx.t("(no title)") });
        let join = if truthy_key(m, "join_url") { field_str(m, "join_url") } else { String::new() };
        let href = if join.is_empty() {
            if truthy_key(m, "html_link") { field_str(m, "html_link") } else { String::new() }
        } else {
            join.clone()
        };
        if is_http(&href) {
            let icon = if join.is_empty() {
                ""
            } else {
                "<svg class='icon' aria-hidden='true'><use href='#i-videocam'/></svg>"
            };
            title = format!("<a href='{}' target='_blank' rel='noopener'>{icon}{title}</a>", h(&href));
        }
        let key = if truthy_key(m, "key") { field_str(m, "key") } else { String::new() };
        let brief = briefs.get(&key).filter(|b| b.is_object());
        let brief_present = brief.is_some_and(py_truthy);
        let (brief_state, brief_label) = if brief_present {
            ("ready", ctx.t("Brief ready"))
        } else if state == "upcoming" {
            ("pending", ctx.t("Brief pending"))
        } else {
            ("none", ctx.t("No brief"))
        };
        let summary = match brief {
            Some(b) if brief_present && truthy_key(b, "summary") => {
                format!("<p class='meeting-summary'>{}</p>", h(&field_str(b, "summary")))
            }
            _ => String::new(),
        };
        let label = ctx.t(&capitalize(state));
        rows.push_str(&format!(
            "<li class='meeting-row meeting-{state}'><span class='meeting-time'>{}</span>\
<span class='meeting-title'>{title}</span><span class='meeting-when'>{}</span>\
<span class='meeting-pills'><span class='pill meeting-brief meeting-brief-{brief_state}'>{}</span>\
<span class='pill meeting-pill'>{}</span>{}</span>{summary}</li>",
            h(&span),
            h(&when),
            h(&brief_label),
            h(&label),
            meeting_notes_button(ctx, &notes, &links, &key, "live")
        ));
    }
    let note = match updated {
        Some(u) => format!(
            "<p class='section-subtitle'>{}</p>",
            h(&ctx.tf("Updated {when}", &[("when", &relative_time(now, &u.to_rfc3339()))]))
        ),
        None => String::new(),
    };
    format!("<section class='card'>{head}{note}<ul class='meeting-list'>{rows}</ul></section>")
}

/// The newest saved report in full, and the run it is from (a custom automation's results are Markdown).
fn latest_report_card(ctx: &UiCtx, name: &str) -> (String, String) {
    loopx_core::content_archive::load(&output_dir(ctx.state, name).join("content.json"))
        .iter()
        .find(|r| r.pointer("/data/markdown").is_some())
        .map(|r| (content_record_html(ctx, r, None, &Default::default()), field_str(r, "run_id")))
        .unwrap_or_default()
}

fn live_body(ctx: &UiCtx, name: &str, flash: Option<&str>, ok: bool) -> String {
    let status = read_status(ctx.state, name);
    let last = read_json_obj(&output_dir(ctx.state, name).join("last-run.json"));
    let mut out = flash_html(flash, ok);
    out.push_str(&status_card(ctx, name, &status, last.as_ref()));
    if name == "meeting-prep-loop" {
        out.push_str(&meetings_today_card(ctx, name));
    } else if name == super::mr_review::LOOP {
        out.push_str(&super::mr_review::latest_results_card(ctx, last.as_ref()));
    } else if loopx_core::custom_loops::is_custom(name) {
        // The report says it all; the outcome row is only news when there is no
        // report from that run.
        let (report, from) = latest_report_card(ctx, name);
        let last_id = last.as_ref().and_then(|l| l.get("run_id")?.as_str()).unwrap_or("");
        let current = !report.is_empty() && from == last_id;
        if !current {
            out.push_str(&latest_results_card(ctx, last.as_ref()));
        }
        out.push_str(&report);
    } else {
        out.push_str(&latest_results_card(ctx, last.as_ref()));
    }
    out
}

// ---- Content -------------------------------------------------------------------------------

type Entry = (String, String);

fn content_list(heading: &str, entries: &[Entry]) -> String {
    let items: String = entries
        .iter()
        .map(|(text, url)| {
            let mut t = h(text);
            if is_http(url) {
                t = format!("<a href='{}' target='_blank' rel='noopener'>{t}</a>", h(url));
            }
            format!("<li>{t}</li>")
        })
        .collect();
    if items.is_empty() {
        return String::new();
    }
    format!("<h3 class='content-heading'>{}</h3><ul class='content-list'>{items}</ul>", h(heading))
}

fn plain(items: Option<&Value>) -> Vec<Entry> {
    obj_list(items).into_iter().map(|v| (py_str(v), String::new())).collect()
}

fn linked(items: Option<&Value>, text_key: &str, url_key: &str) -> Vec<Entry> {
    obj_list(items)
        .into_iter()
        .filter(|o| o.is_object())
        .map(|o| (gs(o, text_key, ""), gs(o, url_key, "")))
        .collect()
}

fn content_record_html(
    ctx: &UiCtx,
    record: &Value,
    notes: Option<&Map<String, Value>>,
    links: &std::collections::HashMap<String, String>,
) -> String {
    let empty = Value::Object(Map::new());
    let data = match record.get("data") {
        Some(d) if d.is_object() => d,
        _ => &empty,
    };
    let brief = data.get("brief").filter(|b| b.is_object());
    let markdown = data.get("markdown").and_then(Value::as_str);
    let label = if truthy_key(record, "label") { field_str(record, "label") } else { gs(record, "item_key", "") };
    let mut title = h(&label);
    let url = if truthy_key(record, "url") { field_str(record, "url") } else { String::new() };
    if is_http(&url) {
        title = format!("<a href='{}' target='_blank' rel='noopener'>{title}</a>", h(&url));
    }
    let saved = record.get("saved_at").and_then(|s| aware(&py_str(s)));
    let mut when = saved.map(|s| local_fmt(&s, "%Y-%m-%d %H:%M")).unwrap_or_default();
    let mut parts: Vec<String> = Vec::new();
    let text_p = |s: String| format!("<p class='content-text'>{}</p>", h(&s));
    if let Some(brief) = brief {
        let ev = data.get("event").filter(|e| e.is_object());
        if let Some(start) = ev.and_then(|e| e.get("start")).and_then(|s| aware(&py_str(s))) {
            when = local_fmt(&start, "%Y-%m-%d %H:%M");
        }
        if truthy_key(brief, "summary") {
            parts.push(text_p(field_str(brief, "summary")));
        }
        parts.push(content_list(&ctx.t("Agenda"), &plain(brief.get("agenda"))));
        parts.push(content_list(&ctx.t("Open items"), &linked(brief.get("open_items"), "text", "link")));
        parts.push(content_list(&ctx.t("Raise"), &plain(brief.get("talking_points"))));
        parts.push(content_list(&ctx.t("From last time"), &plain(brief.get("follow_ups"))));
    } else if matches!(data.get("needs_you"), Some(Value::Array(_))) {
        if truthy_key(data, "summary") {
            parts.push(text_p(field_str(data, "summary")));
        }
        for (heading, key) in [
            ("Needs you", "needs_you"),
            ("Waiting on others", "waiting_on_others"),
            ("Today's meetings", "meetings"),
            ("What LoopX did", "loop_x_did"),
            ("FYI", "fyi"),
        ] {
            parts.push(content_list(&ctx.t(heading), &linked(data.get(key), "text", "url")));
        }
    } else if matches!(data.get("worth_reading"), Some(Value::Array(_))) {
        if truthy_key(data, "summary") {
            parts.push(text_p(field_str(data, "summary")));
        }
        if let Some(counts) = data.get("counts").filter(|c| c.as_object().is_some_and(|m| !m.is_empty())) {
            let c = |k: &str| gs(counts, k, "0");
            parts.push(format!(
                "<p class='section-subtitle'>{}</p>",
                h(&ctx.tf(
                    "{notifications} notifications, {messages} messages, {feed} feed posts",
                    &[("notifications", &c("notifications")), ("messages", &c("messages")), ("feed", &c("feed"))]
                ))
            ));
        }
        parts.push(content_list(&ctx.t("Topics"), &plain(data.get("topics"))));
        let worth: Vec<Entry> = obj_list(data.get("worth_reading"))
            .into_iter()
            .filter(|w| w.is_object())
            .map(|w| (format!("{} - {}", gs(w, "title", ""), gs(w, "why", "")), gs(w, "url", "")))
            .collect();
        parts.push(content_list(&ctx.t("Worth reading"), &worth));
        let people: Vec<Entry> = obj_list(data.get("people"))
            .into_iter()
            .filter(|w| w.is_object())
            .map(|w| (format!("{} - {}", gs(w, "title", ""), gs(w, "why", "")), gs(w, "profile", "")))
            .collect();
        parts.push(content_list(&ctx.t("People to know"), &people));
    } else if matches!(data.get("highlights"), Some(Value::Array(_))) {
        let hl: Vec<Entry> = obj_list(data.get("highlights"))
            .into_iter()
            .filter(|w| w.is_object())
            .map(|w| {
                (
                    format!("{} - {} ({}/5)", gs(w, "title", ""), gs(w, "why", ""), gs(w, "score", "0")),
                    gs(w, "link", ""),
                )
            })
            .collect();
        parts.push(content_list(&ctx.t("Highlights"), &hl));
    } else if let Some(text) = markdown {
        parts.push(format!("<div class='markdown'>{}</div>", render_markdown(text, &GitlabPrefixes::new())));
    } else if truthy_key(record, "summary") {
        parts.push(text_p(field_str(record, "summary")));
    }
    let notes_btn = match notes.filter(|_| brief.is_some()) {
        Some(notes) => meeting_notes_button(ctx, notes, links, &gs(record, "item_key", ""), "content"),
        None => String::new(),
    };
    format!(
        "<section class='card'><div class='section-header'><h2>{title}</h2>{notes_btn}</div>\
<p class='section-subtitle'>{}</p>{}</section>",
        h(&when),
        parts.join("")
    )
}

fn content_body(ctx: &UiCtx, name: &str, flash: Option<&str>, ok: bool) -> String {
    let records = loopx_core::content_archive::load(&output_dir(ctx.state, name).join("content.json"));
    let inner = if records.is_empty() {
        format!(
            "<section class='card'><div class='section-header'><h2>{}</h2></div>\
<p class='section-subtitle'>{}</p></section>",
            h(&ctx.t("Content")),
            h(&ctx.t("Nothing saved yet. Results appear here after the next run."))
        )
    } else {
        let notes = (name == MEETING_LOOP).then(|| read_json_obj(&meeting_notes_path(ctx.state)).unwrap_or_default());
        let links = gemini_links(&records);
        // A meeting's Gemini summary lives in that meeting's notes, not in a row of its own.
        records
            .iter()
            .filter(|r| !gs(r, "item_key", "").starts_with("notes:"))
            .map(|r| content_record_html(ctx, r, notes.as_ref(), &links))
            .collect()
    };
    format!("{}{inner}", flash_html(flash, ok))
}

// ---- People (LinkedIn) -----------------------------------------------------------------------

fn people_body(ctx: &UiCtx, name: &str, flash: Option<&str>, ok: bool) -> String {
    let people: Vec<Value> = std::fs::read_to_string(output_dir(ctx.state, name).join("people.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| match v {
            Value::Array(a) => Some(
                a.into_iter()
                    .filter(|r| r.is_object() && truthy_key(r, "url"))
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .unwrap_or_default();
    let head = format!("<div class='section-header'><h2>{}</h2></div>", h(&ctx.t("People")));
    let inner = if people.is_empty() {
        format!(
            "<p class='section-subtitle'>{}</p>",
            h(&ctx.t("No people collected yet. They appear here after the next run."))
        )
    } else {
        let mut cards = String::new();
        for (idx, p) in people.iter().enumerate() {
            let person = if truthy_key(p, "name") { field_str(p, "name") } else { String::new() };
            let url = if truthy_key(p, "url") { field_str(p, "url") } else { String::new() };
            let avatar = if truthy_key(p, "avatar") { field_str(p, "avatar") } else { String::new() };
            let pic = if avatar.starts_with("https://") {
                format!(
                    "<img class='person-avatar' src='{}' alt='' loading='lazy' referrerpolicy='no-referrer'>",
                    h(&avatar)
                )
            } else {
                format!(
                    "<span class='person-avatar' aria-hidden='true'>{}</span>",
                    h(&person.chars().take(1).collect::<String>().to_uppercase())
                )
            };
            let mut label = h(&person);
            if url.starts_with("https://") {
                label = format!("<a href='{}' target='_blank' rel='noopener'>{label}</a>", h(&url));
            }
            let meta = ["position", "company"]
                .iter()
                .filter(|k| truthy_key(p, k))
                .map(|k| h(&field_str(p, k)))
                .collect::<Vec<_>>()
                .join(" · ");
            let seen = if truthy_key(p, "first_seen") { field_str(p, "first_seen") } else { String::new() };
            let seen: String = seen.chars().take(10).collect();
            let pick_label = ctx.tf("Select {name}", &[("name", &person)]);
            cards.push_str(&format!(
                "<li class='person'><input type='checkbox' class='person-pick' data-i='{idx}' aria-label='{}'>{pic}<div class='person-body'>{label}<span class='person-meta'>{meta}</span>\
<span class='person-meta'>{}</span></div></li>",
                h(&pick_label),
                h(&seen)
            ));
        }
        format!(
            "<p class='section-subtitle'>{}</p>{}<ul class='people-list'>{cards}</ul>",
            h(&ctx.tf("{count} people", &[("count", &people.len().to_string())])),
            people_action_bar(ctx, &people)
        )
    };
    format!("{}<section class='card'>{head}{inner}</section>", flash_html(flash, ok))
}

/// The People tab's action bar: select-all, a selection counter and JSON/CSV export. The
/// export is built in the browser from the same records the cards render, so it needs no
/// route; with nothing ticked it exports everyone.
fn people_action_bar(ctx: &UiCtx, people: &[Value]) -> String {
    let data = serde_json::to_string(people)
        .unwrap_or_else(|_| "[]".into())
        .replace('<', "\\u003c");
    let labels = json!({
        "all": ctx.tf("All {count} people", &[("count", &people.len().to_string())]),
        "selected": ctx.tf("{count} selected", &[("count", "{n}")]),
    });
    let labels = serde_json::to_string(&labels).unwrap_or_default().replace('<', "\\u003c");
    format!(
        "<div class='people-bar'><label class='people-bar-all'><input type='checkbox' id='people-all'> <span>{}</span></label>\
<span class='people-bar-count' id='people-count' aria-live='polite'></span>\
<span class='people-bar-actions'><button type='button' class='btn btn-neutral' data-export='json'>{}</button>\
<button type='button' class='btn btn-neutral' data-export='csv'>{}</button></span></div>\
<script type='application/json' id='people-data'>{data}</script>\
<script type='application/json' id='people-labels'>{labels}</script>\
<script>{PEOPLE_EXPORT_JS}</script>",
        h(&ctx.t("Select all")),
        h(&ctx.t("Export JSON")),
        h(&ctx.t("Export CSV")),
    )
}

const PEOPLE_EXPORT_JS: &str = "(function(){var D=JSON.parse(document.getElementById('people-data').textContent),\
L=JSON.parse(document.getElementById('people-labels').textContent),\
all=document.getElementById('people-all'),cnt=document.getElementById('people-count');\
function picks(){return [].slice.call(document.querySelectorAll('.person-pick'))}\
function chosen(){var r=[];picks().forEach(function(c){if(c.checked)r.push(D[+c.dataset.i])});return r}\
function sync(){var n=chosen().length,t=picks().length;cnt.textContent=n?L.selected.replace('{n}',n):L.all;\
all.checked=n>0&&n===t;all.indeterminate=n>0&&n<t}\
all.addEventListener('change',function(){picks().forEach(function(c){c.checked=all.checked});sync()});\
document.addEventListener('change',function(e){if(e.target.classList&&e.target.classList.contains('person-pick'))sync()});\
function cell(v){if(v==null)return '';if(typeof v==='object')v=JSON.stringify(v);v=String(v);\
if(/^[=+\\-@\\t\\r]/.test(v))v=\"'\"+v;return /[\",\\n\\r]/.test(v)?'\"'+v.replace(/\"/g,'\"\"')+'\"':v}\
function csv(rows){var first=['name','position','company','url','first_seen'],keys=first.filter(function(k){return rows.some(function(r){return k in r})});\
rows.forEach(function(r){Object.keys(r).forEach(function(k){if(keys.indexOf(k)<0)keys.push(k)})});\
return [keys.join(',')].concat(rows.map(function(r){return keys.map(function(k){return cell(r[k])}).join(',')})).join('\\r\\n')+'\\r\\n'}\
function save(text,type,name){var m=window.webkit&&window.webkit.messageHandlers&&window.webkit.messageHandlers.loopxSave;\
if(m){m.postMessage({name:name,text:text});return}var a=document.createElement('a');a.href=URL.createObjectURL(new Blob([text],{type:type}));a.download=name;\
document.body.appendChild(a);a.click();a.remove();setTimeout(function(){URL.revokeObjectURL(a.href)},1000)}\
[].forEach.call(document.querySelectorAll('[data-export]'),function(b){b.addEventListener('click',function(){\
var rows=chosen();if(!rows.length)rows=D;var day=new Date().toISOString().slice(0,10);\
if(b.dataset.export==='json')save(JSON.stringify(rows,null,2),'application/json','linkedin-people-'+day+'.json');\
else save(csv(rows),'text/csv;charset=utf-8','linkedin-people-'+day+'.csv')})});sync()})();";

// ---- History -----------------------------------------------------------------------------------

/// `^\d{4}-\d{2}-\d{2}_\d{6}\.md$`
pub fn valid_history_name(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 20
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b'_',
            17 => *c == b'.',
            18 => *c == b'm',
            19 => *c == b'd',
            _ => c.is_ascii_digit(),
        })
        && s.ends_with(".md")
}

pub(crate) fn history_files(state: &UiState, name: &str) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(output_dir(state, name).join("history")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = rd
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| valid_history_name(n))
        .collect();
    names.sort();
    names.reverse();
    names
}

struct Run {
    file: String,
    ran: DateTime<Local>,
    counts: [usize; 3],
    items: Vec<(String, String)>,
}

fn history_run(state: &UiState, name: &str, filename: &str) -> Option<Run> {
    let stem = &filename[..filename.len() - 3];
    let ran = NaiveDateTime::parse_from_str(stem, "%Y-%m-%d_%H%M%S").ok()?;
    let ran = Utc.from_utc_datetime(&ran).with_timezone(&Local);
    let text = std::fs::read(output_dir(state, name).join("history").join(filename))
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let text: String = text.chars().take(20000).collect();
    let mut counts = [0usize; 3];
    let mut items = Vec::new();
    for line in pyfmt::splitlines(&text) {
        for (i, status) in ["done", "skipped", "failed"].iter().enumerate() {
            if let Some(rest) = line.strip_prefix(&format!("- [{status}] ")) {
                counts[i] += 1;
                items.push((status.to_string(), rest.to_string()));
            }
        }
    }
    Some(Run { file: filename.to_string(), ran, counts, items })
}

/// `^(.*) \((https?://[^\s()]+)\)$`
fn split_link(text: &str) -> Option<(&str, &str)> {
    let inner = text.strip_suffix(')')?;
    let pos = inner.rfind(" (")?;
    let url = &inner[pos + 2..];
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    if rest.is_empty() || url.chars().any(|c| c.is_whitespace() || c == '(' || c == ')') {
        return None;
    }
    Some((&inner[..pos], url))
}

fn day_heading(ctx: &UiCtx, day: NaiveDate, today: NaiveDate) -> String {
    let prefix = if day == today {
        ctx.t("Today")
    } else if day == today - Duration::days(1) {
        ctx.t("Yesterday")
    } else {
        day.format("%a").to_string()
    };
    format!("{prefix} \u{b7} {}", day.format("%Y-%m-%d"))
}

fn history_run_html(ctx: &UiCtx, name: &str, run: &Run) -> String {
    let quoted = pyfmt::quote(name, "/");
    let mut pills = String::new();
    for (i, (key, label)) in [("done", "Done"), ("skipped", "Skipped"), ("failed", "Failed")].iter().enumerate() {
        if run.counts[i] > 0 {
            pills.push_str(&format!(
                "<span class='pill history-pill history-{key}'>{} {}</span>",
                h(&ctx.t(label)),
                run.counts[i]
            ));
        }
    }
    let mut items = String::new();
    for (status, text) in run.items.iter().take(4) {
        let shown = match split_link(text) {
            Some((t, url)) => format!("<a href='{}' target='_blank' rel='noopener'>{}</a>", h(url), h(t)),
            None => h(text),
        };
        items.push_str(&format!("<li class='history-item history-item-{status}'>{shown}</li>"));
    }
    if run.items.len() > 4 {
        items.push_str(&format!(
            "<li class='history-more'>{}</li>",
            h(&ctx.tf("+{count} more", &[("count", &(run.items.len() - 4).to_string())]))
        ));
    }
    let body = if items.is_empty() { String::new() } else { format!("<ul class='history-items'>{items}</ul>") };
    let f = h(&run.file);
    let stem = &f[..f.len() - 3];
    let delete = format!(
        "<form method='post' action='/loops/{quoted}/history/{f}/delete' class='history-run-delete'>{}\
<button type='submit' class='history-run-delete-btn' data-confirm='{}' aria-label='{}' title='{}'>\
<svg class='icon' aria-hidden='true'><use href='#i-delete'/></svg></button></form>",
        ctx.csrf_input(),
        h(&ctx.tf("Delete the run report {name}? This can't be undone.", &[("name", stem)])),
        h(&ctx.tf("Delete {name}", &[("name", stem)])),
        h(&ctx.t("Delete this run"))
    );
    format!(
        "<li class='history-run'><div class='history-run-head'>\
<a class='history-time' href='/loops/{quoted}/history/{f}'>{}<span class='history-file'> {stem}</span></a>{pills}{delete}</div>{body}</li>",
        run.ran.format("%H:%M"),
    )
}

fn history_body(ctx: &UiCtx, name: &str, flash: Option<&str>, ok: bool) -> String {
    let mut runs: Vec<Run> = history_files(ctx.state, name)
        .iter()
        .filter_map(|f| history_run(ctx.state, name, f))
        .collect();
    let inner = if runs.is_empty() {
        format!("<p>{}</p>", h(&ctx.t("No history yet.")))
    } else {
        runs.sort_by(|a, b| b.ran.cmp(&a.ran));
        let today = local_today(ctx.state);
        let mut days: Vec<(NaiveDate, Vec<&Run>)> = Vec::new();
        for r in &runs {
            let d = r.ran.date_naive();
            match days.iter_mut().find(|(day, _)| *day == d) {
                Some((_, v)) => v.push(r),
                None => days.push((d, vec![r])),
            }
        }
        let mut groups = String::new();
        for (i, (day, day_runs)) in days.iter().enumerate() {
            let total = |k: usize| day_runs.iter().map(|r| r.counts[k]).sum::<usize>();
            let mut summary = vec![h(&ctx.tf("{count} runs", &[("count", &day_runs.len().to_string())]))];
            for (k, label) in [(0usize, "Done"), (2usize, "Failed")] {
                if total(k) > 0 {
                    summary.push(format!("{} {}", h(&ctx.t(label)), total(k)));
                }
            }
            groups.push_str(&format!(
                "<details class='day-group'{}><summary><span class='day-title'>{}</span>\
<span class='day-summary'>{}</span></summary><ul class='history-runs'>{}</ul></details>",
                if i == 0 { " open" } else { "" },
                h(&day_heading(ctx, *day, today)),
                summary.join(" \u{b7} "),
                day_runs.iter().map(|r| history_run_html(ctx, name, r)).collect::<String>()
            ));
        }
        groups
    };
    let clear = clear_history_form(ctx, &format!("/loops/{}/history/clear", pyfmt::quote(name, "/")), runs.len());
    format!(
        "{}<section class='card'><div class='section-header'><h2>{}</h2>{clear}</div>{inner}</section>",
        flash_html(flash, ok),
        h(&ctx.t("History"))
    )
}

/// The "Clear history" button for a section header; empty when there is nothing to clear.
pub(super) fn clear_history_form(ctx: &UiCtx, action: &str, count: usize) -> String {
    if count == 0 {
        return String::new();
    }
    format!(
        "<form method='post' action='{}' class='history-clear'>{}\
<button type='submit' class='btn btn-warning history-clear-btn' data-confirm='{}'>\
<svg class='icon' aria-hidden='true'><use href='#i-delete'/></svg>{}</button></form>",
        h(action),
        ctx.csrf_input(),
        h(&ctx.tf("Delete all {count} run reports of this automation? This can't be undone.", &[("count", &count.to_string())])),
        h(&ctx.t("Clear history"))
    )
}

/// Deletes every listed report in `dir`, then redirects to `back` with a summary.
pub(super) fn clear_reports(ctx: &UiCtx, dir: &Path, files: &[String], back: &str) -> UiResponse {
    let failed = files.iter().filter(|f| std::fs::remove_file(dir.join(f)).is_err()).count();
    let deleted = (files.len() - failed).to_string();
    if failed > 0 {
        let msg = ctx.tf(
            "Deleted {count} run reports; {failed} couldn't be deleted",
            &[("count", &deleted), ("failed", &failed.to_string())],
        );
        return UiResponse::flash_redirect(false, &msg, back);
    }
    UiResponse::flash_redirect(true, &ctx.tf("Deleted {count} run reports", &[("count", &deleted)]), back)
}

fn history_back(name: &str) -> String {
    format!("/loops/{}?view=history", pyfmt::quote(name, "/"))
}

fn history_dir_of(ctx: &UiCtx, name: &str) -> Option<PathBuf> {
    if is_builtin(name) || get_loop(ctx.state, name).is_none() {
        return None;
    }
    Some(output_dir(ctx.state, name).join("history"))
}

fn delete_history_run(ctx: &UiCtx) -> UiResponse {
    let (name, fname) = (ctx.param("name"), ctx.param("file"));
    let back = history_back(name);
    let Some(dir) = history_dir_of(ctx, name) else {
        return UiResponse::flash_redirect(false, &ctx.tf("Unknown automation {name}", &[("name", name)]), "/loops");
    };
    let message = |n: &str| ctx.tf("{name} not found", &[("name", n)]);
    if !valid_history_name(fname) {
        return UiResponse::flash_redirect(false, &message(fname), &back);
    }
    match std::fs::remove_file(dir.join(fname)) {
        Ok(()) => UiResponse::flash_redirect(true, &ctx.tf("Deleted {name}", &[("name", fname)]), &back),
        Err(_) => UiResponse::flash_redirect(false, &message(fname), &back),
    }
}

fn clear_history(ctx: &UiCtx) -> UiResponse {
    let name = ctx.param("name");
    let back = history_back(name);
    let Some(dir) = history_dir_of(ctx, name) else {
        return UiResponse::flash_redirect(false, &ctx.tf("Unknown automation {name}", &[("name", name)]), "/loops");
    };
    clear_reports(ctx, &dir, &history_files(ctx.state, name), &back)
}

// ---- Settings ----------------------------------------------------------------------------------

fn setting_id(field: &Field) -> String {
    let key: String = field
        .key
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' { c } else { '-' })
        .collect();
    format!("ls-{key}")
}

/// A `number` setting as the loop reads it: in range, or the default when it is not a number.
fn number_setting(field: &Field, raw: &str) -> String {
    let (lo, hi) = field.range;
    raw.trim()
        .parse::<i64>()
        .map_or_else(|_| field.default.to_string(), |v| v.clamp(lo, hi).to_string())
}

/// The calendars the loop can watch. A saved id that is no longer one of them stays
/// selected, so saving something else does not silently switch to every calendar.
fn calendar_select(ctx: &UiCtx, field: &Field, value: &str) -> String {
    let mut options: Vec<(String, String)> = Accounts(cc::list_accounts(&conn::paths(ctx.state)).unwrap_or_default())
        .with(connectors::CALENDAR)
        .into_iter()
        .map(|a| (a.id, a.label))
        .collect();
    let value = value.trim();
    if !value.is_empty() && !options.iter().any(|(id, _)| id == value) {
        options.push((value.to_string(), ctx.tf("{id} (not available)", &[("id", value)])));
    }
    custom_select(field.key, &options, Some(value), Some(&ctx.t("All calendars")))
}

/// Settings as grouped rows, label on the left and control on the right.
fn grouped_settings_card(
    ctx: &UiCtx,
    name: &str,
    fields: &[Field],
    current: &Map<String, Value>,
    csrf: &str,
) -> String {
    let mut groups: Vec<(&str, String)> = Vec::new();
    for field in fields {
        let value = current.get(field.key).map_or_else(|| field.default.to_string(), py_str);
        let id = setting_id(field);
        let (key, label) = (h(field.key), h(&ctx.t(field.label)));
        let described = if field.help.is_empty() { String::new() } else { format!(" aria-describedby='{id}-help'") };
        let control = match field.kind {
            "number" => format!(
                "<input type='number' name='{key}' id='{id}' min='{}' max='{}' step='1' value='{}'{described}>\
<span class='loop-setting-unit'>{}</span>",
                field.range.0,
                field.range.1,
                h(&number_setting(field, &value)),
                h(&ctx.t(field.unit))
            ),
            // The hidden `no` is what an unchecked box posts.
            "switch" => format!(
                "<input type='hidden' name='{key}' value='no'><span class='md-switch'>\
<input type='checkbox' role='switch' name='{key}' value='yes' id='{id}'{described}{}>\
<span class='md-switch-track' aria-hidden='true'></span></span>",
                if value.trim().eq_ignore_ascii_case("yes") { " checked" } else { "" }
            ),
            "calendar" => calendar_select(ctx, field, &value),
            _ => format!("<input type='text' name='{key}' id='{id}' value='{}' maxlength='1000'{described}>", h(&value)),
        };
        let title = if field.kind == "calendar" {
            format!("<span class='loop-setting-label'>{label}</span>")
        } else {
            format!("<label class='loop-setting-label' for='{id}'>{label}</label>")
        };
        let help = if field.help.is_empty() {
            String::new()
        } else {
            format!("<span class='loop-setting-help' id='{id}-help'>{}</span>", h(&ctx.t(field.help)))
        };
        let row = format!(
            "<div class='loop-setting'><div class='loop-setting-text'>{title}{help}</div>\
<div class='loop-setting-control'>{control}</div></div>"
        );
        match groups.iter_mut().find(|(g, _)| *g == field.group) {
            Some((_, rows)) => rows.push_str(&row),
            None => groups.push((field.group, row)),
        }
    }
    let groups: String = groups
        .iter()
        .map(|(g, rows)| format!("<h3>{}</h3><div class='loop-setting-group'>{rows}</div>", h(&ctx.t(g))))
        .collect();
    format!(
        "<section class='card'><div class='section-header'><h2>{}</h2></div>\
<form method='post' action='/loops/{}/settings' class='loop-setting-form'>{csrf}{groups}\
<div class='loop-setting-foot'><button type='submit' class='btn btn-primary'>{}</button></div></form></section>",
        h(&ctx.t("Settings")),
        h(&pyfmt::quote(name, "")),
        h(&ctx.t("Save"))
    )
}

fn settings_body(ctx: &UiCtx, name: &str, flash: Option<&str>, ok: bool) -> String {
    let loop_ = get_loop(ctx.state, name);
    let fields = loop_settings_fields(loop_.as_ref());
    let current = loop_
        .as_ref()
        .and_then(|l| l.get("settings"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let csrf = ctx.csrf_input();
    if fields.iter().any(|f| !f.group.is_empty()) {
        return format!(
            "{}{}{}",
            flash_html(flash, ok),
            if name == MEETING_LOOP { conn::calendars_card(ctx) } else { String::new() },
            grouped_settings_card(ctx, name, fields, &current, &csrf)
        );
    }
    let mut rows = String::new();
    for field in fields {
        let value = match current.get(field.key) {
            Some(Value::String(s)) => s.clone(),
            None => field.default.to_string(),
            Some(_) => String::new(),
        };
        let field_id = setting_id(field);
        let help = if field.help.is_empty() { String::new() } else { ctx.t(field.help) };
        let placeholder = if field.placeholder.contains(' ') { ctx.t(field.placeholder) } else { field.placeholder.to_string() };
        let ph = if placeholder.is_empty() { String::new() } else { format!(" placeholder='{}'", h(&placeholder)) };
        let described = if help.is_empty() { String::new() } else { format!(" aria-describedby='{field_id}-help'") };
        let req = if field.required { " required" } else { "" };
        let attrs = format!("name='{}' id='{field_id}'{described}{req}", h(field.key));
        let wide = field.kind == "textarea";
        let control = if wide {
            format!("<textarea {attrs} rows='4' maxlength='1000'{ph}>{}</textarea>", h(&value))
        } else {
            format!("<input type='text' {attrs} value='{}' maxlength='1000'{ph}>", h(&value))
        };
        let marker = if field.required {
            " <span class='field-required' aria-hidden='true'>*</span>".to_string()
        } else {
            format!(" <span class='field-optional'>{}</span>", h(&ctx.t("(optional)")))
        };
        let help_html = if help.is_empty() {
            String::new()
        } else {
            format!("<span class='field-help section-subtitle' id='{field_id}-help'>{}</span>", h(&help))
        };
        let cls = if wide { "connector-field connector-field-wide" } else { "connector-field" };
        rows.push_str(&format!(
            "<div class='{cls}'><label for='{field_id}'>{}{marker}</label>{control}{help_html}</div>",
            h(&ctx.t(field.label))
        ));
    }
    let safe_name = h(&pyfmt::quote(name, ""));
    let form = if rows.is_empty() {
        format!("<p>{}</p>", h(&ctx.t("This automation has no settings.")))
    } else {
        format!(
            "<form method='post' action='/loops/{safe_name}/settings' class='stack-form'>{csrf}\
<div class='connector-fields'>{rows}</div>\
<button type='submit' class='btn btn-neutral'>{}</button></form>",
            h(&ctx.t("Save"))
        )
    };
    format!(
        "{}<section class='card'><div class='section-header'><h2>{}</h2></div>{form}</section>",
        flash_html(flash, ok),
        h(&ctx.t("Settings"))
    )
}

// ---- /loops/<name> --------------------------------------------------------------------------------

fn loop_page(ctx: &UiCtx) -> UiResponse {
    let name = ctx.param("name");
    if is_builtin(name) {
        // Rendered by the built-in loop pages (their own literal routes win); only
        // reachable when none is registered.
        return UiResponse::not_found(ctx.lang);
    }
    let Some(loop_) = get_loop(ctx.state, name) else {
        return UiResponse::not_found(ctx.lang);
    };
    let page = generic_page(name, &loop_);
    let q = ctx.query();
    let (flash, ok) = ctx.flash();
    let view = q.first("view");
    let current = hub::resolve_view(&page, view).key.clone();
    let f = flash.as_deref();
    let mut body = match current.as_str() {
        "content" => content_body(ctx, name, f, ok),
        "history" => history_body(ctx, name, f, ok),
        "people" => people_body(ctx, name, f, ok),
        "mrs" => super::mr_review::mrs_body(ctx, f, ok),
        "release" => super::release_mr::view_body(ctx, f, ok),
        "settings" if is_custom_entry(&loop_) => {
            format!("{}{}", flash_html(f, ok), super::custom_loop::settings_view(ctx, name, &loop_))
        }
        "settings" => settings_body(ctx, name, f, ok),
        _ => live_body(ctx, name, f, ok),
    };
    body.insert_str(0, &super::custom_loop::off_note(ctx, &loop_));
    if name == MEETING_LOOP && matches!(current.as_str(), "live" | "content") {
        body.push_str(&meeting_notes_sheet(ctx, &current));
    }
    let badge = status_badge_markup(ctx.lang, &read_status(ctx.state, name));
    UiResponse::html(render_loop_page(ctx, &page, name, view, &body, Some(&badge)))
}

/// The Settings view of the custom automation `name` with `body` in it.
pub(crate) fn custom_page(ctx: &UiCtx, name: &str, body: &str) -> UiResponse {
    let Some(loop_) = get_loop(ctx.state, name) else {
        return UiResponse::not_found(ctx.lang);
    };
    let badge = status_badge_markup(ctx.lang, &read_status(ctx.state, name));
    let page = generic_page(name, &loop_);
    UiResponse::html(render_loop_page(ctx, &page, name, Some("settings"), body, Some(&badge)))
}

fn history_file(ctx: &UiCtx) -> UiResponse {
    let (name, fname) = (ctx.param("name"), ctx.param("file"));
    if is_builtin(name) || !valid_history_name(fname) || get_loop(ctx.state, name).is_none() {
        return UiResponse::not_found(ctx.lang);
    }
    let Ok(dir) = output_dir(ctx.state, name).join("history").canonicalize() else {
        return UiResponse::not_found(ctx.lang);
    };
    let Ok(target) = dir.join(fname).canonicalize() else {
        return UiResponse::not_found(ctx.lang);
    };
    if target.parent() != Some(dir.as_path()) || !target.is_file() {
        return UiResponse::not_found(ctx.lang);
    }
    let text = std::fs::read(&target)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let stem = &fname[..fname.len() - 3];
    let body = format!(
        "<div class='page-title'><h1>{}</h1></div><p><a href='/loops/{}?view=history'>{}</a></p>\
<section class='card'>{}</section>",
        h(stem),
        pyfmt::quote(name, "/"),
        h(&ctx.t("Back to history")),
        render_markdown(&text, &GitlabPrefixes::new())
    );
    let badge = status_badge_markup(ctx.lang, &read_status(ctx.state, name));
    UiResponse::html(render_shell(
        ctx,
        &format!("{stem} · LoopX Engineering"),
        &format!("loop:{name}"),
        &badge,
        &body,
        ShellOpts::default(),
    ))
}

// ---- /loops catalog ---------------------------------------------------------------------------------

fn to_int(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::Bool(b) => Some(i64::from(*b)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

pub(crate) fn schedule_summary(ctx: &UiCtx, loop_: &Value) -> String {
    let Some(schedule) = loop_.get("schedule").and_then(Value::as_object).filter(|s| !s.is_empty()) else {
        let name = loop_.get("name").and_then(Value::as_str).unwrap_or_default();
        return match loopx_core::event_triggers::subscription_for(name, &ctx.state.repo_root) {
            Some(sub) if sub.on == "pipeline_doctor.diagnosed" => {
                ctx.t("Runs when Pipeline Doctor diagnoses a failure on an automation merge request")
            }
            Some(_) => ctx.t("Runs when a matching event happens"),
            None if is_custom_entry(loop_) => ctx.t("Only when you run it"),
            None => ctx.t("No schedule"),
        };
    };
    loopx_core::custom_loops::describe::schedule_text(schedule, &|text, vars| ctx.tf(text, vars))
}

fn return_to_input(return_to: &str) -> String {
    if return_to.is_empty() {
        String::new()
    } else {
        format!("<input type='hidden' name='return_to' value='{}'>", h(return_to))
    }
}

fn schedule_form_html(ctx: &UiCtx, loop_: &Value, csrf: &str, return_to: &str) -> String {
    let empty = Map::new();
    let schedule = loop_.get("schedule").and_then(Value::as_object).filter(|s| !s.is_empty()).unwrap_or(&empty);
    let frequency_key = match schedule.get("frequency").and_then(Value::as_str) {
        Some(f @ ("daily" | "weekly" | "monthly" | "hourly")) => f,
        _ => {
            if schedule.get("weekdays").and_then(Value::as_str) == Some("all") {
                "daily"
            } else {
                "weekly"
            }
        }
    };
    let frequency = capitalize(frequency_key);
    let time_value = match (
        to_int(Some(schedule.get("hour").unwrap_or(&json!(9)))),
        to_int(Some(schedule.get("minute").unwrap_or(&json!(0)))),
    ) {
        (Some(hh), Some(mm)) => format!("{hh:02}:{mm:02}"),
        _ => "09:00".to_string(),
    };
    let labels: Vec<(String, String)> = consts::list("dashboard_server", "_LOOP_WEEKDAY_LABELS")
        .iter()
        .map(|p| (p[0].as_str().unwrap_or("").to_string(), p[1].as_str().unwrap_or("").to_string()))
        .collect();
    let selected: Vec<String> = match schedule.get("weekdays") {
        Some(Value::Array(a)) => a.iter().map(py_str).collect(),
        _ => labels.iter().map(|(v, _)| v.clone()).collect(),
    };
    let checkboxes: String = labels
        .iter()
        .map(|(value, label)| {
            format!(
                "<label class='md-checkbox weekday-check'><input type='checkbox' name='weekday' value='{value}'{}> {label}</label>",
                if selected.contains(value) { " checked" } else { "" }
            )
        })
        .collect();
    let day_of_month = if schedule.get("day").is_some_and(py_truthy) { py_str(&schedule["day"]) } else { "1".to_string() };
    let days: Vec<(String, String)> = (1..=31).map(|d| (d.to_string(), d.to_string())).collect();
    let day_select = custom_select("day_of_month", &days, Some(&day_of_month), None);
    let interval_value = if schedule.get("interval_minutes").is_some_and(py_truthy) {
        format!("{}m", py_str(&schedule["interval_minutes"]))
    } else if schedule.get("interval_hours").is_some_and(py_truthy) {
        py_str(&schedule["interval_hours"])
    } else {
        "4".to_string()
    };
    let mut interval_options: Vec<(String, String)> = Vec::new();
    for m in consts::list("dashboard_server", "_LOOP_MINUTE_INTERVAL_CHOICES") {
        let m = m.as_str().unwrap_or("");
        interval_options.push((format!("{m}m"), ctx.tf("{n} minutes", &[("n", m)])));
    }
    for hh in consts::list("dashboard_server", "_LOOP_HOURLY_INTERVAL_CHOICES") {
        let hh = hh.as_str().unwrap_or("");
        interval_options.push((hh.to_string(), ctx.tf("{n} hour(s)", &[("n", hh)])));
    }
    let interval_select = custom_select("interval_hours", &interval_options, Some(&interval_value), None);
    let freqs: Vec<(String, String)> = consts::list("dashboard_server", "_LOOP_SCHEDULE_FREQUENCIES")
        .iter()
        .map(|f| (f.as_str().unwrap_or("").to_string(), f.as_str().unwrap_or("").to_string()))
        .collect();
    let freq_select = custom_select("frequency", &freqs, Some(&frequency), None);
    let style = |show: bool| if show { "" } else { " style='display:none'" };
    let safe_name = h(&loop_.get("name").map_or_else(|| "?".to_string(), py_str));
    let (missed, precheck) = super::loops_common::schedule_extras(ctx, schedule);
    format!(
        "<form method='post' action='/daemons/loops/{safe_name}/schedule' class='daemon-action-form schedule-form'>\
{csrf}{}<span class='setting-label'>{}</span><div class='setting-controls'><span class='time-control'{}><input type='time' name='time' value='{time_value}'> {missed}</span>\
{freq_select}<span class='weekday-checks weekly-controls'{}>{checkboxes}</span>\
<span class='monthly-controls'{}>on day {day_select}</span>\
<span class='hourly-controls'{}>{} {interval_select}</span>\
{precheck}\
<button type='submit' class='btn btn-neutral setting-save' aria-label='{save}' title='{save}'>{}</button></div></form>",
        return_to_input(return_to),
        h(&ctx.t("Schedule")),
        style(frequency != "Hourly"),
        style(frequency == "Weekly"),
        style(frequency == "Monthly"),
        style(frequency == "Hourly"),
        h(&ctx.t("every")),
        crate::ui::icons::icon("check"),
        save = h(&ctx.t("Save schedule"))
    )
}

fn loop_action_html(loop_: &Value, csrf: &str, return_to: &str, requirements_met: bool) -> String {
    let name = loop_.get("name").map_or_else(|| "?".to_string(), py_str);
    let safe = h(&name);
    let enabled = loop_.get("enabled").is_none_or(py_truthy);
    if enabled {
        return format!(
            "<form method='post' action='/daemons/loops/{safe}/disable' class='daemon-action-form'>\
{csrf}{}<button type='submit' class='switch is-on' role='switch' aria-checked='true' \
aria-label='Disable {safe}' title='Disable {safe}'><span class='switch-thumb'></span></button></form>",
            return_to_input(return_to)
        );
    }
    format!(
        "<form method='post' action='/daemons/loops/{safe}/enable' class='daemon-action-form'>\
{csrf}{}<button type='submit' class='switch is-off' role='switch' aria-checked='false'{} \
aria-label='Enable {safe}' title='Enable {safe}'><span class='switch-thumb'></span></button></form>",
        return_to_input(return_to),
        if requirements_met { "" } else { " disabled" }
    )
}

fn notify_form_html(ctx: &UiCtx, loop_: &Value, csrf: &str, notify_accounts: &[Account]) -> String {
    let selected_list: Vec<String> = match loop_.get("notify") {
        Some(Value::Array(a)) => a.iter().map(py_str).collect(),
        _ => Vec::new(),
    };
    let name = loop_.get("name").map_or_else(|| "?".to_string(), py_str);
    let safe_name = h(&pyfmt::quote(&name, ""));
    if loop_.get("routes_notifications") != Some(&Value::Bool(true)) || notify_accounts.is_empty() {
        if selected_list.is_empty() {
            return String::new();
        }
        let ids = selected_list.iter().map(|i| h(i)).collect::<Vec<_>>().join(", ");
        return format!(
            "<form method='post' action='/loops/{safe_name}/notify' class='daemon-action-form'>{csrf}\
<span>{}: <code>{ids}</code></span> <button type='submit' class='btn btn-neutral'>{}</button></form>",
            h(&ctx.t("Notify via")),
            h(&ctx.t("Clear"))
        );
    }
    let none = h(&ctx.t("None"));
    let native: String = notify_accounts
        .iter()
        .map(|a| {
            format!(
                "<option value='{}'{}>{}</option>",
                h(&a.id),
                if selected_list.contains(&a.id) { " selected" } else { "" },
                h(&a.label)
            )
        })
        .collect();
    let menu: String = notify_accounts
        .iter()
        .map(|a| {
            format!(
                "<div class='custom-select-option{}' role='option' tabindex='-1' data-value='{}' data-label='{}'>{} <span class='custom-select-hint'>{}</span></div>",
                if selected_list.contains(&a.id) { " is-selected" } else { "" },
                h(&a.id),
                h(&a.label),
                h(&a.label),
                h(&a.id)
            )
        })
        .collect();
    let value = notify_accounts
        .iter()
        .filter(|a| selected_list.contains(&a.id))
        .map(|a| h(&a.label))
        .collect::<Vec<_>>()
        .join(", ");
    let value = if value.is_empty() { none.clone() } else { value };
    format!(
        "<form method='post' action='/loops/{safe_name}/notify' class='daemon-action-form'>{csrf}\
<span class='setting-label'>{}</span><div class='setting-controls'><div class='custom-select custom-multi-select' data-empty='{none}'><select multiple name='notify' class='custom-select-native'>{native}</select><button type='button' class='custom-select-trigger' aria-haspopup='listbox' aria-expanded='false'><span class='custom-select-value'>{value}</span><svg class='icon' aria-hidden='true'><use href='#i-unfold_more'/></svg></button><div class='custom-select-menu' role='listbox' aria-multiselectable='true' hidden>{menu}</div></div> \
<button type='submit' class='btn btn-neutral setting-save' aria-label='{save}' title='{save}'>{}</button></div></form>",
        h(&ctx.t("Notify via")),
        crate::ui::icons::icon("check"),
        save = h(&ctx.t("Save"))
    )
}

struct Accounts(Vec<Account>);

impl Accounts {
    fn with(&self, cap: &str) -> Vec<Account> {
        self.0
            .iter()
            .filter(|a| a.enabled && connectors::get_type(&a.kind).is_some_and(|t| t.has_capability(cap)))
            .cloned()
            .collect()
    }
}

fn requirements_missing(loop_: &Value, accounts: &Accounts) -> Vec<String> {
    let Some(Value::Array(requires)) = loop_.get("requires") else {
        return Vec::new();
    };
    requires
        .iter()
        .filter(|c| accounts.with(&py_str(c)).is_empty())
        .map(py_str)
        .collect()
}

fn type_for_capability(cap: &str) -> Option<&'static str> {
    let mut types: Vec<_> = connectors::all_types().to_vec();
    types.sort_by_key(|t| t.name);
    types.into_iter().find(|t| !t.external && t.has_capability(cap)).map(|t| t.name)
}

fn requirement_chips(ctx: &UiCtx, missing: &[String]) -> String {
    let icon = consts::str("dashboard_server", "_LOOP_NEED_ICON");
    missing
        .iter()
        .map(|cap| {
            let label = consts::value("dashboard_server", "_CAPABILITY_LABELS")
                .and_then(|v| v.get(cap.as_str()))
                .and_then(Value::as_str)
                .unwrap_or(cap);
            let text = h(&ctx.tf("Needs: {capability}", &[("capability", &ctx.t(label))]));
            match type_for_capability(cap) {
                Some(t) => format!(
                    "<a class='chip' href='/connectors?view=add&amp;type={}'>{icon}{text}</a>",
                    h(&pyfmt::quote(t, ""))
                ),
                None => format!("<span class='chip'>{icon}{text}</span>"),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_visible(state: &UiState, loop_: &Value) -> bool {
    if is_custom_entry(loop_) || loop_.get("enabled").is_none_or(py_truthy) {
        return true;
    }
    let name = loop_.get("name").map_or_else(|| "?".to_string(), py_str);
    state.status_path_for_loop(&name).exists()
}

fn toggle_html(ctx: &UiCtx, loop_: &Value, csrf: &str, return_to: &str, met: bool) -> String {
    let enabled = loop_.get("enabled").is_none_or(py_truthy);
    format!(
        "<div class='loop-toggle'>{}<span class='loop-toggle-text'>{}</span></div>",
        loop_action_html(loop_, csrf, return_to, met),
        h(&if enabled { ctx.t("On") } else { ctx.t("Off") })
    )
}

struct Parts {
    name: String,
    safe_name: String,
    icon: String,
    title: String,
    description_html: String,
    missing_html: String,
    schedule_html: String,
    settings_html: String,
    toggle_html: String,
    open_html: String,
}

fn catalog_parts(ctx: &UiCtx, loop_: &Value, csrf: &str, notify_accounts: &[Account], accounts: &Accounts) -> Parts {
    let name = loop_.get("name").map_or_else(|| "?".to_string(), py_str);
    let bespoke = hub::builtin_loop_page(&name);
    let page = bespoke.clone().unwrap_or_else(|| generic_page(&name, loop_));
    let label = h(&ctx.t(&match &bespoke {
        Some(b) => b.label.clone(),
        None => {
            if truthy_key(loop_, "label") {
                field_str(loop_, "label")
            } else {
                name.clone()
            }
        }
    }));
    let description = if truthy_key(loop_, "description") { field_str(loop_, "description") } else { String::new() };
    let missing = requirements_missing(loop_, accounts);
    let met = missing.is_empty();
    let href = format!("/loops/{}", pyfmt::quote(&name, "/"));
    let own = is_custom_entry(loop_);
    let settings = if own {
        format!(
            "<div class='loop-settings'>{}<a class='auto-link' href='{}?view=settings'>{}</a></div>",
            super::custom_loop::off_text(ctx, loop_)
                .map_or_else(String::new, |t| format!("<p class='auto-hint'>{}</p>", h(&t))),
            h(&href),
            h(&ctx.t("Edit"))
        )
    } else { format!(
        "<details class='loop-settings'><summary><svg class='icon' aria-hidden='true'><use href='#i-tune'/></svg>{}</summary>\
<div class='loop-settings-body'>{}{}</div></details>",
        h(&ctx.t("Edit schedule")),
        schedule_form_html(ctx, loop_, csrf, "/loops"),
        notify_form_html(ctx, loop_, csrf, notify_accounts)
    ) };
    let toggle = toggle_html(ctx, loop_, csrf, "/loops", met);
    let bot = loopx_core::custom_loops::bot_of(loop_).and_then(|id| crate::ui::bots_chat::bots(ctx.state).get(id));
    let kind = match bot {
        Some(bot) => {
            let title = h(&ctx.tf("Routine of {name}", &[("name", &bot.name)]));
            format!("<a class='auto-kind auto-link' href='{}' title='{title}' aria-label='{title}'>{}</a>", h(&super::bots::href(&bot.id)), h(&bot.name))
        }
        None if own => format!("<span class='auto-kind'>{}</span>", h(&ctx.t("Custom"))),
        None => String::new(),
    };
    Parts {
        safe_name: h(&name),
        icon: page.icon.clone(),
        title: format!("<a class='loop-title' href='{}'><span class='loop-label'>{label}</span></a>{kind}", h(&href)),
        description_html: if description.is_empty() {
            String::new()
        } else {
            format!("<p class='loop-description'>{}</p>", h(&ctx.t(&description)))
        },
        missing_html: if missing.is_empty() { String::new() } else { requirement_chips(ctx, &missing) },
        schedule_html: format!(
            "<span class='loop-meta-item'><svg class='icon' aria-hidden='true'><use href='#i-schedule'/></svg>{}</span>",
            h(&schedule_summary(ctx, loop_))
        ),
        settings_html: settings,
        toggle_html: toggle,
        open_html: format!("<a class='btn btn-neutral loop-open' href='{}'>{}</a>", h(&href), h(&ctx.t("Open"))),
        name,
    }
}

fn catalog_row(
    ctx: &UiCtx,
    loop_: &Value,
    csrf: &str,
    notify: &[Account],
    accounts: &Accounts,
    attention: bool,
) -> String {
    let p = catalog_parts(ctx, loop_, csrf, notify, accounts);
    let dot = if attention {
        format!(
            "<span class='loop-attention-dot' role='img' aria-label='{}'></span>",
            h(&ctx.t("Needs attention"))
        )
    } else {
        String::new()
    };
    let status = read_status(ctx.state, &p.name);
    let last_run = match status.get("updated_at").filter(|v| py_truthy(v)) {
        Some(u) => format!(
            "<span class='loop-meta-item'><svg class='icon' aria-hidden='true'><use href='#i-history'/></svg>{}</span>",
            h(&ctx.tf("Last run {when}", &[("when", &relative_time(ctx.state.now(), &py_str(u)))]))
        ),
        None => String::new(),
    };
    format!(
        "<li class='loop-row' data-loop='{}'><div class='loop-icon'>{}</div><div class='loop-main'>\
<div class='loop-heading'>{}{dot}{}</div>{}<div class='loop-meta'>{}{last_run}{}</div>{}</div>\
<div class='loop-actions'>{}{}{}</div></li>",
        p.safe_name,
        p.icon,
        p.title,
        p.missing_html,
        p.description_html,
        status_badge_markup(ctx.lang, &status),
        p.schedule_html,
        p.settings_html,
        pin_button_html(ctx, &p.name, is_pinned(ctx.state, &p.name), "/loops"),
        p.toggle_html,
        p.open_html
    )
}

fn catalog_tile(ctx: &UiCtx, loop_: &Value, csrf: &str, notify: &[Account], accounts: &Accounts) -> String {
    let p = catalog_parts(ctx, loop_, csrf, notify, accounts);
    let needs = if p.missing_html.is_empty() {
        String::new()
    } else {
        format!(
            "<div class='loop-needs'>{}<span class='loop-needs-hint'>{}</span></div>",
            p.missing_html,
            h(&ctx.t("Add the connector to enable this automation."))
        )
    };
    format!(
        "<li class='loop-tile' data-loop='{}'><div class='loop-tile-head'><div class='loop-icon'>{}</div>{}</div>\
{}{needs}<div class='loop-meta'>{}</div>{}<div class='loop-tile-foot'>{}{}</div></li>",
        p.safe_name, p.icon, p.title, p.description_html, p.schedule_html, p.settings_html, p.toggle_html, p.open_html
    )
}

fn catalog_body(ctx: &UiCtx, flash: Option<&str>, ok: bool) -> String {
    use crate::ui::loop_areas::{area_of, ORDER};
    let loops: Vec<Value> = list_loops(ctx.state)
        .unwrap_or_default()
        .into_iter()
        .filter(Value::is_object)
        .collect();
    let csrf = ctx.csrf_input();
    let (active, available): (Vec<&Value>, Vec<&Value>) = loops.iter().partition(|l| is_visible(ctx.state, l));
    let accounts = Accounts(cc::list_accounts(&conn::paths(ctx.state)).unwrap_or_default());
    let notify: Vec<Account> = accounts.with("notify").into_iter().filter(|a| cc::is_valid_id(&a.id)).collect();
    let attention = crate::ui::sidebar_loops::attention_loops(&super::needs_you::items(ctx.state));
    let section = |title: &str, hint: &str, count: usize, inner: String, attrs: &str| {
        let inner = if count == 0 {
            format!("<p class='loop-empty'>{}</p>", h(&ctx.t("No automations here.")))
        } else {
            inner
        };
        format!(
            "<section class='card loop-section'{attrs}><div class='section-header'><h2>{}</h2>\
<span class='badge-count'>{count}</span></div><p class='loop-section-hint'>{}</p>{inner}</section>",
            h(&ctx.t(title)),
            h(&ctx.t(hint))
        )
    };
    let grouped: String = ORDER
        .iter()
        .filter_map(|area| {
            let rows: String = active
                .iter()
                .filter(|l| area_of(&field_str(l, "name"), Some(l)) == *area)
                .map(|l| catalog_row(ctx, l, &csrf, &notify, &accounts, attention.contains(&field_str(l, "name")) && l.get("enabled").is_none_or(py_truthy)))
                .collect();
            (!rows.is_empty()).then(|| {
                format!(
                    "<div class='loop-area'><h3 class='loop-area-heading'>{}</h3><ul class='loop-list'>{rows}</ul></div>",
                    h(&ctx.t(area.label()))
                )
            })
        })
        .collect();
    let tiles: String = available.iter().map(|l| catalog_tile(ctx, l, &csrf, &notify, &accounts)).collect();
    let head = format!(
        "<div class='page-title auto-page-title'><h1>{}</h1>{}</div>{}",
        h(&ctx.t("All automations")),
        super::custom_loop::new_button(ctx),
        flash_html(flash, ok)
    );
    let list = format!(
        "{}{}",
        section(
            "Active automations",
            "Automations that are on or have run. Turn them off, change when they run, or open one for details.",
            active.len(),
            grouped,
            ""
        ),
        section(
            "Available automations",
            "Automations you can add. Turn one on to start it on its schedule.",
            available.len(),
            format!("<ul class='loop-gallery'>{tiles}</ul>"),
            " data-section='available'"
        )
    );
    format!("{head}{}{list}", super::queue::running_section(ctx))
}

fn catalog_page(ctx: &UiCtx) -> UiResponse {
    UiResponse::html(catalog_with(ctx, &super::custom_loop::requested_sheet(ctx)))
}

/// The Automations page with `sheet` over it.
pub(crate) fn catalog_with(ctx: &UiCtx, sheet: &str) -> String {
    let (flash, ok) = ctx.flash();
    let body = format!("{}{sheet}", catalog_body(ctx, flash.as_deref(), ok));
    render_shell(
        ctx,
        "Automations · LoopX Engineering",
        "loops",
        &default_badge(ctx),
        &body,
        ShellOpts::default(),
    )
}

// ---- POSTs ---------------------------------------------------------------------------------------------

fn loop_location(name: &str) -> String {
    format!("/loops/{}", pyfmt::quote(name, "/"))
}

fn settings(ctx: &UiCtx) -> UiResponse {
    let name = ctx.param("name").to_string();
    let form = ctx.form();
    let loop_ = list_loops(ctx.state).and_then(|l| {
        l.into_iter()
            .find(|l| l.is_object() && l.get("name").and_then(Value::as_str) == Some(name.as_str()))
    });
    let fields = loop_settings_fields(loop_.as_ref());
    let (ok, message) = if loop_.is_none() || is_builtin(&name) {
        (false, ctx.tf("Unknown automation {name}", &[("name", &name)]))
    } else if fields.is_empty() {
        (false, ctx.tf("{name} has no settings", &[("name", &name)]))
    } else {
        let keys: Vec<&str> = fields.iter().map(|f| f.key).collect();
        let raw = conn::form_first_keep_blank(&ctx.req.body);
        let values: Map<String, Value> = fields
            .iter()
            .filter_map(|f| {
                // `ctx.form()` drops blanks, but a blank calendar means every calendar.
                let v = match raw.iter().find(|(k, _)| k == f.key) {
                    Some((_, v)) if !f.group.is_empty() => v.as_str(),
                    _ => form.first(f.key)?,
                };
                let v = match f.kind {
                    "number" => number_setting(f, v),
                    "switch" if form.all(f.key).iter().any(|v| v == "yes") => "yes".to_string(),
                    "switch" => "no".to_string(),
                    _ => v.to_string(),
                };
                Some((f.key.to_string(), Value::String(v)))
            })
            .collect();
        match loops_config::set_settings(
            &name,
            &Value::Object(values),
            &keys,
            &ctx.state.loops_config_path(),
            Some(&ctx.state.loops_template_path()),
        ) {
            Ok(m) => (true, m),
            Err(m) => (false, m),
        }
    };
    UiResponse::flash_redirect(ok, &message, &format!("{}?view=settings", loop_location(&name)))
}

fn pin(ctx: &UiCtx) -> UiResponse {
    let name = ctx.param("name").to_string();
    let form = ctx.form();
    let page = loop_location(&name);
    let back = match form.first("return_to") {
        Some("/loops") => "/loops".to_string(),
        _ => page,
    };
    let registry = list_loops(ctx.state).unwrap_or_default();
    let label = loops_config::label_or_display_name(
        &name,
        registry.iter().find(|l| l.get("name").and_then(Value::as_str) == Some(name.as_str())),
    );
    if !registry.iter().any(|l| l.get("name").and_then(Value::as_str) == Some(name.as_str())) {
        return UiResponse::flash_redirect(false, &ctx.tf("Unknown automation {name}", &[("name", &name)]), &back);
    }
    let pinned = form.first("pinned") == Some("1");
    let path = loopx_core::sidebar_pins::pins_path(&ctx.state.loops_config_path());
    let enabled = crate::ui::sidebar_loops::enabled_names(&registry);
    let (ok, message) = match loopx_core::sidebar_pins::set_pinned(&path, &name, pinned, &enabled) {
        Ok(()) if pinned => (true, ctx.tf("Pinned {name} to the sidebar", &[("name", &label)])),
        Ok(()) => (true, ctx.tf("Unpinned {name} from the sidebar", &[("name", &label)])),
        Err(e) => (false, ctx.tf("Couldn't update the sidebar pins: {error}", &[("error", &e)])),
    };
    UiResponse::flash_redirect(ok, &message, &back)
}

fn notify(ctx: &UiCtx) -> UiResponse {
    let name = ctx.param("name").to_string();
    let form = ctx.form();
    let ids: Vec<String> = form.all("notify").iter().filter(|i| !i.is_empty()).cloned().collect();
    let loop_ = list_loops(ctx.state).and_then(|l| {
        l.into_iter()
            .find(|l| l.is_object() && l.get("name").and_then(Value::as_str) == Some(name.as_str()))
    });
    let mut allowed: Vec<String> = Vec::new();
    let mut config_error: Option<String> = None;
    if loop_.is_some() && !ids.is_empty() {
        match cc::list_accounts(&conn::paths(ctx.state)) {
            Ok(a) => {
                allowed = Accounts(a)
                    .with("notify")
                    .into_iter()
                    .filter(|a| cc::is_valid_id(&a.id))
                    .map(|a| a.id)
                    .collect()
            }
            Err(e) => config_error = Some(e.0),
        }
    }
    let (ok, message) = match &loop_ {
        None => (false, ctx.tf("Unknown automation {name}", &[("name", &name)])),
        Some(l) if !ids.is_empty() && l.get("routes_notifications") != Some(&Value::Bool(true)) => (
            false,
            ctx.tf("{name} does not route notifications through connectors", &[("name", &name)]),
        ),
        _ if config_error.is_some() => (
            false,
            ctx.tf("Could not read connectors: {detail}", &[("detail", config_error.as_deref().unwrap_or(""))]),
        ),
        _ if ids.iter().any(|i| !allowed.contains(i)) => {
            (false, ctx.t("Choose only enabled notification connectors"))
        }
        _ => match loops_config::set_notify(
            &name,
            &json!(ids),
            &ctx.state.loops_config_path(),
            Some(&ctx.state.loops_template_path()),
        ) {
            Ok(m) => (true, m),
            Err(m) => (false, m),
        },
    };
    UiResponse::flash_redirect(ok, &message, "/loops")
}

#[allow(dead_code)]
fn _lang(_: Lang) {}
#[allow(dead_code)]
fn _wd(d: NaiveDate) -> u32 {
    d.day()
}

#[cfg(test)]
mod people_tests {
    use super::*;
    use crate::ui::routes::UiRequest;

    #[test]
    fn people_tab_has_selection_and_export_actions() {
        let dir = tempfile::tempdir().unwrap();
        let state = UiState::explicit(dir.path(), &dir.path().join("loopx"), dir.path(), dir.path(), "tok", None);
        let out = output_dir(&state, "linkedin-autopilot");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(
            out.join("people.json"),
            r#"[{"name":"Ada </script>","url":"https://www.linkedin.com/in/ada","company":"X"},
                {"name":"Bob","url":"https://www.linkedin.com/in/bob"}]"#,
        )
        .unwrap();
        let req = UiRequest::get("/");
        let html = people_body(&UiCtx::new(&state, &req), "linkedin-autopilot", None, false);
        assert_eq!(html.matches("class='person-pick'").count(), 2, "{html}");
        assert!(html.contains("data-i='1'"), "{html}");
        assert!(html.contains("id='people-all'"), "{html}");
        assert!(html.contains("data-export='json'") && html.contains("data-export='csv'"), "{html}");
        assert!(html.contains("id='people-data'"), "{html}");
        // The embedded JSON must not be able to close its own <script> element.
        assert!(!html.contains("Ada </script>"), "{html}");
        assert!(html.contains("Ada \\u003c/script>"), "{html}");
    }
}

#[cfg(test)]
mod history_name_tests {
    use super::*;
    use crate::ui::routes::UiRequest;

    #[test]
    fn a_run_report_name_as_the_runner_writes_it_is_valid() {
        assert!(valid_history_name("2026-10-24_033051.md"));
        assert!(!valid_history_name("2026-10-24_03305.md"));
        assert!(!valid_history_name("2026-10-24_033051.txt"));
        assert!(!valid_history_name("../6-10-24_033051.md"));
    }

    #[test]
    fn history_lists_the_runs_the_runner_saved() {
        let dir = tempfile::tempdir().unwrap();
        let state = UiState::explicit(dir.path(), &dir.path().join("loopx"), dir.path(), dir.path(), "tok", None);
        let hist = output_dir(&state, "daily-digest-loop").join("history");
        std::fs::create_dir_all(&hist).unwrap();
        std::fs::write(hist.join("2026-10-24_033051.md"), "# run\n\n- [done] digest: ok\n").unwrap();
        assert_eq!(history_files(&state, "daily-digest-loop"), vec!["2026-10-24_033051.md"]);
        let req = UiRequest::get("/");
        let html = history_body(&UiCtx::new(&state, &req), "daily-digest-loop", None, false);
        assert!(!html.contains("No history yet"), "{html}");
        assert!(html.contains("/loops/daily-digest-loop/history/2026-10-24_033051.md"), "{html}");
    }

    fn delete_fixture() -> (tempfile::TempDir, UiState, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        std::fs::write(d.path().join("loops.json"), json!([{"name": "rss-watch-loop", "enabled": true}]).to_string()).unwrap();
        let hist = output_dir(&st, "rss-watch-loop").join("history");
        std::fs::create_dir_all(&hist).unwrap();
        for f in ["2026-10-24_033051.md", "2026-10-25_080000.md"] {
            std::fs::write(hist.join(f), "- [done] ok\n").unwrap();
        }
        std::fs::write(hist.join("notes.txt"), "keep").unwrap();
        (d, st, hist)
    }

    fn post(st: &UiState, path: &str, body: &str) -> UiResponse {
        st.registry
            .dispatch(st, &UiRequest::new(axum::http::Method::POST, path).with_body(body.to_string()))
            .unwrap()
    }

    #[test]
    fn the_history_view_offers_deleting_one_run_and_clearing_all() {
        let (_d, st, _hist) = delete_fixture();
        let req = UiRequest::get("/");
        let html = history_body(&UiCtx::new(&st, &req), "rss-watch-loop", None, false);
        assert!(html.contains("action='/loops/rss-watch-loop/history/2026-10-24_033051.md/delete'"), "{html}");
        assert!(html.contains("action='/loops/rss-watch-loop/history/clear'"), "{html}");
        assert!(html.contains("data-confirm="), "{html}");
    }

    #[test]
    fn an_empty_history_has_no_clear_button() {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        let req = UiRequest::get("/");
        let html = history_body(&UiCtx::new(&st, &req), "rss-watch-loop", None, false);
        assert!(!html.contains("/history/clear"), "{html}");
    }

    #[test]
    fn deleting_one_run_removes_only_that_file() {
        let (_d, st, hist) = delete_fixture();
        let r = post(&st, "/loops/rss-watch-loop/history/2026-10-24_033051.md/delete", "csrf_token=tok");
        assert_eq!(r.status, 303);
        let to = r.header("Location").unwrap();
        assert!(to.starts_with("/loops/rss-watch-loop?view=history&flash=") && to.contains("ok=1"), "{to}");
        assert!(!hist.join("2026-10-24_033051.md").exists());
        assert!(hist.join("2026-10-25_080000.md").exists());
    }

    #[test]
    fn clearing_removes_every_run_report_and_nothing_else() {
        let (_d, st, hist) = delete_fixture();
        let r = post(&st, "/loops/rss-watch-loop/history/clear", "csrf_token=tok");
        assert!(r.header("Location").unwrap().contains("ok=1"));
        assert!(history_files(&st, "rss-watch-loop").is_empty());
        assert!(hist.join("notes.txt").exists());
    }

    #[test]
    fn deleting_without_csrf_or_with_a_bad_name_changes_nothing() {
        let (_d, st, hist) = delete_fixture();
        assert_eq!(post(&st, "/loops/rss-watch-loop/history/clear", "").status, 403);
        assert_eq!(post(&st, "/loops/rss-watch-loop/history/2026-10-24_033051.md/delete", "").status, 403);
        let r = post(&st, "/loops/rss-watch-loop/history/notes.txt/delete", "csrf_token=tok");
        assert!(r.header("Location").unwrap().contains("ok=0"));
        let r = post(&st, "/loops/rss-watch-loop/history/2026-01-01_000000.md/delete", "csrf_token=tok");
        assert!(r.header("Location").unwrap().contains("ok=0"));
        let r = post(&st, "/loops/nope-loop/history/clear", "csrf_token=tok");
        assert!(r.header("Location").unwrap().contains("ok=0"));
        assert_eq!(history_files(&st, "rss-watch-loop").len(), 2);
        assert!(hist.join("notes.txt").exists());
    }
}

#[cfg(test)]
mod event_trigger_tests {
    use super::*;
    use crate::ui::routes::UiRequest;

    #[test]
    fn an_event_loop_says_what_triggers_it_instead_of_no_schedule() {
        let dir = tempfile::tempdir().unwrap();
        let def = dir.path().join("loops/mr-autofix");
        std::fs::create_dir_all(&def).unwrap();
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../loops/mr-autofix/loop.yaml"),
            def.join("loop.yaml"),
        )
        .unwrap();
        let state = UiState::explicit(dir.path(), &dir.path().join("loopx"), dir.path(), dir.path(), "tok", None);
        let req = UiRequest::get("/");
        let ctx = UiCtx::new(&state, &req);
        let autofix = json!({"name": "mr-autofix-loop", "enabled": false});
        assert_eq!(
            schedule_summary(&ctx, &autofix),
            "Runs when Pipeline Doctor diagnoses a failure on an automation merge request"
        );
        assert_eq!(schedule_summary(&ctx, &json!({"name": "rss-watch-loop"})), "No schedule");
        let ja_req = UiRequest::get("/").with_header("cookie", "loop_lang=ja");
        let ja = schedule_summary(&UiCtx::new(&state, &ja_req), &autofix);
        assert!(!ja.contains("Runs when"), "{ja}");
    }
}

#[cfg(test)]
mod pin_tests {
    use super::*;
    use crate::ui::routes::UiRequest;
    use axum::http::Method;
    use loopx_core::sidebar_pins::{read, Stored};

    fn fixture() -> (tempfile::TempDir, UiState) {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        std::fs::write(
            d.path().join("loops.json"),
            json!([
                {"name": "issue-loop", "enabled": true},
                {"name": "rss-watch-loop", "label": "RSS Watch", "enabled": true}
            ])
            .to_string(),
        )
        .unwrap();
        std::fs::write(d.path().join("sidebar_pins.json"), r#"{"pinned": ["issue-loop"]}"#).unwrap();
        (d, st)
    }

    fn post(st: &UiState, path: &str, body: &str) -> UiResponse {
        st.registry
            .dispatch(st, &UiRequest::new(Method::POST, path).with_body(body.to_string()))
            .unwrap()
    }

    fn pins(st: &UiState) -> Stored {
        read(&st.home_dir.join("sidebar_pins.json"))
    }

    #[test]
    fn pinning_a_loop_from_the_catalog_writes_the_pins_and_redirects_back() {
        let (_d, st) = fixture();
        let r = post(&st, "/loops/rss-watch-loop/pin", "csrf_token=tok&pinned=1&return_to=%2Floops");
        assert_eq!(r.status, 303);
        assert!(r.header("Location").unwrap().starts_with("/loops?flash="), "{:?}", r.header("Location"));
        assert_eq!(pins(&st), Stored::Pins(vec!["issue-loop".into(), "rss-watch-loop".into()]));
    }

    #[test]
    fn unpinning_removes_it() {
        let (_d, st) = fixture();
        let r = post(&st, "/loops/issue-loop/pin", "csrf_token=tok&pinned=0&return_to=%2Floops%2Fissue-loop");
        assert!(r.header("Location").unwrap().starts_with("/loops/issue-loop?flash="));
        assert_eq!(pins(&st), Stored::Pins(vec![]));
    }

    #[test]
    fn pin_without_csrf_is_refused() {
        let (_d, st) = fixture();
        let r = post(&st, "/loops/rss-watch-loop/pin", "pinned=1");
        assert_eq!(r.status, 403);
        assert_eq!(pins(&st), Stored::Pins(vec!["issue-loop".into()]));
    }

    #[test]
    fn pinning_an_unknown_loop_flashes_an_error_and_writes_nothing() {
        let (_d, st) = fixture();
        let r = post(&st, "/loops/nope-loop/pin", "csrf_token=tok&pinned=1");
        assert!(r.header("Location").unwrap().contains("ok=0"));
        assert_eq!(pins(&st), Stored::Pins(vec!["issue-loop".into()]));
    }

    #[test]
    fn a_foreign_return_to_falls_back_to_the_loop_page() {
        let (_d, st) = fixture();
        let r = post(&st, "/loops/rss-watch-loop/pin", "csrf_token=tok&pinned=1&return_to=https%3A%2F%2Fevil");
        assert!(r.header("Location").unwrap().starts_with("/loops/rss-watch-loop?flash="));
    }

    #[test]
    fn the_catalog_row_and_loop_page_show_the_pin_state() {
        let (_d, st) = fixture();
        let get = |path: &str| {
            st.registry
                .dispatch(&st, &UiRequest::get(path))
                .unwrap()
                .body_text()
        };
        let catalog = get("/loops");
        let row = |name: &str| {
            let at = catalog.find(&format!("data-loop='{name}'")).unwrap();
            catalog[at..at + catalog[at..].find("</li>").unwrap()].to_string()
        };
        assert!(row("issue-loop").contains("aria-pressed='true'"), "{}", row("issue-loop"));
        assert!(row("issue-loop").contains("Unpin from sidebar"));
        assert!(row("rss-watch-loop").contains("aria-pressed='false'"));
        assert!(row("rss-watch-loop").contains("Pin to sidebar"));
        let page = get("/loops/rss-watch-loop");
        assert!(page.contains("action='/loops/rss-watch-loop/pin'"), "{page}");
        assert!(page.contains("aria-pressed='false'"));
        let issue = get("/loops/issue-loop");
        assert!(issue.contains("action='/loops/issue-loop/pin'"));
        assert!(issue.contains("aria-pressed='true'"));
    }
}

#[cfg(test)]
mod area_tests {
    use super::*;
    use crate::ui::routes::UiRequest;

    fn catalog(dir: &Path, loops: Value) -> String {
        let st = UiState::explicit(dir, dir, dir, &dir.join("update"), "tok", None);
        std::fs::write(dir.join("loops.json"), loops.to_string()).unwrap();
        st.registry.dispatch(&st, &UiRequest::get("/loops")).unwrap().body_text()
    }

    #[test]
    fn active_loops_are_grouped_by_area_in_order() {
        let d = tempfile::tempdir().unwrap();
        let html = catalog(
            d.path(),
            json!([
                {"name": "topic-loop", "enabled": true},
                {"name": "my-loop", "label": "Mine", "enabled": true},
                {"name": "meeting-prep-loop", "label": "Meeting Prep", "enabled": true},
                {"name": "issue-loop", "enabled": true},
                {"name": "rss-watch-loop", "label": "RSS Watch", "enabled": false}
            ]),
        );
        let at = |needle: &str| html.find(needle).unwrap_or_else(|| panic!("missing {needle}"));
        let heads = [
            at("<h3 class='loop-area-heading'>Code</h3>"),
            at("<h3 class='loop-area-heading'>Communication</h3>"),
            at("<h3 class='loop-area-heading'>Research &amp; content</h3>"),
            at("<h3 class='loop-area-heading'>Other</h3>"),
        ];
        assert!(heads.windows(2).all(|w| w[0] < w[1]), "{heads:?}");
        assert!(heads[0] < at("data-loop='issue-loop'") && at("data-loop='issue-loop'") < heads[1]);
        assert!(heads[1] < at("data-loop='meeting-prep-loop'") && at("data-loop='meeting-prep-loop'") < heads[2]);
        assert!(heads[2] < at("data-loop='topic-loop'") && at("data-loop='topic-loop'") < heads[3]);
        assert!(heads[3] < at("data-loop='my-loop'"));
    }

    #[test]
    fn an_area_with_no_active_loop_has_no_heading() {
        let d = tempfile::tempdir().unwrap();
        let html = catalog(d.path(), json!([{"name": "issue-loop", "enabled": true}, {"name": "topic-loop", "enabled": false}]));
        assert!(html.contains("<h3 class='loop-area-heading'>Code</h3>"));
        assert!(!html.contains("<h3 class='loop-area-heading'>Research"));
    }

    #[test]
    fn an_active_row_needing_attention_has_the_dot() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("outputs/status")).unwrap();
        std::fs::write(
            d.path().join("outputs/status/rss-watch-loop.json"),
            r#"{"state": "failed", "updated_at": "2026-11-24T08:00:00+00:00"}"#,
        )
        .unwrap();
        let html = catalog(
            d.path(),
            json!([{"name": "issue-loop", "enabled": true}, {"name": "rss-watch-loop", "label": "RSS Watch", "enabled": true}]),
        );
        let row = |name: &str| {
            let at = html.find(&format!("data-loop='{name}'")).unwrap();
            html[at..at + html[at..].find("</li>").unwrap()].to_string()
        };
        assert!(row("rss-watch-loop").contains("loop-attention-dot"), "{}", row("rss-watch-loop"));
        assert!(!row("issue-loop").contains("loop-attention-dot"));
    }

    #[test]
    fn a_disabled_loop_on_all_loops_has_no_dot() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("outputs/status")).unwrap();
        std::fs::write(
            d.path().join("outputs/status/rss-watch-loop.json"),
            r#"{"state": "failed", "updated_at": "2026-11-24T08:00:00+00:00"}"#,
        )
        .unwrap();
        let html = catalog(d.path(), json!([{"name": "rss-watch-loop", "label": "RSS Watch", "enabled": false}]));
        let at = html.find("data-loop='rss-watch-loop'").expect("a disabled loop with a status stays listed");
        let row = &html[at..at + html[at..].find("</li>").unwrap()];
        assert!(!row.contains("loop-attention-dot"), "{row}");
    }
}

#[cfg(test)]
mod next_run_tests {
    use super::*;
    use crate::ui::routes::UiRequest;

    fn card(loops: Value, last_attempted: &str, now: DateTime<Utc>) -> String {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", Some(now));
        std::fs::write(d.path().join("loops.json"), loops.to_string()).unwrap();
        std::fs::write(
            d.path().join("loop_scheduler_state.json"),
            json!({"rss-watch-loop": {"last_attempted_at": last_attempted}}).to_string(),
        )
        .unwrap();
        let req = UiRequest::get("/");
        status_card(&UiCtx::new(&st, &req), "rss-watch-loop", &json!({}), None)
    }

    #[test]
    fn the_status_card_shows_the_next_scheduled_run() {
        let now = Utc.with_ymd_and_hms(2026, 12, 8, 10, 0, 0).unwrap();
        let local = now.with_timezone(&Local).naive_local();
        let last = (local - Duration::minutes(30)).format("%Y-%m-%dT%H:%M:%S").to_string();
        let hourly = json!({"frequency": "hourly", "interval_hours": 2});
        let html = card(json!([{"name": "rss-watch-loop", "enabled": true, "schedule": hourly}]), &last, now);
        let next = (local + Duration::minutes(90)).format("%Y-%m-%d %H:%M").to_string();
        assert!(html.contains("Next run"), "{html}");
        assert!(html.contains(&next), "{html}");
        assert!(html.contains("Every 2 hours"), "{html}");

        let html = card(json!([{"name": "rss-watch-loop", "enabled": false, "schedule": hourly}]), &last, now);
        assert!(html.contains("Next run") && html.contains("Paused"), "{html}");
    }
}

#[cfg(test)]
mod meeting_notes_tests {
    use super::*;
    use crate::ui::routes::UiRequest;
    use axum::http::Method;

    const KEY: &str = "cal:a:ev1:2026-01-01T10:00:00+00:00";

    fn fixture() -> (tempfile::TempDir, UiState) {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        std::fs::write(d.path().join("loops.json"), r#"[{"name": "meeting-prep-loop", "enabled": true}]"#).unwrap();
        let out = output_dir(&st, MEETING_LOOP);
        std::fs::create_dir_all(&out).unwrap();
        let start = st.now().with_timezone(&Local).fixed_offset();
        let today = local_today(&st).format("%Y-%m-%d").to_string();
        std::fs::write(
            out.join("today.json"),
            json!({"date": today, "meetings": [{"key": KEY, "title": "Sync", "start": start.to_rfc3339()}]}).to_string(),
        )
        .unwrap();
        std::fs::write(
            out.join("content.json"),
            json!([{"item_key": KEY, "label": "Sync", "data": {"brief": {"summary": "Past brief"}}}]).to_string(),
        )
        .unwrap();
        (d, st)
    }

    fn send(st: &UiState, method: Method, path: &str, body: &str) -> UiResponse {
        st.registry
            .dispatch(st, &UiRequest::new(method, path).with_body(body.to_string()))
            .unwrap()
    }

    fn page(st: &UiState, path: &str) -> String {
        String::from_utf8(send(st, Method::GET, path, "").body).unwrap()
    }

    fn save(st: &UiState, view: &str, text: &str) -> UiResponse {
        let body = format!(
            "csrf_token=tok&key={}&view={view}&text={}",
            pyfmt::quote(KEY, ""),
            pyfmt::quote(text, "")
        );
        send(st, Method::POST, "/loops/meeting-prep-loop/meeting-notes", &body)
    }

    #[test]
    fn rows_link_to_a_notes_sheet_that_reviews_markdown_and_edits_it() {
        let (_d, st) = fixture();
        let q = pyfmt::quote(KEY, "");
        let live = page(&st, "/loops/meeting-prep-loop");
        assert!(live.contains(&format!("href='/loops/meeting-prep-loop?notes={q}&amp;edit=1'")), "{live}");
        assert!(!live.contains("meeting-notes-sheet"));
        assert!(page(&st, "/loops/meeting-prep-loop?view=content").contains(&format!("?view=content&amp;notes={q}&amp;edit=1")));

        let editor = page(&st, &format!("/loops/meeting-prep-loop?notes={q}&edit=1"));
        assert!(editor.contains("aria-labelledby='meeting-notes-title' data-hold-refresh>") && editor.contains("class='meeting-notes-form'"));
        assert!(editor.contains("<h2 id='meeting-notes-title'>Sync</h2>"), "{editor}");

        let r = save(&st, "content", "**Decided** ship it\n- follow up <img src=x onerror=boom>");
        let back = r.header("Location").unwrap();
        assert!(back.starts_with(&format!("/loops/meeting-prep-loop?view=content&notes={q}&flash=")), "{back}");
        let review = page(&st, &format!("/loops/meeting-prep-loop?view=content&notes={q}"));
        assert!(review.contains("<strong>Decided</strong> ship it") && !review.contains("<img src=x"), "{review}");
        assert!(review.contains("aria-labelledby='meeting-notes-title'>") && !review.contains("class='meeting-notes-form'"));
        assert!(page(&st, "/loops/meeting-prep-loop").contains("meeting-notes-btn has-notes"));

        save(&st, "live", "Rewritten");
        let review = page(&st, &format!("/loops/meeting-prep-loop?notes={q}"));
        assert!(review.contains("Rewritten") && !review.contains("Decided"));

        let r = save(&st, "live", "");
        assert!(r.header("Location").unwrap().starts_with("/loops/meeting-prep-loop?flash="));
        assert!(!read_json_obj(&meeting_notes_path(&st)).unwrap().contains_key(KEY));
        assert!(!page(&st, "/loops/meeting-prep-loop?notes=cal:unknown").contains("meeting-notes-sheet"));
    }

    #[test]
    fn gemini_notes_become_a_link_on_the_meeting_not_a_row() {
        let (_d, st) = fixture();
        std::fs::write(
            output_dir(&st, MEETING_LOOP).join("content.json"),
            json!([{"item_key": KEY, "label": "Sync", "data": {"brief": {"summary": "Past brief"}}},
                   {"item_key": "notes:a:ev1:2026-01-01T10:00:00+00:00", "label": "Sync", "summary": "meeting notes saved",
                    "url": "https://docs.google.com/document/d/g", "data": {"label": "Sync"}}])
            .to_string(),
        )
        .unwrap();
        let html = page(&st, "/loops/meeting-prep-loop?view=content");
        assert!(html.contains("Past brief") && !html.contains("meeting notes saved"), "{html}");
        let gemini = "<a class='meeting-notes-btn meeting-gemini-btn' href='https://docs.google.com/document/d/g'";
        assert!(html.contains(gemini), "{html}");
        assert!(page(&st, "/loops/meeting-prep-loop").contains(gemini));
        assert!(page(&st, &format!("/loops/meeting-prep-loop?notes={}&edit=1", pyfmt::quote(KEY, ""))).contains(gemini));
    }

    #[test]
    fn saving_needs_csrf_and_the_meeting_prep_loop() {
        let (_d, st) = fixture();
        let body = format!("key={}&text=x", pyfmt::quote(KEY, ""));
        assert_eq!(send(&st, Method::POST, "/loops/meeting-prep-loop/meeting-notes", &body).status, 403);
        send(&st, Method::POST, "/loops/rss-watch-loop/meeting-notes", &format!("csrf_token=tok&{body}"));
        assert!(!meeting_notes_path(&st).exists());
    }
}

#[cfg(test)]
mod meeting_settings_tests {
    use super::*;
    use crate::ui::routes::UiRequest;
    use axum::http::Method;

    const PAGE: &str = "/loops/meeting-prep-loop?view=settings";

    fn fixture(accounts: Value, settings: Value) -> (tempfile::TempDir, UiState) {
        let d = tempfile::tempdir().unwrap();
        let mut st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        st.connector_store = Some(std::sync::Arc::new(loopx_core::keychain::MemoryStore::new("test")));
        std::fs::write(
            d.path().join("loops.json"),
            json!([{"name": MEETING_LOOP, "enabled": true, "entry_point": "bin.loop_plugins.calendar_prep", "settings": settings},
                   {"name": "rss-watch-loop", "enabled": true, "entry_point": "bin.loop_plugins.rss_watch"}])
            .to_string(),
        )
        .unwrap();
        std::fs::write(d.path().join("connectors.json"), accounts.to_string()).unwrap();
        std::fs::write(d.path().join("mail_oauth.json"), r#"{"google":{"client_id":"cid","client_secret":"cs"}}"#).unwrap();
        (d, st)
    }

    fn work() -> Value {
        json!([{"id": "work", "type": "google_calendar", "label": "Work", "enabled": true, "settings": {},
                "oauth_connected_at": "2026-01-01T10:00:00"}])
    }

    fn send(st: &UiState, method: Method, path: &str, body: &str) -> UiResponse {
        st.registry
            .dispatch(st, &UiRequest::new(method, path).with_body(body.to_string()))
            .unwrap()
    }

    fn page(st: &UiState) -> String {
        String::from_utf8(send(st, Method::GET, PAGE, "").body).unwrap()
    }

    fn saved(st: &UiState, body: &str) -> Value {
        send(st, Method::POST, "/loops/meeting-prep-loop/settings", &format!("csrf_token=tok&{body}"));
        get_loop(st, MEETING_LOOP).unwrap()["settings"].clone()
    }

    #[test]
    fn a_connected_calendar_can_be_tested_and_reconnected_from_the_settings() {
        let (_d, st) = fixture(work(), json!({}));
        let html = page(&st);
        for want in [
            "action='/connectors/test'",
            "action='/connectors/oauth/google/start'",
            "name='back' value='meeting-prep'",
            "Reconnect",
            "/connectors?view=add&amp;type=google_calendar&amp;id=work",
        ] {
            assert!(html.contains(want), "{want}: {html}");
        }
        assert!(!html.contains("/connectors/delete"), "{html}");
    }

    #[test]
    fn without_a_calendar_the_card_offers_to_connect_one() {
        let (_d, st) = fixture(json!([]), json!({}));
        let html = page(&st);
        assert!(html.contains("Connect a calendar") && !html.contains("action='/connectors/test'"), "{html}");
    }

    #[test]
    fn a_calendar_never_signed_in_offers_connect_not_test() {
        let mut a = work();
        a[0].as_object_mut().unwrap().remove("oauth_connected_at");
        let (_d, st) = fixture(a, json!({}));
        let html = page(&st);
        assert!(html.contains("Connect with Google") && !html.contains("action='/connectors/test'"), "{html}");
    }

    #[test]
    fn a_test_started_here_comes_back_here() {
        let (_d, st) = fixture(work(), json!({}));
        let to = |body: &str| {
            let r = send(&st, Method::POST, "/connectors/test", &format!("csrf_token=tok&id=gone{body}"));
            r.header("Location").unwrap().to_string()
        };
        assert!(to("&back=meeting-prep").starts_with(&format!("{PAGE}&flash=")));
        assert!(to("").starts_with("/connectors?flash="));
        assert!(to("&back=https://evil.example").starts_with("/connectors?flash="));
    }

    #[test]
    fn a_reconnect_started_here_remembers_where_to_return() {
        let (d, st) = fixture(work(), json!({}));
        let r = send(&st, Method::POST, "/connectors/oauth/google/start", "csrf_token=tok&id=work&back=meeting-prep");
        let url = r.header("Location").unwrap();
        assert!(url.starts_with("https://accounts.google.com/"), "{url}");
        let state = url.split("&state=").nth(1).unwrap().split('&').next().unwrap();
        let now = loopx_core::oauth::now_secs();
        let kind = loopx_core::oauth::peek_pending(&d.path().join("oauth"), state, now, true).unwrap().kind;
        assert!(conn::is_connector_kind(&kind));
        assert_eq!(conn::return_location(&kind), PAGE);
        assert_eq!(conn::return_location(conn::FORM_KIND), "/connectors");
    }

    #[test]
    fn settings_use_native_controls_and_show_the_saved_values() {
        let (_d, st) = fixture(work(), json!({"calendar_account": "old", "lead_minutes": "500", "include_solo": "Yes"}));
        let html = page(&st);
        assert!(html.contains("<option value=''>All calendars</option>"), "{html}");
        assert!(html.contains("<option value='work'>Work</option>"), "{html}");
        assert!(html.contains("<option value='old' selected>old (not available)</option>"), "{html}");
        assert!(html.contains("type='number' name='lead_minutes' id='ls-lead_minutes' min='15' max='120'"), "{html}");
        assert!(html.contains("value='120'"), "a value over the range shows what the loop uses: {html}");
        assert!(html.contains("role='switch' name='include_solo' value='yes'") && html.contains(" checked>"), "{html}");
    }

    #[test]
    fn saving_turns_the_switch_off_and_keeps_numbers_in_range() {
        let (_d, st) = fixture(work(), json!({"include_solo": "yes"}));
        let s = saved(&st, "calendar_account=work&lead_minutes=5&mail_days=&notes_window_hours=0&include_solo=no");
        assert_eq!(
            s,
            json!({"include_solo": "no", "calendar_account": "work", "lead_minutes": "15", "mail_days": "30", "notes_window_hours": "0"})
        );
        assert_eq!(saved(&st, "include_solo=no&include_solo=yes")["include_solo"], "yes");
        assert_eq!(saved(&st, "calendar_account=")["calendar_account"], "", "back to every calendar");
    }

    #[test]
    fn other_automations_have_no_calendar_card() {
        let (_d, st) = fixture(work(), json!({}));
        let html = String::from_utf8(send(&st, Method::GET, "/loops/rss-watch-loop?view=settings", "").body).unwrap();
        assert!(html.contains("connector-fields") && !html.contains("/connectors/test"), "{html}");
    }
}
