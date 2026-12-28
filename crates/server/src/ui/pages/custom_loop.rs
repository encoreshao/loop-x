//! The form for an automation the user makes (`loopx_core::custom_loops`): a sheet
//! on Automations for a new one or a chat draft, the Settings view for an existing
//! one, and its Delete.

use super::connectors as conn;
use super::loops::catalog_with;
use super::loops_common::{custom_select, flash_html, schedule_from_form};
use crate::ui::bots_chat;
use crate::ui::icons::icon;
use crate::ui::pyfmt::{escape as h, quote, Form};
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use loopx_core::chat_tools::automation::{self, can_notify, check_setup, connected};
use loopx_core::chat_tools::pending;
use loopx_core::connectors::Account;
use loopx_core::connectors_config as cc;
use loopx_core::custom_loops::{self as custom, describe, Draft, Store};
use loopx_core::run_queue::RunQueue;
use serde_json::Value;

pub fn register(r: &mut Registry) {
    r.post("/loops/new", create);
    r.post("/loops/:name/edit", edit);
    r.post("/loops/:name/delete", delete);
}

fn store(ctx: &UiCtx) -> Store {
    Store::at(ctx.state.loops_config_path(), Some(ctx.state.loops_template_path()))
}

pub(crate) fn accounts(ctx: &UiCtx) -> Vec<Account> {
    cc::list_accounts(&conn::paths(ctx.state)).unwrap_or_default()
}

fn page(name: &str) -> String {
    format!("/loops/{}", quote(name, ""))
}

fn local_now(ctx: &UiCtx) -> chrono::NaiveDateTime {
    ctx.state.now().with_timezone(&chrono::Local).naive_local()
}

/// The chat card a form was opened from.
#[derive(Clone)]
struct Card {
    id: String,
    session: String,
}

impl Card {
    fn fields(&self) -> String {
        format!(
            "<input type='hidden' name='draft' value='{}'><input type='hidden' name='session' value='{}'>",
            h(&self.id),
            h(&self.session)
        )
    }
}

/// The Bot whose routine a form is about.
pub(crate) struct Owner {
    name: String,
    /// What it may use, and so the most its routine can.
    tools: Vec<String>,
}

impl Owner {
    /// `None` for an automation of the user's own.
    pub(crate) fn of(ctx: &UiCtx, bot: Option<&str>) -> Option<Owner> {
        let id = bot?;
        // A routine whose Bot is gone can use nothing.
        let gone = || Owner { name: id.into(), tools: Vec::new() };
        Some(bots_chat::bots(ctx.state).get(id).map_or_else(gone, |b| Owner { name: b.name, tools: b.tools }))
    }
}

/// What the form's controls hold, as typed.
#[derive(Clone)]
pub(crate) struct Values {
    label: String,
    description: String,
    instructions: String,
    frequency: String,
    time: String,
    weekdays: Vec<String>,
    day: String,
    interval: String,
    sources: Vec<String>,
    notify: Vec<String>,
    budget: String,
}

impl Values {
    fn blank() -> Self {
        Values {
            label: String::new(),
            description: String::new(),
            instructions: String::new(),
            frequency: "Weekly".into(),
            time: "09:00".into(),
            weekdays: (1..=5).map(|d| d.to_string()).collect(),
            day: "1".into(),
            interval: "4".into(),
            sources: Vec::new(),
            notify: Vec::new(),
            budget: custom::DEFAULT_BUDGET_USD.to_string(),
        }
    }

    pub(crate) fn from_draft(d: &Draft) -> Self {
        let mut v = Values {
            label: d.label.clone(),
            description: d.description.clone(),
            instructions: d.instructions.clone(),
            sources: sources_of(&d.tools),
            notify: d.notify.clone(),
            budget: d.budget_usd.to_string(),
            frequency: "Manual".into(),
            ..Values::blank()
        };
        let Some(s) = &d.schedule else { return v };
        let int = |k: &str| s.get(k).and_then(Value::as_i64);
        v.frequency = match s.get("frequency").and_then(Value::as_str) {
            Some("weekly") => "Weekly",
            Some("monthly") => "Monthly",
            Some("hourly") => "Hourly",
            _ => "Daily",
        }
        .into();
        if let (Some(hh), Some(mm)) = (int("hour"), int("minute")) {
            v.time = format!("{hh:02}:{mm:02}");
        }
        match s.get("weekdays") {
            Some(Value::Array(days)) => v.weekdays = days.iter().map(Value::to_string).collect(),
            Some(_) => v.weekdays = (1..=7).map(|d| d.to_string()).collect(),
            None => {}
        }
        if let Some(day) = int("day") {
            v.day = day.to_string();
        }
        if let Some(m) = int("interval_minutes") {
            v.interval = format!("{m}m");
        } else if let Some(n) = int("interval_hours") {
            v.interval = n.to_string();
        }
        v
    }

