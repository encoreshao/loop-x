//! POST routes behind the Settings hub and the topic/history actions of the
//! Python `do_POST` that no other page module owns: launchd daemons, the loops
//! registry's enable/disable/schedule, skills install, chat tools, Slack
//! notifications, AI CLI, custom instructions and topic CRUD (history delete lives in `runs.rs`).
//! Every handler is CSRF-checked by the registry (`Registry::post`).

use super::super::connectors as conn;
use super::daemons::{launchctl, RETURN_TO_ALLOWED, RETURN_TO_DEFAULT};
use super::skills::{chat_tools_path, install_status_path, plugin_busy, plugin_log_path, plugin_status_path};
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use crate::ui::pyfmt::Form;
use loopx_core::msg::Msg;
use loopx_core::{
    ai_cli_config, connectors, connectors_config as cc, launchd, loops_config,
    settings_store as store, status, topics,
};
use serde_json::{json, Value};
use std::path::PathBuf;

const TOPIC_LOOP: &str = "/loops/topic-loop?view=topics";

pub fn register(r: &mut Registry) {
    r.post("/skills/install", skills_install);
    r.post("/skills/plugins/install", plugin_install);
    r.post("/skills/plugins/uninstall", plugin_uninstall);
    r.post("/skills/plugins/add-marketplace", marketplace_add);
    r.post("/daemons/loops/:name/enable", loop_enable);
    r.post("/daemons/loops/:name/disable", loop_disable);
    r.post("/daemons/loops/:name/schedule", loop_schedule);
    r.post("/daemons/loops/:name/account", loop_account);
    r.post("/daemons/:file/enable", daemon_enable);
    r.post("/daemons/:file/disable", daemon_disable);
    r.post("/daemons/:file/schedule", daemon_schedule);
    r.post("/settings/chat-tools", chat_tools);
    r.post("/notifications/webhook", webhook);
    r.post("/notifications/message-template", message_template);
    r.post("/notifications/message-template/test", message_template_test);
    r.post("/notifications/quiet-hours", quiet_hours);
    r.post("/notifications/outbox/clear", outbox_clear);
    r.post("/notifications/block-templates", block_template_save);
    r.post("/notifications/block-templates/:name/delete", block_template_delete);
    r.post("/notifications/block-templates/:name/test", block_template_test);
    r.post("/ai-cli", ai_cli);
    r.post("/ai-cli/usage-pause", ai_cli_usage_pause);
    r.post("/ai-cli/fallback", ai_cli_fallback);
    r.post("/ai-cli/review", ai_cli_review);
    r.post("/ai-cli/acp-agent", ai_cli_acp_agent);
    r.post("/ai-cli/utility-model", ai_cli_utility_model);
    r.post("/ai-cli/concurrency", ai_cli_concurrency);
    r.post("/ai-cli/orchestration", ai_cli_orchestration);
    r.post("/ai-cli/auto-switch", ai_cli_auto_switch);
    r.post("/ai-cli/accounts/add", ai_cli_account_add);
    r.post("/ai-cli/accounts/enable", ai_cli_account_enable);
    r.post("/ai-cli/accounts/primary", ai_cli_account_primary);
    r.post("/ai-cli/accounts/remove", ai_cli_account_remove);
    r.post("/instructions", instructions);
    r.post("/settings/preferences/forget", forget_preference);
    r.post("/topic-monitor/topics", topic_save);
    r.post("/topic-monitor/topics/:name/delete", topic_delete);
    r.post("/topic-monitor/topics/:name/enable", topic_enable);
    r.post("/topic-monitor/topics/:name/disable", topic_disable);
}

fn msg(ctx: &UiCtx, m: &Msg) -> String {
    match m {
        Msg::Tr(text, args) => {
            let refs: Vec<(&str, &str)> =
                args.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            ctx.tf(text, &refs)
        }
        Msg::Raw(s) => s.clone(),
    }
}

fn outcome(ctx: &UiCtx, (ok, m): (bool, Msg), location: &str) -> UiResponse {
    UiResponse::flash_redirect(ok, &msg(ctx, &m), location)
}

fn plain(ok: bool, message: String, location: &str) -> UiResponse {
    UiResponse::flash_redirect(ok, &message, location)
}

fn result(r: Result<String, String>, location: &str) -> UiResponse {
    match r {
        Ok(m) => plain(true, m, location),
        Err(m) => plain(false, m, location),
    }
}

fn loops_paths(ctx: &UiCtx) -> (PathBuf, PathBuf) {
    (ctx.state.loops_config_path(), ctx.state.loops_template_path())
}

fn topics_path(ctx: &UiCtx) -> PathBuf {
    ctx.state.home_dir.join("topics.json")
}

/// The form's `return_to` only when it is exactly one of the allowlisted
/// targets (never a prefix/URL check, so it cannot be an open redirect).
fn return_to(form: &Form) -> String {
    let v = form.first("return_to").unwrap_or("");
    if RETURN_TO_ALLOWED.contains(&v) {
        v.to_string()
    } else {
        RETURN_TO_DEFAULT.to_string()
    }
}

// ---- skills ---------------------------------------------------------------------------

const ENCORE_SKILLS_SETUP: &str = include_str!("../../../../../../bin/scripts/setup.sh");

fn skills_install(ctx: &UiCtx) -> UiResponse {
    let loc = "/settings?view=skills";
    let status_path = install_status_path(ctx);
    if status::read_status(&status_path).get("state").and_then(Value::as_str) == Some("installing")
    {
        return plain(false, ctx.t("A setup is already in progress"), loc);
    }
    // Embedded so the installed app, which has no repository checkout, can run it.
    let outputs = ctx.state.repo_root.join("outputs");
    let script = outputs.join("encore-skills-setup.sh");
    if let Err(e) = std::fs::create_dir_all(&outputs)
        .and_then(|_| std::fs::write(&script, ENCORE_SKILLS_SETUP))
    {
        return plain(
            false,
            ctx.tf("Could not write the setup script: {error}", &[("error", &e.to_string())]),
            loc,
        );
    }
    let log = outputs.join("skills_install.log");
    let _ = status::write_status(&status_path, "installing", &[]);
    if ctx.state.spawn_processes {
        use std::os::unix::process::CommandExt;
        let q = loops_config::shell_quote;
        let sp = status_path.display().to_string();
        let write = |state: &str| {
            format!(
                "printf '{{\"state\": \"%s\", \"updated_at\": \"%s\"}}' {state} \"$(date -u +%Y-%m-%dT%H:%M:%SZ)\" > {}",
                q(&sp)
            )
        };
        let command = format!(
            "bash {} >>{} 2>&1; ec=$?; if [ $ec -eq 0 ]; then {}; else {}; fi",
            q(&script.display().to_string()),
            q(&log.display().to_string()),
            write("done"),
            write("failed"),
        );
        let mut cmd = std::process::Command::new("bash");
        cmd.args(["-c", &command])
            .current_dir(&ctx.state.repo_root)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        // Detach so the restart step at the end cannot kill its own shell.
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        let _ = cmd.spawn();
    }
    plain(true, ctx.t("Setup started in the background - the dashboard will restart automatically when it's done"), loc)
}

