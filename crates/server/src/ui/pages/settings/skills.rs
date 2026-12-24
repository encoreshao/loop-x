//! Skills and Chat tools views.

use super::super::loops_common::flash_html;
use crate::ui::consts;
use crate::ui::pyfmt;
use crate::ui::routes::UiCtx;
use crate::ui::template::{Scope, Template};
use loopx_core::settings_store as store;
use loopx_core::skill_catalog::Plugin;

/// (name, description, installed-marker path relative to the user's home, code-path users).
/// An empty users list marks a skill the Creator page and chat use (see `creator_skill_detail`):
/// it installs in several ways, so `creator_skill_file` finds it and the marker is only where
/// a hand install would put it.
const SKILLS: [(&str, &str, &str, &[&str]); 4] = [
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
    (
        "video-scout",
        "Finds, ranks and curates high-quality public videos (TED, YouTube, universities) for the Creator page.",
        ".claude/skills/video-scout/SKILL.md",
        &[],
    ),
    (
        "inspire-video",
        "Turns a talk, interview or video URL into a polished 9:16 bilingual inspirational short video.",
        ".inspire-video/skills/inspire-video/SKILL.md",
        &[],
    ),
    (
        "inspire-showcase",
        "Turns a website or a GitHub or GitLab repository into a short bilingual promo video (a camera flying over the real page, or a framed walkthrough).",
        ".inspire-video/skills/inspire-showcase/SKILL.md",
        &[],
    ),
];

/// A Creator skill's `SKILL.md`, wherever it is installed: a Claude Code plugin, a clone
/// or a link under `~/.claude/skills`. `None` when it is not installed.
fn creator_skill_file(user_home: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    use loopx_core::creator::skills::{self, Engine};
    if name == "video-scout" {
        return skills::scout_skill(user_home).map(|dir| dir.join("SKILL.md"));
    }
    skills::engine(user_home)
        .filter(|engine| engine.has_skill(name))
        .map(|engine| engine.root.join(Engine::skill_file(name)))
}

/// Used-by list, requirements and the repository to install as a plugin for the Creator
/// skills. They are not installed from the page: adding a plugin stays a deliberate action
/// in Claude Code.
fn creator_skill_detail(ctx: &UiCtx, name: &str) -> (String, String, &'static str) {
    let li = |t: String| format!("<li>{}</li>", pyfmt::escape(&t));
    let used = format!("{}{}", li(ctx.t("Creator page")), li(ctx.t("Chat")));
    if name == "video-scout" {
        (used, ctx.t("Web search and fetch (no extra tools)"), "video-scout")
    } else if name == "inspire-showcase" {
        (
            used,
            ctx.t("The inspire-video plugin (it holds both skills), plus Chrome and Playwright for website promos"),
            "inspire-video",
        )
    } else {
        (
            used,
            ctx.t("python 3, node + npm and ffmpeg/ffprobe; yt-dlp, Remotion and its other packages are installed on first use"),
            "inspire-video",
        )
    }
}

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

fn pill(class: &str, icon: &str, text: &str) -> String {
    format!("<span class='pill {class}'>{icon}{}</span>", pyfmt::escape(text))
}

/// The status and Install / Uninstall button of one plugin.
fn plugin_action(ctx: &UiCtx, p: &Plugin, busy: Option<&str>, csrf: &str) -> String {
    let id = p.id();
    if busy == Some(id.as_str()) {
        return pill("pill-blue", consts::ds("_SPINNER_ICON"), &ctx.t("working…"));
    }
    let disabled = if busy.is_some() { " disabled" } else { "" };
    let (status, action, label, class, confirm) = if p.installed {
        (
            pill("pill-green", consts::ds("_CHECK_ICON"), &ctx.t("installed")),
            "uninstall",
            ctx.t("Uninstall"),
            "btn-neutral",
            ctx.tf("Uninstall {plugin} from Claude Code?", &[("plugin", &id)]),
        )
    } else {
        let source = p.repo.clone().unwrap_or_else(|| p.marketplace.clone());
        (
            pill("pill-grey", "", &ctx.t("not installed")),
            "install",
            ctx.t("Install"),
            "btn-primary",
            ctx.tf(
                "Install {plugin} from {source}? A plugin runs its own code on this machine with your access.",
                &[("plugin", &p.name), ("source", &source)],
            ),
        )
    };
    format!(
        "<div class='plugin-action'>{status}<form method='post' action='/skills/plugins/{action}' class='plugin-action-form'>{csrf}\
<input type='hidden' name='plugin' value='{}'>\
<button type='submit' class='btn {class} plugin-action-btn' data-confirm=\"{}\"{disabled}>{}</button></form></div>",
        pyfmt::escape(&id),
        pyfmt::escape(&confirm),
        pyfmt::escape(&label),
    )
}

