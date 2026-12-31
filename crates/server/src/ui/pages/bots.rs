//! Bots: the list, a Bot's conversation, and the sheet with its settings and what it
//! remembers. The reply itself is in `ui/bots_chat.rs`.

use super::custom_loop::{accounts, chosen_tools, source_controls, sources_of, Offer};
use super::loops_common::{aware, flash_html};
use crate::ui::bots_chat;
use crate::ui::icons::icon;
use crate::ui::nav::{bot_avatar, bot_state};
use crate::ui::pyfmt::{escape as h, quote, Form};
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use crate::ui::shell::{render_shell, ShellOpts};
use crate::ui::{assets, badge, gitlab, markdown};
use chrono::{DateTime, Local, NaiveDate};
use loopx_core::bots::{self, conversation, files, memory, Bot, BotDraft, Bots};
use loopx_core::chat::STOPPED_MESSAGE;
use loopx_core::chat_tools::{automation::connected, office};
use loopx_core::custom_loops::describe;
use loopx_core::loop_plugins::custom::custom_cli;
use serde_json::{json, Value};

#[path = "bots/routines.rs"]
mod routines;
#[path = "bots/seat.rs"]
mod seat;

/// How the chat ends its errors; a Bot with a model of its own does not use that setting.
const SWITCH_HINT: &str = "Switch CLI in Settings -> AI CLI.";

pub fn register(r: &mut Registry) {
    r.get("/bots", list);
    r.get("/bots/:id", show);
    r.get("/bots/:id/messages", messages);
    r.post("/bots/new", create);
    r.post("/bots/:id/edit", edit);
    r.post("/bots/:id/chat", chat);
    r.post("/bots/:id/model", pick_model);
    r.post("/bots/:id/stop", stop);
    r.post("/bots/:id/read", read);
    r.post("/bots/:id/reset", reset);
    r.post("/bots/:id/memory", change_memory);
    r.post("/bots/:id/card", card);
    r.post("/bots/:id/delete", delete);
    r.get("/bots/:id/files/:file", download);
    r.post("/bots/:id/files/:file/remove", remove_file);
}

pub fn href(id: &str) -> String {
    format!("/bots/{}", quote(id, ""))
}

fn settings_href(id: &str) -> String {
    format!("{}?view=settings", href(id))
}

fn page(ctx: &UiCtx, title: &str, body: &str) -> String {
    render_shell(
        ctx,
        &format!("{title} · LoopX Engineering"),
        "bots",
        &badge::default_badge(ctx),
        &format!(
            "{}<div class='bot-page'>{body}</div><script>{}</script>",
            include_str!("bots/style.html"),
            assets::text("bots_sheet.js").expect("bots_sheet.js")
        ),
        ShellOpts::default(),
    )
}

// ---- answers -------------------------------------------------------------------------

/// Whether the page's script asks, which wants JSON; a plain form gets a redirect.
fn is_fetch(ctx: &UiCtx) -> bool {
    ctx.req.header("x-requested-with") == Some("fetch")
}

fn done(ctx: &UiCtx, message: &str, to: &str) -> UiResponse {
    if is_fetch(ctx) {
        return UiResponse::json(200, &json!({"ok": true}));
    }
    UiResponse::flash_redirect(true, message, to)
}

fn refused(ctx: &UiCtx, status: u16, error: &str, to: &str) -> UiResponse {
    if is_fetch(ctx) {
        return UiResponse::json(status, &json!({"error": error}));
    }
    UiResponse::flash_redirect(false, error, to)
}

/// The Bot a request is about, or the answer when there is none.
fn asked(ctx: &UiCtx) -> Result<(Bots, Bot), UiResponse> {
    let bots = bots_chat::bots(ctx.state);
    match bots.get(ctx.param("id")) {
        Some(bot) => Ok((bots, bot)),
        None => Err(refused(ctx, 404, &ctx.t("This Bot no longer exists"), "/bots")),
    }
}

// ---- the form ------------------------------------------------------------------------

/// What the form's controls hold, as typed.
struct Values {
    name: String,
    job: String,
    sources: Vec<String>,
    budget: String,
    seat: Option<String>,
    /// Who took the seat the form asks for.
    seat_taken_by: Option<String>,
    color: Option<String>,
}

impl Values {
    fn blank(ctx: &UiCtx) -> Self {
        let asked = ctx.query();
        let asked = asked.first("seat").unwrap_or_default();
        let seat = seat::free(&bots_chat::bots(ctx.state), None).into_iter().find(|s| *s == asked);
        let name = seat.and_then(|s| office::names(&ctx.state.home_dir).get(s)?.as_str().map(String::from));
        Values {
            name: name.unwrap_or_default(),
            job: String::new(),
            sources: Vec::new(),
            budget: bots::DEFAULT_BUDGET_USD.to_string(),
            seat: seat.map(String::from),
            seat_taken_by: None,
            color: Some(unused_color(&bots_chat::bots(ctx.state).list()).into()),
        }
    }

    fn of(bot: &Bot) -> Self {
        Values {
            name: bot.name.clone(),
            job: bot.job.clone(),
            sources: sources_of(&bot.tools),
            budget: bot.budget_usd.to_string(),
            seat: bot.office_id.clone(),
            seat_taken_by: None,
            color: Some(bot.color().0.into()),
        }
    }

    /// `bot` is the one being changed.
    fn from_form(ctx: &UiCtx, form: &Form, bot: Option<&Bot>) -> Self {
        let text = |k: &str| form.first(k).unwrap_or("").replace("\r\n", "\n").trim().to_string();
        let (seat, seat_taken_by) = seat::chosen(&bots_chat::bots(ctx.state), form, bot);
        Values {
            name: text("name"),
            job: text("job"),
            sources: form.all("source").to_vec(),
            budget: text("budget_usd"),
            seat,
            seat_taken_by,
            color: form.first("color").map(String::from).or_else(|| bot?.color.clone()),
        }
    }

    /// What to say when someone took the seat. The form it goes back into has the seat
    /// the Bot has now, so the next Save is the user's answer.
    fn seat_taken(&self, ctx: &UiCtx, before: Option<&Bot>) -> Option<String> {
        let name = [("name", self.seat_taken_by.as_deref()?)];
        Some(match before {
            Some(_) => ctx.tf("{name} took that seat in the Office. Choose another one, or save again to keep this Bot where it is.", &name),
            None => ctx.tf("{name} took that seat in the Office. Save again to add this Bot without a seat.", &name),
        })
    }