    pub(crate) fn from_form(form: &Form) -> Self {
        let text = |k: &str| form.first(k).unwrap_or("").replace("\r\n", "\n").trim().to_string();
        Values {
            label: text("label"),
            description: text("description"),
            instructions: text("instructions"),
            frequency: text("frequency"),
            time: text("time"),
            weekdays: form.all("weekday").to_vec(),
            day: text("day_of_month"),
            interval: text("interval_hours"),
            sources: form.all("source").to_vec(),
            notify: form.all("notify").to_vec(),
            budget: text("budget_usd"),
        }
    }

    /// The tools of the ticked sources; `had` as in [`chosen_tools`]. For a routine
    /// only those its Bot may use.
    fn tools(&self, ctx: &UiCtx, had: &[String], owner: Option<&Owner>) -> Result<Vec<String>, String> {
        let Some(owner) = owner else {
            return Ok(chosen_tools(&self.sources, had));
        };
        let its = |t: &String| owner.tools.contains(t);
        let had: Vec<String> = had.iter().filter(|t| its(t)).cloned().collect();
        let mut tools = chosen_tools(&self.sources, &had);
        tools.retain(its);
        // The Bot lost it after the form was opened.
        match self.sources.iter().filter(|s| !has_source(&tools, s)).find_map(|s| source_label(s)) {
            Some(label) => Err(lost_source(ctx, &owner.name, label)),
            None => Ok(tools),
        }
    }

    /// The draft these values describe; `before` as in [`chosen_tools`].
    pub(crate) fn draft(&self, ctx: &UiCtx, form: &Form, before: Option<&Draft>) -> Result<Draft, String> {
        let schedule = if self.frequency == "Manual" {
            None
        } else {
            Some(schedule_from_form(form).map_err(|()| ctx.t("Invalid schedule: check the time and the days"))?)
        };
        if self.frequency == "Weekly" && self.weekdays.is_empty() {
            return Err(ctx.t("Choose at least one day"));
        }
        let bot = before.and_then(|d| d.bot.clone());
        let owner = Owner::of(ctx, bot.as_deref());
        let tools = self.tools(ctx, before.map_or(&[], |d| &d.tools), owner.as_ref())?;
        let draft = Draft {
            label: self.label.clone(),
            description: self.description.clone(),
            instructions: self.instructions.clone(),
            schedule,
            tools,
            notify: self.notify.clone(),
            budget_usd: self
                .budget
                .parse()
                .map_err(|_| ctx.t("The limit per run must be a number"))?,
            bot,
        };
        draft.validate()?;
        check_setup(&draft, &accounts(ctx))?;
        Ok(draft)
    }
}

/// The tools of the ticked `sources`. A source that was already on keeps exactly the
/// tools it had in `before`; a new one gets all of its reading tools.
pub(crate) fn chosen_tools(sources: &[String], before: &[String]) -> Vec<String> {
    let mut tools: Vec<String> = Vec::new();
    for key in source_keys().filter(|k| sources.iter().any(|s| s == k)) {
        let kept: Vec<String> = before.iter().filter(|t| of_source(t, key)).cloned().collect();
        if kept.is_empty() {
            tools.extend(source_tools(key).map(String::from));
        } else {
            tools.extend(kept);
        }
    }
    tools
}

/// The sources `tools` belong to.
pub(crate) fn sources_of(tools: &[String]) -> Vec<String> {
    source_keys().filter(|k| has_source(tools, k)).map(String::from).collect()
}

