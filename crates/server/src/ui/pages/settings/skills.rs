//! Skills and Chat tools views.

use super::super::loops_common::flash_html;
use crate::ui::icons;
use crate::ui::pyfmt;
use crate::ui::routes::UiCtx;
use crate::ui::rows;
use crate::ui::template::{Scope, Template};
use loopx_core::settings_store as store;
use loopx_core::skill_catalog::Plugin;

/// (name, description, installed-marker path relative to the user's home, code-path users).
const SKILLS: [(&str, &str, &str, &[&str]); 1] = [
    (
        "gitlab-config",
        "GitLab API access - instances, tokens, project aliases, and the local instance/project/issue cache every gitlab_api.py/gitlab_cache.py call reads from.",
        ".encore-skills/skills/gitlab-config/scripts/gitlab_api.py",
        &[
            "bin/web/dashboard_server.py",
            "bin/project_memory.py",
            "bin/track_new_comments.py",
            "bin/list_assigned_issues.py",
            "instructions/gitlab-issue.md",
        ],
    ),
];

pub fn install_status_path(ctx: &UiCtx) -> std::path::PathBuf {
    ctx.state.repo_root.join("outputs").join("skills_install_status.json")
}

pub fn plugin_status_path(ctx: &UiCtx) -> std::path::PathBuf {
    ctx.state.repo_root.join("outputs").join("plugin_install_status.json")
}

pub fn plugin_log_path(ctx: &UiCtx) -> std::path::PathBuf {
    ctx.state.repo_root.join("outputs").join("plugin_install.log")
}

/// The most search results shown at once.
const SEARCH_LIMIT: usize = 50;

/// The plugin a running job is working on.
pub fn plugin_busy(ctx: &UiCtx) -> Option<String> {
    let status = loopx_core::status::read_status(&plugin_status_path(ctx));
    (status.get("state").and_then(|s| s.as_str()) == Some("installing"))
        .then(|| status.get("plugin").and_then(|p| p.as_str()).unwrap_or("").to_string())
}

/// The state of one plugin, and its Install / Uninstall button.
fn plugin_action(ctx: &UiCtx, p: &Plugin, busy: Option<&str>, csrf: &str) -> (String, String) {
    let id = p.id();
    if busy == Some(id.as_str()) {
        return (rows::status("busy", &ctx.t("working…"), ""), String::new());
    }
    let disabled = if busy.is_some() { " disabled" } else { "" };
    let (status, action, label, class, confirm) = if p.installed {
        (
            rows::status("ok", &ctx.t("installed"), ""),
            "uninstall",
            ctx.t("Uninstall"),
            "btn-neutral",
            ctx.tf("Uninstall {plugin} from Claude Code?", &[("plugin", &id)]),
        )
    } else {
        let source = p.repo.clone().unwrap_or_else(|| p.marketplace.clone());
        (
            String::new(),
            "install",
            ctx.t("Install"),
            "btn-primary",
            ctx.tf(
                "Install {plugin} from {source}? A plugin runs its own code on this machine with your access.",
                &[("plugin", &p.name), ("source", &source)],
            ),
        )
    };
    let form = format!(
        "<form method='post' action='/skills/plugins/{action}'>{csrf}\
<input type='hidden' name='plugin' value='{}'>\
<button type='submit' class='btn {class}' data-confirm=\"{}\"{disabled}>{}</button></form>",
        pyfmt::escape(&id),
        pyfmt::escape(&confirm),
        pyfmt::escape(&label),
    );
    (status, form)
}

fn offer(name: &str, source: &str, description: &str, status: &str, action: &str) -> String {
    let description = pyfmt::escape(description);
    rows::row(&rows::Row {
        title: name,
        about: &format!("<p>{}</p><p class='is-clamped' title='{description}'>{description}</p>", pyfmt::escape(source)),
        status,
        actions: action,
        ..Default::default()
    })
}

fn plugin_rows(ctx: &UiCtx, plugins: &[&Plugin], busy: Option<&str>, csrf: &str) -> String {
    plugins
        .iter()
        .map(|p| {
            let (status, action) = plugin_action(ctx, p, busy, csrf);
            offer(&p.name, &p.marketplace, &p.description, &status, &action)
        })
        .collect()
}

