//! The Topic Monitor loop's page `/loops/topic-loop` (views Live and Topics): every
//! enabled topic's status and latest briefing, and the topic list editor. The POSTs
//! behind the Topics view live in `settings/posts.rs` and `runs.rs`.

use super::chat::topic_latest_data_html;
use super::runs::{history_entry_html, topic_history_dir};
use super::loops_common::{
    custom_select_plain, empty_state_html, esc_t, flash_html, relative_time, render_loop_page,
    run_now_action_html, stop_action_html,
};
use crate::ui::badge::status_badge_markup;
use crate::ui::hub::{builtin_loop_page, resolve_view};
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use crate::ui::{ai_cli, consts, pyfmt};
use loopx_core::{pydumps, run_history, status, topics};
use serde_json::{Map, Value};

pub fn register(r: &mut Registry) {
    r.get("/loops/topic-loop", page);
}

fn page(ctx: &UiCtx) -> UiResponse {
    let (flash, flash_ok) = ctx.flash();
    let hub = builtin_loop_page("topic-loop").expect("topic hub");
    let view = ctx.query().first("view").map(str::to_string);
    let body = match resolve_view(&hub, view.as_deref()).key.as_str() {
        "topics" => topics_body(ctx, flash.as_deref(), flash_ok),
        "history" => history_body(ctx),
        _ => live_body(ctx, flash.as_deref(), flash_ok),
    };
    UiResponse::html(render_loop_page(ctx, &hub, "topic-loop", view.as_deref(), &body, None))
}

fn configured_topics(ctx: &UiCtx) -> Vec<Value> {
    topics::load(&ctx.state.home_dir.join("topics.json")).unwrap_or_default()
}

fn is_enabled(topic: &Value) -> bool {
    topic.get("enabled").and_then(Value::as_bool).unwrap_or(true)
}

fn text(topic: &Value, key: &str) -> String {
    topic.get(key).map(pydumps::py_str).unwrap_or_default()
}

/// `_topic_monitor_body`.
fn live_body(ctx: &UiCtx, flash: Option<&str>, flash_ok: bool) -> String {
    let topics: Vec<Value> = configured_topics(ctx).into_iter().filter(is_enabled).collect();
    let status_doc = status::read_topic_status(
        &ctx.state.repo_root.join("outputs").join("topic-monitor").join("status.json"),
    );
    let empty = Map::new();
    let topic_status = status_doc.get("topics").and_then(Value::as_object).unwrap_or(&empty);
    // The last run's CLI ran without a tool allowlist (`record_run_warning`).
    let warning_html = status_doc
        .get("ai_cli_warning")
        .and_then(Value::as_str)
        .map(|w| ai_cli::warning_notice(ctx.lang, w))
        .unwrap_or_default();
    let any_running = topic_status
        .values()
        .any(|e| e.get("state").and_then(Value::as_str) == Some("running"));

    let run_now_form = if any_running {
        stop_action_html(
            ctx,
            "/topic-monitor/stop",
            &ctx.t("Stop the running topic automation? The in-progress topic's work will be abandoned."),
            &ctx.csrf_input(),
        )
    } else if topics.is_empty() {
        String::new()
    } else {
        run_now_action_html(
            ctx,
            "/topic-monitor/run-now",
            &ctx.csrf_input(),
            None,
        )
    };

    let icon = consts::ds("_SECTION_ICON_TOPIC_MONITOR");
    let (topics_html, latest_section) = if topics.is_empty() {
        (
            empty_state_html(
                &esc_t(ctx, "No enabled topics, so there's nothing to monitor."),
                "/loops/topic-loop?view=topics",
                &esc_t(ctx, "Manage topics"),
            ),
            String::new(),
        )
    } else {
        let blocks: String = topics
            .iter()
            .map(|topic| {
                let name = text(topic, "name");
                let label = topic.get("label").map_or_else(|| name.clone(), pydumps::py_str);
                let mut entry = topic_status.get(&name).cloned().unwrap_or_else(|| Value::Object(Map::new()));
                if let Some(o) = entry.as_object_mut() {
                    o.entry("state").or_insert_with(|| Value::String("never_run".into()));
                }
                let badge = status_badge_markup(ctx.lang, &entry);
                let updated = entry.get("updated_at").map(pydumps::py_str).unwrap_or_default();
                let last_run = relative_time(ctx.state.now(), &updated);
                let last_run_html = if last_run.is_empty() {
                    String::new()
                } else {
                    format!(
                        " <span class='topic-last-run'>{}</span>",
                        pyfmt::escape(&ctx.tf("last run {when}", &[("when", &last_run)]))
                    )
                };
                // The agent call's own failure (`mark_topic_failed`), never a
                // topic that reported `failed` by itself.
                let error_html = match entry.get("error").and_then(Value::as_str).filter(|e| !e.is_empty()) {
                    Some(e) => format!(
                        "<div class='flash flash-danger'>{} {}</div>",
                        pyfmt::escape(e),
                        ai_cli::settings_link(ctx.lang)
                    ),
                    None => String::new(),
                };
                format!(
                    "<div class='project-block'><h3>{} {badge}{last_run_html}</h3>{error_html}</div>",
                    pyfmt::escape(&label)
                )
            })
            .collect();
        let latest = format!(
            "\n<div class=\"grid\">\n<section class=\"card\">\n<div class=\"section-header\">{icon}<h2>{}</h2></div>\n{}\n</section>\n</div>\n",
            esc_t(ctx, "Latest Data"),
            topic_latest_data_html(ctx.state, ctx.lang, &topics)
        );
        (blocks, latest)
    };

    let history_link = format!("<a href=\"/runs?view=history\">{}</a>", esc_t(ctx, "Run History"));
    let subtitle = ctx.tf(
        "Status for every configured topic. Saved briefings are on the {link} page.",
        &[("link", &history_link)],
    );
    format!(
        "\n<div class=\"page-title\">\n<h1>{}</h1>\n<p class=\"subtitle\">{subtitle}</p>\n</div>\n\n{}\n\n<div class=\"grid\">\n<section class=\"card\">\n<div class='status-head'><div class=\"section-header\">{icon}<h2>{}</h2></div>{run_now_form}</div>\n{warning_html}{topics_html}\n</section>\n</div>\n{latest_section}\n",
        esc_t(ctx, "Topic Monitor"),
        flash_html(flash, flash_ok),
        esc_t(ctx, "Topics"),
    )
}