fn plugin_install(ctx: &UiCtx) -> UiResponse {
    plugin_job(ctx, loopx_core::skill_catalog::Action::Install)
}

fn plugin_uninstall(ctx: &UiCtx) -> UiResponse {
    plugin_job(ctx, loopx_core::skill_catalog::Action::Uninstall)
}

fn marketplace_add(ctx: &UiCtx) -> UiResponse {
    plugin_job(ctx, loopx_core::skill_catalog::Action::AddMarketplace)
}

/// Installs or uninstalls one catalog plugin with `claude plugin`, in the
/// background; the Skills page shows its progress and outcome.
fn plugin_job(ctx: &UiCtx, action: loopx_core::skill_catalog::Action) -> UiResponse {
    use loopx_core::skill_catalog;
    let mut id = ctx.form().first("plugin").unwrap_or("").trim().to_string();
    let adding = action == skill_catalog::Action::AddMarketplace;
    if adding {
        id = skill_catalog::github_repo(&id).unwrap_or(id);
    }
    // Back to the repository's search, which lists its plugins once it is added.
    let loc = match adding.then(|| skill_catalog::github_repo(&id)).flatten() {
        Some(repo) => format!("/settings?view=skills&q={}", crate::ui::pyfmt::quote(&repo, "")),
        None => "/settings?view=skills".to_string(),
    };
    let loc = loc.as_str();
    if plugin_busy(ctx).is_some() {
        return plain(false, ctx.t("Another plugin is still being changed"), loc);
    }
    let config = skill_catalog::config_dir(&ctx.state.user_home);
    let args = match skill_catalog::job_args(action, &id, &config) {
        Ok(a) => a,
        Err(e) => return plain(false, e, loc),
    };
    let (status_path, log_path) = (plugin_status_path(ctx), plugin_log_path(ctx));
    if ctx.state.spawn_processes {
        let _ = status::write_status(
            &status_path,
            "installing",
            &[("action", json!(action.as_str())), ("plugin", json!(id))],
        );
        let id = id.clone();
        std::thread::spawn(move || {
            let path = loopx_core::runner_util::cli_launch_path();
            let program = loopx_core::doctor::find_on_path("claude", &path)
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "claude".into());
            skill_catalog::run_job(&program, &args, &path, action, &id, &status_path, &log_path);
        });
    }
    let message = match action {
        skill_catalog::Action::Install => ctx.tf("Installing {plugin}…", &[("plugin", &id)]),
        skill_catalog::Action::Uninstall => ctx.tf("Uninstalling {plugin}…", &[("plugin", &id)]),
        skill_catalog::Action::AddMarketplace => {
            ctx.tf("Adding the marketplace {repo}…", &[("repo", &id)])
        }
    };
    plain(true, message, loc)
}

// ---- loops registry ---------------------------------------------------------------------

fn loop_requirements_missing(ctx: &UiCtx, name: &str) -> Vec<String> {
    let (cfg, tpl) = loops_paths(ctx);
    let Ok(l) = loops_config::get_loop(name, &cfg, Some(&tpl)) else {
        return Vec::new();
    };
    let Some(Value::Array(requires)) = l.get("requires") else {
        return Vec::new();
    };
    // A malformed connectors.json counts as "no accounts".
    let accounts = cc::list_accounts(&conn::paths(ctx.state)).unwrap_or_default();
    requires
        .iter()
        .map(loops_config::py_str)
        .filter(|cap| {
            !accounts.iter().any(|a| {
                a.enabled && connectors::get_type(&a.kind).is_some_and(|t| t.has_capability(cap))
            })
        })
        .collect()
}

fn loop_enable(ctx: &UiCtx) -> UiResponse {
    let name = ctx.param("name").to_string();
    let loc = return_to(&ctx.form());
    let missing = loop_requirements_missing(ctx, &name);
    if !missing.is_empty() {
        return plain(
            false,
            ctx.tf(
                "Cannot enable {name}: missing connector for {capabilities}",
                &[("name", &name), ("capabilities", &missing.join(", "))],
            ),
            &loc,
        );
    }
    let (cfg, tpl) = loops_paths(ctx);
    result(loops_config::set_enabled(&name, true, &cfg, Some(&tpl)), &loc)
}

fn loop_disable(ctx: &UiCtx) -> UiResponse {
    let name = ctx.param("name").to_string();
    let loc = return_to(&ctx.form());
    let (cfg, tpl) = loops_paths(ctx);
    result(loops_config::set_enabled(&name, false, &cfg, Some(&tpl)), &loc)
}

fn int(s: &str) -> Result<i64, ()> {
    s.trim().parse::<i64>().map_err(|_| ())
}

fn hour_minute(time: &str) -> Result<(i64, i64), ()> {
    let (h, m) = time.split_once(':').ok_or(())?;
    if m.contains(':') {
        return Err(());
    }
    Ok((int(h)?, int(m)?))
}

fn py_repr(s: &str) -> String {
    loops_config::py_repr_str(s)
}

fn loop_schedule(ctx: &UiCtx) -> UiResponse {
    let name = ctx.param("name").to_string();
    let form = ctx.form();
    let loc = return_to(&form);
    let time = form.first("time").unwrap_or("");
    let frequency = form.first("frequency").unwrap_or("Daily");
    let build = || -> Result<Value, ()> {
        let (hour, minute) = hour_minute(time)?;
        Ok(match frequency {
            "Monthly" => json!({"frequency": "monthly",
                "day": int(form.first("day_of_month").unwrap_or(""))?,
                "hour": hour, "minute": minute}),
            "Weekly" => {
                let mut days = form.all("weekday").iter().map(|v| int(v)).collect::<Result<Vec<_>, _>>()?;
                days.sort_unstable();
                json!({"frequency": "weekly", "weekdays": days, "hour": hour, "minute": minute})
            }
            "Hourly" => {
                let interval = form.first("interval_hours").unwrap_or("");
                match interval.strip_suffix('m') {
                    Some(m) => json!({"frequency": "hourly", "interval_minutes": int(m)?}),
                    None => json!({"frequency": "hourly", "interval_hours": int(interval)?}),
                }
            }
            _ => json!({"frequency": "daily", "hour": hour, "minute": minute}),
        })
    };
    // A missed-run limit only means something for a time-of-day slot.
    let extras = |mut schedule: Value| -> Result<Value, ()> {
        let max_late = form.first("max_late").unwrap_or("").trim();
        if !max_late.is_empty() && frequency != "Hourly" {
            schedule["max_late_minutes"] = json!(int(max_late)?);
        }
        let precheck = form.first("precheck").unwrap_or("").trim();
        if !precheck.is_empty() {
            schedule["precheck"] = json!(precheck);
        }
        Ok(schedule)
    };
    match build().and_then(extras) {
        Err(()) => plain(
            false,
            ctx.tf("Invalid schedule value: {value}", &[("value", &py_repr(time))]),
            &loc,
        ),
        Ok(schedule) => {
            let (cfg, tpl) = loops_paths(ctx);
            result(loops_config::set_schedule(&name, &schedule, &cfg, Some(&tpl)), &loc)
        }
    }
}