/// encore-skills: installed by its own setup script, not as a plugin.
fn encore_skills_row(ctx: &UiCtx, csrf: &str, installing: bool) -> String {
    let installed = ctx.state.user_home.join(".encore-skills").is_dir();
    let (status, action) = if installed {
        (rows::status("ok", &ctx.t("installed"), ""), String::new())
    } else if installing {
        (rows::status("busy", &ctx.t("setup in progress…"), ""), String::new())
    } else {
        let confirm = ctx.tf(
            "Set up {name}? This installs it in the background and restarts the dashboard when done - the page may briefly go offline.",
            &[("name", "encore-skills")],
        );
        let form = format!(
            "<form method='post' action='/skills/install'>{csrf}\
<button type='submit' class='btn btn-primary' data-confirm=\"{}\">{}</button></form>",
            pyfmt::escape(&confirm),
            pyfmt::escape(&ctx.t("Set up & restart dashboard")),
        );
        (String::new(), form)
    };
    offer(
        "encore-skills",
        "encoreshao/encore-skills",
        &ctx.t("GitLab issue workflow skills: write, triage, analyze and fix issues, review code and open merge requests. The issue automation's GitLab access (gitlab-config) comes from here."),
        &status,
        &action,
    )
}

/// Whether this finished job was announced before; remembers it for the next time. Kept
/// apart from the status file, so it never overwrites a job that starts meanwhile.
fn announced(ctx: &UiCtx, job: &serde_json::Value) -> bool {
    let path = ctx.state.repo_root.join("outputs").join("plugin_install_seen.json");
    let seen = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
    if seen.as_ref() == Some(job) {
        return true;
    }
    let _ = std::fs::write(&path, job.to_string());
    false
}

/// The outcome of the last plugin job: a success once, a failure until the next job.
fn last_job_note(ctx: &UiCtx) -> String {
    let status = loopx_core::status::read_status(&plugin_status_path(ctx));
    let text = |k: &str| status.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let plugin = text("plugin");
    let message = match (text("state").as_str(), text("action").as_str()) {
        ("done", "install") => ctx.tf("Installed {plugin}. Start a new Claude Code session to use it.", &[("plugin", &plugin)]),
        ("done", "uninstall") => ctx.tf("Uninstalled {plugin}.", &[("plugin", &plugin)]),
        ("done", "add-marketplace") => ctx.tf(
            "Added the marketplace {repo}. Its plugins are listed under Discover.",
            &[("repo", &plugin)],
        ),
        ("failed", _) => ctx.tf(
            "Could not change {plugin}. Details are in {log}.",
            &[("plugin", &plugin), ("log", &plugin_log_path(ctx).display().to_string())],
        ),
        _ => return String::new(),
    };
    if text("state") == "done" && announced(ctx, &status) {
        return String::new();
    }
    let class = if text("state") == "failed" { "flash-error" } else { "flash-success" };
    format!("<div class='flash {class}'><p>{}</p></div>", pyfmt::escape(&message))
}

/// One line that opens to the whole description, where it comes from and what can be done.
fn fold(name: &str, description: &str, status: &str, body: &str) -> String {
    format!(
        "<details class='set-fold'><summary>{}<strong>{}</strong><span>{}</span>{status}</summary><div class='set-fold-body'><p>{}</p>{body}</div></details>",
        icons::icon("expand_more"),
        pyfmt::escape(name),
        pyfmt::escape(description),
        pyfmt::escape(description),
    )
}

/// A list this long starts with its first ten rows.
const LONG: usize = 12;

fn folds(ctx: &UiCtx, heading: &str, items: &[String], none: &str) -> String {
    if items.is_empty() {
        let row = format!("<div class='set-row'><p class='set-about'>{}</p></div>", pyfmt::escape(none));
        return rows::group(heading, 0, "", &row);
    }
    let html = rows::group(heading, items.len(), "", &items.concat());
    if items.len() <= LONG {
        return html;
    }
    let all = pyfmt::escape(&ctx.tf("Show all {count}", &[("count", &items.len().to_string())]));
    html.replacen("class='set-list'", "class='set-list is-long'", 1).replace(
        "</div></section>",
        &format!("</div><button type='button' class='btn btn-neutral set-all' data-set-all>{all}</button></section>"),
    )
}