/// What people call the source `key`.
fn source_label(key: &str) -> Option<&'static str> {
    describe::SOURCES.into_iter().find(|(prefix, _)| prefix.trim_end_matches('.') == key).map(|(_, label)| label)
}

/// Why a routine cannot have a tool of the source `label`.
pub(crate) fn lost_source(ctx: &UiCtx, bot: &str, label: &str) -> String {
    ctx.tf(
        "{name} can no longer use {source}. Allow it in the Bot's settings, or edit the routine.",
        &[("name", bot), ("source", &ctx.t(label))],
    )
}

fn source_keys() -> impl Iterator<Item = &'static str> {
    describe::SOURCES.iter().map(|(prefix, _)| prefix.trim_end_matches('.'))
}

fn of_source(tool: &str, key: &str) -> bool {
    tool.split_once('.').is_some_and(|(k, _)| k == key)
}

fn source_tools(key: &str) -> impl Iterator<Item = &'static str> + '_ {
    custom::READ_TOOLS.into_iter().filter(move |t| of_source(t, key))
}

fn has_source(tools: &[String], key: &str) -> bool {
    tools.iter().any(|t| of_source(t, key))
}

// ---- the form ------------------------------------------------------------------------

/// A row of the form: its name, the controls, and what to know about them.
fn row(label: &str, id: &str, controls: &str, hint: &str) -> String {
    let name = if id.is_empty() {
        format!("<span class='auto-label'>{}</span>", h(label))
    } else {
        format!("<label class='auto-label' for='{id}'>{}</label>", h(label))
    };
    let hint = if hint.is_empty() { String::new() } else { format!("<p class='auto-hint'>{hint}</p>") };
    format!("<div class='auto-field'>{name}{controls}{hint}</div>")
}

fn check(name: &str, value: &str, on: bool, disabled: bool, label: &str) -> String {
    format!(
        "<label class='auto-check md-checkbox'><input type='checkbox' name='{name}' value='{}'{}{}> {}</label>",
        h(value),
        if on { " checked" } else { "" },
        if disabled { " disabled" } else { "" },
        h(label)
    )
}

fn schedule_controls(ctx: &UiCtx, v: &Values) -> String {
    let own = |pairs: &[(&str, String)]| pairs.iter().map(|(k, l)| ((*k).to_string(), l.clone())).collect::<Vec<_>>();
    let frequencies = own(&[
        ("Daily", ctx.t("Daily")),
        ("Weekly", ctx.t("Weekly")),
        ("Monthly", ctx.t("Monthly")),
        ("Hourly", ctx.t("Hourly")),
        ("Manual", ctx.t("Only when you run it")),
    ]);
    let days = [
        ("1", ctx.t("Mon")),
        ("2", ctx.t("Tue")),
        ("3", ctx.t("Wed")),
        ("4", ctx.t("Thu")),
        ("5", ctx.t("Fri")),
        ("6", ctx.t("Sat")),
        ("7", ctx.t("Sun")),
    ];
    let weekdays: String = days
        .iter()
        .map(|(d, label)| check("weekday", d, v.weekdays.iter().any(|w| w == d), false, label))
        .collect();
    let month: Vec<(String, String)> = (1..=31).map(|d| (d.to_string(), d.to_string())).collect();
    let mut intervals: Vec<(String, String)> = [15, 30, 45]
        .iter()
        .map(|m| (format!("{m}m"), ctx.tf("{n} minutes", &[("n", &m.to_string())])))
        .collect();
    let mut hours = vec!["1".to_string(), "2".into(), "3".into(), "4".into(), "6".into(), "8".into(), "12".into(), "24".into()];
    if !v.interval.is_empty() && !v.interval.ends_with('m') && !hours.contains(&v.interval) {
        hours.push(v.interval.clone());
    }
    intervals.extend(hours.into_iter().map(|n| {
        let label = ctx.tf("{n} hour(s)", &[("n", &n)]);
        (n, label)
    }));
    let show = |on: bool| if on { "" } else { " style='display:none'" };
    let timed = v.frequency != "Hourly";
    format!(
        "<div class='auto-when'>{}<span class='time-control'{}><input type='time' name='time' value='{}' aria-label='{}'></span>\
<span class='monthly-controls'{}>{} {}</span><span class='hourly-controls'{}>{} {}</span></div>\
<div class='auto-checks weekly-controls'{}>{weekdays}</div>",
        custom_select("frequency", &frequencies, Some(&v.frequency), None),
        show(timed),
        h(&v.time),
        h(&ctx.t("Time")),
        show(v.frequency == "Monthly"),
        h(&ctx.t("on day")),
        custom_select("day_of_month", &month, Some(&v.day), None),
        show(v.frequency == "Hourly"),
        h(&ctx.t("every")),
        custom_select("interval_hours", &intervals, Some(&v.interval), None),
        show(v.frequency == "Weekly"),
    )
}