fn loop_account(ctx: &UiCtx) -> UiResponse {
    let name = ctx.param("name").to_string();
    let form = ctx.form();
    let loc = return_to(&form);
    let dir = form.first("ai_config_dir").unwrap_or("");
    let (cfg, tpl) = loops_paths(ctx);
    result(loops_config::set_ai_config_dir(&name, dir, &cfg, Some(&tpl)), &loc)
}

// ---- launchd daemons --------------------------------------------------------------------

fn dirs(ctx: &UiCtx) -> (PathBuf, PathBuf) {
    (
        ctx.state.repo_root.join("launchd"),
        launchd::launch_agents_dir(&ctx.state.user_home),
    )
}

fn daemon_enable(ctx: &UiCtx) -> UiResponse {
    let (dir, agents) = dirs(ctx);
    outcome(
        ctx,
        launchd::enable_daemon(ctx.param("file"), &dir, &agents, &launchctl(ctx)),
        RETURN_TO_DEFAULT,
    )
}

fn daemon_disable(ctx: &UiCtx) -> UiResponse {
    let (dir, agents) = dirs(ctx);
    outcome(
        ctx,
        launchd::disable_daemon(ctx.param("file"), &dir, &agents, &launchctl(ctx)),
        RETURN_TO_DEFAULT,
    )
}

fn daemon_schedule(ctx: &UiCtx) -> UiResponse {
    let form = ctx.form();
    let time = form.first("time").unwrap_or("");
    let frequency = form.first("frequency").unwrap_or("Daily");
    let parsed = (|| -> Result<(i64, i64, Vec<i64>, Option<i64>), ()> {
        let (hour, minute) = hour_minute(time)?;
        if frequency == "Monthly" {
            Ok((hour, minute, Vec::new(), Some(int(form.first("day_of_month").unwrap_or(""))?)))
        } else {
            let days = form.all("weekday").iter().map(|v| int(v)).collect::<Result<Vec<_>, _>>()?;
            Ok((hour, minute, days, None))
        }
    })();
    match parsed {
        Err(()) => plain(
            false,
            ctx.tf(
                "Invalid time, weekday, or day-of-month value: {value}",
                &[("value", &py_repr(time))],
            ),
            RETURN_TO_DEFAULT,
        ),
        Ok((hour, minute, weekdays, day)) => {
            let (dir, agents) = dirs(ctx);
            outcome(
                ctx,
                launchd::update_daemon_schedule(
                    ctx.param("file"),
                    hour,
                    minute,
                    &weekdays,
                    day,
                    &dir,
                    &agents,
                    &launchctl(ctx),
                ),
                RETURN_TO_DEFAULT,
            )
        }
    }
}

// ---- chat tools, notifications, AI CLI, instructions ---------------------------------------

fn chat_tools(ctx: &UiCtx) -> UiResponse {
    let names: Vec<String> = ctx.form().all("auto_approve").to_vec();
    let loc = "/settings?view=chat";
    match store::save_auto_approve(&names, &chat_tools_path(ctx)) {
        Ok(()) => plain(true, ctx.t("Saved"), loc),
        Err(e) => plain(false, e, loc),
    }
}

const NOTIFICATIONS: &str = "/settings?tab=notifications";

fn slack_config(ctx: &UiCtx) -> PathBuf {
    store::slack_config_path(&ctx.state.user_home)
}

fn webhook(ctx: &UiCtx) -> UiResponse {
    let url = ctx.form().first("webhook_url").unwrap_or("").to_string();
    outcome(ctx, store::update_slack_webhook(&url, &slack_config(ctx)), NOTIFICATIONS)
}

fn message_template(ctx: &UiCtx) -> UiResponse {
    let id = ctx.form().first("message_template").unwrap_or("").to_string();
    outcome(ctx, store::set_message_template(&id, &slack_config(ctx)), NOTIFICATIONS)
}

fn message_template_test(ctx: &UiCtx) -> UiResponse {
    let post = |url: &str, text: &str, blocks: Option<&serde_json::Value>| {
        loopx_core::slack::post_message(url, text, blocks).map(|_| ())
    };
    outcome(ctx, store::send_sample_report(&slack_config(ctx), &post), NOTIFICATIONS)
}

fn quiet_hours(ctx: &UiCtx) -> UiResponse {
    use loopx_core::outbox;
    let form = ctx.form();
    let path = outbox::settings_path(&ctx.state.home_dir);
    let quiet = if form.first("enabled").is_some() {
        let (start, end) = (form.first("start").unwrap_or(""), form.first("end").unwrap_or(""));
        match outbox::QuietHours::parse(start, end) {
            Some(q) => Some(q),
            None => return plain(false, ctx.t("Quiet hours need a start and an end that differ."), NOTIFICATIONS),
        }
    } else {
        None
    };
    match outbox::save_quiet_hours(&path, quiet) {
        Ok(()) if quiet.is_some() => plain(true, ctx.t("Quiet hours saved."), NOTIFICATIONS),
        Ok(()) => plain(true, ctx.t("Quiet hours are off."), NOTIFICATIONS),
        Err(e) => plain(false, e.to_string(), NOTIFICATIONS),
    }
}

fn outbox_clear(ctx: &UiCtx) -> UiResponse {
    loopx_core::outbox::Outbox {
        dir: ctx.state.repo_root.join("outputs").join("outbox"),
        quiet: None,
        told: None,
    }
    .clear_failed();
    plain(true, ctx.t("Cleared."), NOTIFICATIONS)
}

fn block_template_save(ctx: &UiCtx) -> UiResponse {
    let form = ctx.form();
    let get = |k: &str| form.first(k).unwrap_or("").to_string();
    let blocks = form.first("blocks_json").unwrap_or("[]").to_string();
    outcome(
        ctx,
        store::upsert_block_template(
            &get("name"),
            &blocks,
            &get("notification_key"),
            &get("original_name"),
            &slack_config(ctx),
        ),
        NOTIFICATIONS,
    )
}

fn block_template_delete(ctx: &UiCtx) -> UiResponse {
    outcome(
        ctx,
        store::delete_block_template(ctx.param("name"), &slack_config(ctx)),
        NOTIFICATIONS,
    )
}

fn block_template_test(ctx: &UiCtx) -> UiResponse {
    let defaults = ctx.state.repo_root.join("docs").join("slack-templates");
    outcome(
        ctx,
        store::send_test_block_template(
            ctx.param("name"),
            &slack_config(ctx),
            &defaults,
            &store::post_to_slack,
        ),
        NOTIFICATIONS,
    )
}

fn ai_cli(ctx: &UiCtx) -> UiResponse {
    let cli = ctx.form().first("cli").unwrap_or("").to_string();
    result(
        ai_cli_config::set_selected_cli(&cli, &ctx.state.ai_cli_config_path()),
        "/settings?tab=ai-cli",
    )
}