    /// The Bot these values describe, or what is wrong with them. `before` is the one
    /// being changed.
    fn draft(&self, ctx: &UiCtx, before: Option<&Bot>) -> Result<BotDraft, String> {
        if let Some(taken) = self.seat_taken(ctx, before) {
            return Err(taken);
        }
        let draft = BotDraft {
            name: self.name.clone(),
            job: self.job.clone(),
            tools: chosen_tools(&self.sources, before.map_or(&[], |b| &b.tools)),
            budget_usd: self
                .budget
                .parse()
                .map_err(|_| ctx.t("The limit per reply must be a number"))?,
            office_id: self.seat.clone(),
            color: self.color.clone(),
        };
        draft.validate().map_err(|e| ctx.t(&e))?;
        let accounts = accounts(ctx);
        if let Some(tool) = draft.tools.iter().find(|t| !connected(t, &accounts)) {
            let (_, name) = describe::SOURCES.into_iter().find(|(p, _)| tool.starts_with(p)).unwrap_or(("", tool));
            let name = ctx.t(name);
            return Err(ctx.tf("{name} is not connected. Add it on the Connectors page, or turn it off here.", &[("name", &name)]));
        }
        Ok(draft)
    }
}

/// A row of the form: its name, the controls, and what to know about them.
fn row(label: &str, id: &str, controls: &str, hint: &str) -> String {
    let name = match id {
        "" => format!("<span class='bot-label'>{}</span>", h(label)),
        id => format!("<label class='bot-label' for='{id}'>{}</label>", h(label)),
    };
    format!("<div class='bot-field'>{name}{controls}<p class='bot-hint'>{}</p></div>", h(hint))
}

/// The first color none of `bots` has, or the first of all.
fn unused_color(bots: &[Bot]) -> &'static str {
    let used = |name: &str| bots.iter().any(|b| b.color().0 == name);
    let mut names = bots::COLORS.into_iter().map(|(name, _)| name);
    names.find(|name| !used(name)).unwrap_or(bots::COLORS[0].0)
}

fn color_name(ctx: &UiCtx, color: &str) -> String {
    match color {
        "violet" => ctx.t("Violet"),
        "blue" => ctx.t("Blue"),
        "teal" => ctx.t("Teal"),
        "green" => ctx.t("Green"),
        "orange" => ctx.t("Orange"),
        "red" => ctx.t("Red"),
        "magenta" => ctx.t("Magenta"),
        _ => ctx.t("Gray"),
    }
}

/// The colors to choose from; `chosen` is checked, or the first if there is no such one.
fn color_row(ctx: &UiCtx, chosen: Option<&str>) -> String {
    let known = |c: &&str| bots::COLORS.iter().any(|(name, _)| name == c);
    let chosen = chosen.filter(known).unwrap_or(bots::COLORS[0].0);
    let swatches: String = bots::COLORS
        .iter()
        .map(|(name, value)| {
            let on = if *name == chosen { " checked" } else { "" };
            let label = h(&color_name(ctx, name));
            format!(
                "<label class='bot-swatch' style='--bot-color:{value}' title='{label}'><input type='radio' name='color' value='{name}'{on}>{}<span class='bot-sr'>{label}</span></label>",
                icon("bot")
            )
        })
        .collect();
    format!("<fieldset class='bot-field bot-colors'><legend class='bot-label'>{}</legend><div>{swatches}</div></fieldset>", h(&ctx.t("Color")))
}

fn selected_cli(ctx: &UiCtx) -> String {
    loopx_core::ai_cli_config::get_selected_cli(&ctx.state.ai_cli_config_path())
}

/// `bot` is the one being changed; a new one takes the seat it was opened for.
fn form_html(ctx: &UiCtx, v: &Values, action: &str, bot: Option<&Bot>) -> String {
    let (hidden_seat, seat_row) = match (bot, &v.seat) {
        (Some(bot), seat) => (String::new(), seat::row(ctx, bot, seat.as_deref())),
        (None, Some(seat)) => (hidden("seat", seat), String::new()),
        (None, None) => Default::default(),
    };
    let limit = if custom_cli(&selected_cli(ctx)) == "codex" {
        ctx.t("Codex does not report its cost, so only the time limit of 5 minutes applies.")
    } else {
        ctx.t("The most one reply may cost. It also stops after 5 minutes.")
    };
    format!(
        "<form method='post' action='{}' class='bot-form'>{}{hidden_seat}{}{}{}{}{}{seat_row}<div class='bot-form-foot'><button type='submit' class='btn btn-primary'>{}</button></div></form>",
        h(action),
        ctx.csrf_input(),
        row(
            &ctx.t("Name"),
            "bot-name",
            &format!("<input type='text' id='bot-name' name='name' value='{}' maxlength='{}' required autocomplete='off'>", h(&v.name), bots::MAX_NAME_CHARS),
            "",
        ),
        color_row(ctx, v.color.as_deref()),
        row(
            &ctx.t("Job"),
            "bot-job",
            &format!(
                "<textarea id='bot-job' name='job' rows='6' maxlength='{}' required placeholder='{}'>{}</textarea>",
                bots::MAX_JOB_CHARS,
                h(&ctx.t("Watch my GitLab issues and tell me which ones are stuck.")),
                h(&v.job)
            ),
            &ctx.t("Write it as you would to a new colleague. It can read and answer; it cannot post, send or change anything."),
        ),
        row(
            &ctx.t("Can read"),
            "",
            &source_controls(ctx, &v.sources, &accounts(ctx), &Offer::Bot),
            &ctx.t("After it reads something private it cannot search the web until you start a new conversation."),
        ),
        row(
            &ctx.t("Limit per reply"),
            "bot-budget",
            &format!(
                "<span class='bot-money'>$ <input type='number' id='bot-budget' name='budget_usd' value='{}' min='{}' max='{}' step='0.05' required></span>",
                h(&v.budget),
                bots::MIN_BUDGET_USD,
                bots::MAX_BUDGET_USD
            ),
            &limit,
        ),
        h(&ctx.t("Save")),
    )
}

/// The right-hand sheet; `back` is the page under it, `opener` the link there that
/// opens it. `bots_sheet.js` keeps the focus in it.
fn sheet(ctx: &UiCtx, title: &str, back: &str, opener: &str, error: Option<&str>, body: &str) -> String {
    let close = h(&ctx.t("Close"));
    let back = h(back);
    format!(
        "<a class='ny-sheet-backdrop' href='{back}' aria-label='{close}' tabindex='-1'></a>\
<aside class='ny-sheet bot-sheet' role='dialog' aria-modal='true' aria-labelledby='bot-sheet-title' tabindex='-1' data-back='{back}' data-opener='{}'>\
<header class='ny-sheet-head'><div><h2 id='bot-sheet-title'>{}</h2></div>\
<a class='ny-sheet-close' href='{back}' title='{close}' aria-label='{close}'>{}</a></header>{}{body}</aside>",
        h(opener),
        h(title),
        icon("close"),
        flash_html(error, false),
    )
}

// ---- what it remembers -----------------------------------------------------------------

/// A change to the memory that failed.
struct Failed<'a> {
    error: &'a str,
    /// The entry's id, or "" for a new one.
    id: &'a str,
    /// What was typed, for an entry to add or edit.
    text: Option<&'a str>,
}

/// Why the memory file cannot be read, if so.
fn memory_problem(ctx: &UiCtx, bots: &Bots, bot: &Bot) -> Option<String> {
    memory::check(bots, &bot.id).err().map(|e| memory_error(ctx, &e))
}