/// Every installed plugin, with its Uninstall button, then the hand-installed skills.
fn installed_html(ctx: &UiCtx, catalog: &[Plugin], busy: Option<&str>, csrf: &str) -> String {
    use loopx_core::skill_catalog;
    let plugins: Vec<String> = skill_catalog::installed_plugins(catalog)
        .iter()
        .map(|p| {
            let (status, action) = plugin_action(ctx, p, busy, csrf);
            // Everything here is installed: only a running job is worth a word.
            let status = if action.is_empty() { status } else { String::new() };
            let from = ctx.tf("From {marketplace}", &[("marketplace", &p.marketplace)]);
            fold(&p.name, &p.description, &status, &format!("<p class='set-about'>{}</p>{action}", pyfmt::escape(&from)))
        })
        .collect();
    let skills: Vec<String> = skill_catalog::personal_skills(&skill_catalog::config_dir(&ctx.state.user_home))
        .iter()
        .map(|sk| {
            let path = match sk.path.strip_prefix(&ctx.state.user_home) {
                Ok(rel) => format!("~/{}", rel.display()),
                Err(_) => sk.path.display().to_string(),
            };
            fold(&sk.name, &sk.description, "", &format!("<p class='set-about'><code>{}</code></p>", pyfmt::escape(&path)))
        })
        .collect();
    let find = pyfmt::escape(&ctx.t("Filter installed plugins and skills"));
    format!(
        "<div class='set-find'><input type='search' data-set-filter placeholder='{find}' aria-label='{find}' autocomplete='off'></div>\
<p class='set-note' data-set-none hidden>{}</p>{}{}",
        pyfmt::escape(&ctx.t("Nothing matches.")),
        folds(ctx, &ctx.t("Plugins"), &plugins, &ctx.t("No plugins installed.")),
        folds(ctx, &ctx.t("Personal skills"), &skills, &ctx.t("No personal skills in ~/.claude/skills.")),
    )
}

/// A GitHub repository typed into the search: its marketplace's plugins once it
/// is added, else a button that adds it.
fn repo_results(
    ctx: &UiCtx,
    config: &std::path::Path,
    catalog: &[Plugin],
    repo: &str,
    busy: Option<&str>,
    csrf: &str,
) -> String {
    use loopx_core::skill_catalog;
    if let Some(name) = skill_catalog::added_marketplace(config, repo) {
        let plugins: Vec<&Plugin> = catalog.iter().filter(|p| p.marketplace == name).collect();
        if plugins.is_empty() {
            return format!(
                "<p class='section-subtitle'>{}</p>",
                pyfmt::escape(&ctx.tf("The marketplace {repo} lists no plugins.", &[("repo", repo)]))
            );
        }
        return rows::group(repo, plugins.len(), "", &plugin_rows(ctx, &plugins, busy, csrf));
    }
    let (status, action) = if busy == Some(repo) {
        (rows::status("busy", &ctx.t("working…"), ""), String::new())
    } else {
        let disabled = if busy.is_some() { " disabled" } else { "" };
        let form = format!(
            "<form method='post' action='/skills/plugins/add-marketplace'>{csrf}\
<input type='hidden' name='plugin' value='{}'>\
<button type='submit' class='btn btn-primary' data-confirm=\"{}\"{disabled}>{}</button></form>",
            pyfmt::escape(repo),
            pyfmt::escape(&ctx.tf(
                "Add the marketplace at github.com/{repo}? Nothing is installed until you install one of its plugins.",
                &[("repo", repo)],
            )),
            pyfmt::escape(&ctx.t("Add marketplace")),
        );
        (String::new(), form)
    };
    let about = ctx.t("A marketplace not added yet. Add it to list and install its plugins here.");
    let row = offer(repo, &format!("github.com/{repo}"), &about, &status, &action);
    rows::group(&ctx.t("Marketplace"), 1, "", &row)
}

