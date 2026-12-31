//! Projects: one home for each project. `/projects` lists them all, `?view=graph` draws
//! how they are linked, `?view=worktrees` and `?view=setup` show what `issue_loop.rs` has
//! on every project's worktrees and shared settings, and `?view=add` adds one. `?project=<alias>` opens one, with the
//! tabs Overview, Memory (`memory.rs`) and Settings (`issue_loop/project_forms.rs`).
//!
//! A project is one the issue automation is configured for, tracked or not, or one that
//! only has saved memory left. The query is untrusted: `project` must be one of them,
//! and nothing from it is echoed.

use super::issue_loop::{self, project_forms::{self, ProjectInfo, Tracking}};
use super::loops_common::flash_html;
use super::{memory, needs_you, tasks};
use crate::ui::badge::default_badge;
use crate::ui::icons::icon;
use crate::ui::pyfmt::{escape, quote};
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use crate::ui::shell::{render_shell, ShellOpts};
use crate::ui::state::UiState;
use loopx_core::providers::Provider;
use loopx_core::work::{self, Group, Task};
use memory::Glance;

pub fn register(r: &mut Registry) {
    r.get("/projects", page);
}

/// A project's address; `view` is `memory`, `settings`, or empty for its Overview.
pub(in crate::ui) fn href(alias: &str, view: &str) -> String {
    let view = if view.is_empty() { String::new() } else { format!("&view={view}") };
    format!("/projects?project={}{view}", quote(alias, ""))
}

/// The Add project form of one source.
pub(super) fn add_href(source: &str) -> String {
    format!("/projects?view=add&source={}", quote(source, ""))
}

/// The names of `(the configured projects, those with only saved memory)`, sorted.
pub(in crate::ui) fn names(state: &UiState) -> (Vec<String>, Vec<String>) {
    let configured = project_forms::names(state);
    let mut rest = memory::remembered(state);
    rest.retain(|a| !configured.contains(a));
    rest.sort_by_key(|a| a.to_lowercase());
    (configured, rest)
}

fn page(ctx: &UiCtx) -> UiResponse {
    let q = ctx.query();
    let view = q.first("view").unwrap_or_default();
    let (configured, rest) = (project_forms::all(ctx), names(ctx.state).1);
    let mut watched = None;
    let body = match q.first("project") {
        Some(raw) => {
            let info = configured.iter().find(|p| p.alias == raw);
            match info.map(|p| p.alias.as_str()).or_else(|| rest.iter().map(String::as_str).find(|a| *a == raw)) {
                Some(alias) => {
                    watched = Some(alias);
                    project_html(ctx, alias, info, view)
                }
                None => unknown_html(ctx),
            }
        }
        None if view == "add" => add_page(ctx),
        None if view == "worktrees" => format!("{}{}", list_head(ctx, view), issue_loop::worktrees_html(ctx)),
        None if view == "setup" => format!("{}{}", list_head(ctx, view), issue_loop::setup_html(ctx)),
        None => all_html(ctx, &configured, &rest, view == "graph"),
    };
    let (flash, ok) = ctx.flash();
    let title = watched.map_or_else(|| ctx.t("Projects"), str::to_string);
    UiResponse::html(render_shell(
        ctx,
        &format!("{title} · LoopX Engineering"),
        "projects",
        &default_badge(ctx),
        &format!(
            "{}{STYLE}<div class='prj'>{}{}{body}</div>{}",
            memory::STYLE,
            flash_html(flash.as_deref(), ok),
            broken_html(ctx),
            memory::live_marker(ctx, watched)
        ),
        ShellOpts::default(),
    ))
}

/// Says so when a config file cannot be read, instead of showing no projects.
fn broken_html(ctx: &UiCtx) -> String {
    project_forms::broken_files(ctx)
        .iter()
        .map(|file| {
            format!(
                "<div class='flash flash-danger' role='alert'>{}</div>",
                escape(&ctx.tf("{file} is not valid JSON, so its projects are missing here. Fix the file first.", &[("file", file)]))
            )
        })
        .collect()
}