/// Core's error for an id it does not have.
const NO_LONGER_THERE: &str = "That memory is no longer there";

/// What to tell the user about an error of core's `memory`.
fn memory_error(ctx: &UiCtx, error: &str) -> String {
    if error == NO_LONGER_THERE {
        return ctx.t("This action expired or was already handled.");
    }
    match error.strip_prefix("Cannot read ") {
        Some(why) => ctx.tf("Its memory cannot be read: {problem}", &[("problem", why)]),
        None => ctx.t(error),
    }
}

fn hidden(name: &str, value: &str) -> String {
    format!("<input type='hidden' name='{name}' value='{}'>", h(value))
}

fn memory_action(bot: &Bot) -> String {
    h(&format!("{}/memory", href(&bot.id)))
}

fn memory_box(id: &str, label: &str, text: &str) -> String {
    format!(
        "<textarea id='{0}' name='text' class='bot-memory-text' rows='2' maxlength='{1}' required aria-label='{2}' placeholder='{2}'>{3}</textarea>",
        h(id),
        memory::MAX_TEXT_CHARS,
        h(label),
        h(text)
    )
}

/// The Memory section of Settings, which its script draws again alone.
fn memories_html(ctx: &UiCtx, bots: &Bots, bot: &Bot, failed: Option<&Failed>) -> String {
    let title = format!("<h3 id='bot-memory-title' tabindex='-1'>{}</h3>", h(&ctx.t("Memory")));
    let section = |body: &str| {
        format!("<section class='bot-section' aria-labelledby='bot-memory-title' data-bot-memories>{title}{body}</section>")
    };
    let alert = |error: &str| format!("<div role='alert'>{}</div>", flash_html(Some(error), false));
    if let Some(problem) = memory_problem(ctx, bots, bot) {
        return section(&alert(&problem));
    }
    let error = failed.map_or_else(String::new, |f| alert(f.error));
    let typed = |id: &str| failed.filter(|f| f.id == id).and_then(|f| f.text);
    let (action, csrf) = (memory_action(bot), ctx.csrf_input());
    let kept: String = memory::list(bots, &bot.id)
        .iter()
        .map(|m| {
            let typed = typed(&m.id);
            format!(
                "<li><details class='bot-memory'{}><summary><span class='bot-memory-line'>{}</span><span class='bot-memory-edit'>{}</span></summary>\
<form method='post' action='{action}' class='bot-memory-form'>{csrf}{}{}\
<div class='bot-buttons'><button name='action' value='edit' class='btn btn-primary'>{}</button>\
<button name='action' value='remove' class='btn btn-neutral' formnovalidate>{}</button>\
<a class='btn btn-neutral' href='{}' data-bot-cancel>{}</a></div></form></details></li>",
                if typed.is_some() { " open" } else { "" },
                h(&m.text),
                h(&ctx.t("Edit")),
                hidden("id", &m.id),
                memory_box(&format!("bot-memory-{}", m.id), &ctx.t("Memory"), typed.unwrap_or(&m.text)),
                h(&ctx.t("Save")),
                h(&ctx.t("Delete")),
                h(&settings_href(&bot.id)),
                h(&ctx.t("Cancel")),
            )
        })
        .collect();
    let kept = if kept.is_empty() {
        format!("<p class='bot-hint'>{}</p>", h(&ctx.t("Nothing yet. It adds what you tell it to remember, and you can add things here.")))
    } else {
        format!("<ul class='bot-items'>{kept}</ul>")
    };
    // One whose chip went away with its conversation can still be decided here.
    let waiting: String = memory::waiting(bots, &bot.id).iter().map(|m| waiting_html(ctx, bot, &m.id, &m.text, "settings")).collect();
    section(&format!(
        "{error}{waiting}{kept}<form method='post' action='{action}' class='bot-memory-form'>{csrf}{}<div class='bot-buttons'><button name='action' value='add' class='btn btn-neutral'>{}</button></div></form>",
        memory_box("bot-memory-new", &ctx.t("Something to remember"), typed("").unwrap_or_default()),
        h(&ctx.t("Add")),
    ))
}

/// A memory that waits: its exact text, whole, and the two answers.
fn waiting_html(ctx: &UiCtx, bot: &Bot, id: &str, text: &str, back: &str) -> String {
    let buttons = format!(
        "<button name='action' value='keep' class='btn btn-primary'>{}</button><button name='action' value='discard' class='btn btn-neutral'>{}</button>",
        h(&ctx.t("Keep")),
        h(&ctx.t("Discard"))
    );
    chip(ctx, bot, &ctx.t("Remember this?"), text, &[("id", id), ("back", back)], &buttons)
}

/// A memory in the conversation. Without `buttons` there is nothing left to do.
fn chip(ctx: &UiCtx, bot: &Bot, title: &str, text: &str, fields: &[(&str, &str)], buttons: &str) -> String {
    let text = if text.is_empty() { String::new() } else { format!("<p class='bot-chip-text'>{}</p>", h(text)) };
    let form = if buttons.is_empty() {
        String::new()
    } else {
        let fields: String = fields.iter().map(|(k, v)| hidden(k, v)).collect();
        format!(
            "<form method='post' action='{}' class='bot-chip-form bot-buttons' data-bot-memory>{}{fields}{buttons}</form>",
            memory_action(bot),
            ctx.csrf_input()
        )
    };
    format!("<div class='bot-chip'>{}<div class='bot-chip-body'><strong>{}</strong>{text}</div>{form}</div>", icon("lightbulb"), h(title))
}

/// What the message that marks a memory shows now, whatever became of it since;
/// `None` for the entries when they cannot be read.
fn memory_chip(ctx: &UiCtx, bot: &Bot, tool: &Value, entries: Option<&(Vec<memory::Entry>, Vec<memory::Entry>)>) -> String {
    let Some((kept, waiting)) = entries else {
        return chip(ctx, bot, &ctx.t("Its memory cannot be read"), "", &[], "");
    };
    let undo = format!("<button name='action' value='{{}}' class='btn btn-neutral'>{}</button>", h(&ctx.t("Undo")));
    if tool["name"] == conversation::MEMORY_FORGOTTEN {
        let text = tool["text"].as_str().unwrap_or_default();
        let back = text.is_empty() || kept.iter().any(|m| m.text == text);
        let undo = if back { String::new() } else { undo.replace("{}", "add") };
        let title = if back && !text.is_empty() { ctx.t("Forgot, then remembered again") } else { ctx.t("Forgot") };
        return chip(ctx, bot, &title, text, &[("undo", "1"), ("text", text), ("back", "chat")], &undo);
    }
    let id = tool["memory_id"].as_str().unwrap_or_default();
    if let Some(m) = waiting.iter().find(|m| m.id == id) {
        return waiting_html(ctx, bot, id, &m.text, "chat");
    }
    match kept.iter().find(|m| m.id == id) {
        Some(m) => chip(ctx, bot, &ctx.t("Remembered"), &m.text, &[("id", id), ("back", "chat")], &undo.replace("{}", "remove")),
        None => chip(ctx, bot, &ctx.t("Not in memory"), "", &[], ""),
    }
}