fn ai_cli_usage_pause(ctx: &UiCtx) -> UiResponse {
    let raw = ctx.form().first("pause_above_percent").unwrap_or("").trim().to_string();
    let percent = match raw.as_str() {
        "" => None,
        p => match p.parse::<i64>() {
            Ok(p) => Some(p),
            Err(_) => return plain(false, format!("Unknown usage threshold: {p}"), "/settings?tab=ai-cli"),
        },
    };
    result(
        ai_cli_config::set_pause_above_percent(percent, &ctx.state.ai_cli_config_path()),
        "/settings?tab=ai-cli",
    )
}

fn ai_cli_fallback(ctx: &UiCtx) -> UiResponse {
    let raw = ctx.form().first("fallback_cli").unwrap_or("").trim().to_string();
    let cli = (!raw.is_empty()).then_some(raw.as_str());
    result(
        ai_cli_config::set_fallback_cli(cli, &ctx.state.ai_cli_config_path()),
        "/settings?tab=ai-cli",
    )
}

fn ai_cli_review(ctx: &UiCtx) -> UiResponse {
    let raw = ctx.form().first("review_cli").unwrap_or("").trim().to_string();
    let cli = (!raw.is_empty()).then_some(raw.as_str());
    result(
        ai_cli_config::set_review_cli(cli, &ctx.state.ai_cli_config_path()),
        "/settings?tab=ai-cli",
    )
}

fn ai_cli_acp_agent(ctx: &UiCtx) -> UiResponse {
    result(
        ai_cli_config::set_acp_agent_command(
            ctx.form().first("command").unwrap_or(""),
            &ctx.state.ai_cli_config_path(),
        ),
        "/settings?tab=ai-cli",
    )
}

fn ai_cli_utility_model(ctx: &UiCtx) -> UiResponse {
    use loopx_core::utility_model;
    let form = ctx.form();
    let path = ctx.state.ai_cli_config_path();
    let store = crate::ui::voice::secret_store(ctx.state);
    let saved = utility_model::save(
        form.first("base_url").unwrap_or(""),
        form.first("model").unwrap_or(""),
        &path,
    )
    .and_then(|msg| {
        let key = form.first("api_key").unwrap_or("").trim();
        if utility_model::load(&path).is_none() {
            store.delete(utility_model::KEY_ACCOUNT).map_err(|e| e.to_string())?;
        } else if !key.is_empty() {
            store.set(utility_model::KEY_ACCOUNT, key).map_err(|e| e.to_string())?;
        }
        Ok(msg)
    });
    result(saved, "/settings?tab=ai-cli")
}

fn ai_cli_auto_switch(ctx: &UiCtx) -> UiResponse {
    // A checkbox is only sent when it is ticked.
    let on = ctx.form().first("enabled").is_some();
    result(
        ai_cli_config::set_auto_switch_accounts(on, &ctx.state.ai_cli_config_path()),
        "/settings?tab=ai-cli",
    )
}

fn ai_cli_account_add(ctx: &UiCtx) -> UiResponse {
    let form = ctx.form();
    result(
        ai_cli_config::add_claude_account(
            form.first("name").unwrap_or(""),
            form.first("config_dir").unwrap_or(""),
            &ctx.state.ai_cli_config_path(),
        ),
        "/settings?tab=ai-cli",
    )
}

fn ai_cli_account_enable(ctx: &UiCtx) -> UiResponse {
    let form = ctx.form();
    result(
        ai_cli_config::set_claude_account_enabled(
            form.first("name").unwrap_or(""),
            form.first("enabled").is_some(),
            &ctx.state.ai_cli_config_path(),
        ),
        "/settings?tab=ai-cli",
    )
}

fn ai_cli_account_primary(ctx: &UiCtx) -> UiResponse {
    result(
        ai_cli_config::set_primary_claude_account(
            ctx.form().first("primary_account").unwrap_or(""),
            &ctx.state.ai_cli_config_path(),
        ),
        "/settings?tab=ai-cli",
    )
}

fn ai_cli_account_remove(ctx: &UiCtx) -> UiResponse {
    result(
        ai_cli_config::remove_claude_account(
            ctx.form().first("name").unwrap_or(""),
            &ctx.state.ai_cli_config_path(),
        ),
        "/settings?tab=ai-cli",
    )
}

fn ai_cli_concurrency(ctx: &UiCtx) -> UiResponse {
    use loopx_core::concurrency_config::{save, Limits};
    const BACK: &str = "/settings?tab=ai-cli";
    let form = ctx.form();
    let number = |key: &str| -> Result<usize, String> {
        let raw = form.first(key).unwrap_or("").trim();
        raw.parse::<usize>()
            .map_err(|_| ctx.tf("Not a whole number: {value}", &[("value", raw)]))
    };
    let limits = match (number("max_parallel_issues"), number("max_parallel_topics"), number("max_parallel_loops")) {
        (Ok(issues), Ok(topics), Ok(loops)) => Limits { issues, topics, loops },
        (Err(e), ..) | (_, Err(e), _) | (.., Err(e)) => return plain(false, e, BACK),
    };
    match save(limits, &ctx.state.concurrency_config_path()) {
        Ok(()) => plain(true, ctx.t("Saved. New runs use these limits."), BACK),
        Err(_) => plain(
            false,
            ctx.tf("Each limit must be between {min} and {max}.", &[("min", "1"), ("max", "10")]),
            BACK,
        ),
    }
}

fn ai_cli_orchestration(ctx: &UiCtx) -> UiResponse {
    use loopx_core::orchestrate::config::{save, Settings};
    const BACK: &str = "/settings?tab=ai-cli";
    let form = ctx.form();
    let raw = |key: &str| form.first(key).unwrap_or("").trim().to_string();
    let whole = |key: &str| raw(key).parse::<usize>().map_err(|_| ctx.tf("Not a whole number: {value}", &[("value", &raw(key))]));
    let money = |key: &str| {
        raw(key)
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| ctx.tf("Not a number: {value}", &[("value", &raw(key))]))
    };
    let settings = (|| -> Result<Settings, String> {
        Ok(Settings {
            ask_above_workers: whole("ask_above_workers")?,
            ask_above_budget_usd: money("ask_above_budget_usd")?,
            max_parallel_workers: whole("max_parallel_workers")?,
            worker_budget_usd: money("worker_budget_usd")?,
            max_subtasks: whole("max_subtasks")?,
        })
    })();
    let settings = match settings {
        Ok(s) => s,
        Err(e) => return plain(false, e, BACK),
    };
    match save(&settings, &ctx.state.home_dir.join("orchestrate.json")) {
        Ok(()) => plain(true, ctx.t("Saved. New orchestrations use these settings."), BACK),
        Err(_) => plain(false, ctx.t("A value is out of range; nothing was saved."), BACK),
    }
}

fn instructions(ctx: &UiCtx) -> UiResponse {
    let text = ctx.form().first("instructions").unwrap_or("").to_string();
    outcome(
        ctx,
        store::write_custom_instructions(&text, &ctx.state.home_dir.join("instructions.md")),
        "/settings?tab=instructions",
    )
}