fn back_link(ctx: &UiCtx) -> String {
    format!("<a class='prj-back' href='/projects'>{}{}</a>", icon("arrow_back"), escape(&ctx.t("All projects")))
}

fn unknown_html(ctx: &UiCtx) -> String {
    format!(
        "{}<section class='card prj-empty'><h1>{}</h1><p>{}</p></section>",
        back_link(ctx),
        escape(&ctx.t("Project not found")),
        escape(&ctx.t("No project by that name is set up or has saved memory here."))
    )
}

// ------------------------------------------------------------------ all projects

fn tracking_label(ctx: &UiCtx, t: Tracking) -> String {
    match t {
        Tracking::Code => ctx.t("Tracked"),
        Tracking::IssuesOnly => ctx.t("Issues only"),
        Tracking::Off => ctx.t("Not tracked"),
    }
}

/// "group/web · main · GitLab".
fn where_it_is(ctx: &UiCtx, p: &ProjectInfo) -> String {
    let source = p.provider.map_or_else(|| ctx.t("Unknown account"), |s| s.label().to_string());
    [p.repo.as_str(), p.place.as_str(), &source].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ")
}

fn active_label(ctx: &UiCtx, n: usize) -> String {
    ctx.tf("{count} active", &[("count", &n.to_string())])
}

/// The memory column: a running job, else its state and when it was last looked at.
fn memory_cell(ctx: &UiCtx, g: Option<&Glance>) -> (String, String) {
    match g {
        Some(g) if g.busy => (
            format!(
                "<span class='prj-busy'><span class='md-spinner md-spinner-pill' aria-hidden='true'></span><span data-mem-step>{}</span></span>",
                escape(&ctx.t("Working…"))
            ),
            String::new(),
        ),
        Some(g) if g.failure.is_some() => (memory::pill("bad", &ctx.t("Failed")), escape(&g.synced)),
        Some(g) => (g.pill.clone(), escape(&g.synced)),
        None => (String::new(), String::new()),
    }
}

fn row_html(ctx: &UiCtx, alias: &str, about: &str, state: &str, active: usize, g: Option<&Glance>) -> String {
    let (memory, synced) = memory_cell(ctx, g);
    let job = if g.is_some_and(|g| g.busy) { format!(" data-mem-job='{}'", escape(alias)) } else { String::new() };
    let active = if active > 0 { active_label(ctx, active) } else { String::new() };
    format!(
        "<a class='prj-row' href='{}'{job}><span class='prj-row-icon'>{}</span>\
         <span class='prj-row-name'><strong>{}</strong><small>{}</small></span>\
         <span class='prj-row-active'>{}</span><span class='prj-row-state'>{state}</span>\
         <span class='prj-row-memory'>{memory}</span><span class='prj-row-age'>{synced}</span></a>",
        escape(&href(alias, "")),
        icon("folder"),
        escape(alias),
        escape(about),
        escape(&active),
    )
}

/// The title, Add project and the tabs of what covers every project.
fn list_head(ctx: &UiCtx, view: &str) -> String {
    let tabs = [
        ("/projects", ctx.t("Projects"), view.is_empty()),
        ("/projects?view=graph", ctx.t("Graph"), view == "graph"),
        ("/projects?view=worktrees", ctx.t("Worktrees"), view == "worktrees"),
        ("/projects?view=setup", ctx.t("Setup"), view == "setup"),
    ];
    format!(
        "<div class='prj-head'><h1>{}</h1><a class='btn btn-primary prj-add' href='/projects?view=add'>{}{}</a></div>{}",
        escape(&ctx.t("Projects")),
        icon("add"),
        escape(&ctx.t("Add project")),
        tabs_html(ctx, &tabs)
    )
}

