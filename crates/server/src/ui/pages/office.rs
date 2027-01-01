//! `GET /office/state`: the JSON the office view polls, one entry per loop.

use crate::ui::assets;
use crate::ui::components::{pill_bar, pill_icon_button, pill_icon_link, ICON_DASHBOARD, ICON_OFFICE};
use crate::ui::office;
use crate::ui::pyfmt::escape as h;
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use crate::ui::shell::{render_shell, ShellOpts};
use serde_json::{json, Value};

pub fn register(r: &mut Registry) {
    r.get("/office", office_page);
    r.get("/office/state", state_json);
    r.get("/office/assets/*rest", asset);
}

/// A vendored file under `assets/office/`, by exact embedded name only.
fn asset(ctx: &UiCtx) -> UiResponse {
    let rest = ctx.param("rest");
    if rest.contains("..") || rest.contains('\\') || rest.contains('\0') || rest.starts_with('/') {
        return UiResponse::not_found(ctx.lang);
    }
    let Some(body) = assets::get(&format!("office/{rest}")) else {
        return UiResponse::not_found(ctx.lang);
    };
    let body = match std::str::from_utf8(body) {
        Ok(text) if rest.ends_with(".js") => assets::versioned_brand_urls(text).into_bytes(),
        _ => body.to_vec(),
    };
    let content_type = if rest.ends_with(".js") {
        "text/javascript; charset=utf-8"
    } else {
        "text/plain; charset=utf-8"
    };
    UiResponse {
        status: 200,
        headers: vec![
            ("Content-Type".to_string(), content_type.to_string()),
            ("Cache-Control".to_string(), "public, max-age=31536000, immutable".to_string()),
        ],
        body,
    }
}

fn cookie_value(ctx: &UiCtx, name: &str) -> Option<String> {
    ctx.req.header("cookie")?.split(';').find_map(|part| {
        let (n, v) = part.trim().split_once('=')?;
        (n == name).then(|| v.to_string())
    })
}

// ---- landing: Office or Dashboard ----------------------------------------------------------

const MODE_COOKIE: &str = "loop_mode";

/// Where `GET /` should go.
pub enum Landing {
    Dashboard,
    Office,
    Choose,
}

fn mode_of(v: &str) -> Option<Landing> {
    match v {
        "office" => Some(Landing::Office),
        "dashboard" => Some(Landing::Dashboard),
        "choose" => Some(Landing::Choose),
        _ => None,
    }
}

/// `?mode=` wins over the remembered `loop_mode` cookie; with neither, the chooser. Only a
/// bare `/` is a landing: `/?session=...` and the like (flash redirects) stay on the Dashboard.
pub fn landing(ctx: &UiCtx) -> Landing {
    if let Some(l) = ctx.query().first("mode").and_then(mode_of) {
        return l;
    }
    if !ctx.req.query.is_empty() {
        return Landing::Dashboard;
    }
    match cookie_value(ctx, MODE_COOKIE).as_deref().and_then(mode_of) {
        Some(Landing::Choose) | None => Landing::Choose,
        Some(l) => l,
    }
}

fn mode_cookie(mode: &str) -> (String, String) {
    ("Set-Cookie".to_string(), format!("{MODE_COOKIE}={mode}; Path=/; Max-Age=31536000; SameSite=Lax"))
}

/// The `Set-Cookie` header remembering an explicit `?mode=dashboard` choice.
pub fn dashboard_cookie_header(ctx: &UiCtx) -> Option<(String, String)> {
    (ctx.query().first("mode") == Some("dashboard")).then(|| mode_cookie("dashboard"))
}

/// Marks `<html>` with a class the stylesheet keys the page's chrome off.
fn with_html_class(html: String, class: &str) -> String {
    html.replacen("<html ", &format!("<html class=\"{class}\" "), 1)
}

const CHOOSER_CSS: &str = "<style>\
html.chooser-mode .sidebar,html.chooser-mode .topbar,html.chooser-mode .status-bar,html.chooser-mode .ai-panel,html.chooser-mode .app-bg,html.chooser-mode .update-banner{display:none!important}\
html.chooser-mode .content-area,html.chooser-mode .main-scroll,html.chooser-mode .wrap{margin:0;padding:0;max-width:none;border-radius:0;overflow:visible}\
.chooser{color-scheme:dark;--md-primary:#0A84FF;--md-primary-container:#1B3A5E;--md-on-primary-container:#64B1FF;--md-surface-dim:#1C1C1E;--md-surface:#242426;\
--md-on-surface:#F5F5F7;--md-on-surface-variant:#AEAEB2;--md-outline-variant:#3A3A3C}\
.chooser{position:fixed;top:0;left:0;right:0;bottom:0;z-index:100;display:flex;overflow:auto;box-sizing:border-box;padding:2rem 1.25rem;color:var(--md-on-surface);\
background:radial-gradient(900px 520px at 50% 18%,color-mix(in srgb,var(--md-primary) 14%,transparent),transparent 70%),var(--md-surface-dim)}\
.chooser-inner{margin:auto;width:min(760px,100%);display:flex;flex-direction:column;align-items:center;gap:2.25rem;text-align:center}\
.chooser-lang{position:fixed;top:1rem;right:1.25rem;z-index:101}\
.chooser-lang button,.chooser-lang .icon{color:var(--md-on-surface-variant)}\
.chooser-mark{display:grid;place-items:center;margin:0 auto}\
.chooser-mark .brand-mark{width:96px;height:96px}\
.chooser-brand{display:flex;justify-content:center}.chooser-name{display:block;height:76px;width:auto}\
.chooser h1{margin:.6rem 0 0;font-size:clamp(2rem,5vw,2.9rem);font-weight:750;letter-spacing:-.02em;line-height:1.1}\
.chooser-sub{margin:.55rem 0 0;font-size:1.05rem;color:var(--md-on-surface-variant)}\
.chooser-human{display:inline-flex;align-items:center;gap:.55rem;margin:1.1rem 0 0;padding:.4rem .95rem .4rem .75rem;border-radius:999px;font-size:.88rem;font-weight:600;letter-spacing:.01em;\
color:var(--md-on-primary-container);background:color-mix(in srgb,var(--md-primary-container) 80%,transparent);border:1px solid color-mix(in srgb,var(--md-primary) 28%,transparent)}\
.chooser-human i{position:relative;width:16px;height:16px;border-radius:50%;border:2px solid var(--md-primary)}\
.chooser-human i::after{content:'';position:absolute;left:50%;top:50%;width:6px;height:6px;margin:-3px 0 0 -3px;border-radius:50%;background:var(--md-primary)}\
@media(prefers-reduced-motion:no-preference){.chooser-human i::after{animation:chooser-orbit 4s linear infinite}}\
@keyframes chooser-orbit{from{transform:rotate(0) translateX(3px)}to{transform:rotate(360deg) translateX(3px)}}\
.chooser-grid{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:1.25rem;width:100%}\
.chooser-card{display:flex;flex-direction:column;align-items:flex-start;gap:.5rem;box-sizing:border-box;padding:1.75rem;text-align:left;color:inherit;text-decoration:none;border-radius:28px;\
border:1px solid color-mix(in srgb,var(--md-outline-variant) 70%,transparent);\
background:color-mix(in srgb,var(--md-surface) 82%,transparent);-webkit-backdrop-filter:saturate(180%) blur(24px);backdrop-filter:saturate(180%) blur(24px);\
box-shadow:0 1px 2px rgba(0,0,0,.06),0 12px 32px rgba(0,0,0,.10)}\
.chooser-card:hover{border-color:color-mix(in srgb,var(--md-primary) 55%,transparent);box-shadow:0 2px 4px rgba(0,0,0,.08),0 18px 44px rgba(0,0,0,.16);text-decoration:none}\
.chooser-card:focus-visible{outline:3px solid color-mix(in srgb,var(--md-primary) 70%,transparent);outline-offset:3px;text-decoration:none}\
.chooser-card:active{transform:scale(.99)}\
.chooser-tile{display:grid;place-items:center;width:52px;height:52px;margin-bottom:.6rem;border-radius:15px;background:var(--md-primary-container);color:var(--md-on-primary-container)}\
.chooser-tile .icon{width:28px;height:28px}\
.chooser-card strong{font-size:1.3rem;font-weight:600;letter-spacing:-.01em}\
.chooser-card span.chooser-text{font-size:.98rem;line-height:1.45;color:var(--md-on-surface-variant)}\
.chooser-open{display:inline-flex;align-items:center;gap:.3rem;margin-top:auto;padding-top:1rem;font-weight:500;color:var(--md-primary)}\
.chooser-open .icon{width:18px;height:18px}\
.chooser-hint{margin:0;font-size:.9rem;color:var(--md-on-surface-variant)}\
@keyframes chooser-assemble{from{opacity:0;transform:scale(.6) rotate(-12deg)}60%{opacity:1}to{opacity:1;transform:none}}\
@media(prefers-reduced-motion:no-preference){.chooser-mark .brand-mark{animation:chooser-assemble 1.1s cubic-bezier(.22,1,.36,1) both}}\
@media(prefers-reduced-motion:no-preference){.chooser-card{transition:transform .18s ease,box-shadow .18s ease,border-color .18s ease}.chooser-card:hover{transform:translateY(-3px)}}\
@media(max-width:640px){.chooser-grid{grid-template-columns:1fr}.chooser-card{padding:1.4rem}}\
</style>";

/// The landing page: a centred pair of cards, one per mode.
pub fn chooser_response(ctx: &UiCtx) -> UiResponse {
    let open = ctx.t("Open");
    let card = |href: &str, icon: &str, title: String, text: String| {
        format!(
            "<a class='chooser-card' href='{href}'><span class='chooser-tile'>{}</span><strong>{}</strong>\
<span class='chooser-text'>{}</span><span class='chooser-open'>{}{}</span></a>",
            crate::ui::icons::icon(icon),
            h(&title),
            h(&text),
            h(&open),
            crate::ui::icons::icon("arrow_forward")
        )
    };
    let brand_name = format!(
        "<img class='chooser-name' src='{}' alt='LoopX'>",
        assets::brand_url("name.png")
    );
    let body = format!(
        "{CHOOSER_CSS}<div class='chooser'><div class='chooser-lang'>{}</div><div class='chooser-inner'>\
<div><div class='chooser-mark'>{}</div><h1 class='chooser-brand'>{}</h1>\
<p class='chooser-human'><i aria-hidden='true'></i><span>{}</span></p><p class='chooser-sub'>{}</p></div>\
<div class='chooser-grid'>{}{}</div><p class='chooser-hint'>{}</p></div></div>",
        crate::ui::shell::lang_switch_html(ctx.lang),
        crate::ui::consts::ds("_BRAND_MARK_ICON"),
        brand_name,
        crate::ui::components::wordmark(&h(&ctx.t("Human in the LoopX"))),
        h(&ctx.t("Agents do the work. You make the calls.")),
        card(
            "/office",
            ICON_OFFICE,
            ctx.t("Office"),
            ctx.t("Watch your agents work in a 3D office, and ask or approve in the chat.")
        ),
        card(
            "/?mode=dashboard",
            ICON_DASHBOARD,
            ctx.t("Dashboard"),
            ctx.t("Review runs, approve what needs you, and steer your automations.")
        ),
        h(&ctx.t("You can switch any time.")),
    );
    let html = render_shell(ctx, "LoopX · LoopX Engineering", "overview", "", &body, ShellOpts { full: true, ..Default::default() });
    UiResponse::html(with_html_class(html, "chooser-mode"))
}