fn plugin_rows(ctx: &UiCtx, plugins: &[&Plugin], busy: Option<&str>, csrf: &str) -> String {
    plugins
        .iter()
        .map(|p| {
            format!(
                "<tr><td><strong>{}</strong><div class='plugin-source'>{}</div></td><td>{}</td><td class='plugin-action-cell'>{}</td></tr>",
                pyfmt::escape(&p.name),
                pyfmt::escape(&p.marketplace),
                pyfmt::escape(&p.description),
                plugin_action(ctx, p, busy, csrf),
            )
        })
        .collect()
}

fn plugin_table(ctx: &UiCtx, rows: &str) -> String {
    format!(
        "<div class='table-wrap'><table class='daemons plugins'>\
<thead><tr><th>{}</th><th>{}</th><th>{}</th></tr></thead><tbody>{rows}</tbody></table></div>",
        pyfmt::escape(&ctx.t("Plugin")),
        pyfmt::escape(&ctx.t("What it does")),
        pyfmt::escape(&ctx.t("Status")),
    )
}

/// encore-skills: installed by its own setup script, not as a plugin.
fn encore_skills_row(ctx: &UiCtx, csrf: &str, installing: bool) -> String {
    let installed = ctx.state.user_home.join(".encore-skills").is_dir();
    let action = if installed {
        pill("pill-green", consts::ds("_CHECK_ICON"), &ctx.t("installed"))
    } else if installing {
        pill("pill-blue", consts::ds("_SPINNER_ICON"), &ctx.t("setup in progress…"))
    } else {
        let confirm = ctx.tf(
            "Set up {name}? This installs it in the background and restarts the dashboard when done - the page may briefly go offline.",
            &[("name", "encore-skills")],
        );
        format!(
            "<div class='plugin-action'>{}<form method='post' action='/skills/install' class='plugin-action-form'>{csrf}\
<button type='submit' class='btn btn-primary plugin-action-btn' data-confirm=\"{}\">{}</button></form></div>",
            pill("pill-grey", "", &ctx.t("not installed")),
            pyfmt::escape(&confirm),
            pyfmt::escape(&ctx.t("Set up & restart dashboard")),
        )
    };
    format!(
        "<tr><td><strong>encore-skills</strong><div class='plugin-source'>encoreshao/encore-skills</div></td><td>{}</td><td class='plugin-action-cell'>{action}</td></tr>",
        pyfmt::escape(&ctx.t("GitLab issue workflow skills: write, triage, analyze and fix issues, review code and open merge requests. The issue automation's GitLab access (gitlab-config) comes from here.")),
    )
}

/// The outcome of the last plugin job, while it is recent.
fn last_job_note(ctx: &UiCtx) -> String {
    let status = loopx_core::status::read_status(&plugin_status_path(ctx));
    let text = |k: &str| status.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let plugin = text("plugin");
    let message = match (text("state").as_str(), text("action").as_str()) {
        ("done", "install") => ctx.tf("Installed {plugin}. Start a new Claude Code session to use it.", &[("plugin", &plugin)]),
        ("done", "uninstall") => ctx.tf("Uninstalled {plugin}.", &[("plugin", &plugin)]),
        ("done", "add-marketplace") => ctx.tf(
            "Added the marketplace {repo}. Its plugins are listed under Find plugins.",
            &[("repo", &plugin)],
        ),
        ("failed", _) => ctx.tf(
            "Could not change {plugin}. Details are in {log}.",
            &[("plugin", &plugin), ("log", &plugin_log_path(ctx).display().to_string())],
        ),
        _ => return String::new(),
    };
    let class = if text("state") == "failed" { "flash-error" } else { "flash-success" };
    format!("<div class='flash {class}'><p>{}</p></div>", pyfmt::escape(&message))
}