// ---- the conversation ------------------------------------------------------------------

fn day_label(ctx: &UiCtx, day: NaiveDate, today: NaiveDate) -> String {
    match (today - day).num_days() {
        0 => ctx.t("Today"),
        1 => ctx.t("Yesterday"),
        _ => day.format("%Y-%m-%d").to_string(),
    }
}

/// The text of `message`. LoopX's own sentence about a routine is stored in English and
/// translated here.
fn text_of(ctx: &UiCtx, message: &Value) -> String {
    let text = message["text"].as_str().unwrap_or_default();
    let own = conversation::routine_result(message).is_some() && loopx_core::bots::routines::SENTENCES.contains(&text);
    if own { ctx.t(text) } else { text.into() }
}

/// The files the user sent with `message`, to download.
fn sent_files_html(ctx: &UiCtx, bot: &Bot, message: &Value) -> String {
    let one = |f: &Value| {
        let field = |k: &str| f[k].as_str().unwrap_or_default();
        format!(
            "<li><a class='bot-file' href='{}' title='{}' download>{}<span class='bot-file-lines'><span class='bot-file-name'>{}</span><span class='bot-file-about'>{}</span></span></a></li>",
            h(&format!("{}/files/{}", href(&bot.id), quote(field("id"), ""))),
            h(&ctx.t("Download")),
            icon("description"),
            h(field("file")),
            h(&bots_chat::size_label(f["size"].as_u64().unwrap_or_default()))
        )
    };
    let files: String = conversation::attached(message).into_iter().map(one).collect();
    if files.is_empty() { files } else { format!("<ul class='bot-files'>{files}</ul>") }
}

/// One message: the user's, the Bot's or a routine's result.
/// `more` goes under its text.
fn message_html(ctx: &UiCtx, bot: &Bot, m: &Value, time: &str, prefixes: &markdown::GitlabPrefixes, more: &str) -> String {
    let body = format!("<div class='bot-text markdown'>{}</div>", markdown::render_markdown(&text_of(ctx, m), prefixes));
    let who = |name: &str| format!("<div class='bot-meta'>{name}<time>{time}</time></div>");
    if m["from"] == "user" {
        let body = if m["text"] == "" { String::new() } else { body };
        let you = who(&format!("<span class='bot-sr'>{}</span>", h(&ctx.t("You"))));
        return format!("<li class='bot-msg is-user'>{you}{}{body}</li>", sent_files_html(ctx, bot, m));
    }
    let tools: Vec<&Value> = m["tools"].as_array().into_iter().flatten().collect();
    let mut name = format!("<strong>{}</strong>", h(&bot.name));
    if let Some(routine) = conversation::routine_result(m) {
        let ok = routine["ok"] != json!(false);
        name += &format!(
            "<span class='bot-routine{}'>{}{}</span>",
            if ok { "" } else { " is-failed" },
            icon(if ok { "schedule" } else { "error" }),
            h(&format!("{}: {}", if ok { ctx.t("Routine") } else { ctx.t("Routine failed") }, routine["label"].as_str().unwrap_or_default()))
        );
    }
    // What it remembered has a line of its own, and a routine it proposes its card.
    let used: Vec<&Value> = tools
        .into_iter()
        .filter(|t| !t["name"].as_str().is_some_and(|n| n.starts_with("memory.") || n.starts_with("routine.")))
        .collect();
    let chips = super::chat::tool_chips_html(ctx.state, ctx.lang, Some(&json!(used)), None);
    format!("<li class='bot-msg is-bot'>{}<div class='bot-said'>{}{chips}{body}{more}</div></li>", bot_avatar(bot), who(&name))
}

/// The routine of which `message` says that it failed.
fn failed_routine(message: &Value) -> Option<&str> {
    let result = conversation::routine_result(message).filter(|r| r["ok"] == false)?;
    result["routine"].as_str()
}

/// The messages as rows, each with the earlier ones it holds. In a stretch with
/// nothing but failures each routine has one row, its latest, as in the Bot's prompt.
fn folded<'a>(messages: &[&'a Value]) -> Vec<(&'a Value, Vec<&'a Value>)> {
    let mut rows = Vec::new();
    for stretch in messages.chunk_by(|a, b| failed_routine(a).is_some() && failed_routine(b).is_some()) {
        for (i, m) in stretch.iter().enumerate() {
            let same = |other: &&&Value| failed_routine(other) == failed_routine(m);
            if !stretch[i + 1..].iter().any(|later| same(&later)) {
                rows.push((*m, stretch[..i].iter().filter(same).copied().collect()));
            }
        }
    }
    rows
}

/// The failures of a routine before its latest, which came on `latest`, closed.
fn earlier_html(ctx: &UiCtx, earlier: &[&Value], latest: Option<NaiveDate>, prefixes: &markdown::GitlabPrefixes) -> String {
    let Some(first) = earlier.first() else {
        return String::new();
    };
    let today = ctx.state.now().with_timezone(&Local).date_naive();
    let mut last_day = latest;
    let mut rows = String::new();
    for m in earlier {
        let at = local_time(m);
        let day = at.map(|t| t.date_naive());
        if let Some(d) = day.filter(|_| day != last_day) {
            rows += &format!("<li class='bot-day'>{}</li>", h(&day_label(ctx, d, today)));
            last_day = day;
        }
        rows += &format!(
            "<li><time>{}</time><div class='bot-text markdown'>{}</div></li>",
            at.map(|t| t.format("%H:%M").to_string()).unwrap_or_default(),
            markdown::render_markdown(&text_of(ctx, m), prefixes)
        );
    }
    let title = match earlier.len() {
        1 => ctx.t("1 earlier failure"),
        n => ctx.tf("{n} earlier failures", &[("n", &n.to_string())]),
    };
    // The first one stays the first, so the page finds an open row again by it.
    let key = format!("{} {}", failed_routine(first).unwrap_or_default(), first["timestamp"].as_str().unwrap_or_default());
    format!("<details class='bot-earlier' data-bot-fold='{}'><summary>{}</summary><ol>{rows}</ol></details>", h(&key), h(&title))
}

fn local_time(message: &Value) -> Option<DateTime<Local>> {
    message["timestamp"].as_str().and_then(aware).map(|t| t.with_timezone(&Local))
}

