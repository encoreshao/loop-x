//! The persistent left sidebar: the main views, always in reach. The list of the view a
//! page belongs to is in a pane beside the page, never here. Also the AI panel's page-to-hub mapping.

use super::bots_chat::{self, Glance};
use super::i18n::{self, Lang};
use super::routes::UiCtx;
use super::state::UiState;
use super::tasks::ActiveTasks;
use super::template::{Scope, Template};
use super::{components, consts, hub, icons, pages, pyfmt, sidebar_loops};
use loopx_core::bots::Bot;
use loopx_core::work::{Group, Kind, StepState, Task};
use serde_json::Value;

/// `_nav_key`: the `_NAV_ITEMS` key a page key belongs to.
pub fn nav_key(page: &str) -> String {
    if page.starts_with("loop:") {
        return "loops".to_string();
    }
    consts::value("dashboard_server", "_LEGACY_PAGE_NAV_KEY")
        .and_then(|m| m.get(page))
        .and_then(Value::as_str)
        .unwrap_or(page)
        .to_string()
}

/// One link. `label` is final text, `marks` markup.
fn row(class: &str, href: &str, label: &str, icon: &str, current: bool, marks: &str) -> String {
    let mut cls = [class, if current { "active" } else { "" }]
        .join(" ")
        .trim()
        .to_string();
    if !cls.is_empty() {
        cls = format!(" class='{cls}'");
    }
    if current {
        cls.push_str(" aria-current='page'");
    }
    let mut scope = Scope::new(Lang::En);
    scope
        .var("href", pyfmt::escape(href))
        .var("label", pyfmt::escape(label))
        .var("cls", cls)
        .var("icon", icon)
        .var("after", marks);
    Template::named("nav_link")
        .render(&scope)
        .expect("nav_link template")
}

/// `loop_is_visible`: only an enabled loop is listed. A loop the user turned
/// off disappears from the sidebar and Activity even if it has run before; its
/// history stays on disk and comes back when it is enabled again.
pub fn loop_is_visible(_state: &UiState, entry: &Value) -> bool {
    entry
        .get("enabled")
        .is_none_or(loopx_core::loops_config::py_truthy)
}

/// The registry's loops, or none when the file is missing or malformed.
pub fn registered_loops(state: &UiState) -> Vec<Value> {
    loopx_core::loops_config::list_loops(
        &state.loops_config_path(),
        Some(&state.loops_template_path()),
    )
    .unwrap_or_default()
}

/// What the sidebar can show. Every page belongs to one.
#[derive(Debug, Clone, Copy, PartialEq)]
enum View {
    Home,
    Tasks,
    Projects,
    Bots,
    Automations,
    Insights,
    Settings,
}

impl View {
    const ALL: [View; 7] = [
        View::Home,
        View::Tasks,
        View::Projects,
        View::Bots,
        View::Automations,
        View::Insights,
        View::Settings,
    ];

    /// The view of a page key.
    fn of(page: &str) -> Option<View> {
        Some(match nav_key(page).as_str() {
            "overview" | "needs-you" | "office" => View::Home,
            "tasks" => View::Tasks,
            "projects" => View::Projects,
            "bots" => View::Bots,
            "loops" => View::Automations,
            "runs" | "insights" | "harness" | "terminal" => View::Insights,
            "connectors" | "settings" | "update" => View::Settings,
            _ => return None,
        })
    }

    /// `(address, label, the `_NAV_ITEMS` entry with its icon)`.
    fn parts(self) -> (&'static str, &'static str, &'static str) {
        match self {
            // A bare `/` opens the Office for those who last used it.
            View::Home => ("/?view=overview", "Home", "overview"),
            View::Tasks => ("/tasks", "Tasks", "tasks"),
            View::Projects => ("/projects", "Projects", "projects"),
            View::Bots => ("/bots", "Bots", "bots"),
            View::Automations => ("/loops", "Automations", "loops"),
            View::Insights => ("/insights", "Insights", "insights"),
            View::Settings => ("/settings", "Settings", "settings"),
        }
    }
}

fn item_glyph(key: &str) -> &'static str {
    consts::list("dashboard_server", "_NAV_ITEMS")
        .iter()
        .find(|i| i[0].as_str() == Some(key))
        .and_then(|i| i[3].as_str())
        .unwrap_or_default()
}

