//! A Bot's routines on its page: the card with which it proposes one, what became
//! of that card, the sheet to change it first, and the list in Settings.

use super::{bot_page, done, hidden, href, refused, sheet};
use crate::chat_tool::tools_env;
use crate::ui::bots_chat::own_tool;
use crate::ui::icons::icon;
use crate::ui::pages::custom_loop::{
    accounts, form_html, lost_source, new_buttons, not_connected, web_note, Owner, Values,
};
use crate::ui::pages::runs;
use crate::ui::pyfmt::{escape as h, quote, Form};
use crate::ui::routes::{UiCtx, UiResponse};
use loopx_core::bots::{conversation, routines, Bot, Bots};
use loopx_core::chat_tools::{automation::connected, pending};
use loopx_core::custom_loops::{self, describe, Draft, Store};
use loopx_core::loops_config;
use loopx_core::run_control::TriggerOutcome;
use loopx_core::run_queue::RunQueue;
use serde_json::{json, Value};

/// The tool name on the message that says which routine a card became: its name, and
/// as `approved` the card it was made from, which is another one after a change in
/// the sheet. It has no text, so the Bot is not told, and the page draws it at the card.
const ADDED: &str = "routine.added";
const EXPIRED: &str = "This action expired or was already handled.";
const SEARCH: &str = "web.search";

pub(super) fn store(ctx: &UiCtx) -> Store {
    Store::at(ctx.state.loops_config_path(), Some(ctx.state.loops_template_path()))
}

pub(super) fn queue(ctx: &UiCtx) -> RunQueue {
    RunQueue::new(ctx.state.home_dir.join("run_queue.json"))
}

fn page(name: &str) -> String {
    format!("/loops/{}", quote(name, ""))
}

/// The routine a waiting card of `bot` describes.
fn waiting(ctx: &UiCtx, bot: &Bot, id: &str) -> Option<Draft> {
    let env = tools_env(ctx.state);
    let now = ctx.state.now().timestamp_micros() as f64 / 1e6;
    let card = pending::lookup(&env, id, &bot.id, Some(now)).filter(|c| c.tool == routines::CREATE)?;
    let draft = routines::draft(&env, bot, card.args.as_object()?).ok()?;
    (!became_routine(ctx, bot, id)).then_some(draft)
}

/// Whether the card `id` is already a routine, by its note or by the routine itself: a
/// card that could not be used up must not make a second one.
fn became_routine(ctx: &UiCtx, bot: &Bot, id: &str) -> bool {
    let messages = conversation::store(&crate::ui::bots_chat::bots(ctx.state), &bot.id).read_messages();
    let noted = messages.iter().filter_map(added).any(|a| a["pending_id"] == id);
    noted || routines::of(&store(ctx), &bot.id).iter().any(|r| is_made_from(r, Some(id)))
}

/// "Daily at 08:00", in the user's language.
fn when(ctx: &UiCtx, draft: &Draft) -> String {
    match draft.schedule.as_ref().and_then(Value::as_object) {
        Some(s) if !s.is_empty() => describe::schedule_text(s, &|text, vars| ctx.tf(text, vars)),
        _ => ctx.t("Only when you run it"),
    }
}

// ---- the card ------------------------------------------------------------------------

/// The tool entries of a message that hold a card.
fn proposals(message: &Value) -> impl Iterator<Item = &Value> {
    let tools = message["tools"].as_array().into_iter().flatten();
    tools.map(|t| &t["pending"]).filter(|p| p["tool"] == routines::CREATE)
}

/// Whether a message only says what became of a card.
pub(super) fn is_note(message: &Value) -> bool {
    added(message).is_some()
}

fn added(message: &Value) -> Option<&Value> {
    own_tool(message, &[ADDED], &["routine", "pending_id"]).filter(|_| message["text"] == "")
}

/// What the cards of a conversation became.
pub(super) struct Cards<'a> {
    added: Vec<&'a Value>,
    /// The Bot's routines now; read only when a card became one.
    routines: Vec<Value>,
}

impl<'a> Cards<'a> {
    pub(super) fn of(ctx: &UiCtx, bot: &Bot, messages: &'a [Value]) -> Self {
        let added: Vec<&Value> = messages.iter().filter_map(added).collect();
        let routines = if added.is_empty() { Vec::new() } else { routines::of(&store(ctx), &bot.id) };
        Cards { added, routines }
    }