fn all_html(ctx: &UiCtx, configured: &[ProjectInfo], rest: &[String], graph: bool) -> String {
    let head = list_head(ctx, if graph { "graph" } else { "" });
    if configured.is_empty() && rest.is_empty() {
        return format!(
            "{}{}<section class='card prj-empty'><h2>{}</h2><p>{}</p></section>",
            head,
            memory::news_html(ctx, None),
            escape(&ctx.t("No projects yet")),
            escape(&ctx.t("Add a project so the automations can work on its issues and LoopX can learn how it is built."))
        );
    }
    let news = memory::news_html(ctx, None);
    if graph {
        return format!("{head}{news}{}", memory::graph_html(ctx));
    }
    let glances = memory::glances(ctx, false);
    let active = crate::ui::tasks::active(ctx.state, &needs_you::items(ctx.state));
    let count = |alias: &str| {
        active.projects.iter().find(|(a, _)| a.as_deref() == Some(alias)).map_or(0, |(_, list)| list.len())
    };
    let section = |title: &str, rows: String| {
        if rows.is_empty() {
            return String::new();
        }
        format!("<section class='card prj-list'>{title}{rows}</section>")
    };
    let rows = configured
        .iter()
        .map(|p| {
            let state = format!(
                "<span class='mem-pill mem-pill-{}'>{}</span>",
                if p.tracking == Tracking::Off { "none" } else { "human" },
                escape(&tracking_label(ctx, p.tracking))
            );
            row_html(ctx, &p.alias, &where_it_is(ctx, p), &state, count(&p.alias), glances.get(&p.alias))
        })
        .collect();
    let others = rest
        .iter()
        .map(|a| row_html(ctx, a, &ctx.t("Only its saved memory is left"), "", count(a), glances.get(a)))
        .collect();
    let title = format!("<h2 class='prj-list-title'>{}</h2>", escape(&ctx.t("Not configured")));
    format!(
        "{head}{news}{}{}{}",
        section("", rows),
        section(&title, others),
        memory::list_controls(ctx)
    )
}

/// `(address, label, open)` as the app's segmented tabs.
fn tabs_html(ctx: &UiCtx, tabs: &[(&str, String, bool)]) -> String {
    let links: String = tabs
        .iter()
        .map(|(to, label, on)| {
            let (class, current) = if *on { ("hub-tab active", " aria-current='page'") } else { ("hub-tab", "") };
            format!("<a class='{class}' href='{}'{current}>{}</a>", escape(to), escape(label))
        })
        .collect();
    format!("<nav class='hub-tabs' aria-label='{}'>{links}</nav>", escape(&ctx.t("Page sections")))
}

// ------------------------------------------------------------------ add

/// The source tabs and the form of the chosen one. `at` is the page it is on, with a query.
fn add_html(ctx: &UiCtx, at: &str, alias: &str) -> String {
    let wanted = ctx.query().first("source").and_then(Provider::from_kind);
    let source = wanted.unwrap_or_else(|| project_forms::default_source(ctx));
    let links: Vec<(String, String, bool)> = Provider::ALL
        .iter()
        .map(|p| (format!("{at}&source={}", p.kind()), p.label().to_string(), *p == source))
        .collect();
    let links: Vec<(&str, String, bool)> = links.iter().map(|(to, l, on)| (to.as_str(), l.clone(), *on)).collect();
    format!("{}<section class='card'>{}</section>", tabs_html(ctx, &links), project_forms::add_html(ctx, source, alias))
}

fn add_page(ctx: &UiCtx) -> String {
    format!(
        "{}<div class='prj-head'><h1>{}</h1></div>{}",
        back_link(ctx),
        escape(&ctx.t("Add project")),
        add_html(ctx, "/projects?view=add", "")
    )
}

// ------------------------------------------------------------------ one project