/// Every installed plugin, with its Uninstall button, then the hand-installed skills.
fn installed_html(ctx: &UiCtx, catalog: &[Plugin], busy: Option<&str>, csrf: &str) -> String {
    use loopx_core::skill_catalog;
    let plugins = skill_catalog::installed_plugins(catalog);
    let plugins_html = if plugins.is_empty() {
        format!("<p class='section-subtitle'>{}</p>", pyfmt::escape(&ctx.t("No plugins installed.")))
    } else {
        plugin_table(ctx, &plugin_rows(ctx, &plugins, busy, csrf))
    };
    let config = skill_catalog::config_dir(&ctx.state.user_home);
    let skills = skill_catalog::personal_skills(&config);
    let skills_html = if skills.is_empty() {
        format!(
            "<p class='section-subtitle'>{}</p>",
            pyfmt::escape(&ctx.t("No personal skills in ~/.claude/skills."))
        )
    } else {
        let rows: String = skills
            .iter()
            .map(|sk| {
                format!(
                    "<tr><td><strong>{}</strong><div class='plugin-source'>{}</div></td><td>{}</td></tr>",
                    pyfmt::escape(&sk.name),
                    pyfmt::escape(&match sk.path.strip_prefix(&ctx.state.user_home) {
                        Ok(rel) => format!("~/{}", rel.display()),
                        Err(_) => sk.path.display().to_string(),
                    }),
                    pyfmt::escape(&sk.description),
                )
            })
            .collect();
        format!(
            "<div class='table-wrap'><table class='daemons plugins'>\
<thead><tr><th>{}</th><th>{}</th></tr></thead><tbody>{rows}</tbody></table></div>",
            pyfmt::escape(&ctx.t("Skill")),
            pyfmt::escape(&ctx.t("What it does")),
        )
    };
    format!(
        "<p class='section-subtitle'>{}</p>{plugins_html}<h3>{}</h3>{skills_html}",
        pyfmt::escape(&ctx.tf(
            "{plugins} plugins and {skills} personal skills available to Claude Code.",
            &[("plugins", &plugins.len().to_string()), ("skills", &skills.len().to_string())],
        )),
        pyfmt::escape(&ctx.t("Personal skills")),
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
        return plugin_table(ctx, &plugin_rows(ctx, &plugins, busy, csrf));
    }
    let action = if busy == Some(repo) {
        pill("pill-blue", consts::ds("_SPINNER_ICON"), &ctx.t("working…"))
    } else {
        let disabled = if busy.is_some() { " disabled" } else { "" };
        format!(
            "<div class='plugin-action'><form method='post' action='/skills/plugins/add-marketplace' class='plugin-action-form'>{csrf}\
<input type='hidden' name='plugin' value='{}'>\
<button type='submit' class='btn btn-primary plugin-action-btn' data-confirm=\"{}\"{disabled}>{}</button></form></div>",
            pyfmt::escape(repo),
            pyfmt::escape(&ctx.tf(
                "Add the marketplace at github.com/{repo}? Nothing is installed until you install one of its plugins.",
                &[("repo", repo)],
            )),
            pyfmt::escape(&ctx.t("Add marketplace")),
        )
    };
    plugin_table(
        ctx,
        &format!(
            "<tr><td><strong>{}</strong><div class='plugin-source'>github.com/{}</div></td><td>{}</td><td class='plugin-action-cell'>{action}</td></tr>",
            pyfmt::escape(repo),
            pyfmt::escape(repo),
            pyfmt::escape(&ctx.t("A marketplace not added yet. Add it to list and install its plugins here.")),
        ),
    )
}