/// Plugins to install: a search, and what is worth having.
fn discover_html(ctx: &UiCtx, catalog: &[Plugin], busy: Option<&str>, csrf: &str, installing_setup: bool) -> String {
    use loopx_core::skill_catalog;
    let query = ctx.query().first("q").unwrap_or("").trim().to_string();
    let marketplaces: std::collections::BTreeSet<&str> = catalog.iter().map(|p| p.marketplace.as_str()).collect();
    let form = format!(
        "<form method='get' action='/settings' class='set-find' role='search'>\
<input type='hidden' name='view' value='skills'><input type='hidden' name='show' value='discover'>\
<input type='search' name='q' value='{}' placeholder='{}' aria-label='{}' autocomplete='off'>\
<button type='submit' class='btn btn-neutral'>{}</button></form>",
        pyfmt::escape(&query),
        pyfmt::escape(&ctx.t("Search by name, purpose or category, or enter a GitHub owner/repo")),
        pyfmt::escape(&ctx.t("Search plugins")),
        pyfmt::escape(&ctx.t("Search")),
    );
    let note = |text: &str| format!("<p class='set-note'>{}</p>", pyfmt::escape(text));
    let config = skill_catalog::config_dir(&ctx.state.user_home);
    if let Some(repo) = skill_catalog::github_repo(&query) {
        return format!("{form}{}", repo_results(ctx, &config, catalog, &repo, busy, csrf));
    }
    if !query.is_empty() {
        let hits = skill_catalog::search(catalog, &query, SEARCH_LIMIT);
        return if hits.is_empty() {
            format!("{form}{}", note(&ctx.t("No plugins match.")))
        } else {
            format!("{form}{}", rows::group(&ctx.t("Results"), hits.len(), "", &plugin_rows(ctx, &hits, busy, csrf)))
        };
    }
    let recommended = skill_catalog::recommended(catalog);
    let list = format!("{}{}", encore_skills_row(ctx, csrf, installing_setup), plugin_rows(ctx, &recommended, busy, csrf));
    format!(
        "{form}{}{}",
        note(&ctx.tf(
            "{count} plugins in {marketplaces} marketplaces. Add more marketplaces in Claude Code with /plugin marketplace add.",
            &[("count", &catalog.len().to_string()), ("marketplaces", &marketplaces.len().to_string())],
        )),
        rows::group(&ctx.t("Recommended"), recommended.len() + 1, "", &list)
    )
}

/// The skills LoopX itself needs.
fn required_html(ctx: &UiCtx, installing: bool) -> (usize, String) {
    let mut missing = 0;
    let items: Vec<String> = SKILLS
        .iter()
        .map(|(name, description, check, used_by)| {
            let path = ctx.state.user_home.join(check);
            let mut hint = String::new();
            let status = if path.exists() {
                rows::status("ok", &ctx.t("installed"), "")
            } else if installing {
                rows::status("busy", &ctx.t("setup in progress…"), "")
            } else {
                missing += 1;
                hint = format!(
                    "<p><a href='/settings?view=skills&amp;show=discover'>{}</a></p>",
                    pyfmt::escape(&ctx.t("Set up encore-skills under Recommended."))
                );
                rows::status("bad", &ctx.t("not installed"), "")
            };
            let used: String = used_by.iter().map(|u| format!("<li><code>{}</code></li>", pyfmt::escape(u))).collect();
            let body = format!(
                "{hint}<p><strong>{}</strong></p><ul class='plain'>{used}</ul><p><strong>{}</strong></p><p><code>{}</code></p>",
                pyfmt::escape(&ctx.t("Used by")),
                pyfmt::escape(&ctx.t("Path")),
                pyfmt::escape(&path.display().to_string())
            );
            fold(name, description, &status, &body)
        })
        .collect();
    (missing, folds(ctx, &ctx.t("Required skills"), &items, &ctx.t("(no skill dependencies registered)")))
}