/// Which sources a form offers.
pub(crate) enum Offer<'a> {
    /// To an automation of the user's own.
    All,
    /// To a Bot.
    Bot,
    /// To the routine of a Bot that has these tools.
    Routine(&'a [String]),
}

/// The boxes for what it can read, one for each connector: `sources` are ticked.
pub(crate) fn source_controls(ctx: &UiCtx, sources: &[String], accounts: &[Account], offer: &Offer) -> String {
    let mut missing = false;
    let boxes: String = describe::SOURCES
        .iter()
        .filter(|(prefix, _)| match offer {
            Offer::Routine(tools) => tools.iter().any(|t| t.starts_with(prefix)),
            Offer::All | Offer::Bot => true,
        })
        .map(|(prefix, label)| {
            let key = prefix.trim_end_matches('.');
            let on = sources.iter().any(|s| s == key);
            let here = source_tools(key).all(|t| connected(t, accounts));
            missing |= !here;
            // One that was chosen and is gone stays ticked, so saving says so
            // instead of dropping it.
            let mut label = ctx.t(label);
            if on && !here && !matches!(offer, Offer::All) {
                label = not_connected(ctx, &label);
            }
            check("source", key, on, !here && !on, &label)
        })
        .collect();
    let connect = if missing {
        format!("<a class='auto-link' href='/connectors'>{}</a>", h(&ctx.t("Connect more")))
    } else {
        String::new()
    };
    format!("<div class='auto-checks auto-sources'>{boxes}{connect}</div>")
}

/// How a source or tool is named whose connector was removed.
pub(crate) fn not_connected(ctx: &UiCtx, name: &str) -> String {
    ctx.tf("{name} (not connected)", &[("name", name)])
}

fn notify_controls(ctx: &UiCtx, v: &Values, accounts: &[Account], owner: Option<&Owner>) -> String {
    let mut boxes: String = accounts
        .iter()
        .filter(|a| can_notify(a) && cc::is_valid_id(&a.id))
        .map(|a| check("notify", &a.id, v.notify.contains(&a.id), false, &a.label))
        .collect();
    for gone in v.notify.iter().filter(|id| !accounts.iter().any(|a| &a.id == *id && can_notify(a))) {
        boxes.push_str(&check("notify", gone, true, false, &ctx.tf("{name} (not available)", &[("name", gone)])));
    }
    let always = |place: &str| format!("<p class='auto-static'>{}</p>", h(place));
    let boxes = if boxes.is_empty() { boxes } else { format!("<div class='auto-checks'>{boxes}</div>") };
    match owner {
        // A Bot is always told; the boxes are for other places as well.
        Some(_) => format!("{}{boxes}", always(&ctx.t("This conversation"))),
        None if boxes.is_empty() => always(&ctx.t("Slack (default)")),
        None => boxes,
    }
}