/// The History view: every saved briefing, newest first, with the same entry rows as Run History.
fn history_body(ctx: &UiCtx) -> String {
    let dir = topic_history_dir(ctx);
    let entries: String = run_history::list_topic_history(None, &dir)
        .iter()
        .map(|name| {
            let content = run_history::read_history_file(name, &dir).unwrap_or_default();
            let safe = pyfmt::quote(name, "/");
            history_entry_html(
                ctx,
                name,
                &format!("/topic-monitor/history/{safe}"),
                &format!("/topic-monitor/history/{safe}/delete"),
                &run_history::extract_history_overview(&content, 240),
                &run_history::topic_history_tags(name, &content),
            )
        })
        .collect();
    let entries = if entries.is_empty() {
        format!("<p>{}</p>", esc_t(ctx, "(none yet)"))
    } else {
        entries
    };
    format!(
        "\n<div class=\"page-title\">\n<h1>{}</h1>\n<p class=\"subtitle\">{}</p>\n</div>\n\n<div class=\"grid\">\n<section class=\"card\">\n<div class=\"section-header\">{}<h2>{}</h2></div>\n{entries}\n</section>\n</div>\n",
        esc_t(ctx, "Topic History"),
        esc_t(ctx, "Every saved topic briefing, most recent first."),
        consts::ds("_SECTION_ICON_HISTORY"),
        esc_t(ctx, "Briefings"),
    )
}

/// `_topic_action_html`: the enable/disable switch of one topic row.
fn action_html(ctx: &UiCtx, topic: &Value, csrf: &str) -> String {
    let name = text(topic, "name");
    let url_name = pyfmt::quote(&name, "");
    let (verb, class, checked, label) = if is_enabled(topic) {
        ("disable", "is-on", "true", ctx.tf("Disable {name}", &[("name", &name)]))
    } else {
        ("enable", "is-off", "false", ctx.tf("Enable {name}", &[("name", &name)]))
    };
    let label = pyfmt::escape(&label);
    format!(
        "<form method='post' action='/topic-monitor/topics/{url_name}/{verb}' class='daemon-action-form topic-row-switch'>{csrf}<button type='submit' class='switch {class}' role='switch' aria-checked='{checked}' aria-label='{label}' title='{label}'><span class='switch-thumb'></span></button></form>"
    )
}