/// The messages, and how the reply stands. Its root says it to the page's script.
fn thread_html(ctx: &UiCtx, bots: &Bots, bot: &Bot) -> String {
    // First how it stands: a reply that ends in between is then only drawn again.
    let key = bots_chat::running(&bot.id);
    let busy = key.is_some() || conversation::is_busy(bots, &bot.id);
    let messages = conversation::store(bots, &bot.id).read_messages();
    let readable = memory_problem(ctx, bots, bot).is_none();
    let entries = readable.then(|| (memory::list(bots, &bot.id), memory::waiting(bots, &bot.id)));
    let prefixes = gitlab::issue_url_prefixes(ctx.state);
    let today = ctx.state.now().with_timezone(&Local).date_naive();

    let mut rows = String::new();
    let mut last_day = None;
    let cards = routines::Cards::of(ctx, bot, &messages);
    let visible: Vec<&Value> = messages.iter().filter(|m| !routines::is_note(m)).collect();
    for (m, earlier) in folded(&visible) {
        let at = local_time(m);
        let day = at.map(|t| t.date_naive());
        if let Some(d) = day.filter(|_| day != last_day) {
            rows += &format!("<li class='bot-day'>{}</li>", h(&day_label(ctx, d, today)));
            last_day = day;
        }
        let marks = [conversation::MEMORY_SAVED, conversation::MEMORY_FORGOTTEN];
        let memory = bots_chat::own_tool(m, &marks, &["memory_id"]).filter(|_| m["text"] == "");
        rows += &match memory {
            Some(tool) => format!("<li class='bot-msg is-memory'>{}</li>", memory_chip(ctx, bot, tool, entries.as_ref())),
            None => {
                let time = at.map(|t| t.format("%H:%M").to_string()).unwrap_or_default();
                let more = cards.html(ctx, bot, m) + &earlier_html(ctx, &earlier, day, &prefixes);
                message_html(ctx, bot, m, &time, &prefixes, &more)
            }
        };
    }
    if busy && key.is_none() {
        // Another process writes it, so there is nothing to stream.
        rows += &format!(
            "<li class='bot-msg is-bot'>{}<div class='bot-said'><p class='bot-working'><span class='md-spinner md-spinner-pill' aria-hidden='true'></span>{}</p></div></li>",
            bot_avatar(bot),
            h(&ctx.t("Replying"))
        );
    } else if let Some(message) = bots_chat::unanswered(&messages).filter(|_| !busy) {
        rows += &failure_html(ctx, bot, message);
    }
    let body = if rows.is_empty() && !busy {
        format!(
            "<div class='bot-start'>{}<p>{}</p></div>",
            bot_avatar(bot),
            h(&ctx.tf("Ask {name} something about its job, or tell it something to remember.", &[("name", &bot.name)]))
        )
    } else {
        format!("<ol class='bot-messages'>{rows}</ol>")
    };
    let last = messages.iter().filter_map(|m| aware(m["timestamp"].as_str()?)).max();
    let glance = bots_chat::glance(bots, bot);
    format!(
        "<div class='bot-thread-body' data-state='{}'{}{}{}{}>{body}</div>",
        h(&bot_state(ctx, &glance)),
        last.map_or_else(String::new, |t| format!(" data-last='{}'", h(&t.to_rfc3339()))),
        if glance.unread { " data-unread" } else { "" },
        if busy { " data-busy" } else { "" },
        key.map_or_else(String::new, |k| format!(" data-reply-key='{}'", h(&k))),
    )
}

/// Why the user's last message has no answer, and a way to send it again.
fn failure_html(ctx: &UiCtx, bot: &Bot, message: &Value) -> String {
    let text = message["text"].as_str().unwrap_or_default();
    let files: String = bots_chat::file_ids(message).iter().map(|id| hidden("file", id)).collect();
    let failure = bots_chat::failure(&bot.id);
    let (kind, sign, mut why) = match failure.as_ref().map(|f| f.why.as_str()) {
        Some(STOPPED_MESSAGE) => ("is-stopped", "stop", ctx.t("You stopped this reply.")),
        Some(error) => ("is-failed", "error", ctx.t(error)),
        None => ("is-stopped", "stop", ctx.t("This message has no reply.")),
    };
    if bot.model.is_some() {
        if let Some(said) = why.strip_suffix(SWITCH_HINT) {
            why = format!("{said}{}", ctx.t("Pick another model below."));
        }
    }
    let dropped = match failure.map_or(0, |f| f.dropped) {
        0 => None,
        1 => Some(ctx.t("The routine it proposed was dropped.")),
        _ => Some(ctx.t("The routines it proposed were dropped.")),
    };
    if let Some(dropped) = dropped {
        // Some reasons, such as the CLI's own words, have no full stop.
        if !why.ends_with(['.', '!', '?', '…', '。', '！', '？']) {
            why.extend(dropped.chars().last());
        }
        let space = if why.ends_with(['。', '！', '？']) { "" } else { " " };
        why = format!("{why}{space}{dropped}");
    }
    format!(
        "<li class='bot-msg is-failure {kind}' role='status'>{}<p>{}</p><form method='post' action='{}/chat' class='bot-buttons' data-bot-retry='{}'>{}{}<button class='btn btn-neutral'>{}</button></form></li>",
        icon(sign),
        h(&why),
        h(&href(&bot.id)),
        h(text),
        ctx.csrf_input(),
        hidden("text", text) + &files,
        h(&ctx.t("Try again")),
    )
}

/// Which CLI answers when it is not the one the user chose, or has no cost limit.
fn cli_note(ctx: &UiCtx, bot: &Bot) -> String {
    let cli = bot.model.as_ref().map_or_else(|| selected_cli(ctx), |m| m.cli.clone());
    let note = if custom_cli(&cli) != cli {
        let name = loopx_core::chat::chat_cli_name(&cli);
        ctx.tf("Claude answers here: {cli} cannot be limited to reading.", &[("cli", name)])
    } else if cli == "codex" {
        ctx.t("Codex does not report its cost, so only the time limit of 5 minutes applies.")
    } else {
        return String::new();
    };
    format!("<p class='bot-note'>{}</p>", h(&note))
}

/// The models `bot` can answer with as `(CLI, its models as (value, label))`.
fn models(ctx: &UiCtx, bot: &Bot) -> Vec<(&'static str, Vec<(String, String)>)> {
    let installed = |cli: &&str| match &ctx.state.bot_clis {
        Some(clis) => clis.contains(cli),
        None => !ctx.state.spawn_processes || loopx_core::runner_util::agent_installed(cli),
    };
    let mut groups = Vec::new();
    for cli in ["claude", "codex"] {
        let mut names = match installed(&cli) {
            true => loopx_core::models::chat_choices(cli, &ctx.state.user_home),
            false => Vec::new(),
        };
        // What it answers with is always shown, also when it is no longer offered.
        if let Some(m) = bot.model.as_ref().filter(|m| m.cli == cli) {
            if !names.iter().any(|(name, _)| *name == m.name) {
                names.push((m.name.clone(), m.name.clone()));
            }
        }
        if !names.is_empty() {
            let values = names.into_iter().map(|(name, label)| (format!("{cli}/{name}"), label));
            groups.push((cli, values.collect()));
        }
    }
    groups
}