/// "Recommended", "Find plugins" and "Installed": Claude Code plugins the user can
/// install, and what is already installed.
fn plugins_html(ctx: &UiCtx, installing_setup: bool) -> (String, String, String) {
    use loopx_core::skill_catalog;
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
    let recommended = skill_catalog::recommended(&catalog);
    let rows = format!(
        "{}{}",
        encore_skills_row(ctx, &csrf, installing_setup),
        plugin_rows(ctx, &recommended, busy.as_deref(), &csrf)
    );
    if busy.is_some() {
        notes.push_str("<script>setTimeout(function () { location.reload(); }, 3000);</script>");
    }
    let recommended_html = format!("{notes}{}", plugin_table(ctx, &rows));

    let query = ctx.query().first("q").unwrap_or("").trim().to_string();
    let marketplaces: std::collections::BTreeSet<&str> =
        catalog.iter().map(|p| p.marketplace.as_str()).collect();
    let form = format!(
        "<form method='get' action='/settings' class='plugin-search' role='search'>\
<input type='hidden' name='view' value='skills'>\
<input type='search' name='q' value='{}' placeholder='{}' aria-label='{}' autocomplete='off'>\
<button type='submit' class='btn btn-neutral plugin-search-btn'>{}</button></form>",
        pyfmt::escape(&query),
        pyfmt::escape(&ctx.t("Search by name, purpose or category, or enter a GitHub owner/repo")),
        pyfmt::escape(&ctx.t("Search plugins")),
        pyfmt::escape(&ctx.t("Search")),
    );
    let results = if let Some(repo) = skill_catalog::github_repo(&query) {
        repo_results(ctx, &config, &catalog, &repo, busy.as_deref(), &csrf)
    } else if query.is_empty() {
        format!(
            "<p class='section-subtitle'>{}</p>",
            pyfmt::escape(&ctx.tf(
                "{count} plugins in {marketplaces} marketplaces. Add more marketplaces in Claude Code with /plugin marketplace add.",
                &[
                    ("count", &catalog.len().to_string()),
                    ("marketplaces", &marketplaces.len().to_string()),
                ],
            ))
        )
    } else {
        let hits = skill_catalog::search(&catalog, &query, SEARCH_LIMIT);
        if hits.is_empty() {
            format!("<p class='section-subtitle'>{}</p>", pyfmt::escape(&ctx.t("No plugins match.")))
        } else {
            plugin_table(ctx, &plugin_rows(ctx, &hits, busy.as_deref(), &csrf))
        }
    };
    let installed = installed_html(ctx, &catalog, busy.as_deref(), &csrf);
    (recommended_html, format!("{form}{results}"), installed)
}