fn t(lang: Lang, text: &str) -> String {
    i18n::t(lang, text, &[])
}

fn dot(lang: Lang) -> String {
    dot_for(lang, "Needs you")
}

fn dot_for(lang: Lang, why: &str) -> String {
    format!(
        "<span class='nav-dot' role='img' aria-label='{}'></span>",
        pyfmt::escape(&t(lang, why))
    )
}

fn count(n: usize) -> String {
    match n {
        0 => String::new(),
        n => format!("<span class='nav-count'>{n}</span>"),
    }
}

/// `(key, label, address, icon)` of the pages listed under Home, Insights and Settings.
/// A key is a page key, or `hub:view` for one view of a hub (in Settings also `hub:tab`).
type Item = (&'static str, &'static str, &'static str, &'static str);
const HOME: &[Item] = &[
    (
        "overview:overview",
        "Overview",
        "/?view=overview",
        components::ICON_DASHBOARD,
    ),
    ("overview:activity", "Activity", "/?view=activity", "chat"),
    ("needs-you", "Needs you", "/needs-you", "bell"),
    ("office", "Office", "/office", components::ICON_OFFICE),
];
const INSIGHTS: &[Item] = &[
    ("runs", "Runs", "/runs", "loop"),
    (
        "insights:analytics",
        "Analytics",
        "/insights?view=analytics",
        "monitoring",
    ),
    ("insights:cost", "Cost", "/insights?view=cost", "payments"),
    (
        "insights:budget",
        "Budget",
        "/insights?view=budget",
        "account_balance_wallet",
    ),
    ("harness", "Harness", "/harness", "fact_check"),
    ("terminal", "Terminal", "/terminal", "terminal"),
];
const SETTINGS: &[Item] = &[
    (
        "settings:appearance",
        "Appearance",
        "/settings?tab=appearance",
        "palette",
    ),
    (
        "settings:notifications",
        "Notifications",
        "/settings?tab=notifications",
        "bell",
    ),
    (
        "settings:ai-cli",
        "AI CLI",
        "/settings?tab=ai-cli",
        "auto_awesome",
    ),
    (
        "settings:instructions",
        "Instructions",
        "/settings?tab=instructions",
        "edit",
    ),
    ("settings:voice", "Voice", "/settings?tab=voice", "mic"),
    ("connectors", "Connectors", "/connectors", "hub"),
    (
        "settings:daemons",
        "Daemons",
        "/settings?view=daemons",
        "dns",
    ),
    (
        "settings:skills",
        "Skills",
        "/settings?view=skills",
        "extension",
    ),
    (
        "settings:chat",
        "Chat tools",
        "/settings?view=chat",
        "smart_toy",
    ),
    ("update", "Update", "/update", "system_update"),
];

/// The key of the open page among the items above.
fn open_item(ctx: &UiCtx, page: &str) -> String {
    let key = nav_key(page);
    if !matches!(key.as_str(), "overview" | "insights" | "settings") {
        return key;
    }
    let hub = hub::hub_by_key(&key).expect("a hub");
    let view = hub::resolve_view(&hub, ctx.query().first("view"))
        .key
        .clone();
    if view == "general" {
        let tab = pages::settings::general::open_tab(ctx.query().first("tab").unwrap_or_default());
        return format!("{key}:{tab}");
    }
    format!("{key}:{view}")
}

fn items_html(ctx: &UiCtx, page: &str, items: &[Item], needs: usize) -> String {
    let open = open_item(ctx, page);
    items
        .iter()
        .map(|(key, label, href, icon)| {
            let marks = if *key == "needs-you" {
                count(needs)
            } else {
                String::new()
            };
            row(
                "",
                href,
                &t(ctx.lang, label),
                &icons::icon(icon),
                *key == open,
                &marks,
            )
        })
        .collect()
}

/// How many projects, and tasks in each, the sidebar lists.
const PROJECTS: usize = 5;
const TASKS: usize = 6;

/// Where a task stands, in a word or two.
fn task_state(ctx: &UiCtx, task: &Task) -> String {
    if task.group == Group::NeedsYou {
        return t(ctx.lang, "Needs you");
    }
    let step = task.steps.iter().find(|s| s.state == StepState::Current);
    match (task.kind, task.count, step) {
        (Kind::Orchestration, Some((done, all)), _) if all > 0 => format!("{done}/{all}"),
        (_, _, Some(step)) => pages::tasks::step_name(ctx, step.name),
        _ => String::new(),
    }
}