const OFFICE_MODE_CSS: &str = "<style>\
html.office-mode .sidebar,html.office-mode .topbar,html.office-mode .app-bg,html.office-mode .update-banner{display:none!important}\
html.office-mode .content-area,html.office-mode .main-scroll,html.office-mode .wrap{margin:0;padding:0;max-width:none;border-radius:0;overflow:hidden}\
html.office-mode .ai-panel{top:0;right:0;bottom:0;border-radius:0;box-shadow:-1px 0 0 var(--md-outline-variant,#d0d0d0)}\
html.office-mode #office{position:fixed;top:0;left:0;bottom:var(--shell-bottom);right:0;height:auto;min-height:0;border-radius:0}\
html.office-mode.ai-panel-open #office{right:var(--ai-panel-width)}\
html.office-mode .status-bar{padding:0 12px}html.office-mode.ai-panel-open .status-bar{padding-right:calc(var(--ai-panel-width) + 12px)}\
.pill-btn.office-chat-toggle{display:none}\
html.office-mode:not(.ai-panel-open) .pill-btn.office-chat-toggle{display:inline-flex}\
html.office-mode .office-panel{top:56px;max-height:calc(100% - 116px)}\
html.office-mode .app-toasts{left:60px;width:min(340px,calc(100vw - 72px))}\
#office-list:not([hidden]){position:fixed;top:0;left:0;bottom:0;right:0;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:1rem;padding:1.5rem;text-align:center}\
html.office-mode.ai-panel-open #office-list:not([hidden]){right:var(--ai-panel-width)}\
.office-fallback-link{padding:.6rem 1.2rem;border-radius:999px;background:var(--md-primary);color:var(--md-on-primary);text-decoration:none}\
@media(max-width:760px){html.office-mode.ai-panel-open #office,html.office-mode.ai-panel-open #office-list:not([hidden]){right:0}}\
</style>";

/// Opens the chat on first visit; a width the person chose or a closed chat stays as it is.
const OFFICE_CHAT_OPEN_JS: &str = "<script>try{if(localStorage.getItem('loop-ai-panel-open')===null)document.documentElement.classList.add('ai-panel-open')}catch(e){document.documentElement.classList.add('ai-panel-open')}window.__loopNoReloadOnChange=true;</script>";

/// `GET /office`: the 3D office filling the window, with the assistant docked on the right
/// and no menu: the Dashboard and Open chat pills sit top right of the office view.
fn office_page(ctx: &UiCtx) -> UiResponse {
    let controls = pill_bar(&format!(
        "{}{}",
        pill_icon_link(
            "/?mode=dashboard",
            &ctx.t("Switch to Dashboard"),
            &crate::ui::icons::icon(ICON_DASHBOARD),
            "onclick=\"try{localStorage.removeItem('loop-ai-panel-open')}catch(e){}\""
        ),
        pill_icon_button(
            &ctx.t("Open chat"),
            &crate::ui::icons::icon("chat"),
            "office-chat-toggle",
            &format!("title=\"{} (⌘O)\" aria-keyshortcuts='Meta+O' data-office-chat-toggle", h(&ctx.t("Open chat")))
        )
    ));
    let view = office_view_html(ctx).replacen("</section>", &format!("{controls}</section>"), 1);
    // What shows when the scene cannot (no WebGL, a failed load): the way to the Dashboard.
    let fallback = format!(
        "<div id='office-list' hidden><a class='office-fallback-link' href='/?mode=dashboard' onclick=\"try{{localStorage.removeItem('loop-ai-panel-open')}}catch(e){{}}\">{}</a></div>",
        h(&ctx.t("Switch to Dashboard"))
    );
    let body = format!("{OFFICE_MODE_CSS}{OFFICE_CHAT_OPEN_JS}{view}{fallback}");
    let html = render_shell(ctx, "Office · LoopX Engineering", "office", "", &body, ShellOpts { full: true, ..Default::default() });
    let mut resp = UiResponse::html(with_html_class(html, "office-mode"));
    resp.headers.push(mode_cookie("office"));
    resp
}