pub fn skills_body(ctx: &UiCtx, flash: Option<&str>, flash_ok: bool) -> String {
    let status = loopx_core::status::read_status(&install_status_path(ctx));
    let installing = status.get("state").and_then(|s| s.as_str()) == Some("installing");
    let mut rows = String::new();
    for (name, description, check, used_by) in SKILLS {
        let creator = used_by.is_empty();
        let found = if creator { creator_skill_file(&ctx.state.user_home, name) } else { None };
        let installed = found.is_some() || (!creator && ctx.state.user_home.join(check).exists());
        let path = found.unwrap_or_else(|| ctx.state.user_home.join(check));
        let status_cell = if installed {
            format!(
                "<span class='pill pill-green'>{}{}</span>",
                consts::ds("_CHECK_ICON"),
                pyfmt::escape(&ctx.t("installed"))
            )
        } else if creator {
            format!("<span class='pill pill-grey'>{}</span>", pyfmt::escape(&ctx.t("not installed")))
        } else if installing {
            format!(
                "<span class='pill pill-blue'>{}{}</span>",
                consts::ds("_SPINNER_ICON"),
                pyfmt::escape(&ctx.t("setup in progress…"))
            )
        } else {
            format!(
                "<span class='pill pill-grey'>{}</span> <span class='plugin-source'>{}</span>",
                pyfmt::escape(&ctx.t("not installed")),
                pyfmt::escape(&ctx.t("Set up encore-skills under Recommended."))
            )
        };
        let mut used: String = used_by
            .iter()
            .map(|u| format!("<li><code>{}</code></li>", pyfmt::escape(u)))
            .collect();
        let mut extra = String::new();
        if creator {
            let (users, requirements, repo) = creator_skill_detail(ctx, name);
            used = users;
            extra.push_str(&format!(
                "<p><strong>{}</strong> {}</p>",
                pyfmt::escape(&ctx.t("Requires")),
                pyfmt::escape(&requirements)
            ));
            if !installed {
                extra.push_str(&format!(
                    "<p><strong>{}</strong></p>\
<p><code>/plugin marketplace add encoreshao/{repo}</code></p>\
<p><code>/plugin install {repo}@{repo}</code></p>",
                    pyfmt::escape(&ctx.t("Set up in Claude Code"))
                ));
            }
        }
        rows.push_str(&format!(
            "<tr class='skill-row' tabindex='0' role='button' aria-expanded='false' \
onclick=\"this.classList.toggle('is-expanded'); this.setAttribute('aria-expanded', this.classList.contains('is-expanded'))\" \
onkeydown=\"if (event.key === 'Enter' || event.key === ' ') {{ event.preventDefault(); this.click(); }}\">\
<td>{} {}</td><td>{status_cell}</td><td>{}</td></tr>\
<tr class='skill-detail-row'><td colspan='3'>\
<p><strong>{}</strong></p><ul class='plain'>{used}</ul>\
<p><strong>{}</strong></p><code>{}</code>{extra}</td></tr>",
            pyfmt::escape(name),
            consts::ds("_EXPAND_ICON"),
            pyfmt::escape(description),
            pyfmt::escape(&ctx.t("Used by")),
            pyfmt::escape(&ctx.t("Path")),
            pyfmt::escape(&path.display().to_string())
        ));
    }
    let skills_html = if rows.is_empty() {
        format!("<p>{}</p>", pyfmt::escape(&ctx.t("(no skill dependencies registered)")))
    } else {
        format!(
            "<div class='table-wrap'><table class='daemons skills'>\
<thead><tr><th>{}</th><th>{}</th><th>{}</th></tr></thead><tbody>{rows}</tbody></table></div>",
            pyfmt::escape(&ctx.t("Skill")),
            pyfmt::escape(&ctx.t("Status")),
            pyfmt::escape(&ctx.t("What it does"))
        )
    };
    let (recommended_html, search_html, installed_html) = plugins_html(ctx, installing);
    let mut scope = Scope::new(ctx.lang);
    scope
        .var("flash_html", flash_html(flash, flash_ok))
        .var("recommended_html", recommended_html)
        .var("search_html", search_html)
        .var("installed_html", installed_html)
        .var("skills_html", skills_html);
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

    fn page(user: &std::path::Path) -> String {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), user, &d.path().join("update"), "tok", None);
        st.registry
            .dispatch(&st, &UiRequest::get("/settings?view=skills"))
            .unwrap()
            .body_text()
    }

    #[test]
    fn chat_settings_never_offer_to_skip_review_for_creator_writes() {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        let html = st
            .registry
            .dispatch(&st, &UiRequest::get("/settings?view=chat"))
            .unwrap()
            .body_text();
        // Creator writes always need the Approve card, so review can't be turned off here.
        assert_eq!(html.matches("name='auto_approve'").count(), 5, "{html}");
        assert!(html.contains("value='mail.send'"), "{html}");
        assert!(!html.contains("value='creator.") && !html.contains("<code>creator."), "{html}");
    }

    #[test]
    fn skills_page_lists_video_skills() {
        let user = tempfile::tempdir().unwrap();
        let none = page(user.path());
        assert!(none.contains("video-scout") && none.contains("inspire-video"), "{none}");
        assert!(none.contains("not installed"), "{none}");
        // Both are Claude Code plugins now: the page shows the two commands for each.
        for repo in ["video-scout", "inspire-video"] {
            assert!(none.contains(&format!("/plugin marketplace add encoreshao/{repo}")), "{none}");
            assert!(none.contains(&format!("/plugin install {repo}@{repo}")), "{none}");
        }
        assert!(!none.contains("git clone") && !none.contains("install.sh"), "{none}");
        assert!(none.contains("Creator page"), "{none}");
        assert_eq!(none.matches("action='/skills/install'").count(), 1, "{none}");

        let scout = user.path().join(".claude/skills/video-scout");
        std::fs::create_dir_all(&scout).unwrap();
        std::fs::write(scout.join("SKILL.md"), "x").unwrap();
        let inspire = user.path().join(".inspire-video/skills");
        std::fs::create_dir_all(inspire.join("inspire-video")).unwrap();
        std::fs::write(inspire.join("inspire-video/SKILL.md"), "x").unwrap();
        // An older clone has no showcase skill yet.
        let older = page(user.path());
        assert_eq!(older.matches("pill pill-green").count(), 2, "{older}");
        assert!(older.contains("/plugin install inspire-video@inspire-video"), "{older}");
        assert!(!older.contains("/plugin install video-scout@video-scout"), "{older}");
        std::fs::create_dir_all(inspire.join("inspire-showcase")).unwrap();
        std::fs::write(inspire.join("inspire-showcase/SKILL.md"), "x").unwrap();
        let both = page(user.path());
        assert_eq!(both.matches("pill pill-green").count(), 3, "{both}");
        assert!(!both.contains("/plugin install"), "{both}");
        // gitlab-config keeps its restart-the-dashboard setup button.
        assert!(both.contains("Set up &amp; restart dashboard"), "{both}");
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
        let html = page_at(user.path(), "/settings?view=skills", "claude");
        let rec = &html[html.find("<h2>Recommended").unwrap()..html.find("<h2>Installed").unwrap()];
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
        let html = st.registry.dispatch(&st, &UiRequest::get("/settings?view=skills")).unwrap().body_text();
        assert!(html.contains("working…"), "{html}");
        assert!(!html.contains("value='superpowers@superpowers-marketplace'"), "{html}");
        assert!(html.contains("value='code-review@claude-plugins-official'"), "{html}");
        let rec = |h: &str| h[h.find("<h2>Recommended").unwrap()..h.find("<h2>Installed").unwrap()].to_string();
        assert!(rec(&html).contains(" disabled>"), "{html}");
        assert!(html.contains("location.reload"), "{html}");

        loopx_core::status::write_status(
            &d.path().join("outputs/plugin_install_status.json"),
            "failed",
            &[("action", serde_json::json!("install")), ("plugin", serde_json::json!("superpowers@superpowers-marketplace"))],
        )
        .unwrap();
        let html = st.registry.dispatch(&st, &UiRequest::get("/settings?view=skills")).unwrap().body_text();
        assert!(html.contains("Could not change superpowers@superpowers-marketplace"), "{html}");
        assert!(!rec(&html).contains(" disabled>"), "{html}");
    }

    #[test]
    fn search_lists_matching_plugins_escaped_with_their_state() {
        let user = tempfile::tempdir().unwrap();
        marketplace(user.path(), &["deploy@demo"]);
        let html = page_at(user.path(), "/settings?view=skills", "claude");
        assert!(html.contains("plugins in 4 marketplaces"), "{html}");
        let html = page_at(user.path(), "/settings?view=skills&q=lint", "claude");
        let found = &html[html.find("<h2>Find plugins").unwrap()..html.find("<h2>Recommended").unwrap()];
        assert!(found.contains("value='lint'"), "{found}");
        assert!(found.contains("Runs &lt;b&gt;linters&lt;/b&gt;"), "{found}");
        assert!(found.contains("action='/skills/plugins/install'"), "{found}");
        assert!(!found.contains("deploy"), "{found}");
        let html = page_at(user.path(), "/settings?view=skills&q=deploy", "claude");
        let found = &html[html.find("<h2>Find plugins").unwrap()..html.find("<h2>Recommended").unwrap()];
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
        let html = page_at(user.path(), "/settings?view=skills", "claude");
        let rec = &html[html.find("<h2>Recommended").unwrap()..html.find("<h2>Installed").unwrap()];
        assert!(rec.contains("name='plugin' value='superpowers@claude-plugins-official'"), "{rec}");
        assert!(!rec.contains("superpowers@superpowers-marketplace"), "{rec}");
        let inst = &html[html.find("<h2>Installed").unwrap()..html.find("<h2>Required skills").unwrap()];
        for id in ["deploy@demo", "superpowers@claude-plugins-official"] {
            assert!(inst.contains(&format!("name='plugin' value='{id}'")), "{id}: {inst}");
        }
        assert!(!inst.contains("lint-helper"), "{inst}");
        assert!(inst.contains("my-skill") && inst.contains("Does &lt;i&gt;mine&lt;/i&gt;"), "{inst}");
        assert!(inst.contains("~/.claude/skills/my-skill/SKILL.md"), "{inst}");

        let empty = tempfile::tempdir().unwrap();
        let html = page_at(empty.path(), "/settings?view=skills", "claude");
        let inst = &html[html.find("<h2>Installed").unwrap()..html.find("<h2>Required skills").unwrap()];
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
            html[html.find("<h2>Find plugins").unwrap()..html.find("<h2>Recommended").unwrap()].to_string()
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

    #[test]
    fn skills_installed_as_plugins_are_installed_and_show_where_they_are() {
        let user = tempfile::tempdir().unwrap();
        let config = user.path().join(".claude");
        let scout = config.join("plugins/cache/video-scout/video-scout/1.0.0");
        let inspire = config.join("plugins/cache/inspire-video/inspire-video/abc123");
        for file in [
            scout.join("skills/video-scout/SKILL.md"),
            inspire.join("skills/inspire-video/SKILL.md"),
            inspire.join("skills/inspire-showcase/SKILL.md"),
        ] {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "x").unwrap();
        }
        let record = serde_json::json!({"version": 2, "plugins": {
            "video-scout@video-scout": [{"installPath": scout}],
            "inspire-video@inspire-video": [{"installPath": inspire}],
        }});
        std::fs::write(config.join("plugins/installed_plugins.json"), record.to_string()).unwrap();
        let html = page(user.path());
        let required = &html[html.find("<h2>Required skills").unwrap()..];
        assert_eq!(required.matches("pill pill-green").count(), 3, "{html}");
        assert!(!html.contains("/plugin install"), "{html}");
        for file in ["1.0.0/skills/video-scout/SKILL.md", "abc123/skills/inspire-showcase/SKILL.md"] {
            assert!(html.contains(file), "{file}: {html}");
        }
    }
}