fn task_row(ctx: &UiCtx, task: &Task) -> String {
    let title = pages::tasks::title(ctx, task);
    let label = match &task.iid {
        Some(iid) if !task.title.trim().is_empty() => format!("#{iid} {title}"),
        _ => title,
    };
    let mark = if task.group == Group::NeedsYou {
        "needs"
    } else {
        "active"
    };
    row(
        "nav-task",
        &pages::tasks::href("", &task.id),
        &label,
        &format!("<span class='nav-mark is-{mark}'></span>"),
        false,
        &format!(
            "<span class='nav-state is-{mark}'>{}</span>",
            pyfmt::escape(&task_state(ctx, task))
        ),
    )
}

/// The Tasks view's list: each project with its tasks under way. Only the collapsed
/// sidebar shows it: the Tasks page has a list of its own.
pub fn tasks_list_html(ctx: &UiCtx, active: &ActiveTasks) -> String {
    let mut out = row(
        "",
        "/tasks",
        &t(ctx.lang, "All tasks"),
        &icons::icon("task_alt"),
        false,
        "",
    );
    if active.count == 0 {
        out.push_str(&format!(
            "<p class='nav-empty'>{}</p>",
            pyfmt::escape(&t(ctx.lang, "Nothing in progress"))
        ));
    }
    for (alias, tasks) in active.projects.iter().take(PROJECTS) {
        let href = pages::tasks::href(alias.as_deref().unwrap_or_default(), "");
        out.push_str(&match alias {
            // An alias is a name, never a phrase to translate.
            Some(a) => row(
                "nav-project",
                &href,
                a,
                &icons::icon("folder"),
                false,
                &count(tasks.len()),
            ),
            None => format!(
                "<p class='sidebar-group-label'>{}</p>",
                pyfmt::escape(&t(ctx.lang, "No project"))
            ),
        });
        out.extend(tasks.iter().take(TASKS).map(|task| task_row(ctx, task)));
        if tasks.len() > TASKS {
            let more = i18n::t(
                ctx.lang,
                "{count} more",
                &[("count", &(tasks.len() - TASKS).to_string())],
            );
            out.push_str(&row("nav-more", &href, &more, "", false, ""));
        }
    }
    out
}

/// What the Tasks link carries: how many are under way, and whether one needs you.
pub fn tasks_marks_html(lang: Lang, active: &ActiveTasks) -> String {
    let needs = if active.needs_you {
        dot(lang)
    } else {
        String::new()
    };
    format!("{}{needs}", count(active.count))
}

/// Whether a Needs you item is an update to a project's memory that waits for a decision.
fn is_memory_proposal(item: &Value) -> bool {
    item["kind"] == "approval"
        && [
            loopx_core::profile_sync::KIND,
            loopx_core::guide_proposal::KIND,
        ]
        .iter()
        .any(|k| item["approval_kind"] == *k)
}

/// The Projects view's list: every project by name, the quiet ones too. It is on every
/// page of the view, so it reads names, never a project's memory. `on_page` as above.
fn projects_list_html(ctx: &UiCtx, needs: &[Value], active: &ActiveTasks, on_page: bool) -> String {
    let q = ctx.query();
    let (configured, remembered) = pages::projects::names(ctx.state);
    let open = q.first("project").filter(|_| on_page);
    let open = open.filter(|o| configured.iter().chain(&remembered).any(|a| a == o));
    let adding = on_page && open.is_none() && q.first("view") == Some("add");
    let jobs = loopx_core::profile_progress::running(&super::profile_jobs::base(ctx));
    let project = |alias: &String| {
        let waits = needs
            .iter()
            .any(|i| is_memory_proposal(i) && i["project"] == alias.as_str())
            || active.projects.iter().any(|(a, tasks)| {
                a.as_ref() == Some(alias) && tasks.iter().any(|t| t.group == Group::NeedsYou)
            });
        let mut marks = String::new();
        if jobs.iter().any(|j| !j.is_sync() && j.alias == *alias) {
            marks.push_str(&format!(
                "<span class='md-spinner md-spinner-pill nav-spinner' role='img' aria-label='{}'></span>",
                pyfmt::escape(&t(ctx.lang, "Working…"))
            ));
        }
        if waits {
            marks.push_str(&dot(ctx.lang));
        }
        row(
            "",
            &pages::projects::href(alias, ""),
            alias,
            &icons::icon("folder"),
            open == Some(alias.as_str()),
            &marks,
        )
    };
    let mut out = row(
        "",
        "/projects",
        &t(ctx.lang, "All projects"),
        &icons::icon("space_dashboard"),
        on_page && open.is_none() && !adding,
        "",
    );
    out.extend(configured.iter().map(project));
    if !remembered.is_empty() {
        out.push_str(&format!(
            "<p class='sidebar-group-label'>{}</p>",
            pyfmt::escape(&t(ctx.lang, "Not configured"))
        ));
        out.extend(remembered.iter().map(project));
    }
    out.push_str(&row(
        "",
        "/projects?view=add",
        &t(ctx.lang, "Add project"),
        &icons::icon("add"),
        adding,
        "",
    ));
    out
}