    /// The cards in `message`, each as it stands now.
    pub(super) fn html(&self, ctx: &UiCtx, bot: &Bot, message: &Value) -> String {
        proposals(message)
            .map(|p| {
                let id = p["pending_id"].as_str().unwrap_or_default();
                if let Some(draft) = waiting(ctx, bot, id) {
                    return card_html(ctx, bot, id, &draft);
                }
                let label = p["args"]["label"].as_str().unwrap_or_default();
                let made = self.added.iter().find(|a| a["pending_id"] == id);
                match made.map(|a| self.routines.iter().find(|r| is_made_from(r, a["approved"].as_str()) && r["name"] == a["routine"])) {
                    None => settled(id, label, &ctx.t(EXPIRED), ""),
                    Some(None) => settled(id, label, &ctx.t("This routine was deleted."), ""),
                    Some(Some(routine)) => made_html(ctx, bot, id, routine),
                }
            })
            .collect()
    }
}

/// A name can be used again after its routine was deleted; a card cannot.
fn is_made_from(entry: &Value, card: Option<&str>) -> bool {
    card.is_some() && custom_loops::card_of(entry) == card
}

/// Everything the user says yes to, in full.
fn card_html(ctx: &UiCtx, bot: &Bot, id: &str, draft: &Draft) -> String {
    let cli = super::selected_cli(ctx);
    let accounts = accounts(ctx);
    let facts = describe::facts(draft, None, &accounts, &cli, &|text, vars| ctx.tf(text, vars));
    let (uses, sends, limit) = (ctx.t("Can use"), ctx.t("Sends to"), ctx.t("Limit"));
    let small = |text: &str| format!("<small>{}</small>", h(text));
    let rows: String = facts
        .facts
        .iter()
        .map(|f| {
            let mut value = h(&f.value);
            if f.name == uses {
                // The sources alone do not say which of their tools.
                let tools: Vec<String> = draft
                    .tools
                    .iter()
                    .map(|t| if connected(t, &accounts) { t.clone() } else { not_connected(ctx, t) })
                    .collect();
                value += &small(&tools.join(", "));
            } else if f.name == sends && !draft.notify.is_empty() {
                value = format!("{}, {value}", h(&ctx.t("This conversation")));
            } else if f.name == limit && cli != "codex" {
                value += &small(&ctx.t("Each run also stops after 10 minutes."));
            }
            format!("<dt>{}</dt><dd>{value}</dd>", h(&f.name))
        })
        .collect();
    let search = draft.tools.iter().any(|t| t == SEARCH).then(|| web_note(ctx));
    let notes: String = search
        .iter()
        .chain(&facts.notes)
        .map(|n| format!("<p class='bot-card-note'>{}<span>{}</span></p>", icon("warning"), h(n)))
        .collect();
    format!(
        "<section class='bot-card' data-bot-card='{0}' aria-label='{1}'><header>{2}<span>{1}</span></header><h2>{3}</h2><dl>{rows}</dl>{notes}\
<form method='post' action='{4}/card' class='bot-buttons' data-bot-answer>{5}{6}\
<button name='action' value='on' class='btn btn-primary'>{7}</button>\
<button name='action' value='try' class='btn btn-neutral'>{8}</button>\
<a class='btn btn-neutral' href='{4}?card={0}'>{9}</a>\
<button name='action' value='reject' class='btn btn-neutral'>{10}</button></form></section>",
        h(id),
        h(&ctx.tf("{name} proposes a routine", &[("name", &bot.name)])),
        icon("schedule"),
        h(&facts.label),
        h(&href(&bot.id)),
        ctx.csrf_input(),
        hidden("card", id),
        h(&ctx.t("Turn on")),
        h(&ctx.t("Try it now")),
        h(&ctx.t("Edit")),
        h(&ctx.t("Reject")),
    )
}

/// A card that was answered or is too old: its routine's name, how it stands, and
/// what can still be done.
fn settled(id: &str, label: &str, state: &str, more: &str) -> String {
    settled_with(id, &format!("<strong>{}</strong>", h(label)), state, more)
}