/// The form itself. `action` is where it posts, with the hidden `fields`; `buttons`
/// end it. `owner` is the Bot whose routine it is.
pub(crate) fn form_html(ctx: &UiCtx, v: &Values, action: &str, fields: &str, buttons: &str, owner: Option<&Owner>) -> String {
    let accounts = accounts(ctx);
    let cli = loopx_core::ai_cli_config::get_selected_cli(&ctx.state.ai_cli_config_path());
    let tr = |text: &str, vars: &[(&str, &str)]| ctx.tf(text, vars);
    let offer = owner.map_or(Offer::All, |o| Offer::Routine(&o.tools));
    let mut use_hint = ctx.t("Read only. Web searches run before it reads anything private, so nothing private ends up in a search.");
    let mut send_hint = ctx.t("With none chosen, results go to the default Slack.");
    if let Some(owner) = owner {
        if has_source(&owner.tools, "web") {
            use_hint = format!("{use_hint} {}", web_note(ctx));
        }
        send_hint = ctx.tf("Results always go to the conversation with {name}. They also go to the places you choose here.", &[("name", &owner.name)]);
    }
    let limit_hint = if cli == "codex" {
        h(&ctx.t("10 minutes per run (Codex does not report its cost)"))
    } else {
        h(&ctx.t("The most one run may cost, web searches included. It also stops after 10 minutes."))
    };
    let note = describe::cli_note(&cli, &tr)
        .map(|n| format!("<p class='auto-note'>{}{}</p>", icon("smart_toy"), h(&n)))
        .unwrap_or_default();
    format!(
        "<form method='post' action='{}' class='auto-form' data-hold-refresh>{}{fields}{}{}{}{}{}{}{}{note}<div class='auto-foot'>{buttons}</div></form>",
        h(action),
        ctx.csrf_input(),
        row(
            &ctx.t("Name"),
            "auto-label",
            &format!(
                "<input type='text' id='auto-label' name='label' value='{}' maxlength='{}' required placeholder='{}'>",
                h(&v.label),
                custom::MAX_LABEL_CHARS,
                h(&ctx.t("Stale issues"))
            ),
            ""
        ),
        row(
            &ctx.t("What should it do?"),
            "auto-instructions",
            &format!(
                "<textarea id='auto-instructions' name='instructions' rows='8' maxlength='{}' required placeholder='{}'>{}</textarea>",
                custom::MAX_INSTRUCTIONS_CHARS,
                h(&ctx.t("List my open GitLab issues with no update for 5 days, oldest first, with a link to each.")),
                h(&v.instructions)
            ),
            &h(&ctx.t("Write it as you would to a colleague. It can read and report; it cannot post, send or change anything. Add \"only tell me if...\" to stay quiet when there is nothing to say."))
        ),
        row(&ctx.t("When"), "", &schedule_controls(ctx, v), ""),
        row(
            &ctx.t("Can use"),
            "",
            &source_controls(ctx, &v.sources, &accounts, &offer),
            &h(&use_hint)
        ),
        row(
            &ctx.t("Sends to"),
            "",
            &notify_controls(ctx, v, &accounts, owner),
            &format!(
                "{}<span class='auto-private'>{}{}</span>",
                h(&send_hint),
                icon("warning"),
                h(&ctx.t("Results may include your mail or calendar"))
            )
        ),
        row(
            &ctx.t("Limit"),
            "auto-budget",
            &format!(
                "<span class='auto-money'>$<input type='number' id='auto-budget' name='budget_usd' value='{}' min='{}' max='{}' step='any' required></span>",
                h(&v.budget),
                custom::MIN_BUDGET_USD,
                custom::MAX_BUDGET_USD
            ),
            &limit_hint
        ),
        row(
            &ctx.t("Description (optional)"),
            "auto-about",
            &format!(
                "<input type='text' id='auto-about' name='description' value='{}' maxlength='{}'>",
                h(&v.description),
                custom::MAX_DESCRIPTION_CHARS
            ),
            ""
        ),
    )
}

/// What to know before a routine with web search is turned on.
pub(crate) fn web_note(ctx: &UiCtx) -> String {
    ctx.t("Its instructions can be sent to a web search, so check that they hold nothing private.")
}

/// The two ways to save a new one.
pub(crate) fn new_buttons(ctx: &UiCtx) -> String {
    format!(
        "{}<button type='submit' class='btn btn-neutral'>{}</button>",
        primary("turn_on", &ctx.t("Turn on")),
        h(&ctx.t("Save turned off"))
    )
}

fn primary(name: &str, label: &str) -> String {
    let name = if name.is_empty() { String::new() } else { format!(" name='{name}' value='1'") };
    format!("<button type='submit' class='btn btn-primary'{name}>{}</button>", h(label))
}