fn model_picker_html(ctx: &UiCtx, bot: &Bot) -> String {
    let now = bot.model.as_ref().map(|m| format!("{}/{}", m.cli, m.name)).unwrap_or_default();
    let option = |value: &str, label: &str| {
        let on = if value == now { " selected" } else { "" };
        format!("<option value='{}'{on}>{}</option>", h(value), h(label))
    };
    let groups: String = models(ctx, bot)
        .iter()
        .map(|(cli, models)| {
            let options: String = models.iter().map(|(value, label)| option(value, label)).collect();
            format!("<optgroup label='{}'>{options}</optgroup>", h(loopx_core::chat::chat_cli_name(cli)))
        })
        .collect();
    format!(
        "<span class='bot-model'><select data-bot-model autocomplete='off' title='{0}' aria-label='{0}'>{1}{groups}</select>{2}</span>",
        h(&ctx.t("Model")),
        option("", &ctx.t("Default")),
        icon("unfold_more"),
    )
}

/// The chips of the message that is being written; `bots_files.js` fills them.
fn attachments_html(ctx: &UiCtx, bot: &Bot) -> String {
    let bots = bots_chat::bots(ctx.state);
    let words = json!({
        "reading": ctx.t("Reading…"),
        "cut": ctx.t("Only the beginning can be read"),
        "remove": ctx.t("Remove {name}"),
        "pasted": ctx.t("Pasted image"),
        "failed": ctx.t("Something went wrong - try again."),
        "tooLarge": ctx.t(files::TOO_LARGE),
        "tooMany": ctx.t(files::TOO_MANY),
        "max": files::MAX_PER_MESSAGE,
        "maxBytes": files::MAX_BYTES,
    });
    format!(
        "<ul class='bot-files' data-bot-files data-words='{}' data-unsent='{}'{} hidden></ul><p class='bot-files-note' data-bot-files-note hidden>{}</p><input type='file' multiple hidden data-bot-file-input>",
        h(&words.to_string()),
        files::unsent(&bots, &bot.id).join(" "),
        if conversation::is_private(&bots, &bot.id) { " data-private" } else { "" },
        h(&ctx.t("Files are private: the Bot cannot search the web until you start a new conversation.")),
    )
}

fn composer_html(ctx: &UiCtx, bot: &Bot) -> String {
    let ask = h(&ctx.tf("Message {name}", &[("name", &bot.name)]));
    format!(
        "<form method='post' action='{0}/chat' class='bot-composer' data-bot-composer>{1}{10}\
<textarea name='text' rows='1' placeholder='{ask}' aria-label='{ask}'></textarea><div class='bot-bar'><button type='button' class='bot-tool bot-attach' data-bot-attach title='{11}' aria-label='{11}'>{12}</button>{7}\
<button type='button' class='bot-tool' data-voice-input aria-pressed='false' title='{8}' aria-label='{8}'>{9}</button>\
<button type='submit' class='bot-send' title='{2}' aria-label='{2}'>{3}</button>\
<button type='button' class='bot-send bot-stop' title='{4}' aria-label='{4}' data-bot-stop hidden>{5}</button></div></form><div data-bot-note>{6}</div>",
        h(&href(&bot.id)),
        ctx.csrf_input(),
        h(&ctx.t("Send")),
        icon("arrow_upward"),
        h(&ctx.t("Stop")),
        icon("stop"),
        cli_note(ctx, bot),
        model_picker_html(ctx, bot),
        h(&ctx.t("Dictate")),
        icon("mic"),
        attachments_html(ctx, bot),
        h(&ctx.t("Attach files")),
        icon("attach_file"),
    )
}

/// A Bot's page. `sheet` is over it.
fn bot_page(ctx: &UiCtx, bots: &Bots, bot: &Bot, sheet: &str) -> UiResponse {
    let thread = thread_html(ctx, bots, bot);
    let words = json!({
        "thinking": ctx.t("Thinking…"),
        "stopping": ctx.t("Stopping…"),
        "failed": ctx.t("Something went wrong - try again."),
        "remember": ctx.t("Saving to memory"),
        "forget": ctx.t("Removing from memory"),
        "propose": ctx.t("Proposing a routine"),
    });
    let confirm = ctx.tf(
        "Delete this conversation? Its messages cannot be restored. {name} keeps its memory.",
        &[("name", &bot.name)],
    );
    let url = h(&href(&bot.id));
    let body = format!(
        "<div class='bot-chat' data-bot='{url}' data-words='{}'><header class='bot-head'>{}<div class='bot-title'><h1>{}</h1><p>{}</p></div>\
<div class='bot-actions'><form method='post' action='{url}/reset'>{}<button type='submit' class='btn btn-neutral' data-confirm='{}'>{}</button></form>\
<a class='btn btn-neutral' href='{}'>{}</a></div></header>\
<div class='bot-thread' tabindex='-1' data-bot-thread>{thread}</div>\
<div class='bot-msg is-bot bot-live' data-bot-live hidden>{}<div class='bot-said'><div class='bot-meta'><strong>{}</strong></div><p class='bot-working'><span class='md-spinner md-spinner-pill' aria-hidden='true'></span><span role='status' data-bot-status></span></p><div class='bot-text bot-stream message-text' data-bot-stream></div></div></div>\
<div class='bot-dock'>{}</div><div class='bot-drop' data-bot-drop hidden>{}<span>{}</span></div></div>{sheet}<script>{}</script><script>{}</script>",
        h(&words.to_string()),
        bot_avatar(bot),
        h(&bot.name),
        h(&bot.job),
        ctx.csrf_input(),
        h(&confirm),
        h(&ctx.t("New conversation")),
        h(&settings_href(&bot.id)),
        h(&ctx.t("Settings")),
        bot_avatar(bot),
        h(&bot.name),
        composer_html(ctx, bot),
        icon("attach_file"),
        h(&ctx.t("Drop files to attach them")),
        assets::text("bots_files.js").expect("bots_files.js"),
        assets::text("bots.js").expect("bots.js"),
    );
    UiResponse::html(page(ctx, &bot.name, &body))
}

fn settings_sheet(ctx: &UiCtx, bots: &Bots, bot: &Bot, v: &Values, failed: Option<&Failed>, error: Option<&str>) -> String {
    let url = href(&bot.id);
    let its = loopx_core::bots::routines::of(&routines::store(ctx), &bot.id);
    let body = format!(
        "{}{}{}{}",
        form_html(ctx, v, &format!("{url}/edit"), Some(bot)),
        memories_html(ctx, bots, bot, failed),
        routines::section(ctx, bot, &its),
        delete_html(ctx, bot, &its)
    );
    sheet(ctx, &ctx.t("Settings"), &url, &settings_href(&bot.id), error, &body)
}