fn settled_with(id: &str, title: &str, state: &str, more: &str) -> String {
    format!(
        "<div class='bot-chip' data-bot-card='{}'>{}<div class='bot-chip-body'>{title}<p class='bot-chip-text'>{}</p></div>{more}</div>",
        h(id),
        icon("schedule"),
        h(state)
    )
}

/// The card once it is the routine `entry`, which can be turned on right here.
fn made_html(ctx: &UiCtx, bot: &Bot, id: &str, entry: &Value) -> String {
    let name = entry["name"].as_str().unwrap_or_default();
    let on = entry["enabled"] == true;
    let mut state = summary(ctx, entry);
    if queue(ctx).is_active(name) {
        state = format!("{state}. {}", ctx.t("It is running now; the result comes here."));
    }
    let turn_on = format!(
        "<form method='post' action='{}/card' class='bot-buttons' data-bot-answer>{}{}<button name='action' value='enable' class='btn btn-primary'>{}</button></form>",
        h(&href(&bot.id)),
        ctx.csrf_input(),
        hidden("routine", name) + &hidden("card", custom_loops::card_of(entry).unwrap_or_default()),
        h(&ctx.t("Turn on"))
    );
    let title = format!("<a class='bot-link' href='{}'>{}</a>", h(&page(name)), h(&label(entry)));
    settled_with(id, &title, &state, if on { "" } else { &turn_on })
}

fn label(entry: &Value) -> String {
    entry["label"].as_str().unwrap_or_default().to_string()
}

/// "Daily at 08:00 · On".
fn summary(ctx: &UiCtx, entry: &Value) -> String {
    let when = Draft::from_entry(entry).map(|d| when(ctx, &d)).unwrap_or_default();
    let on = if entry["enabled"] == true { ctx.t("On") } else { ctx.t("Off") };
    format!("{when} · {on}")
}

// ---- Settings --------------------------------------------------------------------------

/// The Routines section of Settings.
pub(super) fn section(ctx: &UiCtx, bot: &Bot, routines: &[Value]) -> String {
    let rows: String = routines
        .iter()
        .map(|entry| {
            format!(
                "<li><a class='bot-routine-row' href='{}'><strong>{}</strong><small>{}</small>{}</a></li>",
                h(&page(entry["name"].as_str().unwrap_or_default())),
                h(&label(entry)),
                h(&summary(ctx, entry)),
                icon("arrow_forward")
            )
        })
        .collect();
    let list = if rows.is_empty() {
        let none = ctx.tf("No routines yet. Ask {name} in the conversation to do something on a schedule.", &[("name", &bot.name)]);
        format!("<p class='bot-hint'>{}</p>", h(&none))
    } else {
        format!("<ul class='bot-items'>{rows}</ul>")
    };
    format!(
        "<section class='bot-section' aria-labelledby='bot-routines-title' data-bot-routines><h3 id='bot-routines-title'>{}</h3>{list}</section>",
        h(&ctx.t("Routines"))
    )
}

/// The names of `routines`, for the question before a Bot is deleted.
pub(super) fn names(routines: &[Value]) -> String {
    // In quotes, as a name can hold a comma.
    routines.iter().map(|r| format!("\"{}\"", label(r))).collect::<Vec<_>>().join(", ")
}

// ---- the sheet over a card ---------------------------------------------------------------

fn card_sheet(ctx: &UiCtx, bot: &Bot, id: &str, values: &Values, error: Option<&str>, buttons: &str) -> String {
    let url = href(&bot.id);
    let fields = format!("{}{}", hidden("action", "save"), hidden("card", id));
    let owner = Owner::of(ctx, Some(&bot.id));
    let form = form_html(ctx, values, &format!("{url}/card"), &fields, buttons, owner.as_ref());
    sheet(ctx, &ctx.t("Edit routine"), &url, &format!("{url}?card={id}"), error, &form)
}

/// The sheet with what the card `id` proposes, for `/bots/:id?card=<id>`; looking
/// does not use the card up.
pub(super) fn requested_sheet(ctx: &UiCtx, bot: &Bot, id: &str) -> Option<String> {
    let draft = waiting(ctx, bot, id)?;
    Some(card_sheet(ctx, bot, id, &Values::from_draft(&draft), None, &new_buttons(ctx)))
}