pub fn skills_body(ctx: &UiCtx, flash: Option<&str>, flash_ok: bool) -> String {
    use loopx_core::skill_catalog;
    let status = loopx_core::status::read_status(&install_status_path(ctx));
    let installing = status.get("state").and_then(|s| s.as_str()) == Some("installing");
    let config = skill_catalog::config_dir(&ctx.state.user_home);
    let catalog = skill_catalog::catalog(&config);
    let busy = plugin_busy(ctx);
    let csrf = ctx.csrf_input();
    let cli = loopx_core::ai_cli_config::get_selected_cli(&ctx.state.ai_cli_config_path());
    let mut notes = last_job_note(ctx);
    if cli != "claude" {
        notes.push_str(&format!(
            "<div class='flash flash-warning'><p>{}</p></div>",
            pyfmt::escape(&ctx.tf(
                "Plugins and skills apply to Claude Code only; the selected AI CLI is {cli}.",
                &[("cli", &crate::ui::ai_cli::display_name(&cli))],
            ))
        ));
    }
    if busy.is_some() {
        notes.push_str("<script>setTimeout(function () { location.reload(); }, 3000);</script>");
    }
    let query = ctx.query();
    let show = match query.first("show") {
        Some(s @ ("discover" | "required")) => s,
        // A search is always for something to install.
        _ if query.first("q").is_some() => "discover",
        _ => "installed",
    };
    let (missing, required) = required_html(ctx, installing);
    let have = skill_catalog::installed_plugins(&catalog).len() + skill_catalog::personal_skills(&config).len();
    let tab = |key: &str, label: String, count: usize| {
        let (class, current) = if key == show { ("hub-tab active", " aria-current='page'") } else { ("hub-tab", "") };
        let count = if count == 0 { String::new() } else { format!(" <span class='set-tab-count'>{count}</span>") };
        format!("<a class='{class}' href='/settings?view=skills&amp;show={key}'{current}>{}{count}</a>", pyfmt::escape(&label))
    };
    let tabs = format!(
        "<nav class='hub-tabs set-tabs' aria-label='{}'>{}{}{}</nav>",
        pyfmt::escape(&ctx.t("Skills")),
        tab("installed", ctx.t("Installed"), have),
        tab("discover", ctx.t("Discover"), 0),
        tab("required", ctx.t("Needed by LoopX"), missing),
    );
    let content = match show {
        "discover" => discover_html(ctx, &catalog, busy.as_deref(), &csrf, installing),
        "required" => required,
        _ => installed_html(ctx, &catalog, busy.as_deref(), &csrf),
    };
    let mut scope = Scope::new(ctx.lang);
    scope
        .var("flash_html", flash_html(flash, flash_ok))
        .var("notes_html", notes)
        .var("tabs_html", tabs)
        .var("content_html", format!("{content}{}", rows::SCRIPT));
    Template::named("settings_skills_body")
        .render(&scope)
        .unwrap_or_else(|e| panic!("{e}"))
}

pub fn chat_tools_path(ctx: &UiCtx) -> std::path::PathBuf {
    ctx.state.home_dir.join("chat_tools.json")
}

pub fn chat_body(ctx: &UiCtx, flash: Option<&str>, flash_ok: bool) -> String {
    let chosen = store::auto_approved(&chat_tools_path(ctx));
    let rows: String = store::CHAT_WRITE_TOOLS
        .iter()
        .map(|(name, _)| {
            let (title, description) = match *name {
                "calendar.create_event" => (
                    ctx.t("Create calendar event"),
                    ctx.t("Adds an event to your Google Calendar and invites the attendees."),
                ),
                "github.comment" => (
                    ctx.t("Comment on GitHub"),
                    ctx.t("Posts a comment on a GitHub issue or pull request."),
                ),
                "gitlab.comment" => (
                    ctx.t("Comment on GitLab"),
                    ctx.t("Posts a comment on a GitLab issue."),
                ),
                "gitlab.create_issue" => (
                    ctx.t("Create GitLab issue"),
                    ctx.t("Creates a GitLab issue, with assignees, labels and @mentions."),
                ),
                "mail.send" => (
                    ctx.t("Send email"),
                    ctx.t("Sends a plain-text email from your Gmail mailbox, to at most 10 recipients."),
                ),
                other => (other.to_string(), String::new()),
            };
            format!(
                "<li class='chat-tool-row'><label class='md-checkbox'><input type='checkbox' name='auto_approve' value='{n}'{}> \
<span class='chat-tool-text'><span class='chat-tool-title'>{}<code>{n}</code></span><span class='chat-tool-desc'>{}</span></span></label></li>",
                if chosen.iter().any(|c| c == name) { " checked" } else { "" },
                pyfmt::escape(&title),
                pyfmt::escape(&description),
                n = pyfmt::escape(name)
            )
        })
        .collect();
    let mut scope = Scope::new(ctx.lang);
    scope
        .var("flash_html", flash_html(flash, flash_ok))
        .var("csrf_input", ctx.csrf_input())
        .var("rows", rows);
    Template::named("settings_chat_body")
        .render(&scope)
        .unwrap_or_else(|e| panic!("{e}"))
}