/// How an automation stands: at work, waiting for you, or when it runs next.
fn loop_state(ctx: &UiCtx, l: &sidebar_loops::SidebarLoop, state: &str) -> String {
    if state == "running" {
        return t(ctx.lang, "Running");
    }
    if l.attention {
        return t(
            ctx.lang,
            if state == "failed" {
                "Failed"
            } else {
                "Needs you"
            },
        );
    }
    let Some((next, _)) = pages::loops::next_run_tile(ctx, &l.name) else {
        return String::new();
    };
    // "2026-12-26 10:00": the time today, the day after that.
    let today = ctx
        .state
        .now()
        .with_timezone(&chrono::Local)
        .format("%Y-%m-%d ")
        .to_string();
    match next.split_once(' ') {
        Some((day, _)) if day.len() == 10 && day.starts_with(|c: char| c.is_ascii_digit()) => {
            next.strip_prefix(&today).unwrap_or(&day[5..]).to_string()
        }
        _ => next,
    }
}

fn automations_html(ctx: &UiCtx, page: &str, loops: &[sidebar_loops::SidebarLoop]) -> String {
    let statuses = crate::snapshot::loop_statuses(&ctx.state.repo_root.join("outputs"));
    // The open one is listed even when it is paused, or neither pinned nor waiting.
    let open = page
        .strip_prefix("loop:")
        .filter(|name| {
            let listed = |l: &sidebar_loops::SidebarLoop| l.name == *name;
            !loops.iter().any(listed) && !sidebar_loops::others(ctx.state, loops).iter().any(listed)
        })
        .and_then(|name| sidebar_loops::one(ctx.state, name));
    let line = |l: &sidebar_loops::SidebarLoop| {
        let state = statuses
            .get(&l.name)
            .and_then(|s| s["state"].as_str())
            .unwrap_or_default();
        let class = match (state, l.attention) {
            ("running", _) => "active",
            (_, true) => "needs",
            _ => "idle",
        };
        let marks = format!(
            "<span class='nav-state is-{class}'>{}</span>{}",
            pyfmt::escape(&loop_state(ctx, l, state)),
            if l.attention {
                dot(ctx.lang)
            } else {
                String::new()
            }
        );
        // A label is a name, translated only when it is one of LoopX's own.
        row(
            "",
            &l.path,
            &t(ctx.lang, &l.label),
            &l.icon,
            page == format!("loop:{}", l.name),
            &marks,
        )
    };
    let mut out = row(
        "",
        "/loops",
        &t(ctx.lang, "All automations"),
        item_glyph("loops"),
        page == "loops",
        "",
    );
    out.extend(loops.iter().map(line));
    let rest: String = sidebar_loops::others(ctx.state, loops)
        .iter()
        .chain(&open)
        .map(line)
        .collect();
    if !rest.is_empty() && !loops.is_empty() {
        out.push_str(&format!(
            "<p class='sidebar-group-label'>{}</p>",
            pyfmt::escape(&t(ctx.lang, "Other automations"))
        ));
    }
    out + &rest
}