// ---- answers -----------------------------------------------------------------------------

pub(super) fn used(ctx: &UiCtx, bot: &Bot) -> UiResponse {
    refused(ctx, 409, &ctx.t(EXPIRED), &href(&bot.id))
}

/// `action` = `on|try|reject` answers a card, `save` a card changed in its sheet,
/// and `enable` turns on a routine that a card became.
pub(super) fn answer(ctx: &UiCtx, bots: &Bots, bot: &Bot) -> UiResponse {
    let form = ctx.form();
    let id = form.first("card").unwrap_or_default();
    match form.first("action").unwrap_or_default() {
        "on" => approve(ctx, bots, bot, id, true),
        "try" => approve(ctx, bots, bot, id, false),
        "save" => save(ctx, bots, bot, id, &form),
        "enable" => enable(ctx, bot, form.first("routine").unwrap_or_default(), id),
        "reject" => reject(ctx, bots, bot, id),
        _ => used(ctx, bot),
    }
}

fn reject(ctx: &UiCtx, bots: &Bots, bot: &Bot, id: &str) -> UiResponse {
    let gone = conversation::locked(bots, &bot.id, || {
        Ok(waiting(ctx, bot, id).is_some() && pending::discard(&tools_env(ctx.state), id, &bot.id))
    });
    match gone {
        Ok(true) => done(ctx, &ctx.t("Rejected"), &href(&bot.id)),
        Ok(false) => used(ctx, bot),
        Err(e) => refused(ctx, 409, &ctx.t(&e), &href(&bot.id)),
    }
}

/// Why `draft` cannot be approved now, in words for the user. Core checks the same.
fn obstacle(ctx: &UiCtx, bot: &Bot, draft: &Draft) -> Option<String> {
    let source = |tool: &str| {
        let found = describe::SOURCES.into_iter().find(|(prefix, _)| tool.starts_with(prefix));
        found.map_or("", |(_, label)| label)
    };
    if let Some(tool) = draft.tools.iter().find(|t| !bot.tools.contains(t)) {
        return Some(lost_source(ctx, &bot.name, source(tool)));
    }
    let accounts = accounts(ctx);
    let tool = draft.tools.iter().find(|t| !connected(t, &accounts))?;
    let name = ctx.t(source(tool));
    Some(ctx.tf("{name} is not connected. Add it on the Connectors page, or edit the routine.", &[("name", &name)]))
}

/// The card as it is: turned on, or saved off with one run.
fn approve(ctx: &UiCtx, bots: &Bots, bot: &Bot, id: &str, on: bool) -> UiResponse {
    let Some(draft) = waiting(ctx, bot, id) else {
        return used(ctx, bot);
    };
    let back = href(&bot.id);
    if let Some(why) = obstacle(ctx, bot, &draft) {
        return refused(ctx, 409, &why, &back);
    }
    // One answer at a time, as the sheet of the same card may be saved just now.
    let made = conversation::locked(bots, &bot.id, || {
        if waiting(ctx, bot, id).is_none() {
            return Err(EXPIRED.into());
        }
        let name = routines::approve(&tools_env(ctx.state), bots, bot, id, false)?;
        let noted = note(bots, bot, id, &name, id);
        Ok((name, noted))
    });
    let (name, noted) = match made {
        Ok(made) => made,
        Err(e) => return refused(ctx, 409, &ctx.t(&e), &back),
    };
    let label = draft.label.trim();
    if on {
        return turned_on(ctx, bot, &name, label, noted);
    }
    let vars = [("name", label)];
    match runs::trigger_named(ctx.state, &name) {
        Some(TriggerOutcome::Started | TriggerOutcome::Queued(_)) => {
            let message = ctx.tf("{name} is saved and turned off, and a trial run has started.", &vars);
            now_routine(ctx, message, noted, &back)
        }
        _ => {
            let message = ctx.tf("{name} is saved and turned off, but the trial run could not start.", &vars);
            refused(ctx, 409, &with_note(ctx, message, noted), &back)
        }
    }
}