fn forget_preference(ctx: &UiCtx) -> UiResponse {
    let id = ctx.form().first("id").unwrap_or("").to_string();
    let paths = loopx_core::user_memory::Paths {
        home: ctx.state.home_dir.clone(),
        memory_root: ctx.state.home_dir.join("memory"),
        approvals_dir: ctx.state.repo_root.join("outputs").join("approvals"),
        events_dir: ctx.state.events_dir.clone(),
        loops_root: ctx.state.repo_root.join("outputs").join("loops"),
    };
    match loopx_core::user_memory::forget(&paths, &id) {
        Ok(true) => plain(true, ctx.t("Preference removed. The automations stop following it from their next run."), "/settings?tab=instructions"),
        Ok(false) => plain(false, ctx.t("That preference was already removed."), "/settings?tab=instructions"),
        Err(e) => plain(false, e, "/settings?tab=instructions"),
    }
}

fn topic_history_dir(ctx: &UiCtx) -> PathBuf {
    ctx.state.repo_root.join("outputs").join("topic-monitor").join("history")
}

// ---- topics -----------------------------------------------------------------------------

fn topic_msg(ctx: &UiCtx, (ok, message): (bool, String)) -> UiResponse {
    plain(ok, ctx.t(&message), TOPIC_LOOP)
}

fn topic_save(ctx: &UiCtx) -> UiResponse {
    let form = ctx.form();
    let get = |k: &str| form.first(k).unwrap_or("").to_string();
    let (name, label, brief, bundle) = (get("name"), get("label"), get("brief"), get("slack_bundle"));
    let original = get("original_name").trim().to_string();
    let path = topics_path(ctx);
    if !original.is_empty() && original != name.trim() {
        let r = topics::rename_topic(&original, &name, &path);
        if !r.0 {
            return topic_msg(ctx, r);
        }
        let root = ctx.state.repo_root.join("outputs").join("topic-monitor");
        topics::migrate_topic_rename(
            &original,
            name.trim(),
            &root.join("status.json"),
            &topic_history_dir(ctx),
            &loopx_core::topic_seen::default_state_dir(),
        );
    }
    topic_msg(ctx, topics::upsert_topic(&name, &label, &brief, &bundle, &path))
}

fn topic_delete(ctx: &UiCtx) -> UiResponse {
    topic_msg(ctx, topics::delete_topic(ctx.param("name"), &topics_path(ctx)))
}

fn topic_enable(ctx: &UiCtx) -> UiResponse {
    topic_msg(ctx, topics::set_enabled(ctx.param("name"), true, &topics_path(ctx)))
}

fn topic_disable(ctx: &UiCtx) -> UiResponse {
    topic_msg(ctx, topics::set_enabled(ctx.param("name"), false, &topics_path(ctx)))
}

#[cfg(test)]
mod tests {
    use crate::ui::routes::UiRequest;
    use crate::ui::state::UiState;
    use axum::http::Method;
    use serde_json::{json, Value};

    fn post(st: &UiState, path: &str, body: &str) -> crate::ui::routes::UiResponse {
        st.registry
            .dispatch(st, &UiRequest::new(Method::POST, path).with_body(body.to_string()))
            .unwrap()
    }