/// The last section of Settings; the question names all that goes with the Bot.
fn delete_html(ctx: &UiCtx, bot: &Bot, its: &[Value]) -> String {
    let question = if its.is_empty() {
        ctx.tf("Delete {name}? Its conversation and memory are deleted too. This cannot be undone.", &[("name", &bot.name)])
    } else {
        ctx.tf(
            "Delete {name}? Its conversation and memory are deleted too, and so are its routines: {routines}. This cannot be undone.",
            &[("name", &bot.name), ("routines", &routines::names(its))],
        )
    };
    let title = h(&ctx.t("Delete Bot"));
    format!(
        "<section class='bot-section' aria-labelledby='bot-delete-title'><h3 id='bot-delete-title'>{title}</h3><p class='bot-hint'>{}</p>\
<form method='post' action='{}/delete' class='bot-form-foot'>{}<button type='submit' class='btn btn-warning' data-confirm='{}'>{} {title}</button></form></section>",
        h(&ctx.t("Removes it with its conversation, memory and routines. This cannot be undone.")),
        h(&href(&bot.id)),
        ctx.csrf_input(),
        h(&question),
        icon("delete"),
    )
}

fn show(ctx: &UiCtx) -> UiResponse {
    let bots = bots_chat::bots(ctx.state);
    let Some(bot) = bots.get(ctx.param("id")) else {
        let body = format!(
            "<div class='card bot-none'><h1>{}</h1><p>{}</p><a class='btn btn-neutral' href='/bots'>{}</a></div>",
            h(&ctx.t("This Bot no longer exists")),
            h(&ctx.t("It may have been deleted.")),
            h(&ctx.t("All Bots"))
        );
        let mut answer = UiResponse::html(page(ctx, "Bots", &body));
        answer.status = 404;
        return answer;
    };
    let query = ctx.query();
    if let Some(card) = query.first("card") {
        return match routines::requested_sheet(ctx, &bot, card) {
            Some(sheet) => bot_page(ctx, &bots, &bot, &sheet),
            None => routines::used(ctx, &bot),
        };
    }
    let sheet = match query.first("view") {
        Some("settings") => settings_sheet(ctx, &bots, &bot, &Values::of(&bot), None, None),
        _ => String::new(),
    };
    bot_page(ctx, &bots, &bot, &sheet)
}

/// The conversation alone, which the open page asks for while it is visible. It
/// marks nothing as read: only the page knows what it has drawn ([`read`]).
fn messages(ctx: &UiCtx) -> UiResponse {
    let bots = bots_chat::bots(ctx.state);
    let Some(bot) = bots.get(ctx.param("id")) else {
        return UiResponse::not_found(ctx.lang);
    };
    UiResponse::html(thread_html(ctx, &bots, &bot))
}

fn list_page(ctx: &UiCtx, sheet: &str) -> UiResponse {
    let bots = bots_chat::bots(ctx.state);
    let new = format!("<a class='btn btn-primary bot-new' href='/bots?new=1'>{} {}</a>", icon("add"), h(&ctx.t("New Bot")));
    let rows: String = bots
        .list()
        .iter()
        .map(|bot| {
            let glance = bots_chat::glance(&bots, bot);
            let dot = if glance.unread {
                format!("<span class='bot-dot' role='img' aria-label='{}'></span>", h(&ctx.t("New result")))
            } else {
                String::new()
            };
            format!(
                "<a class='bot-row' href='{}'>{}<span class='bot-row-name'><strong>{}</strong><small>{}</small></span><span class='bot-row-state'>{}</span>{dot}</a>",
                h(&href(&bot.id)),
                bot_avatar(bot),
                h(&bot.name),
                h(&bot.job),
                h(&bot_state(ctx, &glance)),
            )
        })
        .collect();
    let body = if rows.is_empty() {
        format!(
            "<div class='card bot-none'>{}<h1>{}</h1><p>{}</p>{new}</div>",
            icon("bot"),
            h(&ctx.t("No Bots yet")),
            h(&ctx.t("A Bot is a teammate with a name, a job and its own memory. It reads what you let it and answers you here."))
        )
    } else {
        format!("<div class='bot-list-head'><h1>{}</h1>{new}</div><div class='card bot-list'>{rows}</div>", h(&ctx.t("All Bots")))
    };
    UiResponse::html(page(ctx, "Bots", &format!("{body}{sheet}")))
}

fn new_sheet(ctx: &UiCtx, v: &Values, error: Option<&str>) -> String {
    sheet(ctx, &ctx.t("New Bot"), "/bots", "/bots?new=1", error, &form_html(ctx, v, "/bots/new", None))
}

fn list(ctx: &UiCtx) -> UiResponse {
    let sheet = match ctx.query().first("new") {
        Some("1") => new_sheet(ctx, &Values::blank(ctx), None),
        _ => String::new(),
    };
    list_page(ctx, &sheet)
}

// ---- changes ---------------------------------------------------------------------------

/// Gives what the form says to `save`; or else back what it holds, and what is wrong.
/// `before` is the Bot being changed.
fn save_form(ctx: &UiCtx, before: Option<&Bot>, save: impl FnOnce(&BotDraft) -> Result<Bot, String>) -> Result<Bot, (Box<Values>, String)> {
    let form = ctx.form();
    let values = Values::from_form(ctx, &form, before);
    let draft = match values.draft(ctx, before) {
        Ok(draft) => draft,
        Err(e) => return Err((Box::new(values), e)),
    };
    save(&draft).map_err(|e| {
        // Someone may have sat down since the values were read.
        let now = Values::from_form(ctx, &form, before);
        match now.seat_taken(ctx, before) {
            Some(taken) => (Box::new(now), taken),
            None => (Box::new(values), ctx.t(&e)),
        }
    })
}

fn create(ctx: &UiCtx) -> UiResponse {
    match save_form(ctx, None, |draft| bots_chat::bots(ctx.state).create(draft, ctx.state.now())) {
        Ok(bot) => UiResponse::flash_redirect(true, &ctx.tf("{name} is ready", &[("name", &bot.name)]), &href(&bot.id)),
        Err((values, e)) => list_page(ctx, &new_sheet(ctx, &values, Some(&e))),
    }
}