fn project_html(ctx: &UiCtx, alias: &str, info: Option<&ProjectInfo>, view: &str) -> String {
    let view = if matches!(view, "memory" | "settings") { view } else { "" };
    let about = match info {
        Some(p) => {
            let place = where_it_is(ctx, p);
            let place = match &p.repo_url {
                Some(url) => format!("<a href='{}' target='_blank' rel='noopener'>{}</a>", escape(url), escape(&place)),
                None => escape(&place),
            };
            format!("{place} · {}", escape(&tracking_label(ctx, p.tracking)))
        }
        None => escape(&ctx.t("Not configured")),
    };
    let refresh = info.map_or_else(String::new, |p| memory::refresh_button(ctx, alias, view, p.tracking != Tracking::Off));
    let tab = |v: &'static str, label: String| (href(alias, v), label, v == view);
    let tabs = [tab("", ctx.t("Overview")), tab("memory", ctx.t("Memory")), tab("settings", ctx.t("Settings"))];
    let tabs: Vec<(&str, String, bool)> = tabs.iter().map(|(to, l, on)| (to.as_str(), l.clone(), *on)).collect();
    let body = match (view, info) {
        ("memory", _) => memory::tab_html(ctx, alias),
        ("settings", Some(p)) => project_forms::settings_html(ctx, p),
        ("settings", None) => format!(
            "<p class='subtitle'>{}</p>{}",
            escape(&ctx.t("This project is not set up any more. Add it again to keep working with the memory it has.")),
            add_html(ctx, &href(alias, "settings"), alias)
        ),
        _ => overview_html(ctx, alias, info),
    };
    format!(
        "{}<div class='prj-head'><div class='prj-title'><h1>{}</h1><p class='subtitle'>{about}</p></div>{refresh}</div>{}{}{body}",
        back_link(ctx),
        escape(alias),
        tabs_html(ctx, &tabs),
        memory::news_html(ctx, Some(alias)),
    )
}

/// How many tasks each Overview section lists.
const TASKS: usize = 5;

fn task_row(ctx: &UiCtx, alias: &str, t: &Task) -> String {
    let (mark, words) = tasks::standing(ctx, t);
    let number = t.iid.as_ref().map(|i| format!("<span class='prj-num'>#{}</span>", escape(i))).unwrap_or_default();
    format!(
        "<a class='prj-line' href='{}'><span class='prj-mark is-{mark}' aria-hidden='true'></span>{number}\
         <span class='prj-line-title'>{}</span><span class='prj-line-state'>{}</span><span class='prj-line-age'>{}</span></a>",
        escape(&tasks::href(alias, &t.id)),
        escape(&tasks::title(ctx, t)),
        escape(&words),
        escape(&tasks::age(ctx, &t.updated_at)),
    )
}

fn section(title: &str, link: Option<(String, String)>, body: &str) -> String {
    if body.is_empty() {
        return String::new();
    }
    let link = link.map(|(to, label)| format!("<a href='{}'>{}</a>", escape(&to), escape(&label))).unwrap_or_default();
    format!("<section class='card prj-section'><div class='prj-section-head'><h2>{}</h2>{link}</div>{body}</section>", escape(title))
}

fn overview_html(ctx: &UiCtx, alias: &str, info: Option<&ProjectInfo>) -> String {
    let mine: Vec<Task> = crate::ui::tasks::with_sources(ctx.state, &needs_you::items(ctx.state), |src| {
        work::tasks(src).into_iter().filter(|t| t.project.as_deref() == Some(alias)).collect()
    });
    let rows = |g: Group| -> String {
        mine.iter().filter(|t| t.group == g).take(TASKS).map(|t| task_row(ctx, alias, t)).collect()
    };
    let glances = memory::glances(ctx, true);
    let glance = glances.get(alias);
    let proposals = match glance.map_or(0, |g| g.proposals) {
        0 => String::new(),
        n => format!(
            "<a class='prj-line' href='{}'><span class='prj-mark is-needs' aria-hidden='true'></span><span class='prj-line-title'>{}</span></a>",
            escape(&memory::project_url(alias, Some("proposals"))),
            escape(&if n == 1 {
                ctx.t("1 memory proposal to review")
            } else {
                ctx.tf("{n} memory proposals to review", &[("n", &n.to_string())])
            })
        ),
    };
    let all_tasks = || Some((tasks::href(alias, ""), ctx.t("All tasks")));
    format!(
        "<div class='prj-sections'>{}{}{}{}{}</div>",
        section(&ctx.t("Needs you"), None, &format!("{}{proposals}", rows(Group::NeedsYou))),
        section(&ctx.t("In progress"), all_tasks(), &rows(Group::InProgress)),
        section(&ctx.t("Recent"), all_tasks(), &rows(Group::Closed)),
        section(
            &ctx.t("Memory"),
            Some((href(alias, "memory"), ctx.t("Open memory"))),
            &memory_html(ctx, glance)
        ),
        section(
            &ctx.t("Setup"),
            Some((href(alias, "settings"), if info.is_some() { ctx.t("Edit settings") } else { ctx.t("Add project") })),
            &info.map_or_else(
                || format!("<p class='prj-text-line'>{}</p>", escape(&ctx.t("This project is not set up, so no automation works on it."))),
                |p| facts_html(&setup_facts(ctx, p))
            )
        ),
    )
}