/// The list beside a page: what its view has. Tasks, Runs and Needs you bring their own.
pub fn pane_list(ctx: &UiCtx, page: &str) -> Option<super::panes::PaneList> {
    let view = View::of(page)?;
    let rows = match view {
        View::Projects => {
            let needs = pages::needs_you::items(ctx.state);
            let active = super::tasks::active(ctx.state, &needs);
            projects_list_html(ctx, &needs, &active, true)
        }
        View::Bots => bots_html(ctx, true),
        View::Automations => {
            let needs = pages::needs_you::items(ctx.state);
            automations_html(ctx, page, &sidebar_loops::for_state(ctx.state, &needs))
        }
        View::Tasks => return None,
        View::Home => items_html(ctx, page, HOME, pages::needs_you::items(ctx.state).len()),
        View::Insights => items_html(ctx, page, INSIGHTS, 0),
        View::Settings => items_html(ctx, page, SETTINGS, 0),
    };
    let title = t(ctx.lang, view.parts().1);
    Some(super::panes::PaneList {
        rows: format!(
            "<nav class='sidebar-nav nav-list' aria-label='{}'>{rows}</nav>",
            pyfmt::escape(&title)
        ),
        title,
        slim: matches!(view, View::Home | View::Insights | View::Settings),
        ..Default::default()
    })
}

/// A Bot's icon on its color.
pub fn bot_avatar(bot: &Bot) -> String {
    let (_, color) = bot.color();
    format!(
        "<span class='bot-avatar' style='--bot-color:{color}' aria-hidden='true'>{}</span>",
        icons::icon("bot")
    )
}

/// What a Bot does now, or when its last message came: the time today, the day
/// before that.
pub fn bot_state(ctx: &UiCtx, glance: &Glance) -> String {
    if glance.busy {
        return t(ctx.lang, "Replying");
    }
    let local = |at: chrono::DateTime<chrono::Utc>| at.with_timezone(&chrono::Local);
    let Some(at) = glance.last_at.map(local) else {
        return String::new();
    };
    let today = at.date_naive() == local(ctx.state.now()).date_naive();
    at.format(if today { "%H:%M" } else { "%m-%d" }).to_string()
}

/// The Bots view's list. `on_page` as above.
fn bots_html(ctx: &UiCtx, on_page: bool) -> String {
    let bots = bots_chat::bots(ctx.state);
    let path = ctx.req.path.strip_prefix("/bots").filter(|_| on_page);
    let open = path.and_then(|p| p.split('/').nth(1)).unwrap_or_default();
    let adding = open == "new" || path == Some("") && ctx.query().first("new") == Some("1");
    let mut out = row(
        "",
        "/bots",
        &t(ctx.lang, "All Bots"),
        item_glyph("bots"),
        on_page && !adding && !bots.list().iter().any(|b| b.id == open),
        "",
    );
    out.extend(bots.list().iter().map(|bot| {
        let glance = bots_chat::glance(&bots, bot);
        let marks = format!(
            "<span class='nav-state is-{}'>{}</span>{}",
            if glance.busy { "active" } else { "idle" },
            pyfmt::escape(&bot_state(ctx, &glance)),
            if glance.unread {
                dot_for(ctx.lang, "New result")
            } else {
                String::new()
            }
        );
        row(
            "",
            &pages::bots::href(&bot.id),
            &bot.name,
            &bot_avatar(bot),
            bot.id == open,
            &marks,
        )
    }));
    out.push_str(&row(
        "",
        "/bots?new=1",
        &t(ctx.lang, "New Bot"),
        &icons::icon("add"),
        adding,
        "",
    ));
    out
}

/// The list of the view at `href`, for the collapsed sidebar of a page in another
/// view. `None` when no view has that address.
pub fn list_html(ctx: &UiCtx, href: &str) -> Option<String> {
    let view = View::ALL.into_iter().find(|v| v.parts().0 == href)?;
    let needs = || pages::needs_you::items(ctx.state);
    Some(match view {
        View::Home => items_html(ctx, "", HOME, needs().len()),
        View::Tasks => tasks_list_html(ctx, &super::tasks::active(ctx.state, &needs())),
        View::Projects => {
            let needs = needs();
            projects_list_html(ctx, &needs, &super::tasks::active(ctx.state, &needs), false)
        }
        View::Bots => bots_html(ctx, false),
        View::Automations => {
            automations_html(ctx, "", &sidebar_loops::for_state(ctx.state, &needs()))
        }
        View::Insights => items_html(ctx, "", INSIGHTS, 0),
        View::Settings => items_html(ctx, "", SETTINGS, 0),
    })
}