fn starters(ctx: &UiCtx) -> [(&'static str, Values); 3] {
    let make = |label: String, instructions: String, time: &str, days: &[u8], sources: &[&str]| Values {
        label,
        instructions,
        time: time.into(),
        weekdays: days.iter().map(u8::to_string).collect(),
        sources: sources.iter().map(|s| (*s).to_string()).collect(),
        ..Values::blank()
    };
    [
        (
            "brief",
            make(
                ctx.t("Morning brief"),
                ctx.t("Give me a short brief for today: my calendar with times and who I meet, mail from the last day that needs a reply from me, and my open GitLab issues that changed since yesterday. Most important first."),
                "08:30",
                &[1, 2, 3, 4, 5],
                &["calendar", "mail", "gitlab"],
            ),
        ),
        (
            "stale",
            make(
                ctx.t("Stale issues"),
                ctx.t("List my open GitLab issues with no update for 5 days, oldest first, with a link to each and one line on what it is waiting for."),
                "09:00",
                &[1, 2, 3, 4, 5],
                &["gitlab"],
            ),
        ),
        (
            "news",
            make(
                ctx.t("News on a topic"),
                ctx.t("Find the most important news of the past week about [your topic]. Give me up to 5 items, each with one or two sentences on why it matters and a link."),
                "09:00",
                &[1],
                &["web"],
            ),
        ),
    ]
}

/// The right-hand sheet over Automations with the form in it.
fn sheet(ctx: &UiCtx, v: &Values, target: &Target, error: Option<&str>) -> String {
    let title = match target.name {
        None => ctx.t("New automation"),
        Some(_) => ctx.t("Edit automation"),
    };
    let start: String = if target.name.is_none() && target.card.is_none() {
        let links: String = starters(ctx)
            .iter()
            .map(|(key, s)| {
                format!("<a class='auto-starter' href='/loops?new=1&amp;starter={key}'>{}</a>", h(&s.label))
            })
            .collect();
        format!("<nav class='auto-starters' aria-label='{0}'><span>{0}</span>{links}</nav>", h(&ctx.t("Start from")))
    } else {
        String::new()
    };
    let close = h(&ctx.t("Close"));
    format!(
        "<a class='ny-sheet-backdrop' href='/loops' aria-label='{close}' tabindex='-1'></a>\
<aside class='ny-sheet auto-sheet' role='dialog' aria-modal='true' aria-labelledby='auto-title' data-hold-refresh>\
<header class='ny-sheet-head'><div><h2 id='auto-title'>{}</h2><p class='muted'>{}</p></div>\
<a class='ny-sheet-close' href='/loops' title='{close}' aria-label='{close}'>{}</a></header>{}{start}{}</aside>\
<script>document.addEventListener('keydown',function(e){{if(e.key==='Escape'&&!e.defaultPrevented&&!document.querySelector('.auto-sheet .custom-select.is-open'))location.href='/loops';}});</script>",
        h(&title),
        h(&ctx.t("Describe a task once; LoopX does it on schedule and sends you the result.")),
        icon("close"),
        flash_html(error, false),
        form_html(ctx, v, &target.action(), &target.fields(), &target.buttons(ctx), target.owner.as_ref()),
    )
}

/// What a form saves to.
struct Target {
    name: Option<String>,
    card: Option<Card>,
    /// The Bot, when it is a routine.
    owner: Option<Owner>,
}

impl Target {
    fn action(&self) -> String {
        match &self.name {
            None => "/loops/new".into(),
            Some(n) => format!("{}/edit", page(n)),
        }
    }

    fn fields(&self) -> String {
        self.card.as_ref().map_or_else(String::new, Card::fields)
    }

    fn buttons(&self, ctx: &UiCtx) -> String {
        match self.name {
            None => new_buttons(ctx),
            Some(_) => primary("", &ctx.t("Save")),
        }
    }
}

/// The draft of a waiting `automation.*` card, and the automation it changes.
fn card_draft(ctx: &UiCtx, card: &Card) -> Option<(Draft, Option<String>)> {
    let env = crate::chat_tool::tools_env(ctx.state);
    let record = pending::lookup(&env, &card.id, &card.session, None)?;
    if !automation::ALWAYS_REVIEW.contains(&record.tool.as_str()) {
        return None;
    }
    let args = record.args.as_object()?;
    let (draft, old) = automation::drafts(&env, &record.tool, args).ok()?;
    let name = old.and_then(|_| args.get("name")?.as_str().map(|n| n.trim().to_string()));
    Some((draft, name))
}

/// The sheet the Automations page's address asks for: `?new=1[&starter=..]` or
/// `?draft=<card>&session=<chat>`.
pub(crate) fn requested_sheet(ctx: &UiCtx) -> String {
    let q = ctx.query();
    if let (Some(id), Some(session)) = (q.first("draft"), q.first("session")) {
        let card = Card { id: id.into(), session: session.into() };
        return match card_draft(ctx, &card) {
            Some((draft, name)) => {
                let owner = Owner::of(ctx, draft.bot.as_deref());
                sheet(ctx, &Values::from_draft(&draft), &Target { name, card: Some(card), owner }, None)
            }
            None => flash_html(Some(&ctx.t("This action expired or was already handled.")), false),
        };
    }
    if q.first("new") != Some("1") {
        return String::new();
    }
    let mut values = Values::blank();
    if let Some((_, starter)) = starters(ctx).into_iter().find(|(k, _)| q.first("starter") == Some(k)) {
        let accounts = accounts(ctx);
        values = starter;
        values.sources.retain(|s| source_tools(s).all(|t| connected(t, &accounts)));
    }
    sheet(ctx, &values, &Target { name: None, card: None, owner: None }, None)
}

pub(crate) fn new_button(ctx: &UiCtx) -> String {
    format!("<a class='btn btn-primary auto-new' href='/loops?new=1'>{} {}</a>", icon("add"), h(&ctx.t("New automation")))
}

/// Why it is off although the user never turned it off.
pub(crate) fn off_note(ctx: &UiCtx, entry: &Value) -> String {
    off_text(ctx, entry).map_or_else(String::new, |t| flash_html(Some(&t), false))
}

/// [`off_note`] as plain text.
pub(crate) fn off_text(ctx: &UiCtx, entry: &Value) -> Option<String> {
    if entry.pointer("/custom/off_reason").and_then(Value::as_str) != Some("no_target") {
        return None;
    }
    Some(
        ctx.t("Turned off, because the place it sent results to was removed. Choose another one in Settings, or turn it on to use the default Slack."),
    )
}

fn settings_with(ctx: &UiCtx, name: &str, v: &Values, target: &Target, error: Option<&str>) -> String {
    let delete = h(&ctx.t("Delete automation"));
    format!(
        "{}<section class='card'><div class='section-header'><h2>{}</h2></div>{}</section>\
<section class='card'><div class='section-header'><h2>{delete}</h2></div><p class='section-subtitle'>{}</p>\
<form method='post' action='{}/delete'>{}<button type='submit' class='btn btn-warning' data-confirm='{}'>{} {delete}</button></form></section>",
        flash_html(error, false),
        h(&ctx.t("Settings")),
        form_html(ctx, v, &target.action(), &target.fields(), &target.buttons(ctx), target.owner.as_ref()),
        h(&ctx.t("Removes it with its history and results. This cannot be undone.")),
        page(name),
        ctx.csrf_input(),
        h(&ctx.tf("Delete {name} with its history and results?", &[("name", &v.label)])),
        icon("delete"),
    )
}

/// The Settings view of `entry`.
pub(crate) fn settings_view(ctx: &UiCtx, name: &str, entry: &Value) -> String {
    let Some(draft) = Draft::from_entry(entry) else {
        return String::new();
    };
    let target = Target { name: Some(name.into()), card: None, owner: Owner::of(ctx, draft.bot.as_deref()) };
    settings_with(ctx, name, &Values::from_draft(&draft), &target, None)
}

// ---- POSTs ---------------------------------------------------------------------------

fn card_of(form: &Form) -> Option<Card> {
    let id = form.first("draft").filter(|s| !s.is_empty())?;
    Some(Card { id: id.into(), session: form.first("session").unwrap_or("").into() })
}

/// Uses up the card, so it cannot be approved as well; `false` when it was used.
fn take(ctx: &UiCtx, card: Option<&Card>) -> bool {
    card.is_none_or(|c| {
        pending::claim(&crate::chat_tool::tools_env(ctx.state), &c.id, &c.session, None).is_some()
    })
}

fn used(ctx: &UiCtx) -> UiResponse {
    UiResponse::flash_redirect(false, &ctx.t("This action expired or was already handled."), "/loops")
}

fn create(ctx: &UiCtx) -> UiResponse {
    let form = ctx.form();
    let values = Values::from_form(&form);
    let card = card_of(&form);
    let before = card.as_ref().and_then(|c| card_draft(ctx, c)).map(|(d, _)| d);
    if card.is_some() && before.is_none() {
        return used(ctx);
    }
    let again = |error: &str| {
        let target = Target { name: None, card: card.clone(), owner: None };
        UiResponse::html(catalog_with(ctx, &sheet(ctx, &values, &target, Some(error))))
    };
    let draft = match values.draft(ctx, &form, before.as_ref()) {
        Ok(d) => d,
        Err(e) => return again(&ctx.t(&e)),
    };
    if !take(ctx, card.as_ref()) {
        return used(ctx);
    }
    let on = form.first("turn_on") == Some("1");
    match custom::create(&store(ctx), &draft, on, local_now(ctx)) {
        Ok(name) => {
            let message = if on {
                ctx.tf("{name} is on", &[("name", &draft.label)])
            } else {
                ctx.tf("Saved {name}, turned off. Run it once to try it, then turn it on.", &[("name", &draft.label)])
            };
            UiResponse::flash_redirect(true, &message, &page(&name))
        }
        Err(e) => again(&ctx.t(&e)),
    }
}

fn edit(ctx: &UiCtx) -> UiResponse {
    let name = ctx.param("name").to_string();
    let store = store(ctx);
    let Some(current) = store.get(&name).as_ref().and_then(Draft::from_entry) else {
        return UiResponse::flash_redirect(false, &ctx.tf("Unknown automation {name}", &[("name", &name)]), "/loops");
    };
    let form = ctx.form();
    let values = Values::from_form(&form);
    let card = card_of(&form);
    let before = match &card {
        None => current,
        Some(c) => match card_draft(ctx, c) {
            Some((d, Some(n))) if n == name => d,
            _ => return used(ctx),
        },
    };
    let saved = values.draft(ctx, &form, Some(&before)).and_then(|mut draft| {
        // Set elsewhere (Settings, the schedule row); this form does not show it.
        let late = before.schedule.as_ref().and_then(|s| s.get("max_late_minutes"));
        if let (Some(late), Some(s)) = (late, draft.schedule.as_mut()) {
            if s["frequency"] != "hourly" {
                s["max_late_minutes"] = late.clone();
            }
        }
        if !take(ctx, card.as_ref()) {
            return Err(ctx.t("This action expired or was already handled."));
        }
        custom::update(&store, &name, &draft, local_now(ctx))
    });
    match saved {
        Ok(()) => UiResponse::flash_redirect(
            true,
            &ctx.tf("Saved {name}", &[("name", &values.label)]),
            &format!("{}?view=settings", page(&name)),
        ),
        Err(e) => {
            let e = ctx.t(&e);
            let target = Target { name: Some(name.clone()), card, owner: Owner::of(ctx, before.bot.as_deref()) };
            if target.card.is_some() {
                return UiResponse::html(catalog_with(ctx, &sheet(ctx, &values, &target, Some(&e))));
            }
            let body = settings_with(ctx, &name, &values, &target, Some(&e));
            super::loops::custom_page(ctx, &name, &body)
        }
    }
}

fn delete(ctx: &UiCtx) -> UiResponse {
    let name = ctx.param("name").to_string();
    let label = store(ctx).get(&name).map_or_else(|| name.clone(), |e| e["label"].as_str().unwrap_or(&name).to_string());
    let queue = RunQueue::new(ctx.state.home_dir.join("run_queue.json"));
    let now = ctx.state.now().to_rfc3339();
    match custom::delete(&store(ctx), &name, &queue, &ctx.state.repo_root, &now) {
        Ok(()) => UiResponse::flash_redirect(true, &ctx.tf("Deleted {name}", &[("name", &label)]), "/loops"),
        Err(e) => UiResponse::flash_redirect(false, &ctx.t(&e), &format!("{}?view=settings", page(&name))),
    }
}

#[cfg(test)]
#[path = "../custom_loop_tests.rs"]
mod tests;