fn edit(ctx: &UiCtx) -> UiResponse {
    let (bots, bot) = match asked(ctx) {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    match save_form(ctx, Some(&bot), |draft| bots.update(&bot.id, draft)) {
        Ok(_) => UiResponse::flash_redirect(true, &ctx.t("Saved"), &settings_href(&bot.id)),
        Err((values, e)) => bot_page(ctx, &bots, &bot, &settings_sheet(ctx, &bots, &bot, &values, None, Some(&e))),
    }
}

fn chat(ctx: &UiCtx) -> UiResponse {
    let (_, bot) = match asked(ctx) {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    let form = ctx.form();
    match bots_chat::start(ctx.state, ctx.lang, &bot, form.first("text").unwrap_or_default(), form.all("file")) {
        Ok(key) if is_fetch(ctx) => UiResponse::json(200, &json!({"reply_key": key})),
        Ok(_) => UiResponse::redirect(303, &href(&bot.id)),
        Err(e) => refused(ctx, 409, &e, &href(&bot.id)),
    }
}

/// Picks the model of the next replies; `model` is empty for the default, else one the
/// page offers.
fn pick_model(ctx: &UiCtx) -> UiResponse {
    let (bots, bot) = match asked(ctx) {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    let form = ctx.form();
    let asked_for = form.first("model").unwrap_or_default();
    let model = asked_for.split_once('/').map(|(cli, name)| bots::Model { cli: cli.into(), name: name.into() });
    let offered = models(ctx, &bot).iter().any(|(_, models)| models.iter().any(|(value, _)| value == asked_for));
    let saved = if asked_for.is_empty() || offered {
        bots.set_model(&bot.id, model)
    } else {
        Err("That model cannot be used here".into())
    };
    match saved {
        Ok(bot) if is_fetch(ctx) => UiResponse::json(200, &json!({"note": cli_note(ctx, &bot)})),
        Ok(bot) => UiResponse::redirect(303, &href(&bot.id)),
        Err(e) => refused(ctx, 409, &ctx.t(&e), &href(&bot.id)),
    }
}

fn stop(ctx: &UiCtx) -> UiResponse {
    let (bots, bot) = match asked(ctx) {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    let stopped = bots_chat::stop(&bots, &bot.id);
    if is_fetch(ctx) {
        return UiResponse::json(200, &json!({"ok": stopped}));
    }
    UiResponse::redirect(303, &href(&bot.id))
}

/// The page has drawn the messages up to `at`, and is visible. Says which dots stay.
fn read(ctx: &UiCtx) -> UiResponse {
    let (bots, bot) = match asked(ctx) {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    bots_chat::mark_read(&bots, &bot.id, ctx.form().first("at").unwrap_or_default(), ctx.state.now());
    let unread: Vec<String> = bots.list().iter().filter(|b| bots_chat::unread(&bots, b)).map(|b| b.id.clone()).collect();
    UiResponse::json(200, &json!({"unread": unread.contains(&bot.id), "any": !unread.is_empty()}))
}

fn reset(ctx: &UiCtx) -> UiResponse {
    let (bots, bot) = match asked(ctx) {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    match conversation::reset(&bots, &bot.id) {
        Ok(()) => done(ctx, &ctx.t("New conversation started"), &href(&bot.id)),
        Err(e) => refused(ctx, 409, &ctx.t(&e), &href(&bot.id)),
    }
}

/// Never shown in the page: it could be anything, HTML included.
fn download(ctx: &UiCtx) -> UiResponse {
    let bots = bots_chat::bots(ctx.state);
    let (bot, id) = (ctx.param("id"), ctx.param("file"));
    let Some(file) = files::get(&bots, bot, id) else {
        return UiResponse::not_found(ctx.lang);
    };
    let Some(Ok(bytes)) = files::original(&bots, bot, id).map(std::fs::read) else {
        return UiResponse::not_found(ctx.lang);
    };
    let plain: String =
        file.name.chars().map(|c| if matches!(c, ' '..='~') && !matches!(c, '"' | '\\') { c } else { '_' }).collect();
    let name = format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{}", quote(&file.name, ""));
    let headers = [("Content-Disposition", name.as_str()), ("X-Content-Type-Options", "nosniff"), ("Cache-Control", "no-store")];
    UiResponse::bytes(200, "application/octet-stream", &headers, bytes)
}

fn remove_file(ctx: &UiCtx) -> UiResponse {
    let (bots, bot) = match asked(ctx) {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    match files::remove(&bots, &bot.id, ctx.param("file")) {
        Ok(()) => done(ctx, &ctx.t("File removed"), &href(&bot.id)),
        Err(e) => refused(ctx, 409, &ctx.t(&e), &href(&bot.id)),
    }
}

/// `action` = `add|edit|remove|keep|discard`, from the conversation (`back=chat`) or
/// from Settings, where a text that cannot be saved stays in its box.
fn change_memory(ctx: &UiCtx) -> UiResponse {
    let (bots, bot) = match asked(ctx) {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    let form = ctx.form();
    let field = |k: &str| form.first(k).unwrap_or_default().trim().replace("\r\n", "\n");
    let (action, id, text, in_chat) = (field("action"), field("id"), field("text"), field("back") == "chat");
    let taken = |text: &str| memory::list(&bots, &bot.id).iter().any(|m| m.text == text);
    let result = match action.as_str() {
        "keep" => memory::keep(&bots, &bot.id, &id),
        "discard" => memory::discard(&bots, &bot.id, &id),
        "remove" => memory::remove(&bots, &bot.id, &id),
        "edit" => memory::edit(&bots, &bot.id, &id, &text),
        // Undone already.
        "add" if field("undo") == "1" && taken(&text) => Err(NO_LONGER_THERE.into()),
        "add" if taken(&text) => Err("There is already a memory with that text".into()),
        "add" => memory::save(&bots, &bot.id, &text, memory::Source::User).map(drop),
        _ => Err(NO_LONGER_THERE.into()),
    };
    let error = result.err().map(|e| memory_error(ctx, &e));
    let status = if error.is_some() { 409 } else { 200 };
    let typed = action == "add" || action == "edit";
    let failed = error.as_deref().map(|error| Failed { error, id: &id, text: typed.then_some(text.as_str()) });
    if is_fetch(ctx) && !in_chat {
        return UiResponse::json(status, &json!({"html": memories_html(ctx, &bots, &bot, failed.as_ref())}));
    }
    let to = if in_chat { href(&bot.id) } else { settings_href(&bot.id) };
    match &failed {
        None => done(ctx, &ctx.t("Saved"), &to),
        Some(f) if !in_chat && typed => {
            bot_page(ctx, &bots, &bot, &settings_sheet(ctx, &bots, &bot, &Values::of(&bot), Some(f), None))
        }
        Some(f) => refused(ctx, status, f.error, &to),
    }
}

/// The user's answer to a routine the Bot proposes.
fn card(ctx: &UiCtx) -> UiResponse {
    match asked(ctx) {
        Ok((bots, bot)) => routines::answer(ctx, &bots, &bot),
        Err(answer) => answer,
    }
}

fn delete(ctx: &UiCtx) -> UiResponse {
    let (bots, bot) = match asked(ctx) {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    let now = ctx.state.now().to_rfc3339();
    let (store, queue) = (routines::store(ctx), routines::queue(ctx));
    let deleted = loopx_core::bots::routines::delete_bot(&bots, &store, &bot.id, &queue, &now);
    let error = deleted.err().map(|e| routines::delete_error(ctx, &e));
    match error {
        None => done(ctx, &ctx.tf("Deleted {name}", &[("name", &bot.name)]), "/bots"),
        // It is gone, but something of it is left on the disk.
        Some(e) if bots.get(&bot.id).is_none() => refused(ctx, 500, &e, "/bots"),
        Some(e) if is_fetch(ctx) => refused(ctx, 409, &e, &settings_href(&bot.id)),
        Some(e) => bot_page(ctx, &bots, &bot, &settings_sheet(ctx, &bots, &bot, &Values::of(&bot), None, Some(&e))),
    }
}