/// `_sidebar_html(active_page)`.
pub fn sidebar_html(ctx: &UiCtx, page: &str) -> String {
    let (state, lang) = (ctx.state, ctx.lang);
    let view = View::of(page);
    let needs = pages::needs_you::items(state);
    let active = super::tasks::active(state, &needs);
    let loops = sidebar_loops::for_state(state, &needs);
    let bots = bots_chat::bots(state);
    let link = |v: View| {
        let (href, label, icon) = v.parts();
        let marks = match v {
            // Kept current by the Tasks page.
            View::Tasks => {
                format!(
                    "<span class='nav-marks' id='nav-tasks-marks'>{}</span>",
                    tasks_marks_html(lang, &active)
                )
            }
            // Waiting tasks already mark Tasks.
            View::Projects if needs.iter().any(is_memory_proposal) => dot(lang),
            View::Bots if bots.list().iter().any(|b| bots_chat::unread(&bots, b)) => {
                dot_for(lang, "New result")
            }
            View::Automations if loops.iter().any(|l| l.attention) => dot(lang),
            _ => String::new(),
        };
        row(
            "",
            href,
            &t(lang, label),
            item_glyph(icon),
            view == Some(v),
            &marks,
        )
    };
    let main = [
        View::Home,
        View::Tasks,
        View::Projects,
        View::Bots,
        View::Automations,
        View::Insights,
    ];
    let views: String = main.into_iter().map(link).collect();
    let nav = |class: &str, label: &str, html: &str| {
        format!(
            "<nav class='sidebar-nav {class}' aria-label='{}'>{html}</nav>",
            pyfmt::escape(&t(lang, label))
        )
    };
    let mut scope = Scope::new(lang);
    scope.var(
        "nav_html",
        format!(
            "{}{}",
            nav("nav-views", "Pages", &views),
            nav("nav-foot", "Settings", &link(View::Settings)),
        ),
    );
    Template::named("sidebar")
        .render(&scope)
        .expect("sidebar template")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_page_keys_map_to_their_hub() {
        assert_eq!(nav_key("loop:rss"), "loops");
        assert_eq!(nav_key("history"), "runs");
        assert_eq!(nav_key("overview"), "overview");
        assert_eq!(nav_key("update"), "update");
    }

    #[test]
    fn only_enabled_loops_are_visible_even_when_a_disabled_one_has_run_before() {
        let dir = tempfile::tempdir().unwrap();
        let state = UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
        let status = state.status_path_for_loop("rss-watch-loop");
        std::fs::create_dir_all(status.parent().unwrap()).unwrap();
        std::fs::write(&status, r#"{"state": "idle"}"#).unwrap();
        assert!(!loop_is_visible(
            &state,
            &serde_json::json!({"name": "rss-watch-loop", "enabled": false})
        ));
        assert!(loop_is_visible(
            &state,
            &serde_json::json!({"name": "rss-watch-loop", "enabled": true})
        ));
        assert!(loop_is_visible(
            &state,
            &serde_json::json!({"name": "no-flag-loop"})
        ));
    }

    #[test]
    fn every_label_is_translated_and_every_icon_exists() {
        for v in View::ALL {
            let (_, label, icon) = v.parts();
            assert!(
                i18n::has_translation(Lang::Fr, label) && !item_glyph(icon).is_empty(),
                "{label}"
            );
        }
        for (_, label, _, icon) in HOME.iter().chain(INSIGHTS).chain(SETTINGS) {
            // "AI CLI" is the same in every language.
            assert!(
                *label == "AI CLI" || i18n::has_translation(Lang::Fr, label),
                "{label}"
            );
            assert!(icons::is_known(icon), "{label}: {icon}");
        }
        for label in [
            "All tasks",
            "No project",
            "{count} more",
            "All automations",
            "All projects",
            "Not configured",
            "Add project",
            "All Bots",
            "New Bot",
            "New result",
            "Replying",
        ] {
            assert!(i18n::has_translation(Lang::Fr, label), "{label}");
        }
    }

    #[test]
    fn link_markup() {
        assert_eq!(
            row("x", "/a?b=1&c=2", "<A>", "<i/>", true, "<b/>"),
            "<a href='/a?b=1&amp;c=2' title='&lt;A&gt;' class='x active' aria-current='page'><span class='nav-icon'><i/></span><span class='nav-label'>&lt;A&gt;</span><b/></a>"
        );
    }
}