/// JSON that is safe inside a `<script>` element.
fn script_json(v: &Value) -> String {
    serde_json::to_string(v)
        .unwrap_or_else(|_| "{}".to_string())
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn client_strings(ctx: &UiCtx) -> Value {
    let mut all = base_strings(ctx);
    for more in [
        assign_strings(ctx),
        persona_strings(ctx),
        routine_strings(ctx),
        toast_strings(ctx),
        needs_you_strings(ctx),
        bot_strings(ctx),
    ] {
        all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    }
    all
}

/// The panel's card for what a colleague is waiting on you for.
fn needs_you_strings(ctx: &UiCtx) -> Value {
    json!({
        "needs_you": ctx.t("Needs you"),
        "open_in_needs_you": ctx.t("Open in Needs you"),
    })
}

/// The card and the screen of a colleague who is a Bot, and the way to make one of them.
fn bot_strings(ctx: &UiCtx) -> Value {
    json!({
        "replying": ctx.t("Replying"),
        "job": ctx.t("Job"),
        "last_message": ctx.t("Latest message"),
        "open_chat": ctx.t("Open chat"),
        "make_bot": ctx.t("Make {name} a Bot"),
    })
}

/// The bottom-left notifications: a run starting, its step, its outcome.
fn toast_strings(ctx: &UiCtx) -> Value {
    json!({
        "toast_started": ctx.t("{loop} started a run"),
        "toast_step": ctx.t("{loop}: {step}"),
        "toast_done": ctx.t("{loop} finished its run"),
        "toast_failed": ctx.t("{loop} failed"),
        "toast_waiting": ctx.t("{loop} is waiting for your approval"),
    })
}

/// The colleague card's break and conversation controls, and the lines of an assigned chat.
fn assign_strings(ctx: &UiCtx) -> Value {
    json!({
        "take_break": ctx.t("Take a break"),
        "coffee_break": ctx.t("Coffee break"),
        "read_break": ctx.t("Read in the library"),
        "call_back": ctx.t("Call back to desk"),
        "talk_about": ctx.t("Talk with a colleague"),
        "any_topic": ctx.t("Any topic…"),
        "chat_with": ctx.t("Chat with {name}"),
        "unavailable": ctx.t("{name} is busy or away right now"),
        "human_1": ctx.t("weekend plans"),
        "human_2": ctx.t("favourite food"),
        "human_3": ctx.t("a good movie"),
        "human_4": ctx.t("travel"),
        "human_5": ctx.t("music"),
        "human_6": ctx.t("sports"),
        "human_7": ctx.t("pets"),
        "human_8": ctx.t("the weather"),
        "talk_line_1": ctx.t("Hey, got any thoughts on {topic}?"),
        "talk_line_2": ctx.t("Hmm, {topic}... I would love to hear more."),
        "talk_line_3": ctx.t("Ha, that reminds me of something from last week."),
        "talk_line_4": ctx.t("We should chat about {topic} over coffee sometime.")
    })
}

/// Each colleague's role and one line about them; their names are not translated.
fn persona_strings(ctx: &UiCtx) -> Value {
    json!({
        "persona_E1_role": ctx.t("Senior Software Engineer"),
        "persona_E1_bio": ctx.t("Calm and methodical. Reads every diff twice before it ships."),
        "persona_E2_role": ctx.t("Software Engineer"),
        "persona_E2_bio": ctx.t("Quick and curious. First to grab a whiteboard marker."),
        "persona_E3_role": ctx.t("QA Engineer"),
        "persona_E3_bio": ctx.t("Breaks things on purpose so customers never do."),
        "persona_E4_role": ctx.t("Video Producer"),
        "persona_E4_bio": ctx.t("Storyboards everything, even lunch."),
        "persona_E5_role": ctx.t("Support Lead"),
        "persona_E5_bio": ctx.t("Answers your question before you finish asking it."),
    })
}

/// What a colleague is doing between tasks (their name tag and card), the stand-up's lines and
/// the room's signs.
fn routine_strings(ctx: &UiCtx) -> Value {
    json!({
        "doing_coffee": ctx.t("Making a coffee"),
        "doing_water": ctx.t("At the water cooler"),
        "doing_fridge": ctx.t("Grabbing a snack"),
        "doing_print": ctx.t("At the printer"),
        "doing_read": ctx.t("Reading in the library"),
        "doing_sofa": ctx.t("On the lounge sofa"),
        "doing_phone": ctx.t("On a call"),
        "doing_whiteboard": ctx.t("At the whiteboard"),
        "doing_studio": ctx.t("Watching the shoot"),
        "doing_window": ctx.t("Looking out of the window"),
        "doing_collab": ctx.t("Working at the big table"),
        "doing_lunch": ctx.t("Having lunch"),
        "doing_standup": ctx.t("In the stand-up"),
        "doing_pair": ctx.t("Pairing with {name}"),
        "doing_visit": ctx.t("Talking with {name}"),
        "doing_back": ctx.t("Heading back to the desk"),
        "standup_ok": ctx.t("{loop} ran cleanly. No blockers."),
        "standup_failed": ctx.t("{loop} failed on its last run. I'm on it."),
        "standup_waiting": ctx.t("{loop} is waiting on a decision from you."),
        "standup_disabled": ctx.t("{loop} is still switched off."),
        "standup_none": ctx.t("Nothing new from me. No blockers."),
        "standup_chat": ctx.t("Answering questions as they come in."),
        "standup_end": ctx.t("Thanks, everyone. Back to it!"),
        "meeting_room": ctx.t("Meeting room"),
        "kitchen": ctx.t("Kitchen"),
        "studio": ctx.t("Studio"),
        "library": ctx.t("Library"),
        "under_way": ctx.t("In progress"),
        "quiet": ctx.t("Nothing in progress"),
        "last_ran": ctx.t("Last run {ago}"),
        "ago_m": ctx.t("{n}m ago"),
        "ago_h": ctx.t("{n}h ago"),
        "ago_d": ctx.t("{n}d ago"),
        "not_run": ctx.t("Not run yet"),
    })
}

fn base_strings(ctx: &UiCtx) -> Value {
    json!({
        "state_working": ctx.t("Working"),
        "state_waiting": ctx.t("Waiting for you"),
        "state_idle": ctx.t("Idle"),
        "state_failed": ctx.t("Failed"),
        "state_disabled": ctx.t("Disabled"),
        "run_now": ctx.t("Run now"),
        "enable": ctx.t("Enable"),
        "disable": ctx.t("Disable"),
        "stale": ctx.t("Showing last known state"),
        "animate": ctx.t("Animate the office"),
        "animate_hint": ctx.t("Your system's Reduce Motion setting is on, so the office stays still. Turn this on to animate it anyway."),
        "no_webgl": ctx.t("The office view needs WebGL, which this browser has turned off. Use the Dashboard instead."),
        "canvas_label": ctx.t("3D office: the LoopX team at work in an open-plan office"),
        "loops": ctx.t("Automations"),
        "board_empty": ctx.t("Nothing is running"),
        "no_loops": ctx.t("No automations yet"),
        "answering": ctx.t("Answering your question"),
        "topic_1": ctx.t("Should the daily review run earlier?"),
        "topic_2": ctx.t("Which automation is costing us the most time?"),
        "topic_3": ctx.t("Can we trust the inbox triage on its own yet?"),
        "topic_4": ctx.t("What should we automate next?"),
        "topic_5": ctx.t("Are any approvals piling up?"),
        "topic_failed": ctx.t("Why did {loop} fail last time?"),
        "topic_waiting": ctx.t("{loop} needs a decision. Who takes it?"),
        "topic_ok": ctx.t("{loop} ran cleanly. Can it run more often?"),
        "topic_disabled": ctx.t("Is {loop} still worth keeping switched off?"),
        "action_failed": ctx.t("Action failed"),
        "close": ctx.t("Close"),
        "reload": ctx.t("Reload the page and try again"),
        "context_lost": ctx.t("The 3D view stopped (graphics were reset). Reload the page."),
        "style_failed": ctx.t("This office style could not be shown. The one you had is still here."),
        "load_failed": ctx.t("The office view could not load. Use the Dashboard instead."),
    })
}

/// Runs when the entry module (or something it imports) fails to load: shows the List
/// with the translated note, as `office.js` itself does when WebGL is missing.
const LOAD_FAILED_JS: &str = "var r=document.getElementById('office'),l=document.getElementById('office-list'),p=document.createElement('p');p.className='office-note';p.setAttribute('role','status');try{p.textContent=JSON.parse(document.getElementById('office-i18n').textContent).load_failed||''}catch(e){}if(r)r.hidden=true;if(l){l.prepend(p);l.hidden=false}";

// A small drawing of each style's floor and what lies round it, for its card.
const RIVERSIDE_PLAN: &str = "<rect width='96' height='60' fill='#a9c39a'/><path d='M0 11C24 1 52 15 72 9s18 14 24 34' fill='none' stroke='#8fc0dc' stroke-width='8'/><rect x='14' y='17' width='62' height='33' rx='1' fill='#e9dcc8'/><rect x='14' y='17' width='17' height='13' fill='#b3bbc4'/><rect x='20' y='34' width='26' height='11' rx='1' fill='#a9b6c2'/><g fill='#b98f5e'><rect x='23' y='38' width='8' height='3'/><rect x='35' y='38' width='8' height='3'/><rect x='50' y='41' width='10' height='4'/></g><rect x='36' y='18' width='18' height='2.5' fill='#66745f'/>";
const ORCHARD_PLAN: &str = "<rect width='96' height='60' fill='#9cc083'/><g fill='#5f8f50'><circle cx='10' cy='12' r='4'/><circle cx='24' cy='7' r='4'/><circle cx='39' cy='4' r='4'/><circle cx='54' cy='4' r='4'/></g><g fill='#f0cfd2'><circle cx='5' cy='25' r='4'/><circle cx='91' cy='27' r='4'/></g><circle cx='77' cy='8' r='8' fill='#8fc0dc'/><path d='M8 28Q48 4 88 28L72 55Q48 42 24 55Z' fill='#f4f3ef'/><path d='M8 28Q48 4 88 28' fill='none' stroke='#c3ccd3' stroke-width='1.6'/><g fill='none' stroke='#d8b98c' stroke-width='3.4'><path d='M23 35L32 30'/><path d='M41 27H55'/><path d='M64 30L73 35'/></g><g fill='#5b7c9e' stroke='#eceae4' stroke-width='1.4'><path d='M8 28L0 35V60H21L24 55Z'/><path d='M88 28L96 35V60H75L72 55Z'/></g><circle cx='41' cy='38' r='3' fill='#7f9b72'/>";
const CAMPUS_PLAN: &str = "<rect width='96' height='60' fill='#a5cc7c'/><path d='M40 60C58 46 78 50 96 34' fill='none' stroke='#e3d9c6' stroke-width='5'/><path d='M20 8H88V29H38V53H10V18Z' fill='#e6e3dc'/><circle cx='23' cy='22' r='7.5' fill='#4aa96c'/><rect x='41' y='16' width='16' height='11' fill='#3f7de0'/><rect x='62' y='9' width='12' height='12' fill='#2aa5a0'/><rect x='12' y='37' width='9' height='14' fill='#f6bd3b'/><circle cx='29' cy='37' r='5.5' fill='#f0705a'/>";
const SKYLINE_PLAN: &str = "<rect width='96' height='60' fill='#8fa3b5'/><g fill='#b9c6d2'><rect x='2' y='3' width='11' height='13'/><rect x='18' y='0' width='9' height='8'/><rect x='66' y='0' width='13' height='7'/><rect x='84' y='5' width='10' height='14'/><rect x='1' y='24' width='8' height='12'/><rect x='88' y='28' width='8' height='14'/><rect x='2' y='46' width='13' height='12'/><rect x='80' y='50' width='14' height='10'/></g><path d='M24 12H72L81 21V50H15V21Z' fill='#4a3a30'/><rect x='34' y='18' width='22' height='4' fill='#e8e6e1'/><path d='M62 12H72L81 21V28H62Z' fill='#7d8f9f'/><g fill='#a5794f'><rect x='30' y='29' width='5' height='12'/><rect x='45' y='29' width='5' height='12'/><rect x='60' y='32' width='5' height='12'/></g><rect x='17' y='38' width='4' height='9' fill='#2f6b55'/>";
const GREENHOUSE_PLAN: &str = "<rect width='96' height='60' fill='#9ac487'/><g fill='#5d9455'><circle cx='8' cy='9' r='5'/><circle cx='30' cy='5' r='4'/><circle cx='88' cy='9' r='5'/><circle cx='70' cy='5' r='4'/><circle cx='6' cy='53' r='4'/><circle cx='91' cy='54' r='4'/></g><g fill='#f0ece1' stroke='#ffffff' stroke-width='1.5'><circle cx='23' cy='33' r='15'/><circle cx='73' cy='33' r='15'/><circle cx='48' cy='30' r='20'/></g><circle cx='48' cy='32' r='6.5' fill='#c99c66'/><circle cx='48' cy='32' r='2.5' fill='#3f8a4a'/><circle cx='22' cy='27' r='5' fill='#c99c66'/><g fill='#4b9a55'><circle cx='34' cy='22' r='2.5'/><circle cx='62' cy='40' r='2.5'/><circle cx='13' cy='40' r='2.5'/><circle cx='83' cy='38' r='2.5'/><circle cx='55' cy='45' r='2.5'/></g>";
const LOFT_PLAN: &str = "<rect width='96' height='60' fill='#b9b6ae'/><rect width='96' height='13' fill='#6fa3bd'/><g fill='#ffffff'><path d='M12 9L16 2V9ZM34 9L38 2V9ZM78 9L82 2V9Z'/></g><rect x='14' y='18' width='68' height='37' fill='#9c5340'/><rect x='17' y='21' width='62' height='34' fill='#b98d63'/><rect x='20' y='22' width='18' height='4' fill='#3b4248'/><rect x='61' y='21' width='18' height='12' fill='#8fa0a8'/><rect x='24' y='36' width='11' height='6' fill='#6d4a30'/><rect x='41' y='36' width='11' height='6' fill='#6d4a30'/><rect x='60' y='37' width='10' height='6' fill='#2f7d6a'/><rect x='18' y='46' width='4' height='8' fill='#c77f3c'/>";
const KYOTO_PLAN: &str = "<rect width='96' height='60' fill='#a9b98a'/><g fill='#c7523a'><circle cx='8' cy='10' r='5'/><circle cx='27' cy='5' r='4'/><circle cx='90' cy='25' r='4'/><circle cx='6' cy='48' r='4'/></g><ellipse cx='74' cy='6' rx='16' ry='6' fill='#8cb6c4'/><rect x='13' y='13' width='70' height='42' fill='#4b4a4c'/><rect x='15' y='18' width='66' height='37' fill='#dcc49a'/><rect x='17' y='19' width='18' height='11' fill='#b9c187'/><rect x='17' y='42' width='13' height='11' fill='#b9c187'/><rect x='40' y='30' width='16' height='12' fill='#ece7da'/><circle cx='45' cy='35' r='2.5' fill='#c7523a'/><circle cx='52' cy='38' r='1.6' fill='#8a8a86'/><rect x='23' y='33' width='10' height='5' fill='#8d6740'/><rect x='64' y='35' width='10' height='5' fill='#8d6740'/>";

/// The control bar `bar.js` puts at the left of the scene: zoom, reset, the areas (in the order
/// of office.js `AREAS`), the office styles, what needs you, and help.
fn control_bar(ctx: &UiCtx) -> String {
    let icon = crate::ui::icons::icon;
    let button = |act: &str, label: String, key: &str, inner: String, attrs: &str| {
        format!(
            "<button type='button' data-act='{act}' aria-label=\"{0}\" data-tip=\"{0} ({key})\" {attrs}>{inner}</button>",
            h(&label)
        )
    };
    let areas: String = [
        ctx.t("Desks"),
        ctx.t("Meeting room"),
        ctx.t("Kitchen"),
        ctx.t("Studio"),
        ctx.t("Lounge"),
        ctx.t("Library"),
    ]
    .iter()
    .enumerate()
    .map(|(i, a)| format!("<button type='button' aria-label=\"{0}\"><span>{0}</span><kbd>{1}</kbd></button>", h(a), i + 1))
    .collect();
    let styles: String = [
        ("riverside", ctx.t("Riverside"), ctx.t("Oak and glass by a river"), RIVERSIDE_PLAN),
        ("orchard", ctx.t("Orchard"), ctx.t("Calm, pale and curved, among fruit trees"), ORCHARD_PLAN),
        ("campus", ctx.t("Campus"), ctx.t("Bright and playful, on sunny lawns"), CAMPUS_PLAN),
        ("skyline", ctx.t("Skyline"), ctx.t("Dark wood and brass, high above a city"), SKYLINE_PLAN),
        ("greenhouse", ctx.t("Greenhouse"), ctx.t("Three glass domes full of plants"), GREENHOUSE_PLAN),
        ("loft", ctx.t("Loft"), ctx.t("A brick warehouse on the harbor"), LOFT_PLAN),
        ("kyoto", ctx.t("Kyoto"), ctx.t("Timber and paper round a quiet garden"), KYOTO_PLAN),
    ]
    .iter()
    .map(|(id, name, about, plan)| {
        format!(
            "<button type='button' data-style='{id}' aria-pressed='false'><svg viewBox='0 0 96 60' aria-hidden='true'>{plan}</svg><span><b>{}</b><small>{}</small></span></button>",
            h(name),
            h(about)
        )
    })
    .collect();
    let tips: String = [
        (ctx.t("Move around"), ctx.t("Drag")),
        (ctx.t("Turn the view"), ctx.t("Right-drag or two fingers")),
        (ctx.t("Zoom"), ctx.t("Scroll, or + and −")),
        (ctx.t("Look closer"), ctx.t("Click a person or a screen")),
        (ctx.t("Go to an area"), "1 – 6".to_string()),
        (ctx.t("Next that needs you"), "N".to_string()),
        (ctx.t("Change the office style"), "S".to_string()),
        (ctx.t("Reset the office"), "0".to_string()),
    ]
    .iter()
    .map(|(what, how)| format!("<dt>{}</dt><dd>{}</dd>", h(what), h(how)))
    .collect();
    format!(
        "<template id='office-bar'><div class='office-bar' role='toolbar' aria-orientation='vertical'>\
<div class='office-bar-group'>{}{}{}</div><div class='office-bar-group'>{}{}{}</div>{}\
<div class='office-pop office-styles' role='group' aria-label=\"{}\" hidden>{styles}</div>\
<div class='office-pop office-areas' role='group' aria-label=\"{}\" hidden>{areas}</div>\
<div class='office-pop office-help' role='group' aria-label=\"{}\" hidden><h3>{}</h3><dl>{tips}</dl></div>\
</div></template>",
        button("in", ctx.t("Zoom in"), "+", icon("add"), ""),
        button("out", ctx.t("Zoom out"), "−", icon("remove"), ""),
        button("reset", ctx.t("Reset the office"), "0", icon("reset"), ""),
        button("areas", ctx.t("Areas"), "1–6", icon("place"), "aria-expanded='false'"),
        button("styles", ctx.t("Office style"), "S", icon("palette"), "aria-expanded='false'"),
        button("help", ctx.t("How to move around"), "?", icon("help"), "aria-expanded='false'"),
        button("next", ctx.t("Next that needs you"), "N", format!("{}<span class='office-bar-count'></span>", icon("bell")), &format!("data-counted=\"{}\" hidden", h(&ctx.t("Next that needs you, {count} waiting")))),
        h(&ctx.t("Office style")),
        h(&ctx.t("Areas")),
        h(&ctx.t("How to move around")),
        h(&ctx.t("How to move around")),
    )
}

/// The Office view: the import map, the entry module, the panel template and the
/// translated strings the client script reads.
pub fn office_view_html(ctx: &UiCtx) -> String {
    // office.js passes its own ?v= on to the modules it imports.
    let version = assets::version_of("office/");
    let token = ctx.state.csrf_token.clone();
    format!(
        "<style>\
#office{{position:relative;height:calc(100vh - 220px);min-height:480px;border-radius:12px;overflow:hidden;background:#20232a}}\
#office canvas{{display:block;width:100%;height:100%}}\
.office-tod{{position:absolute;right:12px;bottom:12px;display:flex;gap:2px;padding:2px;border-radius:999px;background:rgba(20,22,28,.72)}}\
.office-tod.office-motion{{right:auto;left:12px}}\
.office-tod button{{font:inherit;font-size:.8rem;padding:.2rem .7rem;border:0;border-radius:999px;background:none;color:#e6e8ee;cursor:pointer}}\
.office-tod button[aria-pressed='true']{{background:rgba(255,255,255,.18);color:#fff}}\
.office-note{{margin:0 0 1rem}}\
.office-panel{{position:absolute;top:12px;right:12px;max-height:calc(100% - 68px);width:min(300px,calc(100% - 24px));box-sizing:border-box;overflow:auto;padding:1rem;border-radius:12px;background:rgba(20,22,28,.94);color:#e6e8ee;font-size:.9rem;box-shadow:0 8px 28px rgba(0,0,0,.4)}}\
.office-panel-close{{position:absolute;top:.5rem;right:.5rem;font:inherit;font-size:.8rem;padding:.2rem .6rem;border:0;border-radius:999px;background:rgba(255,255,255,.12);color:inherit;cursor:pointer}}\
.office-panel-name{{margin:0 3.5rem .15rem 0;color:inherit;font-size:1.1rem;word-break:break-word}}\
.office-panel-role{{margin:0 0 .35rem;color:#c9ced8;font-size:.85rem;font-weight:600}}\
.office-panel-bio{{margin:0 0 .7rem;color:#9aa1ad;font-size:.82rem;line-height:1.35}}\
.office-panel-state{{display:inline-block;margin:0 0 .8rem;padding:.15rem .7rem;border-radius:999px;background:rgba(255,255,255,.12);font-size:.8rem}}\
.office-panel-state::before{{content:'';display:inline-block;width:.55rem;height:.55rem;margin-right:.4rem;border-radius:50%;background:#7d8590}}\
.office-panel-state[data-state='working']::before{{background:#3ddc84}}\
.office-panel-state[data-state='waiting']::before{{background:#ffb020}}\
.office-panel-state[data-state='failed']::before{{background:#ff5252}}\
.office-panel-state[data-state='disabled']::before{{background:#6b7280}}\
.office-panel-note{{margin:0 0 .8rem;color:#9aa1ad;font-size:.85rem}}\
.office-panel .office-panel-loops{{list-style:none;padding:0}}.office-panel-loop{{display:flex;flex-wrap:wrap;align-items:center;gap:.3rem .6rem;padding:.55rem 0;border-top:1px solid rgba(255,255,255,.1)}}.office-panel-loop .office-panel-state{{margin:0;font-size:.75rem}}.office-panel-loop .office-panel-actions{{flex-basis:100%;margin-top:.2rem}}\
.office-panel-empty{{margin:.3rem 0 0;color:#9aa1ad}}\
.office-panel h3{{margin:.8rem 0 .3rem;font-size:.8rem;color:#9aa1ad;font-weight:600}}\
.office-panel ul{{margin:0;padding-left:1.1rem}}.office-panel a{{color:#8ab4f8}}\
.office-panel-actions{{display:flex;flex-wrap:wrap;gap:.5rem;margin-top:1rem;align-items:center}}\
.office-panel-assign h3{{margin:.9rem 0 .3rem}}.office-panel-row{{display:flex;flex-wrap:wrap;gap:.5rem;margin:.3rem 0}}.office-panel-assign-msg{{margin:.3rem 0 0;color:#e8b04a;font-size:.8rem}}.office-panel-assign button{{font:inherit;font-size:.8rem;padding:.3rem .8rem;border:0;border-radius:999px;background:var(--primary,#1a73e8);color:#fff;cursor:pointer}}.office-panel-assign button[aria-disabled='true']{{opacity:.45;cursor:not-allowed}}\
.office-panel-actions button{{font:inherit;font-size:.8rem;padding:.3rem .8rem;border:0;border-radius:999px;background:var(--primary,#1a73e8);color:#fff;cursor:pointer}}\
.office-panel-actions button[data-act='toggle']{{background:rgba(255,255,255,.14);color:inherit}}\
.office-panel-actions button[aria-disabled='true']{{opacity:.45;cursor:not-allowed}}\
.office-panel button:focus-visible,.office-panel a:focus-visible,#office:focus-visible{{outline:2px solid #8ab4f8;outline-offset:2px}}\
/* The topic field and its suggestions, drawn like a macOS combo box and menu. */\
.office-combo{{position:relative}}\
.office-panel-topic{{width:100%;box-sizing:border-box;font:13px/1.3 -apple-system,BlinkMacSystemFont,'SF Pro Text',system-ui,sans-serif;padding:.38rem 2rem .38rem .6rem;border-radius:6px;border:.5px solid rgba(255,255,255,.18);background:rgba(255,255,255,.07);color:inherit;box-shadow:inset 0 .5px 0 rgba(255,255,255,.06);outline:none}}\
.office-panel-topic::placeholder{{color:rgba(235,235,245,.38)}}\
.office-panel-topic:focus{{box-shadow:0 0 0 3px rgba(10,132,255,.5);border-color:rgba(10,132,255,.9)}}\
.office-panel-assign .office-combo-toggle{{position:absolute;top:50%;right:4px;transform:translateY(-50%);display:flex;align-items:center;justify-content:center;width:20px;height:20px;padding:0;border:0;border-radius:5px;background:linear-gradient(#3b99fc,#0a84ff);color:#fff;box-shadow:0 .5px 1px rgba(0,0,0,.4),inset 0 .5px 0 rgba(255,255,255,.25);cursor:default}}\
.office-combo-toggle svg{{width:8px;height:12px}}\
.office-panel .office-menu{{position:fixed;z-index:40;box-sizing:border-box;max-height:240px;overflow:auto;margin:0;padding:5px;list-style:none;border-radius:10px;background:rgba(36,36,40,.82);-webkit-backdrop-filter:blur(30px) saturate(190%);backdrop-filter:blur(30px) saturate(190%);border:.5px solid rgba(255,255,255,.16);box-shadow:0 0 0 .5px rgba(0,0,0,.7),0 12px 36px rgba(0,0,0,.5);font:13px/1.25 -apple-system,BlinkMacSystemFont,'SF Pro Text',system-ui,sans-serif;color:rgba(255,255,255,.88);cursor:default;user-select:none;-webkit-user-select:none}}\
.office-panel .office-menu[hidden]{{display:none}}\
.office-menu-item{{position:relative;padding:3px 10px 3px 22px;border-radius:5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}}\
.office-menu-item[data-checked='true']::before{{content:'\u{2713}';position:absolute;left:7px;font-weight:600}}\
.office-menu-item[aria-selected='true']{{background:#0a84ff;color:#fff}}\
@media(prefers-reduced-transparency:reduce){{.office-panel .office-menu{{background:#2a2a2e;-webkit-backdrop-filter:none;backdrop-filter:none}}}}\
.office-panel-error{{margin:.8rem 0 0;color:#ff8a80}}\
.office-panel-needs{{margin:0 0 .9rem;padding:.2rem .8rem;border-radius:12px;background:rgba(255,176,32,.1);box-shadow:inset 0 0 0 .5px rgba(255,176,32,.35)}}\
.office-panel-needs h3{{margin:.55rem 0 .1rem;color:#ffcf70}}\
.office-panel .office-panel-needs ul{{list-style:none;margin:0;padding:0}}\
.office-panel-needs li{{padding:.5rem 0;border-top:.5px solid rgba(255,255,255,.12)}}.office-panel-needs li:first-child{{border-top:0}}\
.office-panel-needs p{{margin:0 0 .4rem;line-height:1.35;word-break:break-word}}\
.office-panel-needs a{{display:inline-flex;align-items:center;box-sizing:border-box;height:28px;padding:0 .8rem;border-radius:999px;background:rgba(255,255,255,.14);color:#fff;font-size:.8rem;text-decoration:none;transition:background .2s ease}}\
.office-panel-needs a:hover{{background:rgba(255,255,255,.22)}}\
.office-panel-bot{{margin:0 0 .9rem}}.office-panel .office-panel-bot h3{{margin:.55rem 0 .15rem}}.office-panel .office-panel-bot h3:first-child{{margin-top:0}}\
.office-panel-boticon{{display:flex;align-items:center;justify-content:center;width:32px;height:32px;margin-bottom:.6rem;border-radius:50%;color:#fff}}.office-panel-boticon .icon{{width:66%;height:66%}}.office-panel .office-panel-boticon+h3{{margin-top:0}}\
.office-panel-bot p{{display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:4;overflow:hidden;margin:0;line-height:1.4;overflow-wrap:anywhere}}\
.office-panel-bot a{{display:inline-flex;align-items:center;box-sizing:border-box;min-height:28px;margin-top:.7rem;padding:.2rem .8rem;border-radius:999px;background:rgba(255,255,255,.14);color:#fff;font-size:.8rem;line-height:1.25;overflow-wrap:anywhere;text-decoration:none;transition:background .2s ease}}\
.office-panel-bot a:hover{{background:rgba(255,255,255,.22)}}.office-panel-bot a:only-child{{margin-top:0}}\
.office-panel[aria-busy='true']{{cursor:progress}}\
.office-stale{{position:absolute;left:50%;top:12px;transform:translateX(-50%);margin:0;padding:.25rem .8rem;border-radius:999px;background:rgba(120,70,0,.88);color:#fff;font-size:.8rem}}\
.office-stale[hidden]{{display:none}}\
.office-bar{{position:absolute;top:50%;left:12px;transform:translateY(-50%);z-index:5;display:flex;flex-direction:column;gap:8px}}\
.office-bar-group{{display:flex;flex-direction:column;border-radius:18px;background:rgba(20,22,28,.78)}}\
.office-bar button{{position:relative;box-sizing:border-box;font:inherit;border:0;color:#e6e8ee;cursor:pointer;transition:background .2s ease,color .2s ease}}\
.office-bar button[data-act]{{display:flex;align-items:center;justify-content:center;width:36px;height:36px;padding:0;border-radius:18px;background:none}}\
.office-bar button[data-act] .icon{{width:18px;height:18px}}\
.office-bar button[data-act]:hover,.office-bar button[aria-expanded='true']{{background:rgba(255,255,255,.18);color:#fff}}\
.office-bar button[data-act='next']{{background:rgba(20,22,28,.78)}}.office-bar button[data-act='next']:hover{{background:rgba(20,22,28,.92)}}\
.office-bar button[hidden]{{display:none}}\
.office-bar-count{{position:absolute;top:-5px;left:20px;box-sizing:border-box;min-width:18px;height:18px;padding:0 5px;border-radius:9px;background:#ffb020;color:#231600;font-size:11px;font-weight:700;line-height:18px;text-align:center}}\
.office-bar button[data-tip]::after{{content:attr(data-tip);position:absolute;left:44px;top:50%;transform:translateY(-50%);padding:.3rem .65rem;border-radius:8px;background:rgba(20,22,28,.94);color:#e6e8ee;font-size:.78rem;font-weight:400;line-height:1.3;white-space:nowrap;opacity:0;visibility:hidden;pointer-events:none;transition:opacity .2s ease}}\
.office-bar button[data-tip]:hover::after,.office-bar button[data-tip]:focus-visible::after{{opacity:1;visibility:visible}}\
.office-bar button[aria-expanded='true']::after{{display:none}}\
.office-bar button:focus-visible{{outline:2px solid #8ab4f8;outline-offset:2px}}\
.office-pop{{position:absolute;left:46px;top:50%;transform:translateY(-50%);max-height:min(460px,calc(100vh - 40px));overflow-y:auto;box-sizing:border-box;padding:6px;border-radius:14px;background:rgba(30,32,38,.94);color:#e6e8ee;font-size:.85rem;box-shadow:0 8px 28px rgba(0,0,0,.35),inset 0 0 0 .5px rgba(255,255,255,.14)}}\
.office-pop[hidden]{{display:none}}\
.office-areas{{width:200px}}\
.office-areas button{{display:flex;align-items:center;justify-content:space-between;width:100%;height:32px;padding:0 10px;border-radius:8px;background:none;text-align:left}}\
.office-areas button:hover,.office-areas button:focus-visible{{background:#0a84ff;color:#fff}}\
.office-areas kbd{{font:inherit;font-size:.78rem;opacity:.6}}\
.office-styles{{width:min(300px,calc(100vw - 80px))}}\
.office-styles button{{display:flex;align-items:center;gap:12px;width:100%;height:60px;padding:5px 10px 5px 6px;border-radius:10px;background:none;text-align:left}}\
.office-styles button:hover{{background:rgba(255,255,255,.12)}}\
.office-styles svg{{flex:none;width:77px;height:48px;border-radius:7px}}\
.office-styles button[aria-pressed='true'] svg{{box-shadow:0 0 0 2px #20232a,0 0 0 4px #0a84ff}}\
.office-styles span{{display:flex;flex-direction:column;gap:2px;min-width:0}}\
.office-styles b{{font-size:.9rem;font-weight:600}}.office-styles small{{color:#aab0bb;font-size:.78rem;line-height:1.3}}\
#office[aria-busy='true'] .office-styles button{{cursor:progress}}\
.office-help{{width:max-content;max-width:min(330px,calc(100vw - 80px));padding:14px 16px}}\
.office-help h3{{margin:0 0 .6rem;color:inherit;font-size:.9rem;font-weight:600}}\
.office-help dl{{display:grid;grid-template-columns:auto 1fr;gap:.4rem 1.2rem;margin:0}}.office-help dt{{color:#aab0bb}}.office-help dd{{margin:0}}\
@media(prefers-reduced-motion:reduce){{.office-bar button,.office-bar button::after{{transition:none!important}}}}\
</style>\
<noscript><style>#office{{display:none}}#office-list[hidden]{{display:block}}</style></noscript>\
<section id='office' aria-label=\"{label}\">\
<script type='importmap'>{{\"imports\":{{\"three\":\"/office/assets/three.module.min.js?v={version}\",\"three/addons/controls/OrbitControls.js\":\"/office/assets/OrbitControls.js?v={version}\"}}}}</script>\
<template id='office-panel'><aside class='office-panel' role='dialog' aria-label=\"{panel_label}\">\
<button type='button' class='office-panel-close' aria-label=\"{close}\">{close}</button>\
<h2 class='office-panel-name'></h2><p class='office-panel-role' hidden></p><p class='office-panel-bio' hidden></p><p class='office-panel-state'></p>\
<p class='office-panel-note' hidden></p>\
<h3>{loops}</h3><ul class='office-panel-loops'></ul><p class='office-panel-empty' hidden>{no_loops}</p>\
<p class='office-panel-error' role='alert' hidden>{action_failed}</p></aside></template>\
{bar}\
<script type='application/json' id='office-i18n'>{i18n}</script>\
<input type='hidden' id='office-csrf' value=\"{token}\">\
<script type='module' src='/office/assets/office.js?v={version}' onerror=\"{load_failed_js}\"></script>\
</section>",
        label = h(&ctx.t("3D office: the LoopX team at work in an open-plan office")),
        panel_label = h(&ctx.t("Colleague details")),
        close = h(&ctx.t("Close")),
        loops = h(&ctx.t("Automations")),
        no_loops = h(&ctx.t("No automations yet")),
        action_failed = h(&ctx.t("Action failed")),
        load_failed_js = h(LOAD_FAILED_JS),
        bar = control_bar(ctx),
        i18n = script_json(&client_strings(ctx)),
        token = h(&token),
        version = version,
    )
}

fn state_json(ctx: &UiCtx) -> UiResponse {
    UiResponse::json(200, &office::build_office_state(ctx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::routes::UiRequest;
    use crate::ui::state::UiState;
    use loopx_core::approvals::{self, NewApproval};
    use loopx_core::bots::{conversation, Bot, BotDraft, Bots};
    use serde_json::{json, Value};

    struct Fx {
        dir: tempfile::TempDir,
        state: UiState,
    }

    fn fx(loops: Value) -> Fx {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("loops.json"), loops.to_string()).unwrap();
        let state = UiState::explicit(dir.path(), &home, dir.path(), dir.path(), "tok", None);
        Fx { dir, state }
    }

    impl Fx {
        fn status(&self, name: &str, doc: &str) {
            let p = self.state.status_path_for_loop(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, doc).unwrap();
        }

        fn approval(&self) {
            let new = NewApproval {
                kind: "merge_request".into(),
                run_id: "r".into(),
                project: "p".into(),
                issue_iid: Some(1),
                title: "t".into(),
                branch: "b".into(),
                target_branch: "main".into(),
                summary: "s".into(),
                timeout_seconds: 3600,
                target: None,
            };
            approvals::create(&self.dir.path().join("outputs").join("approvals"), &new, chrono::Utc::now()).unwrap();
        }

        fn get(&self, lang: Option<&str>) -> Value {
            let mut req = UiRequest::new("GET".parse().unwrap(), "/office/state");
            if let Some(l) = lang {
                req = req.with_header("accept-language", l);
            }
            let resp = Registry::with_pages().dispatch(&self.state, &req).expect("route");
            assert_eq!(resp.status, 200);
            serde_json::from_str(&resp.body_text()).unwrap()
        }
    }

    fn four() -> Value {
        json!([
            {"name": "issue-loop", "enabled": true},
            {"name": "off-loop", "enabled": false},
            {"name": "busy-loop", "enabled": true},
            {"name": "never-loop", "enabled": true},
        ])
    }

    fn by<'a>(doc: &'a Value, name: &str) -> &'a Value {
        doc["loops"].as_array().unwrap().iter().find(|l| l["name"] == name).unwrap()
    }

    fn running_now() -> String {
        format!(r#"{{"state":"running","pid":{},"updated_at":"2026-01-01T00:00:00Z"}}"#, std::process::id())
    }

    #[test]
    fn state_json_has_one_entry_per_registered_loop() {
        let f = fx(four());
        f.status("off-loop", r#"{"state":"running","pid":999999999}"#);
        f.status("busy-loop", &running_now());
        f.status("issue-loop", r#"{"state":"failed","updated_at":"2026-01-02T00:00:00Z"}"#);
        let doc = f.get(None);
        let names: Vec<&str> = doc["loops"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap()).collect();
        assert_eq!(names.len(), 4, "{names:?}");
        assert_eq!(by(&doc, "busy-loop")["state"], "working");
        assert_eq!(by(&doc, "issue-loop")["state"], "failed");
        assert_eq!(by(&doc, "issue-loop")["last_run"], "2026-01-02T00:00:00Z");
        assert_eq!(by(&doc, "never-loop")["state"], "idle");
        assert!(by(&doc, "never-loop")["last_run"].is_null());
        assert_eq!(by(&doc, "busy-loop")["run_now_url"], "/loops/busy-loop/run-now");
        assert_eq!(by(&doc, "issue-loop")["run_now_url"], "/run-now");
        assert_eq!(by(&doc, "busy-loop")["toggle_url"], "/daemons/loops/busy-loop/disable");
        assert_eq!(by(&doc, "off-loop")["toggle_url"], "/daemons/loops/off-loop/enable");
        assert!(doc["generated_at"].is_string());
    }

    #[test]
    fn state_json_carries_the_running_step_for_the_notifications() {
        let f = fx(four());
        f.status("busy-loop", &format!(r#"{{"state":"running","pid":{},"current_step":"analyzing"}}"#, std::process::id()));
        f.status("issue-loop", r#"{"state":"failed","current_step":"left over"}"#);
        let doc = f.get(None);
        assert_eq!(by(&doc, "busy-loop")["step"], "analyzing");
        assert!(by(&doc, "issue-loop")["step"].is_null(), "only a working loop has a step");
        assert!(by(&doc, "never-loop")["step"].is_null());
    }

    #[test]
    fn office_page_notifications_use_the_shared_toast_and_carry_their_text() {
        let f = fx(four());
        let body = page(&f, "/office", None, None).body_text();
        // The cards come from the shell's shared toast, so the page itself styles none.
        assert!(!body.contains(".office-toast"), "no Office-only toast styles");
        assert!(body.contains("window.loopxToast = toast") && body.contains(".app-toasts{"));
        let i18n_at = body.find("id='office-i18n'>").unwrap();
        for key in ["toast_started", "toast_step", "toast_done", "toast_failed", "toast_waiting"] {
            assert!(body[i18n_at..].contains(&format!("\"{key}\":")), "{key}");
        }
    }

    #[test]
    fn office_page_ships_needs_you_strings() {
        let f = fx(four());
        let body = page(&f, "/office", None, None).body_text();
        let i18n_at = body.find("id='office-i18n'>").unwrap();
        for key in ["needs_you", "open_in_needs_you"] {
            assert!(body[i18n_at..].contains(&format!("\"{key}\":")), "{key}");
        }
        assert!(body[i18n_at..].contains("\"open_in_needs_you\":\"Open in Needs you\""), "{}", &body[i18n_at..i18n_at + 200]);
        assert!(body.contains(".office-panel-needs{"), "the card is styled by the office page");
        assert!(body.contains(".office-panel-needs a{") && body.contains("height:"), "the link has an explicit height");
        let ja = page(&f, "/office", None, Some("ja")).body_text();
        assert!(!ja.contains("\"open_in_needs_you\":\"Open in Needs you\""));
    }

    #[test]
    fn disabled_loop_with_running_status_is_disabled() {
        let f = fx(four());
        f.status("off-loop", &running_now());
        let doc = f.get(None);
        assert_eq!(by(&doc, "off-loop")["state"], "disabled");
        assert_eq!(by(&doc, "off-loop")["enabled"], false);
    }

    #[test]
    fn pending_approval_makes_gitlab_loop_waiting() {
        let f = fx(four());
        f.approval();
        let doc = f.get(None);
        assert_eq!(by(&doc, "issue-loop")["state"], "waiting");
        assert_eq!(by(&doc, "issue-loop")["pending_approvals"], 1);
        assert_eq!(by(&doc, "never-loop")["state"], "idle");
        assert_eq!(doc["pending_approvals"], 1);
    }

    impl Fx {
        fn event(&self, kind: &str, run: &str, issue: Option<(&str, i64)>, data: Value) {
            let dir = &self.state.events_dir;
            std::fs::create_dir_all(dir).unwrap();
            let now = chrono::Utc::now();
            let (issue_run_id, project, iid) = match issue {
                Some((p, i)) => (json!(run), json!(p), json!(i)),
                None => (Value::Null, Value::Null, Value::Null),
            };
            let line = json!({"event_id": loopx_core::events::new_uuid_hex(), "timestamp": loopx_core::events::fmt_timestamp(now),
                "event_type": kind, "run_id": if issue.is_some() { "R" } else { run }, "issue_run_id": issue_run_id,
                "project": project, "issue_iid": iid, "data": data});
            loopx_core::events::append_line(&dir.join(format!("{}.jsonl", now.format("%Y-%m-%d"))), &format!("{line}\n"))
                .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(3));
        }

        fn reviewing(&self) {
            self.event("issue.queued", "R_web_12", Some(("web", 12)), json!({}));
            self.event("verification.started", "R_web_12", None, json!({"iteration": 1}));
            self.event("verification.check_started", "R_web_12", None, json!({"iteration": 1, "verifier": "agent_review"}));
        }

        fn spec_awaiting(&self, iid: &str) {
            let state = loopx_core::spec_gate::SpecState {
                status: loopx_core::spec_gate::SpecStatus::Awaiting,
                spec: "**Goal:** x".into(),
                posted_at: chrono::Utc::now().to_rfc3339(),
                decided_at: None,
                decided_by: None,
                notes: String::new(),
            };
            loopx_core::spec_gate::save(&self.state.home_dir.join("memory"), "web", iid, &state).unwrap();
        }
    }

    #[test]
    fn state_json_carries_the_issue_stage_and_scope() {
        let f = fx(four());
        f.status("issue-loop", &running_now());
        f.reviewing();
        let doc = f.get(None);
        let l = by(&doc, "issue-loop");
        assert_eq!(l["state"], "working");
        assert_eq!(l["stage"], "reviewing");
        assert_eq!(l["stage_label"], "Reviewing");
        assert_eq!(l["stage_scope"], "web #12");
        assert!(by(&doc, "busy-loop")["stage"].is_null(), "issue stages belong to the issue loop only");

        f.event("issue.completed", "R_web_12", Some(("web", 12)), json!({"action": "fix"}));
        let doc = f.get(None);
        assert!(by(&doc, "issue-loop")["stage"].is_null(), "a finished run is not still reviewing");
    }

    #[test]
    fn state_json_says_how_far_each_task_is() {
        let f = fx(four());
        assert_eq!(f.get(None)["work"], json!([]));
        f.status("issue-loop", &running_now());
        f.reviewing();
        let doc = f.get(None);
        let task = &doc["work"][0];
        assert_eq!(task["scope"], by(&doc, "issue-loop")["stage_scope"], "{doc}");
        assert_eq!(task["state"], "working");
        let steps: Vec<&str> = task["steps"].as_array().unwrap().iter().map(|s| s["state"].as_str().unwrap()).collect();
        assert_eq!(steps, ["done", "done", "done", "current", "todo"], "{doc}");
        assert_eq!(task["steps"][3]["name"], "Review");
    }

    #[test]
    fn stage_label_is_translated() {
        let f = fx(four());
        f.status("issue-loop", &running_now());
        f.reviewing();
        let label = by(&f.get(Some("ja")), "issue-loop")["stage_label"].clone();
        assert!(label.is_string() && label != "Reviewing", "{label}");
    }

    #[test]
    fn spec_awaiting_shows_as_the_issue_loops_stage_and_waits() {
        let f = fx(four());
        f.spec_awaiting("12");
        let doc = f.get(None);
        let l = by(&doc, "issue-loop");
        assert_eq!(l["state"], "waiting");
        assert_eq!(l["stage"], "awaiting_spec");
        assert_eq!(l["stage_label"], "Awaiting spec approval");
        let ny = l["needs_you"].as_array().unwrap();
        assert_eq!(ny.len(), 1);
        assert_eq!(ny[0]["kind"], "spec");
        assert_eq!(ny[0]["title"], "Approve the spec for web #12");
        assert_eq!(ny[0]["href"], "/needs-you#ny-spec_3Aweb_3A12");
    }

    #[test]
    fn needs_you_items_attach_only_to_their_loop() {
        let f = fx(json!([
            {"name": "issue-loop", "enabled": true},
            {"name": "rss-watch-loop", "enabled": true},
            {"name": "mr-autofix-loop", "enabled": true},
        ]));
        f.status("rss-watch-loop", r#"{"state":"failed","updated_at":"2026-11-20T09:00:00Z"}"#);
        std::fs::write(
            f.state.home_dir.join("auth_health.json"),
            json!({"checks": {"mailbox:work": {"ok": false, "confirmed": true, "label": "work",
                "message": "expired", "failing_since": "2026-11-20T06:00:00"}}})
            .to_string(),
        )
        .unwrap();
        f.event(
            "mr_autofix.escalated",
            "A",
            None,
            json!({"mr_ref": "work:9!7", "mr_web_url": "https://gl/x", "sha": "abc", "pipeline_id": 1, "reason": "fix_failed"}),
        );
        for i in 0..5 {
            f.spec_awaiting(&format!("{}", 20 + i));
        }
        let doc = f.get(None);
        let ids = |name: &str| -> Vec<String> {
            by(&doc, name)["needs_you"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap().to_string()).collect()
        };
        assert_eq!(ids("rss-watch-loop"), ["loop_failed:rss-watch-loop"]);
        assert_eq!(by(&doc, "rss-watch-loop")["state"], "failed");
        assert_eq!(by(&doc, "rss-watch-loop")["stage"], "blocked");
        assert_eq!(ids("mr-autofix-loop"), ["mr_autofix:work:9!7:abc"]);
        assert_eq!(by(&doc, "mr-autofix-loop")["state"], "waiting");
        assert_eq!(by(&doc, "mr-autofix-loop")["stage"], "awaiting_you");
        let issue = ids("issue-loop");
        assert_eq!(issue.len(), 3, "at most three: {issue:?}");
        assert!(issue.iter().all(|i| i.starts_with("spec:")), "{issue:?}");
        // The control bar counts them all, also those a card has no room for; the ownerless last.
        let needs = doc["needs"].as_array().unwrap();
        assert_eq!(needs.len(), 8, "{needs:?}");
        assert_eq!(needs.iter().filter(|n| n["loop"] == "issue-loop").count(), 5);
        assert!(needs[7]["loop"].is_null() && needs[7]["id"].as_str().unwrap().starts_with("sign_in:"), "{needs:?}");
        assert!(needs.iter().all(|n| n["href"].as_str().unwrap().starts_with("/needs-you#")));
        let all: Vec<String> = ["issue-loop", "rss-watch-loop", "mr-autofix-loop"].iter().flat_map(|n| ids(n)).collect();
        assert!(!all.iter().any(|i| i.starts_with("sign_in:")), "a sign-in belongs to no loop");
        assert_eq!(super::super::super::office::owner_of(&json!({"kind": "sign_in"})), None);
        assert_eq!(
            super::super::super::office::owner_of(&json!({"kind": "approval"})).as_deref(),
            Some("issue-loop")
        );
    }

    #[test]
    fn idle_loop_has_null_stage() {
        let f = fx(four());
        let doc = f.get(None);
        for name in ["never-loop", "issue-loop", "off-loop"] {
            let l = by(&doc, name);
            assert!(l["stage"].is_null() && l["stage_label"].is_null(), "{name}: {l}");
            assert_eq!(l["needs_you"], json!([]), "{name}");
        }
    }

    #[test]
    fn pending_approval_without_gitlab_loop_changes_nobody_and_is_counted() {
        let f = fx(json!([{"name": "a-loop", "enabled": true}]));
        f.approval();
        let doc = f.get(None);
        assert_eq!(by(&doc, "a-loop")["state"], "idle");
        assert_eq!(by(&doc, "a-loop")["pending_approvals"], 0);
        assert_eq!(doc["pending_approvals"], 1);
        assert_eq!(doc["needs"].as_array().unwrap().len(), 1);
        assert!(doc["needs"][0]["loop"].is_null(), "its loop has no colleague here");
    }

    #[test]
    fn office_control_bar_names_every_button_in_every_language() {
        let f = fx(four());
        for lang in [None, Some("ja"), Some("zh"), Some("fr")] {
            let body = page(&f, "/office", None, lang).body_text();
            let start = body.find("<template id='office-bar'>").expect("the bar");
            let bar = &body[start..start + body[start..].find("</template>").unwrap()];
            for act in ["in", "out", "reset", "areas", "styles", "next", "help"] {
                assert!(bar.contains(&format!("data-act='{act}'")), "{act}");
            }
            assert_eq!(bar.matches("<button").count(), 20, "seven controls, six areas and seven styles");
            assert_eq!(bar.matches("<button").count(), bar.matches("<button type='button'").count());
            assert_eq!(bar.matches("aria-label=\"").count(), 16, "every control and area, and the three popovers");
            // A style's card is named by its text.
            for card in bar.split("data-style='").skip(1) {
                let name = card.split("<b>").nth(1).and_then(|t| t.split("</b>").next()).unwrap_or("");
                assert!(!name.trim().is_empty(), "a style card has no name ({lang:?})");
            }
            assert_eq!(bar.contains("aria-label=\"Zoom in\""), lang.is_none(), "{lang:?}");
        }
    }

    #[test]
    fn corrupt_or_missing_status_is_idle() {
        let f = fx(four());
        f.status("busy-loop", "{not json");
        let doc = f.get(None);
        assert_eq!(by(&doc, "busy-loop")["state"], "idle");
        assert_eq!(by(&doc, "never-loop")["state"], "idle");
    }

    #[test]
    fn names_with_slashes_quotes_and_non_ascii_are_encoded_in_urls() {
        let f = fx(json!([{"name": "a/b'c é", "enabled": true}]));
        let doc = f.get(None);
        let l = by(&doc, "a/b'c é");
        assert_eq!(l["run_now_url"], "/loops/a%2Fb%27c%20%C3%A9/run-now");
        assert_eq!(l["toggle_url"], "/daemons/loops/a%2Fb%27c%20%C3%A9/disable");
    }

    #[test]
    fn available_loop_with_no_status_file_is_listed_as_disabled() {
        let f = fx(json!([{"name": "idle-one", "enabled": false}]));
        let doc = f.get(None);
        assert_eq!(doc["loops"].as_array().unwrap().len(), 1);
        assert_eq!(by(&doc, "idle-one")["state"], "disabled");
        assert!(by(&doc, "idle-one")["last_run"].is_null());
    }

    #[test]
    fn urls_for_hostile_names_are_percent_encoded() {
        let name = "a/b\"c<d é";
        let f = fx(json!([{"name": name, "enabled": true}]));
        let doc = f.get(None);
        let l = by(&doc, name);
        for key in ["run_now_url", "toggle_url"] {
            let u = l[key].as_str().unwrap();
            let tail = u.rsplit_once('/').unwrap().0;
            let seg = tail.rsplit_once('/').unwrap().1;
            assert!(!seg.contains(['"', '<', '/', ' ']) && seg.is_ascii(), "{u}");
            assert!(seg.contains("%2F") && seg.contains("%22") && seg.contains("%3C"), "{u}");
        }
        let toggle = l["toggle_url"].as_str().unwrap();
        let routed = Registry::with_pages().pattern_for(&"POST".parse().unwrap(), toggle);
        assert_eq!(routed, Some("/daemons/loops/:name/disable"));
    }

    #[test]
    fn empty_registry_gives_empty_list() {
        let f = fx(json!([]));
        let doc = f.get(None);
        assert_eq!(doc["loops"], json!([]));
        assert_eq!(doc["pending_approvals"], 0);
    }

    #[test]
    fn reason_is_translated() {
        let f = fx(four());
        assert_eq!(by(&f.get(None), "never-loop")["reason"], "Idle until the next run");
        assert_ne!(by(&f.get(Some("fr")), "never-loop")["reason"], "Idle until the next run");
    }

    // ---- employees who are Bots ----

    impl Fx {
        fn bots(&self) -> Bots {
            crate::ui::bots_chat::bots(&self.state)
        }

        fn bot(&self, name: &str, seat: Option<&str>) -> Bot {
            let draft = BotDraft {
                name: name.into(),
                job: "Watch <b>my</b> issues".into(),
                tools: vec!["web.search".into()],
                budget_usd: 0.5,
                office_id: seat.map(String::from),
                color: None,
            };
            self.bots().create(&draft, chrono::Utc::now()).unwrap()
        }

        fn says(&self, bot: &Bot, from: &str, text: &str, tools: Value) {
            conversation::store(&self.bots(), &bot.id).append_message(from, text, Some(&bot.id), Some(&tools));
        }

        fn last_message(&self) -> Value {
            self.get(None)["bots"][0]["last_message"].clone()
        }
    }

    fn routine(name: &str, bot: &str) -> Value {
        let entry_point = format!("custom:{name}");
        json!({"name": name, "label": name, "entry_point": entry_point, "enabled": true, "custom": {"bot": bot}})
    }

    #[test]
    fn a_seated_bots_routine_names_its_employee() {
        let f = fx(json!([routine("custom-morning", "bot-mia"), {"name": "issue-loop", "enabled": true}]));
        let mia = f.bot("Mia", Some("E2"));
        let doc = f.get(None);
        assert_eq!(by(&doc, "custom-morning")["employee"], "E2");
        assert_eq!(doc["names"]["E2"], "Mia");
        assert_eq!(
            doc["bots"],
            json!([{"id": mia.id, "name": "Mia", "office_id": "E2", "job": "Watch <b>my</b> issues",
                "color": mia.color().1, "replying": false, "last_message": null, "url": "/bots/bot-mia"}])
        );
    }

    #[test]
    fn a_seatless_bots_routine_and_a_built_in_have_none() {
        let f = fx(json!([
            routine("custom-a", "bot-rex"),
            routine("custom-gone", "bot-gone"),
            {"name": "issue-loop", "enabled": true},
        ]));
        f.bot("Rex", None);
        f.bot("Mia", Some("E1"));
        let doc = f.get(None);
        for name in ["custom-a", "custom-gone", "issue-loop"] {
            let l = by(&doc, name).as_object().unwrap();
            assert_eq!(l.get("employee"), Some(&Value::Null), "{name}");
        }
        assert_eq!(doc["bots"].as_array().unwrap().len(), 1, "only a Bot with a seat is in the Office");
    }

    #[test]
    fn five_seated_bots_leave_every_enabled_loop_in_the_state() {
        let mut loops = four();
        let all = loops.as_array_mut().unwrap();
        all.extend((1..=5).map(|i| routine(&format!("custom-{i}"), &format!("bot-b{i}"))));
        all.push(routine("custom-none", "bot-seatless"));
        let f = fx(loops.clone());
        for i in 1..=5 {
            f.bot(&format!("B{i}"), Some(&format!("E{i}")));
        }
        f.bot("Seatless", None);
        let doc = f.get(None);
        for l in loops.as_array().unwrap() {
            let name = l["name"].as_str().unwrap();
            let want = name.strip_prefix("custom-").filter(|n| *n != "none").map(|n| format!("E{n}"));
            assert_eq!(by(&doc, name)["employee"], json!(want), "{name}");
        }
        assert_eq!(doc["loops"].as_array().unwrap().len(), 10);
        assert_eq!(doc["bots"].as_array().unwrap().len(), 5);
    }

    #[test]
    fn the_last_message_is_cut_to_120_characters() {
        let f = fx(json!([]));
        let bot = f.bot("Mia", Some("E1"));
        let exact = "é".repeat(120);
        f.says(&bot, "loop", &exact, json!([]));
        assert_eq!(f.last_message(), exact.as_str());
        f.says(&bot, "loop", &"日".repeat(121), json!([]));
        assert_eq!(f.last_message(), format!("{}…", "日".repeat(119)));
    }

    #[test]
    fn the_last_message_is_what_the_bot_said_last_as_one_plain_line() {
        let f = fx(json!([]));
        let bot = f.bot("Mia", Some("E1"));
        f.says(
            &bot,
            "loop",
            "## Stuck\n\n- **#41** by [Ann](https://x.test/a?b=1&c=2)\n- `a < b` & <img src=x onerror=1>\r\n",
            json!([]),
        );
        // None of these is something it said: its memory chips, a card's note, the user.
        f.says(&bot, "loop", "", json!([{"name": "memory.save", "memory_id": "m1"}]));
        f.says(&bot, "loop", "", json!([{"name": "memory.forget", "memory_id": "m1", "text": "secret"}]));
        f.says(&bot, "loop", "", json!([{"name": "routine.added", "routine": "custom-a", "pending_id": "p"}]));
        f.says(&bot, "loop", " \n ", json!([]));
        f.says(&bot, "user", "And today?", json!([]));
        assert_eq!(f.last_message(), "Stuck #41 by Ann a < b & <img src=x onerror=1>");
    }

    #[test]
    fn a_bots_reply_shows_while_it_runs_and_looking_changes_nothing() {
        let f = fx(json!([]));
        let bot = f.bot("Mia", Some("E1"));
        conversation::add_routine_result(&f.bots(), &bot.id, "custom-a", "A", true, "Three are stuck").unwrap();
        let busy = conversation::try_busy(&f.bots(), &bot.id).unwrap().unwrap();
        let doc = f.get(None);
        assert_eq!(doc["bots"][0]["replying"], true);
        assert_eq!(doc["bots"][0]["last_message"], "Three are stuck");
        drop(busy);
        assert_eq!(f.get(None)["bots"][0]["replying"], false);
        assert!(crate::ui::bots_chat::unread(&f.bots(), &bot), "the Office marks nothing as read");
        assert_eq!(f.bots().get(&bot.id), Some(bot));
    }

    #[test]
    fn deleting_a_seated_bot_leaves_the_employee_and_the_name() {
        let f = fx(json!([routine("custom-a", "bot-mia"), {"name": "issue-loop", "enabled": true}]));
        f.bot("Mia", Some("E3"));
        let req = UiRequest::new("POST".parse().unwrap(), "/bots/bot-mia/delete").with_body("csrf_token=tok");
        assert_eq!(Registry::with_pages().dispatch(&f.state, &req).expect("route").status, 303);
        assert!(f.bots().list().is_empty());
        let doc = f.get(None);
        assert_eq!((&doc["bots"], &doc["names"]["E3"]), (&json!([]), &json!("Mia")));
        assert_eq!(doc["loops"].as_array().unwrap().len(), 1, "its routine went with it");
    }

    #[test]
    fn office_page_ships_the_strings_of_a_bots_card() {
        let f = fx(four());
        let strings = |lang: Option<&str>| -> Value {
            let body = page(&f, "/office", None, lang).body_text();
            let json = body.split("id='office-i18n'>").nth(1).unwrap().split("</script>").next().unwrap();
            serde_json::from_str(json).unwrap()
        };
        let en = strings(None);
        assert_eq!(en["make_bot"], "Make {name} a Bot");
        for lang in ["ja", "zh", "fr"] {
            let other = strings(Some(lang));
            for key in ["replying", "open_chat", "make_bot", "job", "last_message"] {
                assert!(other[key].is_string() && other[key] != en[key], "{lang} {key}");
            }
            assert!(other["make_bot"].as_str().unwrap().contains("{name}"), "{lang}");
        }
    }

    fn get_asset(path: &str) -> UiResponse {
        let f = fx(json!([]));
        let req = UiRequest::get(path);
        Registry::with_pages().dispatch(&f.state, &req).expect("route")
    }

    #[test]
    fn serves_vendored_three_with_js_type_and_cache_header() {
        let resp = get_asset("/office/assets/three.module.min.js?v=1");
        assert_eq!(resp.status, 200);
        assert_eq!(resp.content_type(), Some("text/javascript; charset=utf-8"));
        assert_eq!(resp.header("cache-control"), Some("public, max-age=31536000, immutable"));
        assert!(resp.body.len() > 100_000);
        let orbit = get_asset("/office/assets/OrbitControls.js");
        assert_eq!(orbit.status, 200);
        assert_eq!(orbit.content_type(), Some("text/javascript; charset=utf-8"));
        let licence = get_asset("/office/assets/LICENSE-three.txt");
        assert_eq!(licence.status, 200);
        assert_eq!(licence.content_type(), Some("text/plain; charset=utf-8"));
    }

    #[test]
    fn unknown_asset_is_404() {
        assert_eq!(get_asset("/office/assets/nope.js").status, 404);
        assert_eq!(get_asset("/office/assets/three.module.js").status, 404);
    }

    #[test]
    fn path_traversal_is_404() {
        for p in [
            "/office/assets/..%2f..%2fCargo.toml",
            "/office/assets/%2e%2e/x",
            "/office/assets/a/../three.module.min.js",
            "/office/assets/..%5cthree.module.min.js",
            "/office/assets/%2fthree.module.min.js",
            "/office/assets/three.module.min.js%00",
        ] {
            assert_eq!(get_asset(p).status, 404, "{p}");
        }
    }

    #[test]
    fn loops_page_has_no_office_switch() {
        let f = fx(four());
        let body = page(&f, "/loops", None, None).body_text();
        assert!(!body.contains("view-toggle") && !body.contains("view=office") && !body.contains("id='office'"));
        assert!(body.contains("class='card loop-section'"));
    }

    #[test]
    fn office_art_loads_the_versioned_brand_images() {
        let f = fx(four());
        let art = page(&f, "/office/assets/art.js", None, None).body_text();
        assert!(art.contains(&assets::brand_url("mark.png")) && art.contains(&assets::brand_url("name-light.png")), "{art}");
        let v = assets::version_of("office/");
        assert_ne!(v, assets::hash_of(&["office/"]), "a new brand image must bust the cached office modules too");
    }

    #[test]
    fn office_script_version_covers_every_office_module() {
        let f = fx(four());
        let body = page(&f, "/office", None, None).body_text();
        let v = assets::version_of("office/");
        assert!(body.contains(&format!("/office/assets/office.js?v={v}")), "{body}");
        let entry_only = loopx_core::sha256::hex(&loopx_core::sha256::sha256(assets::get("office/office.js").unwrap()))[..8].to_string();
        assert_ne!(v, entry_only, "world.js etc. must bust the cache too");
        assert!(body.contains(&format!("/office/assets/three.module.min.js?v={v}")), "{body}");
        assert!(body.contains(&format!("/office/assets/OrbitControls.js?v={v}")), "{body}");
        assert!(body.contains("onerror=") && body.contains("office-list"), "module load failure falls back to the Dashboard link");
        assert!(body.contains("<div id='office-list' hidden>") && body.contains("href='/?mode=dashboard'"));
    }

    #[test]
    fn every_office_style_has_a_card_and_a_building() {
        let list = String::from_utf8(assets::get("office/styles.js").unwrap().to_vec()).unwrap();
        let start = list.find("STYLES = [").unwrap() + "STYLES = [".len();
        let ids: Vec<&str> = list[start..start + list[start..].find(']').unwrap()].split(',').map(|s| s.trim().trim_matches('"')).collect();
        let body = page(&fx(four()), "/office", None, None).body_text();
        assert_eq!(ids, ["riverside", "orchard", "campus", "skyline", "greenhouse", "loft", "kyoto"]);
        assert_eq!(body.matches("data-style='").count(), ids.len());
        for id in ids {
            assert!(body.contains(&format!("data-style='{id}'")), "{id} has no card");
            assert_eq!(get_asset(&format!("/office/assets/styles/{id}.js?v=1")).status, 200, "{id} has no building");
        }
    }

    #[test]
    fn office_i18n_json_is_translated_per_language() {
        let f = fx(four());
        let body = page(&f, "/office", None, Some("fr")).body_text();
        let start = body.find("id='office-i18n'>").unwrap() + "id='office-i18n'>".len();
        let end = start + body[start..].find("</script>").unwrap();
        let raw = body[start..end].replace("\\u003c", "<").replace("\\u003e", ">").replace("\\u0026", "&");
        let doc: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(doc["run_now"], "Exécuter maintenant");
        assert_eq!(doc["answering"], "Répond à votre question");
        let en = page(&f, "/office", None, None).body_text();
        assert!(en.contains("\"run_now\":\"Run now\""));
    }

    fn page(f: &Fx, path: &str, cookie: Option<&str>, lang: Option<&str>) -> UiResponse {
        let mut req = UiRequest::new("GET".parse().unwrap(), path);
        if let Some(c) = cookie {
            req = req.with_header("cookie", c);
        }
        if let Some(l) = lang {
            req = req.with_header("accept-language", l);
        }
        Registry::with_pages().dispatch(&f.state, &req).expect("route")
    }

    fn sets_mode_cookie(resp: &UiResponse, mode: &str) -> bool {
        resp.headers.iter().any(|(k, v)| {
            k == "Set-Cookie" && v.starts_with(&format!("loop_mode={mode};")) && v.contains("Max-Age=31536000") && v.contains("SameSite=Lax")
        })
    }

    #[test]
    fn landing_without_a_remembered_mode_is_the_chooser() {
        let f = fx(four());
        let resp = page(&f, "/", None, None);
        assert_eq!(resp.status, 200);
        let body = resp.body_text();
        assert!(body.contains("<html class=\"chooser-mode\""), "{body}");
        assert!(body.contains("href='/office'"));
        assert!(body.contains("href='/?mode=dashboard'"));
        // The LoopX logo and name, and the same mode icons the topbar and office use.
        assert!(body.contains("<img class='brand-mark'") && body.contains(&format!("src='{}'", assets::brand_url("name.png"))));
        assert!(body.contains("#i-office") && body.contains("#i-space_dashboard") && !body.contains("#i-apartment"));
        assert!(!body.contains("id='office'"));
    }

    #[test]
    fn chooser_logo_zooms_in_unless_motion_is_reduced() {
        let f = fx(four());
        let body = page(&f, "/?mode=choose", None, None).body_text();
        assert!(body.contains("@keyframes chooser-assemble"), "{body}");
        let at = body.find("@media(prefers-reduced-motion:no-preference){.chooser-mark").expect("gated animation");
        assert!(body[at..].contains("animation:chooser-assemble"));
        assert!(!body[..at].contains("animation:chooser-assemble"), "the animation must sit inside the media query");
    }

    #[test]
    fn brand_mark_and_name_are_the_brand_images() {
        for key in ["_BRAND_MARK_ICON", "_MESSAGE_BRAND_ICON"] {
            let mark = crate::ui::consts::ds(key);
            assert!(mark.starts_with("<img ") && mark.contains(&format!("src='{}'", assets::brand_url("mark.png"))), "{key}: {mark}");
        }
        let f = fx(four());
        let body = page(&f, "/?mode=choose", None, None).body_text();
        // The landing page is dark in either scheme, so it shows the white lettering only.
        assert!(
            body.contains(&format!("<img class='chooser-name' src='{}'", assets::brand_url("name.png"))),
            "{body}"
        );
        assert!(body.contains(".chooser{color-scheme:dark;"), "{body}");
        let unversioned = body.match_indices("/brand/").any(|(i, _)| !body[i..].split(['\'', '"']).next().unwrap().contains("?v="));
        assert!(!unversioned, "every brand image is versioned: {body}");
        assert!(body.contains("alt='LoopX'"));
    }

    #[test]
    fn landing_follows_the_remembered_mode() {
        let f = fx(four());
        let to_office = page(&f, "/", Some("loop_mode=office"), None);
        assert_eq!(to_office.status, 302);
        assert_eq!(to_office.header("location"), Some("/office"));
        let dash = page(&f, "/", Some("loop_mode=dashboard"), None);
        assert_eq!(dash.status, 200);
        assert!(!dash.body_text().contains("chooser-mode"));
        assert!(dash.body_text().contains("class=\"sidebar\""));
    }

    #[test]
    fn mode_query_picks_remembers_or_reopens_the_chooser() {
        let f = fx(four());
        let dash = page(&f, "/?mode=dashboard", Some("loop_mode=office"), None);
        assert_eq!(dash.status, 200);
        assert!(sets_mode_cookie(&dash, "dashboard"));
        assert!(!dash.body_text().contains("chooser-mode"));
        let choose = page(&f, "/?mode=choose", Some("loop_mode=office"), None);
        assert_eq!(choose.status, 200);
        assert!(choose.body_text().contains("chooser-mode"));
    }

    #[test]
    fn office_page_is_the_scene_and_the_chat_with_nothing_else() {
        let f = fx(four());
        let resp = page(&f, "/office", None, None);
        assert_eq!(resp.status, 200);
        let body = resp.body_text();
        assert!(body.contains("<html class=\"office-mode\""), "{body}");
        assert!(body.contains("<section id='office'"));
        assert!(body.contains("<template id='office-panel'>"));
        assert!(body.contains("id='ai-panel'"), "the chat sits beside the scene");
        assert!(body.contains("href='/?mode=dashboard'"), "the switch lives in the chat header");
        assert!(body.contains("data-office-chat-toggle"));
        assert!(sets_mode_cookie(&resp, "office"));
    }

    #[test]
    fn office_open_chat_is_the_dashboards_chat_icon_with_its_shortcut() {
        let f = fx(four());
        let body = page(&f, "/office", None, None).body_text();
        let start = body.find("class='pill-btn pill-btn-icon office-chat-toggle'").expect("icon pill");
        let pill = &body[start..start + body[start..].find("</button>").unwrap()];
        assert!(pill.contains(&crate::ui::icons::icon("chat")), "{pill}");
        assert!(pill.contains("aria-label=\"Open chat\"") && pill.contains("aria-keyshortcuts='Meta+O'"), "{pill}");
        assert!(pill.contains("title=\"Open chat (⌘O)\""), "{pill}");
    }

    #[test]
    fn office_card_always_sits_below_the_corner_pills() {
        // The Dashboard pill stays top right while the chat is open, so the card must
        // clear it in both states or it covers the card's close button.
        assert!(OFFICE_MODE_CSS.contains("html.office-mode .office-panel{top:56px"), "{OFFICE_MODE_CSS}");
        assert!(!OFFICE_MODE_CSS.contains(":not(.ai-panel-open) .office-panel"));
    }

    #[test]
    fn office_topic_suggestions_are_a_styled_menu_not_a_native_datalist() {
        let f = fx(four());
        let body = page(&f, "/office", None, None).body_text();
        assert!(body.contains(".office-panel .office-menu{"), "the Apple-style menu is styled");
        assert!(body.contains(".office-menu-item[aria-selected='true']"));
        let panel_js = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/office/panel.js")).unwrap();
        assert!(!panel_js.contains("datalist"), "the native datalist renders unstyled in WKWebView");
        assert!(panel_js.contains("role\", \"combobox\"") && panel_js.contains("\"listbox\""));
    }

    #[test]
    fn office_page_chat_text_is_translated() {
        let f = fx(four());
        let body = page(&f, "/office", None, Some("fr")).body_text();
        assert!(!body.contains("\"answering\":\"Answering your question\""), "{body}");
        let choose = page(&f, "/?mode=choose", None, Some("fr")).body_text();
        assert!(!choose.contains(">Choose how you want to work<"));
    }
}