#[cfg(test)]
mod tests {
    use crate::ui::routes::UiRequest;
    use crate::ui::state::UiState;

    /// The part LoopX itself needs.
    fn page(user: &std::path::Path) -> String {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), user, &d.path().join("update"), "tok", None);
        st.registry
            .dispatch(&st, &UiRequest::get("/settings?view=skills&show=required"))
            .unwrap()
            .body_text()
    }

    #[test]
    fn the_required_skill_shows_whether_it_is_installed() {
        let user = tempfile::tempdir().unwrap();
        let none = page(user.path());
        assert!(none.contains("gitlab-config") && none.contains("not installed"), "{none}");
        let script = user.path().join(".encore-skills/skills/gitlab-config/scripts/gitlab_api.py");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::write(&script, "x").unwrap();
        let html = page(user.path());
        assert_eq!(html.matches("set-status is-ok").count(), 1, "{html}");
        assert!(html.contains(&script.display().to_string()), "{html}");
    }

    #[test]
    fn chat_settings_offer_to_skip_review_only_for_writes_that_allow_it() {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        let html = st
            .registry
            .dispatch(&st, &UiRequest::get("/settings?view=chat"))
            .unwrap()
            .body_text();
        // Orchestrations and automations always need the Approve card, so review can't be turned off here.
        assert_eq!(html.matches("name='auto_approve'").count(), 5, "{html}");
        assert!(html.contains("value='mail.send'"), "{html}");
        assert!(!html.contains("value='orchestrate.") && !html.contains("value='automation."), "{html}");
    }

    /// A Claude profile in `user` with one added marketplace and `installed`.
    fn marketplace(user: &std::path::Path, installed: &[&str]) {
        let plugins = user.join(".claude/plugins");
        let mk = plugins.join("marketplaces/demo/.claude-plugin");
        std::fs::create_dir_all(&mk).unwrap();
        std::fs::write(
            mk.join("marketplace.json"),
            serde_json::json!({"plugins": [
                {"name": "lint-helper", "description": "Runs <b>linters</b>"},
                {"name": "deploy", "description": "Ships it"}
            ]})
            .to_string(),
        )
        .unwrap();
        std::fs::write(plugins.join("known_marketplaces.json"), r#"{"demo": {}}"#).unwrap();
        let record: serde_json::Map<String, serde_json::Value> =
            installed.iter().map(|id| (id.to_string(), serde_json::json!([{}]))).collect();
        std::fs::write(
            plugins.join("installed_plugins.json"),
            serde_json::json!({"plugins": record}).to_string(),
        )
        .unwrap();
    }

    fn page_at(user: &std::path::Path, url: &str, cli: &str) -> String {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("ai_cli.json"), format!(r#"{{"cli": "{cli}"}}"#)).unwrap();
        let st = UiState::explicit(d.path(), d.path(), user, &d.path().join("update"), "tok", None);
        st.registry.dispatch(&st, &UiRequest::get(url)).unwrap().body_text()
    }

    #[test]
    fn recommended_plugins_are_offered_and_never_installed_by_the_page() {
        let user = tempfile::tempdir().unwrap();
        let html = page_at(user.path(), "/settings?view=skills&show=discover", "claude");
        let rec = &html[html.find("<h2>Recommended").unwrap()..];
        assert!(rec.contains("encore-skills") && rec.contains("action='/skills/install'"), "{rec}");
        for id in ["superpowers@superpowers-marketplace", "code-review@claude-plugins-official"] {
            assert!(rec.contains(&format!("name='plugin' value='{id}'")), "{id}: {rec}");
        }
        assert!(rec.contains("from obra/superpowers-marketplace?"), "{rec}");
        assert!(!rec.contains("value='uninstall'") && !rec.contains("/skills/plugins/uninstall"), "{rec}");
        assert!(!html.contains("Claude Code only"), "{html}");
        assert!(page_at(user.path(), "/settings?view=skills", "codex").contains("Claude Code only"));
    }

    #[test]
    fn a_running_job_shows_progress_and_holds_the_other_buttons() {
        let user = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        loopx_core::status::write_status(
            &d.path().join("outputs/plugin_install_status.json"),
            "installing",
            &[("plugin", serde_json::json!("superpowers@superpowers-marketplace"))],
        )
        .unwrap();
        let st = UiState::explicit(d.path(), d.path(), user.path(), &d.path().join("update"), "tok", None);
        let html = st.registry.dispatch(&st, &UiRequest::get("/settings?view=skills&show=discover")).unwrap().body_text();
        assert!(html.contains("working…"), "{html}");
        assert!(!html.contains("value='superpowers@superpowers-marketplace'"), "{html}");
        assert!(html.contains("value='code-review@claude-plugins-official'"), "{html}");
        let rec = |h: &str| {
            let (_, rest) = h.split_once("<h2>Recommended").unwrap();
            rest.split_once("</section>").unwrap().0.to_string()
        };
        assert!(rec(&html).contains(" disabled>"), "{html}");
        assert!(html.contains("location.reload"), "{html}");

        loopx_core::status::write_status(
            &d.path().join("outputs/plugin_install_status.json"),
            "failed",
            &[("action", serde_json::json!("install")), ("plugin", serde_json::json!("superpowers@superpowers-marketplace"))],
        )
        .unwrap();
        let html = st.registry.dispatch(&st, &UiRequest::get("/settings?view=skills&show=discover")).unwrap().body_text();
        assert!(html.contains("Could not change superpowers@superpowers-marketplace"), "{html}");
        assert!(!rec(&html).contains(" disabled>"), "{html}");
    }

    #[test]
    fn a_success_is_announced_once_and_a_failure_until_the_next_job() {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        let job = |state: &str, action: &str| {
            let extra = [("action", serde_json::json!(action)), ("plugin", serde_json::json!("a@b"))];
            loopx_core::status::write_status(&d.path().join("outputs/plugin_install_status.json"), state, &extra).unwrap();
        };
        let page = || st.registry.dispatch(&st, &UiRequest::get("/settings?view=skills")).unwrap().body_text();
        job("done", "install");
        assert!(page().contains("Installed a@b."));
        assert!(!page().contains("Installed a@b."));
        job("done", "uninstall");
        assert!(page().contains("Uninstalled a@b."));
        assert!(!page().contains("Uninstalled a@b."));
        job("failed", "install");
        assert!(page().contains("Could not change a@b"));
        assert!(page().contains("Could not change a@b"));
    }

    #[test]
    fn search_lists_matching_plugins_escaped_with_their_state() {
        let user = tempfile::tempdir().unwrap();
        marketplace(user.path(), &["deploy@demo"]);
        let html = page_at(user.path(), "/settings?view=skills&show=discover", "claude");
        assert!(html.contains("plugins in 4 marketplaces"), "{html}");
        let html = page_at(user.path(), "/settings?view=skills&q=lint", "claude");
        let found = &html[html.find("class='set-find'").unwrap()..];
        assert!(found.contains("value='lint'"), "{found}");
        assert!(found.contains("Runs &lt;b&gt;linters&lt;/b&gt;"), "{found}");
        assert!(found.contains("action='/skills/plugins/install'"), "{found}");
        assert!(!found.contains("deploy"), "{found}");
        let html = page_at(user.path(), "/settings?view=skills&q=deploy", "claude");
        let found = &html[html.find("class='set-find'").unwrap()..];
        assert!(found.contains("action='/skills/plugins/uninstall'"), "{found}");
        let html = page_at(user.path(), "/settings?view=skills&q=zzz", "claude");
        assert!(html.contains("No plugins match."), "{html}");
        assert!(!html.contains("location.reload"), "{html}");
    }

    #[test]
    fn installed_lists_plugins_from_any_marketplace_and_personal_skills() {
        let user = tempfile::tempdir().unwrap();
        marketplace(user.path(), &["deploy@demo", "superpowers@claude-plugins-official"]);
        let skill = user.path().join(".claude/skills/my-skill");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(skill.join("SKILL.md"), "---\ndescription: Does <i>mine</i>\n---\n").unwrap();
        let html = page_at(user.path(), "/settings?view=skills&show=discover", "claude");
        let rec = &html[html.find("<h2>Recommended").unwrap()..];
        assert!(rec.contains("name='plugin' value='superpowers@claude-plugins-official'"), "{rec}");
        assert!(!rec.contains("superpowers@superpowers-marketplace"), "{rec}");
        let html = page_at(user.path(), "/settings?view=skills", "claude");
        let inst = &html[html.find("<h2>Plugins").unwrap()..];
        for id in ["deploy@demo", "superpowers@claude-plugins-official"] {
            assert!(inst.contains(&format!("name='plugin' value='{id}'")), "{id}: {inst}");
        }
        assert!(!inst.contains("lint-helper"), "{inst}");
        assert!(inst.contains("my-skill") && inst.contains("Does &lt;i&gt;mine&lt;/i&gt;"), "{inst}");
        assert!(inst.contains("~/.claude/skills/my-skill/SKILL.md"), "{inst}");

        let empty = tempfile::tempdir().unwrap();
        let html = page_at(empty.path(), "/settings?view=skills", "claude");
        let inst = &html[html.find("<h2>Plugins").unwrap()..];
        assert!(inst.contains("No plugins installed."), "{inst}");
        assert!(inst.contains("No personal skills"), "{inst}");
    }

    #[test]
    fn searching_a_github_repo_adds_its_marketplace_then_lists_its_plugins() {
        let user = tempfile::tempdir().unwrap();
        marketplace(user.path(), &["deploy@demo"]);
        std::fs::write(
            user.path().join(".claude/plugins/known_marketplaces.json"),
            r#"{"demo": {"source": {"source": "github", "repo": "someone/demo"}}}"#,
        )
        .unwrap();
        let found = |q: &str| {
            let html = page_at(user.path(), &format!("/settings?view=skills&q={q}"), "claude");
            html[html.find("class='set-find'").unwrap()..].to_string()
        };
        let add = found("https://github.com/someone/new-tools");
        assert!(add.contains("action='/skills/plugins/add-marketplace'"), "{add}");
        assert!(add.contains("name='plugin' value='someone/new-tools'"), "{add}");
        assert!(add.contains("github.com/someone/new-tools"), "{add}");

        let listed = found("someone/demo");
        assert!(!listed.contains("add-marketplace"), "{listed}");
        assert!(listed.contains("name='plugin' value='lint-helper@demo'"), "{listed}");
        assert!(listed.contains("name='plugin' value='deploy@demo'"), "{listed}");
    }

    #[test]
    fn adding_a_marketplace_returns_to_its_search() {
        let user = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), user.path(), &d.path().join("update"), "tok", None);
        let post = |body: &str| {
            st.registry
                .dispatch(
                    &st,
                    &UiRequest::new(axum::http::Method::POST, "/skills/plugins/add-marketplace")
                        .with_body(body.to_string()),
                )
                .unwrap()
        };
        let ok = post("csrf_token=tok&plugin=someone%2Fnew-tools");
        assert_eq!(ok.status, 303);
        let loc = ok.header("location").unwrap();
        assert!(loc.starts_with("/settings?view=skills&q=someone%2Fnew-tools&flash="), "{loc}");
        assert!(loc.contains("ok=1"), "{loc}");
        let bad = post("csrf_token=tok&plugin=rm+-rf");
        assert!(bad.header("location").unwrap().contains("ok=0"));
    }

}