/// Turns on the routine a card has just become. A step of its own: when it fails, the
/// routine is there all the same, and the user is told so.
fn turned_on(ctx: &UiCtx, bot: &Bot, name: &str, label: &str, noted: bool) -> UiResponse {
    let back = href(&bot.id);
    match set_on(ctx, name) {
        Ok(()) => now_routine(ctx, ctx.tf("{name} is on", &[("name", label)]), noted, &back),
        Err(e) => {
            let vars = [("name", label), ("error", &ctx.t(&e))];
            let message = ctx.tf("{name} was added but is off, because it could not be turned on: {error}", &vars);
            refused(ctx, 409, &with_note(ctx, message, noted), &back)
        }
    }
}

fn set_on(ctx: &UiCtx, name: &str) -> Result<(), String> {
    let (config, template) = (ctx.state.loops_config_path(), ctx.state.loops_template_path());
    loops_config::set_enabled(name, true, &config, Some(&template)).map(drop)
}

/// The answer to a card that is a routine now. The page's script draws the card again,
/// which says it all; only when the card cannot, the script shows the message.
fn now_routine(ctx: &UiCtx, message: String, noted: bool, back: &str) -> UiResponse {
    let message = with_note(ctx, message, noted);
    if super::is_fetch(ctx) && !noted {
        return UiResponse::json(200, &json!({"ok": true, "message": message}));
    }
    done(ctx, &message, back)
}

/// `message`, and that the card says something else when it could not be `noted`.
fn with_note(ctx: &UiCtx, message: String, noted: bool) -> String {
    if noted {
        return message;
    }
    ctx.tf("{message}. The card could not be updated.", &[("message", message.trim_end_matches(['.', '。']))])
}

/// Keeps which routine the card `id` became, so that the page can say it there;
/// `false` when it cannot. The caller holds the lock of the conversation.
fn note(bots: &Bots, bot: &Bot, id: &str, name: &str, approved: &str) -> bool {
    let tool = json!([{"name": ADDED, "routine": name, "pending_id": id, "approved": approved}]);
    let store = conversation::store(bots, &bot.id);
    let added = store.try_append_message("loop", "", Some(&bot.id), Some(&tool));
    if let Err(why) = &added {
        eprintln!("loopx: the card of {name} cannot say what it became: {why}");
    }
    added.is_ok()
}

/// The card with the changes from its sheet. They become a card of their own, which
/// core checks and approves like any other. The first one is used up only once the
/// routine exists, so whatever fails before leaves it as it was; all under one lock,
/// so sending the sheet twice makes one routine.
fn save(ctx: &UiCtx, bots: &Bots, bot: &Bot, id: &str, form: &Form) -> UiResponse {
    let values = Values::from_form(form);
    let again = |e: &str| {
        // Nothing can be saved any more, but what was typed can be copied.
        let close = format!("<a class='btn btn-neutral' href='{}'>{}</a>", h(&href(&bot.id)), h(&ctx.t("Close")));
        let buttons = if e == EXPIRED { close } else { new_buttons(ctx) };
        bot_page(ctx, bots, bot, &card_sheet(ctx, bot, id, &values, Some(&ctx.t(e)), &buttons))
    };
    let Some(before) = waiting(ctx, bot, id) else {
        return again(EXPIRED);
    };
    let draft = match values.draft(ctx, form, Some(&before)) {
        Ok(draft) => draft,
        Err(e) => return again(&e),
    };
    let args = json!({
        "label": draft.label, "description": draft.description, "instructions": draft.instructions,
        "schedule": draft.schedule, "tools": draft.tools, "notify": draft.notify, "budget_usd": draft.budget_usd,
    });
    let env = tools_env(ctx.state);
    let made = conversation::locked(bots, &bot.id, || {
        if waiting(ctx, bot, id).is_none() {
            return Err(EXPIRED.into());
        }
        let card = routines::propose(&env, bots, bot, args.as_object().expect("an object"))?;
        let changed = card["id"].as_str().unwrap_or_default();
        let name = routines::approve(&env, bots, bot, changed, false).inspect_err(|_| {
            pending::discard(&env, changed, &bot.id);
        })?;
        if pending::claim(&env, id, &bot.id, None).is_none() {
            let gone = pending::discard(&env, id, &bot.id);
            eprintln!("loopx: the card {id} of {name} could not be used up; discarded: {gone}");
        }
        let noted = note(bots, bot, id, &name, changed);
        Ok((name, noted))
    });
    let (name, noted) = match made {
        Ok(made) => made,
        Err(e) => return again(&e),
    };
    if form.first("turn_on") == Some("1") {
        return turned_on(ctx, bot, &name, &draft.label, noted);
    }
    let message = ctx.tf("Saved {name}, turned off. Run it once to try it, then turn it on.", &[("name", &draft.label)]);
    now_routine(ctx, message, noted, &href(&bot.id))
}