/// One line of a list of facts: `(name, value as HTML)`.
type Fact = (String, String);

fn facts_html(facts: &[Fact]) -> String {
    let rows: String = facts.iter().map(|(k, v)| format!("<dt>{}</dt><dd>{v}</dd>", escape(k))).collect();
    format!("<dl class='prj-facts'>{rows}</dl>")
}

fn memory_html(ctx: &UiCtx, g: Option<&Glance>) -> String {
    let Some(g) = g else {
        return format!("<p class='prj-text-line'>{}</p>", escape(&ctx.t("No profile yet")));
    };
    let summary = g.summary.as_ref().map(|s| format!("<p class='prj-text-line'>{}</p>", escape(s))).unwrap_or_default();
    let mut facts: Vec<Fact> = vec![(ctx.t("Profile"), g.pill.clone())];
    if !g.synced.is_empty() {
        let failed = g.failure.as_ref().map(|e| format!(" · <span class='prj-problem'>{}</span>", escape(e))).unwrap_or_default();
        facts.push((ctx.t("Last checked"), format!("{}{failed}", escape(&g.synced))));
    }
    if g.lessons > 0 {
        facts.push((ctx.t("Lessons"), g.lessons.to_string()));
    }
    if !g.links.is_empty() {
        let links: Vec<String> = g.links.iter().map(|a| format!("<a href='{}'>{}</a>", escape(&href(a, "")), escape(a))).collect();
        facts.push((ctx.t("Linked projects"), links.join(", ")));
    }
    format!("{summary}{}", facts_html(&facts))
}

fn setup_facts(ctx: &UiCtx, p: &ProjectInfo) -> Vec<Fact> {
    let text = |key: &str| p.entry[key].as_str().unwrap_or_default().trim().to_string();
    let code = |s: &str| format!("<code>{}</code>", escape(s));
    let mut out: Vec<Fact> = vec![(ctx.t("Automations"), escape(&tracking_label(ctx, p.tracking)))];
    let folder = text("local_path");
    if !folder.is_empty() {
        let state = if std::path::Path::new(&folder).is_dir() {
            escape(&ctx.t("Found"))
        } else {
            format!("<a class='prj-problem' href='{}'>{}</a>", escape(&href(&p.alias, "settings")), escape(&ctx.t("Folder is missing")))
        };
        out.push((ctx.t("Folder"), format!("{} {state}", code(&folder))));
        let worktree = if project_forms::uses_worktree(p) { ctx.t("On") } else { ctx.t("Off") };
        out.push((ctx.t("Worktree"), escape(&worktree)));
    }
    for (label, key) in [(ctx.t("Target branch"), "target_branch"), (ctx.t("Worktree setup command"), "setup_cmd")] {
        let value = text(key);
        if !value.is_empty() {
            out.push((label, code(&value)));
        }
    }
    if !text("custom_instructions").is_empty() {
        out.push((ctx.t("Custom instructions"), escape(&ctx.t("Set"))));
    }
    out
}

const STYLE: &str = include_str!("projects/style.html");

#[cfg(test)]
#[path = "projects/tests.rs"]
mod tests;