/// `_topic_settings_body`.
fn topics_body(ctx: &UiCtx, flash: Option<&str>, flash_ok: bool) -> String {
    let topics = configured_topics(ctx);
    let gitlab: Value = std::fs::read_to_string(ctx.state.user_home.join(".gitlab").join("config.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let bundles: Vec<String> = gitlab
        .get("bundles")
        .and_then(Value::as_object)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    let csrf = ctx.csrf_input();
    let empty_label = ctx.t("(use default webhook)");
    let e = |s: &str| pyfmt::escape(&ctx.t(s));

    let rows: String = topics
        .iter()
        .enumerate()
        .map(|(index, topic)| {
            let name = text(topic, "name");
            let safe_name = pyfmt::escape(&name);
            let url_name = pyfmt::quote(&name, "");
            let delete_confirm = pyfmt::escape(&ctx.tf(
                "Delete topic {name}? This does not delete its saved briefings.",
                &[("name", &name)],
            ));
            let disabled = if is_enabled(topic) { "" } else { " is-disabled" };
            let bundle = text(topic, "slack_bundle");
            let select = custom_select_plain("slack_bundle", &bundles, Some(&bundle), Some(&empty_label));
            format!(
                "\n<div class='project-block topic-settings-row{disabled}'>\n<div class='topic-row'>\n{action}\n<form method='post' action='/topic-monitor/topics' class='daemon-action-form topic-row-fields' id='topic-edit-form-{index}'>\n{csrf}\n<input type='hidden' name='original_name' value='{safe_name}'>\n<div class='topic-row-line1'>\n<input type='text' name='label' value='{label}' placeholder='{ph_label}' required>\n<input type='text' name='name' value='{safe_name}' placeholder='{ph_name}' class='topic-row-name-input' required>\n{select}\n</div>\n<textarea name='brief' rows='2' placeholder='{ph_brief}' class='topic-row-brief' required>{brief}</textarea>\n</form>\n<div class='topic-row-actions'>\n<button type='submit' form='topic-edit-form-{index}' class='btn btn-neutral'>\n<svg class='icon' aria-hidden='true'><use href='#i-save'/></svg> {save}</button>\n<form method='post' action='/topic-monitor/topics/{url_name}/delete' id='topic-delete-form-{index}'>{csrf}</form>\n<button type='submit' form='topic-delete-form-{index}' class='btn btn-warning' data-confirm=\"{delete_confirm}\">\n<svg class='icon' aria-hidden='true'><use href='#i-delete'/></svg> {delete}</button>\n</div>\n</div>\n</div>\n",
                action = action_html(ctx, topic, &csrf),
                label = pyfmt::escape(&text(topic, "label")),
                brief = pyfmt::escape(&text(topic, "brief")),
                ph_label = e("label"),
                ph_name = e("topic name"),
                ph_brief = e("what counts as notable"),
                save = e("Save"),
                delete = e("Delete"),
            )
        })
        .collect();

    let add_select = custom_select_plain("slack_bundle", &bundles, None, Some(&empty_label));
    let add_form = format!(
        "\n<div class='project-block topic-settings-row'>\n<div class='topic-row'>\n<div class='topic-row-switch-spacer'></div>\n<form method='post' action='/topic-monitor/topics' class='daemon-action-form topic-row-fields' id='topic-add-form'>\n{csrf}\n<div class='topic-row-line1'>\n<input type='text' name='name' placeholder='{ph_name}' required>\n<input type='text' name='label' placeholder='{ph_label}' required>\n{add_select}\n</div>\n<textarea name='brief' rows='2' placeholder='{ph_brief}' class='topic-row-brief' required></textarea>\n</form>\n<div class='topic-row-actions'>\n<button type='submit' form='topic-add-form' class='btn btn-neutral'><svg class='icon' aria-hidden='true'><use href='#i-add'/></svg> {add}</button>\n</div>\n</div>\n</div>\n",
        ph_name = e("topic name"),
        ph_label = e("label"),
        ph_brief = e("what counts as notable"),
        add = e("Add topic"),
    );

    let monitor_link = format!("<a href=\"/loops/topic-loop\">{}</a>", e("Topic Monitor"));
    let subtitle = ctx.tf(
        "Add, edit, or delete topics. Live status is on the {link} page.",
        &[("link", &monitor_link)],
    );
    format!(
        "\n<div class=\"page-title\">\n<h1>{title}</h1>\n<p class=\"subtitle\">{subtitle}</p>\n</div>\n\n{flash}\n\n<div class=\"grid\">\n<section class=\"card\">\n<div class=\"section-header\">{icon}<h2>{title}</h2></div>\n{rows}\n{add_form}\n</section>\n</div>\n",
        title = e("Topic Settings"),
        flash = flash_html(flash, flash_ok),
        icon = consts::ds("_SECTION_ICON_SETTINGS"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::state::UiState;
    use crate::ui::UiRequest;

    fn sandbox() -> (tempfile::TempDir, UiState) {
        let dir = tempfile::tempdir().unwrap();
        let state = UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
        (dir, state)
    }

    fn history_html(state: &UiState) -> String {
        let req = UiRequest::get("/loops/topic-loop?view=history");
        String::from_utf8(page(&UiCtx::new(state, &req)).body).unwrap()
    }

    fn live_html(state: &UiState) -> String {
        let req = UiRequest::get("/loops/topic-loop?view=live");
        String::from_utf8(page(&UiCtx::new(state, &req)).body).unwrap()
    }

    #[test]
    fn the_live_tabs_run_now_and_stop_sit_top_right_like_the_gitlab_loop() {
        let (dir, state) = sandbox();
        std::fs::write(dir.path().join("topics.json"), r#"[{"name": "ai", "label": "AI"}]"#).unwrap();
        let html = live_html(&state);
        let head = html.find("<div class='status-head'>").expect("status head");
        let run = html.find("action='/topic-monitor/run-now'").expect("run now");
        let first_topic = html.find("<div class='project-block'>").expect("topic row");
        assert!(head < run && run < first_topic, "{html}");

        let status = dir.path().join("outputs/topic-monitor/status.json");
        std::fs::create_dir_all(status.parent().unwrap()).unwrap();
        std::fs::write(&status, r#"{"topics": {"ai": {"state": "running"}}}"#).unwrap();
        let html = live_html(&state);
        assert!(html.contains("action='/topic-monitor/stop'"), "{html}");
        assert!(!html.contains("action='/topic-monitor/run-now'"), "{html}");
    }

    #[test]
    fn the_topic_monitor_has_a_history_tab() {
        let (_dir, state) = sandbox();
        let html = history_html(&state);
        assert!(html.contains("href='/loops/topic-loop?view=history'"), "{html}");
    }

    #[test]
    fn history_lists_saved_briefings_newest_first_with_delete() {
        let (dir, state) = sandbox();
        let hist = dir.path().join("outputs/topic-monitor/history");
        std::fs::create_dir_all(&hist).unwrap();
        std::fs::write(hist.join("2026-01-13-ai-news.md"), "# older\n\nfirst briefing").unwrap();
        std::fs::write(hist.join("2026-01-14-ai-news.md"), "# newer\n\nsecond briefing").unwrap();
        let html = history_html(&state);
        let newer = html.find("/topic-monitor/history/2026-01-14-ai-news.md").expect("newer link");
        let older = html.find("/topic-monitor/history/2026-01-13-ai-news.md").expect("older link");
        assert!(newer < older);
        assert!(html.contains("/topic-monitor/history/2026-01-14-ai-news.md/delete"));
    }

    #[test]
    fn empty_history_says_none_yet() {
        let (_dir, state) = sandbox();
        assert!(history_html(&state).contains("(none yet)"));
    }

    fn live_with(status: Value) -> String {
        let (dir, state) = sandbox();
        std::fs::write(dir.path().join("topics.json"), r#"[{"name": "news", "label": "News"}]"#).unwrap();
        let out = dir.path().join("outputs/topic-monitor");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("status.json"), status.to_string()).unwrap();
        let req = UiRequest::get("/loops/topic-loop");
        live_body(&UiCtx::new(&state, &req), None, false)
    }

    #[test]
    fn a_failed_cli_call_shows_its_message_and_the_way_to_switch() {
        let html = live_with(serde_json::json!({"topics": {"news": {"state": "failed", "error": "exited 3: quota <gone>"}}}));
        assert!(html.contains("exited 3: quota &lt;gone&gt;"), "{html}");
        assert!(html.contains("href='/settings?tab=ai-cli'"), "{html}");
    }

    #[test]
    fn an_unrestricted_run_shows_its_warning() {
        let warning = loopx_core::ai_cli_safety::warning("gemini", loopx_core::ai_cli_safety::CallSite::TopicMonitor).unwrap();
        let html = live_with(serde_json::json!({"ai_cli_warning": warning, "topics": {"news": {"state": "idle"}}}));
        assert!(html.contains("<div class='flash flash-warning'>"), "{html}");
        assert!(html.contains(&pyfmt::escape(warning)), "{html}");
    }

    #[test]
    fn a_clean_or_self_reported_failure_shows_neither() {
        for status in [
            serde_json::json!({"topics": {"news": {"state": "idle"}}}),
            serde_json::json!({"topics": {"news": {"state": "failed"}}}),
        ] {
            let html = live_with(status);
            assert!(!html.contains("tab=ai-cli"), "{html}");
            assert!(!html.contains("flash-warning"), "{html}");
        }
    }
}