/// Turns on the routine `name`, if it is the one made from `card`.
fn enable(ctx: &UiCtx, bot: &Bot, name: &str, card: &str) -> UiResponse {
    let entry = store(ctx).get(name).filter(|e| custom_loops::bot_of(e) == Some(&bot.id) && is_made_from(e, Some(card)));
    let Some(entry) = entry else {
        return used(ctx, bot);
    };
    match set_on(ctx, name) {
        Ok(()) => done(ctx, &ctx.tf("{name} is on", &[("name", &label(&entry))]), &href(&bot.id)),
        Err(e) => refused(ctx, 409, &ctx.t(&e), &href(&bot.id)),
    }
}

/// What to tell the user when core did not delete the Bot, or not all of it.
pub(super) fn delete_error(ctx: &UiCtx, error: &str) -> String {
    let routine = error
        .strip_prefix("The routine ")
        .and_then(|e| e.strip_suffix(" is running or about to run. Wait for it or stop it, then try again."));
    match routine {
        Some(name) => ctx.tf("The routine {name} is running or about to run. Wait for it or stop it, then try again.", &[("name", name)]),
        None => ctx.t(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::routes::UiRequest;
    use crate::ui::state::UiState;
    use loopx_core::bots::BotDraft;
    use std::os::unix::fs::PermissionsExt;

    /// Core writes the routine and its switch to one file, so no request makes only
    /// the second fail; this fails it between the two.
    #[test]
    fn a_routine_that_cannot_be_turned_on_is_there_and_off() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        std::fs::create_dir_all(at("home")).unwrap();
        std::fs::write(at("home/loops.json"), "[]").unwrap();
        let state = UiState::explicit(&at("repo"), &at("home"), &at("user"), &at("update"), "tok", None);
        let bots = crate::ui::bots_chat::bots(&state);
        let draft = BotDraft {
            name: "Ada".into(),
            job: "x".into(),
            tools: vec!["web.search".into()],
            budget_usd: 0.5,
            office_id: None,
            color: None,
        };
        let bot = bots.create(&draft, chrono::Utc::now()).unwrap();
        let env = tools_env(&state);
        let args = json!({"label": "News", "instructions": "Look.", "tools": ["web.search"],
                          "schedule": {"frequency": "daily", "hour": 8, "minute": 0}});
        let card = routines::propose(&env, &bots, &bot, args.as_object().unwrap()).unwrap();
        let id = card["id"].as_str().unwrap();
        let tool = json!([{"name": "routine.propose", "pending": {"pending_id": id, "tool": routines::CREATE, "args": args}}]);
        let said = conversation::store(&bots, &bot.id).try_append_message("loop", "So?", Some(&bot.id), Some(&tool));
        said.unwrap();
        let name = routines::approve(&env, &bots, &bot, id, false).unwrap();
        assert!(note(&bots, &bot, id, &name, id));

        let req = UiRequest::get("/").with_header("x-requested-with", "fetch");
        let ctx = UiCtx::new(&state, &req);
        let mode = |m| std::fs::set_permissions(at("home"), std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o555);
        let answer = turned_on(&ctx, &bot, &name, "News", true);
        mode(0o755);
        let text = answer.body_text();
        assert_eq!(answer.status, 409, "{text}");
        assert!(text.contains("News was added but is off, because it could not be turned on: "), "{text}");
        assert!(text.contains("denied"), "the reason: {text}");
        let messages = conversation::store(&bots, &bot.id).read_messages();
        let html = Cards::of(&ctx, &bot, &messages).html(&ctx, &bot, &messages[0]);
        assert!(html.contains("Off") && html.contains("value='enable'"), "{html}");
    }
}