    fn schedule(dir: &std::path::Path) -> Value {
        let loops: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("loops.json")).unwrap()).unwrap();
        loops[0]["schedule"].clone()
    }

    #[test]
    fn encore_skills_setup_runs_without_a_repository_checkout() {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        assert!(!d.path().join("bin/scripts/setup.sh").exists());
        assert_eq!(post(&st, "/skills/install", "csrf_token=tok").status, 303);
        let status = loopx_core::status::read_status(&d.path().join("outputs/skills_install_status.json"));
        assert_eq!(status["state"], "installing", "{status}");
        let script = std::fs::read_to_string(d.path().join("outputs/encore-skills-setup.sh")).unwrap();
        assert!(script.contains("encoreshao/encore-skills"), "{script}");
    }

    #[test]
    fn the_loop_schedule_form_saves_and_shows_the_missed_run_limit_and_precheck() {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        std::fs::write(
            d.path().join("loops.json"),
            json!([{"name": "a-loop", "schedule": {"frequency": "daily", "hour": 9, "minute": 0}}]).to_string(),
        )
        .unwrap();
        let url = "/daemons/loops/a-loop/schedule";
        let body = "csrf_token=tok&time=08%3A00&frequency=Daily&max_late=120&precheck=test+-s+todo.txt";
        assert_eq!(post(&st, url, body).status, 303);
        assert_eq!(
            schedule(d.path()),
            json!({"frequency": "daily", "hour": 8, "minute": 0,
                   "max_late_minutes": 120, "precheck": "test -s todo.txt"})
        );

        let page = st.registry.dispatch(&st, &UiRequest::get("/settings?view=daemons")).unwrap().body_text();
        assert!(page.contains("<option value='120' selected>"), "{page}");
        assert!(page.contains("name='precheck' class='precheck-input' value='test -s todo.txt'"), "{page}");

        // Blank fields drop the keys again.
        let body = "csrf_token=tok&time=08%3A00&frequency=Daily&max_late=&precheck=+";
        assert_eq!(post(&st, url, body).status, 303);
        assert_eq!(schedule(d.path()), json!({"frequency": "daily", "hour": 8, "minute": 0}));
    }

    #[test]
    fn the_ai_cli_tab_picks_the_reviewer_from_the_read_only_clis() {
        let d = tempfile::tempdir().unwrap();
        let mut st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        st.cli_pinned = Some(vec!["claude".into(), "codex".into(), "gemini".into()]);
        std::fs::write(d.path().join("ai_cli.json"), r#"{"cli": "claude"}"#).unwrap();
        let page = st.registry.dispatch(&st, &UiRequest::get("/settings?tab=ai-cli")).unwrap().body_text();
        let form = &page[page.find("action='/ai-cli/review'").unwrap()..];
        let form = &form[..form.find("</form>").unwrap()];
        assert!(form.contains("value='codex'"), "{form}");
        assert!(form.contains("value='claude'"), "{form}");
        assert!(!form.contains("value='gemini'"), "no read-only mode: {form}");

        let url = "/ai-cli/review";
        assert_eq!(post(&st, url, "review_cli=codex").status, 403);
        assert_eq!(post(&st, url, "csrf_token=tok&review_cli=codex").status, 303);
        let cfg = || -> Value { serde_json::from_str(&std::fs::read_to_string(d.path().join("ai_cli.json")).unwrap()).unwrap() };
        assert_eq!(cfg(), json!({"cli": "claude", "review_cli": "codex"}));
        let r = post(&st, url, "csrf_token=tok&review_cli=gemini");
        assert!(r.header("location").unwrap_or_default().contains("ok=0"), "{:?}", r.header("location"));
        assert_eq!(post(&st, url, "csrf_token=tok&review_cli=").status, 303);
        assert_eq!(cfg(), json!({"cli": "claude"}));
    }

    #[test]
    fn the_ai_cli_tab_offers_installed_clis_as_the_fallback() {
        let d = tempfile::tempdir().unwrap();
        let mut st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        st.cli_pinned = Some(vec!["claude".into(), "codex".into()]);
        std::fs::write(d.path().join("ai_cli.json"), r#"{"cli": "claude"}"#).unwrap();
        let page = st.registry.dispatch(&st, &UiRequest::get("/settings?tab=ai-cli")).unwrap().body_text();
        let form = &page[page.find("action='/ai-cli/fallback'").unwrap()..];
        let form = &form[..form.find("</form>").unwrap()];
        assert!(form.contains("value='codex'"), "{form}");
        assert!(!form.contains("value='claude'"), "the selected CLI is no fallback: {form}");
        assert!(!form.contains("value='gemini'"), "not installed: {form}");

        let url = "/ai-cli/fallback";
        assert_eq!(post(&st, url, "fallback_cli=codex").status, 403);
        assert_eq!(post(&st, url, "csrf_token=tok&fallback_cli=codex").status, 303);
        let cfg = |d: &std::path::Path| -> Value {
            serde_json::from_str(&std::fs::read_to_string(d.join("ai_cli.json")).unwrap()).unwrap()
        };
        assert_eq!(cfg(d.path()), json!({"cli": "claude", "fallback_cli": "codex"}));
        let r = post(&st, url, "csrf_token=tok&fallback_cli=claude");
        assert!(r.header("location").unwrap_or_default().contains("ok=0"), "{:?}", r.header("location"));
        assert_eq!(post(&st, url, "csrf_token=tok&fallback_cli=").status, 303);
        assert_eq!(cfg(d.path()), json!({"cli": "claude"}));
    }

    #[test]
    fn plugin_jobs_take_only_catalog_plugins_and_one_at_a_time() {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        let url = "/skills/plugins/install";
        let ok = |r: &crate::ui::routes::UiResponse| r.header("location").unwrap_or_default().contains("ok=1");
        assert_eq!(post(&st, url, "plugin=superpowers%40superpowers-marketplace").status, 403);
        let r = post(&st, url, "csrf_token=tok&plugin=superpowers%40superpowers-marketplace");
        assert!(ok(&r), "{:?}", r.header("location"));
        assert!(!ok(&post(&st, url, "csrf_token=tok&plugin=evil%40nowhere")));
        assert!(!ok(&post(&st, "/skills/plugins/uninstall", "csrf_token=tok&plugin=superpowers%40superpowers-marketplace")));
        loopx_core::status::write_status(
            &d.path().join("outputs/plugin_install_status.json"),
            "installing",
            &[("plugin", json!("code-review@claude-plugins-official"))],
        )
        .unwrap();
        let r = post(&st, url, "csrf_token=tok&plugin=superpowers%40superpowers-marketplace");
        assert!(!ok(&r), "a second job waits: {:?}", r.header("location"));
    }

    #[test]
    fn the_ai_cli_tab_stores_the_acp_agent_command() {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        std::fs::write(d.path().join("ai_cli.json"), r#"{"cli": "acp"}"#).unwrap();
        let url = "/ai-cli/acp-agent";
        assert_eq!(post(&st, url, "command=x").status, 403);
        let body = "csrf_token=tok&command=npx++some-agent+--acp+";
        assert_eq!(post(&st, url, body).status, 303);
        let cfg = || -> Value {
            serde_json::from_str(&std::fs::read_to_string(d.path().join("ai_cli.json")).unwrap()).unwrap()
        };
        assert_eq!(cfg()["acp_agent_command"], json!(["npx", "some-agent", "--acp"]));
        let page = st.registry.dispatch(&st, &UiRequest::get("/settings?tab=ai-cli")).unwrap().body_text();
        assert!(page.contains("value='npx some-agent --acp'"), "{page}");
        assert_eq!(post(&st, url, "csrf_token=tok&command=").status, 303);
        assert_eq!(cfg(), json!({"cli": "acp"}));
    }

    #[test]
    fn the_ai_cli_tab_stores_the_utility_model_with_its_key_in_the_keychain() {
        use loopx_core::utility_model::KEY_ACCOUNT;
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        std::fs::write(d.path().join("ai_cli.json"), r#"{"cli": "claude"}"#).unwrap();
        let url = "/ai-cli/utility-model";
        let store = crate::ui::voice::secret_store(&st);
        let cfg = || -> Value {
            serde_json::from_str(&std::fs::read_to_string(d.path().join("ai_cli.json")).unwrap()).unwrap()
        };
        let page = || st.registry.dispatch(&st, &UiRequest::get("/settings?tab=ai-cli")).unwrap().body_text();
        assert!(page().contains("action='/ai-cli/utility-model'"));
        assert_eq!(post(&st, url, "base_url=http%3A%2F%2Flocalhost%3A11434%2Fv1&model=m").status, 403);
        let body = "csrf_token=tok&base_url=http%3A%2F%2Flocalhost%3A11434%2Fv1%2F&model=small&api_key=sk-1";
        assert_eq!(post(&st, url, body).status, 303);
        assert_eq!(cfg()["utility_model"], json!({"base_url": "http://localhost:11434/v1", "model": "small"}));
        assert_eq!(store.get(KEY_ACCOUNT).unwrap().as_deref(), Some("sk-1"));
        let html = page();
        assert!(html.contains("value='http://localhost:11434/v1'") && html.contains("value='small'"), "{html}");
        assert!(!html.contains("sk-1"));
        let keep = "csrf_token=tok&base_url=http%3A%2F%2Flocalhost%3A11434%2Fv1&model=other&api_key=";
        assert_eq!(post(&st, url, keep).status, 303);
        assert_eq!(store.get(KEY_ACCOUNT).unwrap().as_deref(), Some("sk-1"));
        let insecure = "csrf_token=tok&base_url=http%3A%2F%2Fexample.com%2Fv1&model=x&api_key=sk-2";
        post(&st, url, insecure);
        assert_eq!(cfg()["utility_model"]["model"], "other");
        assert_eq!(store.get(KEY_ACCOUNT).unwrap().as_deref(), Some("sk-1"));
        assert_eq!(post(&st, url, "csrf_token=tok&base_url=&model=other").status, 303);
        assert_eq!(cfg(), json!({"cli": "claude"}));
        assert_eq!(store.get(KEY_ACCOUNT).unwrap(), None);
    }

    #[test]
    fn the_ai_cli_tab_sets_and_shows_the_usage_pause() {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        std::fs::write(d.path().join("ai_cli.json"), r#"{"cli": "claude"}"#).unwrap();
        let url = "/ai-cli/usage-pause";
        assert_eq!(post(&st, url, "pause_above_percent=90").status, 403);
        assert_eq!(post(&st, url, "csrf_token=tok&pause_above_percent=90").status, 303);
        let cfg: Value =
            serde_json::from_str(&std::fs::read_to_string(d.path().join("ai_cli.json")).unwrap()).unwrap();
        assert_eq!(cfg, json!({"cli": "claude", "pause_above_percent": 90}));

        std::fs::write(
            d.path().join("quota_pause.json"),
            json!({"cli": "claude", "until": "2999-01-01T00:00:00+00:00",
                   "reason": "5-hour usage at 93% (pausing at 90%)"})
            .to_string(),
        )
        .unwrap();
        let page = st.registry.dispatch(&st, &UiRequest::get("/settings?tab=ai-cli")).unwrap().body_text();
        assert!(page.contains("<option value='90' selected>"), "{page}");
        assert!(page.contains("Scheduled runs are paused: 5-hour usage at 93% (pausing at 90%)"), "{page}");

        assert_eq!(post(&st, url, "csrf_token=tok&pause_above_percent=").status, 303);
        let cfg: Value =
            serde_json::from_str(&std::fs::read_to_string(d.path().join("ai_cli.json")).unwrap()).unwrap();
        assert_eq!(cfg, json!({"cli": "claude"}));
    }

    #[test]
    fn the_notifications_tab_sets_quiet_hours_and_shows_what_is_waiting() {
        use loopx_core::outbox::{Clock, Outbox, Outgoing, QuietHours};
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        let url = "/notifications/quiet-hours";
        assert_eq!(post(&st, url, "enabled=on&start=22:00&end=08:00").status, 403);
        assert_eq!(post(&st, url, "csrf_token=tok&enabled=on&start=21:30&end=07:00").status, 303);
        let path = loopx_core::outbox::settings_path(d.path());
        assert_eq!(loopx_core::outbox::load_quiet_hours(&path), QuietHours::parse("21:30", "07:00"));
        let page = || st.registry.dispatch(&st, &UiRequest::get("/settings?tab=notifications")).unwrap().body_text();
        let p = page();
        assert!(p.contains("name='enabled' checked") && p.contains("value='21:30'"), "{p}");
        assert!(p.contains("Nothing is waiting to be sent."), "{p}");

        assert_eq!(post(&st, url, "csrf_token=tok&enabled=on&start=09:00&end=09:00").status, 303);
        assert_eq!(loopx_core::outbox::load_quiet_hours(&path), QuietHours::parse("21:30", "07:00"));
        assert_eq!(post(&st, url, "csrf_token=tok&start=21:30&end=07:00").status, 303);
        assert_eq!(loopx_core::outbox::load_quiet_hours(&path), None);

        let outbox = Outbox { dir: d.path().join("outputs/outbox"), quiet: None, told: None };
        let then = Clock { utc: chrono::Utc::now() - chrono::Duration::days(2), local: chrono::Local::now().naive_local() };
        let msg = Outgoing::slack_text("hi", None, None).for_loop("inbox-triage-loop");
        let down = |_: &_, _: &[_], _: &str| Err(loopx_core::loop_notify::SendError::Http(503));
        outbox.deliver_at(msg, &down, then);
        outbox.tick_at(&down, Clock::now());
        let p = page();
        assert!(p.contains("inbox-triage-loop") && p.contains("not sent after 2 tries (HTTP 503)"), "{p}");
        assert_eq!(post(&st, "/notifications/outbox/clear", "csrf_token=tok").status, 303);
        assert!(outbox.records().is_empty());
    }

    #[test]
    fn the_ai_cli_tab_manages_the_claude_accounts_and_auto_switching() {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        std::fs::write(d.path().join("ai_cli.json"), r#"{"cli": "claude"}"#).unwrap();
        let cfg = || -> Value {
            serde_json::from_str(&std::fs::read_to_string(d.path().join("ai_cli.json")).unwrap()).unwrap()
        };
        // Every route is CSRF-checked.
        for url in ["/ai-cli/auto-switch", "/ai-cli/accounts/add", "/ai-cli/accounts/enable", "/ai-cli/accounts/primary", "/ai-cli/accounts/remove"] {
            assert_eq!(post(&st, url, "name=work&config_dir=%2Fa&enabled=on").status, 403, "{url}");
        }
        let add = "csrf_token=tok&name=work&config_dir=%7E%2F.claude-work";
        assert_eq!(post(&st, "/ai-cli/accounts/add", add).status, 303);
        assert_eq!(
            cfg()["claude_accounts"],
            json!([{"name": "work", "config_dir": "~/.claude-work"}])
        );
        assert_eq!(post(&st, "/ai-cli/auto-switch", "csrf_token=tok&enabled=on").status, 303);
        assert_eq!(cfg()["auto_switch_accounts"], json!(true));
        assert_eq!(post(&st, "/ai-cli/auto-switch", "csrf_token=tok").status, 303);
        assert!(cfg().get("auto_switch_accounts").is_none());
        assert_eq!(post(&st, "/ai-cli/accounts/primary", "csrf_token=tok&primary_account=work").status, 303);
        assert_eq!(cfg()["primary_account"], json!("work"));
        assert_eq!(post(&st, "/ai-cli/accounts/primary", "csrf_token=tok&primary_account=").status, 303);
        assert!(cfg().get("primary_account").is_none());
        assert_eq!(post(&st, "/ai-cli/accounts/enable", "csrf_token=tok&name=work").status, 303);
        assert_eq!(cfg()["claude_accounts"][0]["enabled"], json!(false));
        assert_eq!(post(&st, "/ai-cli/accounts/enable", "csrf_token=tok&name=work&enabled=on").status, 303);
        assert!(cfg()["claude_accounts"][0].get("enabled").is_none());
        assert_eq!(post(&st, "/ai-cli/accounts/remove", "csrf_token=tok&name=work").status, 303);
        assert!(cfg().get("claude_accounts").is_none());
    }

    #[test]
    fn the_ai_cli_tab_lists_the_claude_accounts_only_while_claude_is_selected() {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        let page = |st: &UiState| {
            st.registry.dispatch(st, &UiRequest::get("/settings?tab=ai-cli")).unwrap().body_text()
        };
        std::fs::write(d.path().join("ai_cli.json"), r#"{"cli": "claude"}"#).unwrap();
        let empty = page(&st);
        assert!(empty.contains("Claude accounts"), "{empty}");
        assert!(empty.contains("action='/ai-cli/accounts/add'"), "{empty}");
        // The built-in sign-in is listed without being added, and can't be removed.
        assert!(empty.contains("claude-acct-row is-builtin"), "{empty}");
        assert_eq!(empty.matches("class='claude-acct-badge'").count(), 1, "{empty}");
        assert!(empty.contains("<code>~/.claude</code>"), "{empty}");
        assert!(!empty.contains("action='/ai-cli/accounts/remove'"), "{empty}");
        assert!(!empty.contains("aria-label='Switch accounts automatically' checked"), "{empty}");

        std::fs::write(
            d.path().join("ai_cli.json"),
            r#"{"cli": "claude", "auto_switch_accounts": true,
                "primary_account": "a&b",
                "claude_accounts": [{"name": "a&b", "config_dir": "~/.claude-work"},
                                    {"name": "spare", "config_dir": "/spare", "enabled": false}]}"#,
        )
        .unwrap();
        let full = page(&st);
        assert!(full.contains("action='/ai-cli/auto-switch'"), "{full}");
        assert!(full.contains("aria-label='Switch accounts automatically' checked"), "{full}");
        assert!(full.contains("aria-label='Use a&amp;b' checked"), "{full}");
        assert!(!full.contains("aria-label='Use spare' checked"), "{full}");
        assert!(full.contains("a&amp;b") && full.contains("~/.claude-work"), "{full}");
        assert!(full.contains("action='/ai-cli/accounts/remove'"), "{full}");
        assert!(full.contains("action='/ai-cli/accounts/enable'"), "{full}");
        assert!(full.contains("action='/ai-cli/accounts/primary'"), "{full}");
        assert!(full.contains("<option value='a&amp;b' selected>a&amp;b</option>"), "{full}");
        assert!(!full.contains("<option value='spare'"), "an account that is off can't be chosen: {full}");
        assert_eq!(full.matches("class='md-switch'").count(), 3, "{full}");
        assert!(full.contains("claude-acct-row is-off"), "{full}");
        assert_eq!(full.matches("class='claude-acct-badge'").count(), 1, "only the start account: {full}");
        assert!(full.contains("claude-acct-row is-builtin"), "{full}");
        let builtin = full.split("claude-acct-row is-builtin").nth(1).unwrap();
        let builtin = &builtin[..builtin.find("</li>").unwrap()];
        assert!(!builtin.contains("class='claude-acct-badge'"), "{builtin}");

        std::fs::write(d.path().join("ai_cli.json"), r#"{"cli": "codex"}"#).unwrap();
        assert!(!page(&st).contains("action='/ai-cli/accounts/add'"));
    }

    #[test]
    fn the_ai_cli_tab_sets_how_much_runs_at_once() {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        let page = st.registry.dispatch(&st, &UiRequest::get("/settings?tab=ai-cli")).unwrap().body_text();
        assert!(page.contains("Running at once"), "{page}");
        assert!(page.contains("action='/ai-cli/concurrency'"), "{page}");
        // The defaults are shown before anything is saved.
        assert!(page.contains("name='max_parallel_issues' value='5'"), "{page}");
        assert!(page.contains("name='max_parallel_topics' value='2'"), "{page}");
        assert!(page.contains("name='max_parallel_loops' value='3'"), "{page}");

        let url = "/ai-cli/concurrency";
        let form = "max_parallel_issues=8&max_parallel_topics=1&max_parallel_loops=4";
        assert_eq!(post(&st, url, form).status, 403);
        assert_eq!(post(&st, url, &format!("csrf_token=tok&{form}")).status, 303);
        let path = d.path().join("concurrency.json");
        assert_eq!(
            loopx_core::concurrency_config::load(&path),
            loopx_core::concurrency_config::Limits { issues: 8, topics: 1, loops: 4 }
        );
        let page = st.registry.dispatch(&st, &UiRequest::get("/settings?tab=ai-cli")).unwrap().body_text();
        assert!(page.contains("name='max_parallel_issues' value='8'"), "{page}");

        // Out of range or not a number: refused, nothing changes.
        for bad in ["max_parallel_issues=0&max_parallel_topics=1&max_parallel_loops=4",
                    "max_parallel_issues=x&max_parallel_topics=1&max_parallel_loops=4"] {
            assert_eq!(post(&st, url, &format!("csrf_token=tok&{bad}")).status, 303);
        }
        assert_eq!(loopx_core::concurrency_config::load(&path).issues, 8);
    }

    #[test]
    fn the_ai_cli_tab_sets_how_orchestrations_run() {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        let get = || st.registry.dispatch(&st, &UiRequest::get("/settings?tab=ai-cli")).unwrap().body_text();
        let page = get();
        assert!(page.contains("action='/ai-cli/orchestration'"), "{page}");
        assert!(page.contains("name='ask_above_workers' value='3'"), "{page}");
        assert!(page.contains("name='worker_budget_usd' value='2'"), "{page}");

        let url = "/ai-cli/orchestration";
        let form = "ask_above_workers=4&ask_above_budget_usd=7.5&max_parallel_workers=2&worker_budget_usd=1.5&max_subtasks=8";
        assert_eq!(post(&st, url, form).status, 403);
        let path = d.path().join("orchestrate.json");
        assert!(!path.exists());
        assert_eq!(post(&st, url, &format!("csrf_token=tok&{form}")).status, 303);
        let saved = loopx_core::orchestrate::config::load(&path);
        assert_eq!((saved.ask_above_workers, saved.ask_above_budget_usd, saved.max_parallel_workers), (4, 7.5, 2));
        assert_eq!((saved.worker_budget_usd, saved.max_subtasks), (1.5, 8));
        assert!(get().contains("name='ask_above_budget_usd' value='7.5'"));

        for bad in ["ask_above_workers=4&ask_above_budget_usd=7.5&max_parallel_workers=0&worker_budget_usd=1.5&max_subtasks=8",
                    "ask_above_workers=4&ask_above_budget_usd=NaN&max_parallel_workers=2&worker_budget_usd=1.5&max_subtasks=8",
                    "ask_above_workers=x&ask_above_budget_usd=7.5&max_parallel_workers=2&worker_budget_usd=1.5&max_subtasks=8"] {
            assert_eq!(post(&st, url, &format!("csrf_token=tok&{bad}")).status, 303);
        }
        assert_eq!(loopx_core::orchestrate::config::load(&path).max_parallel_workers, 2);
    }

    #[test]
    fn a_loop_can_be_given_its_own_ai_account_folder() {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", None);
        std::fs::write(
            d.path().join("loops.json"),
            json!([{"name": "a-loop", "schedule": {"frequency": "daily", "hour": 9, "minute": 0}}]).to_string(),
        )
        .unwrap();
        let url = "/daemons/loops/a-loop/account";
        assert_eq!(post(&st, url, "ai_config_dir=%2Fsrv%2Fbot").status, 403, "needs CSRF");
        assert_eq!(post(&st, url, "csrf_token=tok&ai_config_dir=~%2F.claude-bot").status, 303);
        let loops: Value =
            serde_json::from_str(&std::fs::read_to_string(d.path().join("loops.json")).unwrap()).unwrap();
        assert_eq!(loops[0]["ai_config_dir"], "~/.claude-bot");

        let page = st.registry.dispatch(&st, &UiRequest::get("/settings?view=daemons")).unwrap().body_text();
        assert!(
            page.contains("action='/daemons/loops/a-loop/account'")
                && page.contains("name='ai_config_dir' class='precheck-input' value='~/.claude-bot'"),
            "{page}"
        );

        assert_eq!(post(&st, url, "csrf_token=tok&ai_config_dir=").status, 303);
        let loops: Value =
            serde_json::from_str(&std::fs::read_to_string(d.path().join("loops.json")).unwrap()).unwrap();
        assert!(loops[0].get("ai_config_dir").is_none());
    }
}

