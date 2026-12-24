//! General view: Appearance, Notifications, AI CLI, Instructions and Voice tabs.

use crate::ui::ai_cli;
use crate::ui::consts;
use crate::ui::i18n;
use crate::ui::pages::loops_common::{custom_select, flash_html, mask_secret};
use crate::ui::pyfmt;
use crate::ui::routes::UiCtx;
use crate::ui::template::{Scope, Template};
use loopx_core::settings_store as store;
use loopx_core::{account_switch, ai_cli_config, ai_cli_safety, outbox, slack_report};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn render(name: &str, scope: &Scope) -> String {
    Template::named(name)
        .render(scope)
        .unwrap_or_else(|e| panic!("{e}"))
}

const CLI_TTL_SECS: u64 = 3600;
static CLI_PROBING: AtomicBool = AtomicBool::new(false);

fn cli_flags_path(ctx: &UiCtx) -> PathBuf {
    ctx.state.home_dir.join("cli_status.json")
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Is `name` installed, as last recorded in `cli_status.json`? Never runs a shell
/// on the page's path: `None` means not checked yet. A missing or stale flag starts
/// one background probe, so the next page view sees the refreshed answer.
pub fn cli_available(ctx: &UiCtx, names: &[&str]) -> HashMap<String, Option<bool>> {
    if let Some(pinned) = &ctx.state.cli_pinned {
        return names
            .iter()
            .map(|n| (n.to_string(), Some(pinned.iter().any(|p| p == n))))
            .collect();
    }
    let path = cli_flags_path(ctx);
    let saved = store::read_object(&path);
    let now = now_secs();
    let mut stale = false;
    let flags = names
        .iter()
        .map(|n| {
            let entry = saved.get(*n).and_then(Value::as_object);
            let found = entry.and_then(|e| e.get("found")).and_then(Value::as_bool);
            let at = entry.and_then(|e| e.get("at")).and_then(Value::as_u64).unwrap_or(0);
            stale |= found.is_none() || now.saturating_sub(at) > CLI_TTL_SECS;
            (n.to_string(), found)
        })
        .collect();
    if stale {
        refresh_cli_flags(path, names.iter().map(|n| n.to_string()).collect());
    }
    flags
}

/// Resolve `names` in one interactive login shell on a background thread and write
/// the flags to `path`. A zshrc that takes seconds to load costs the page nothing.
fn refresh_cli_flags(path: PathBuf, names: Vec<String>) {
    if CLI_PROBING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let script: String = names
            .iter()
            .map(|n| format!("command -v {n} >/dev/null 2>&1 && echo FOUND:{n}; "))
            .collect();
        let mut cmd = std::process::Command::new("zsh");
        cmd.args(["-i", "-l", "-c", &script]);
        let out = loopx_core::proc::run(&mut cmd, None, Some(Duration::from_secs(10))).ok();
        let at = now_secs();
        let mut flags = Map::new();
        for n in &names {
            let found = out
                .as_ref()
                .is_some_and(|o| o.stdout.lines().any(|l| l.trim() == format!("FOUND:{n}")));
            flags.insert(n.clone(), serde_json::json!({"found": found, "at": at}));
        }
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&path, Value::Object(flags).to_string());
        CLI_PROBING.store(false, Ordering::SeqCst);
    });
}

fn notifications_panel(ctx: &UiCtx, csrf: &str) -> String {
    let slack = store::read_object(&store::slack_config_path(&ctx.state.user_home));
    let webhook = slack.get("webhook_url").map(loopx_core::loops_config::py_str).unwrap_or_default();
    let webhook_display = if webhook.is_empty() || slack.get("webhook_url").is_none_or(|v| !loopx_core::loops_config::py_truthy(v)) {
        pyfmt::escape(&ctx.t("(not set)"))
    } else {
        mask_secret(&store::display_secret(&webhook))
    };
    let saved = slack
        .get("block_templates")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let defaults = store::read_default_block_templates(&ctx.state.repo_root.join("docs").join("slack-templates"));
    let mut merged: Map<String, Value> = defaults.clone();
    for (k, v) in &saved {
        merged.insert(k.clone(), v.clone());
    }
    let default_only: Vec<Value> = defaults
        .keys()
        .filter(|k| !saved.contains_key(*k))
        .map(|k| Value::String(k.clone()))
        .collect();
    let js_safe = |v: &Value| loopx_core::pydumps::dumps(v).replace('<', "\\u003c");
    let key_options: String = store::BLOCK_TEMPLATE_NOTIFICATION_KEYS
        .iter()
        .map(|(key, label)| {
            format!(
                "<option value='{}'>{}</option>",
                pyfmt::escape(key),
                pyfmt::escape(&i18n::t(ctx.lang, label, &[]))
            )
        })
        .collect();
    let subtitle = ctx.tf(
        "Compose a Slack Block Kit template, optionally bind it to a real automation alert, and preview the JSON that will be sent. \
{token} in any text field is replaced with the real alert text when a bound template fires. \
Templates marked \"(default)\" ship with the app - pick one, preview or send a test message freely, \
and Save to make it your own (Delete is disabled until then).",
        &[("token", "<code>{{message}}</code>")],
    );
    let mut scope = Scope::new(ctx.lang);
    scope
        .var(
            "message_template_html",
            message_template_html(ctx, csrf, &slack) + &quiet_hours_html(ctx, csrf) + &outbox_html(ctx, csrf),
        )
        .var("webhook_display", webhook_display)
        .var("csrf_input", csrf)
        .var("bkb_subtitle", subtitle)
        .var("block_templates_json", js_safe(&Value::Object(merged)))
        .var("default_only_names_json", js_safe(&Value::Array(default_only)))
        .var("notification_key_options", key_options);
    render("settings_notifications_panel", &scope)
}

/// The run-report template picker: which `slack_report::Template` every loop's
/// Slack report uses, plus a button that posts a sample in it.
fn message_template_html(ctx: &UiCtx, csrf: &str, slack: &Value) -> String {
    let current = slack_report::selected_template(slack);
    let options: Vec<(String, String)> = slack_report::Template::ALL
        .iter()
        .map(|t| (t.id().to_string(), i18n::t(ctx.lang, t.label(), &[])))
        .collect();
    let descriptions: String = slack_report::Template::ALL
        .iter()
        .map(|t| {
            format!(
                "<li><strong>{}</strong> \u{2014} {}</li>",
                pyfmt::escape(&i18n::t(ctx.lang, t.label(), &[])),
                pyfmt::escape(&i18n::t(ctx.lang, t.description(), &[]))
            )
        })
        .collect();
    format!(
        "<h3>{heading}</h3>\n<p class='section-subtitle'>{subtitle}</p>\n<ul>{descriptions}</ul>\n\
<div class='template-picker-row'>\n\
<form method='post' action='/notifications/message-template' class='daemon-action-form single-field'>\n{csrf}\n{select}\n\
<button type='submit' class='btn btn-neutral'>{save}</button>\n</form>\n\
<form method='post' action='/notifications/message-template/test' class='daemon-action-form'>\n{csrf}\n\
<button type='submit' class='btn btn-neutral'>{sample}</button>\n</form>\n</div>",
        heading = pyfmt::escape(&ctx.t("Message template")),
        subtitle = pyfmt::escape(&ctx.t("How each automation's end-of-run report looks in Slack.")),
        select = custom_select("message_template", &options, Some(current.id()), None),
        save = pyfmt::escape(&ctx.t("Save")),
        sample = pyfmt::escape(&ctx.t("Send a sample report")),
    )
}

/// Quiet hours: when routine messages wait and go out together (`loopx_core::outbox`).
fn quiet_hours_html(ctx: &UiCtx, csrf: &str) -> String {
    let saved = outbox::load_quiet_hours(&outbox::settings_path(&ctx.state.home_dir));
    let time = |t: Option<chrono::NaiveTime>, default: &str| {
        t.map(|t| t.format("%H:%M").to_string()).unwrap_or_else(|| default.to_string())
    };
    format!(
        "<h3>{heading}</h3>\n<p class='section-subtitle'>{subtitle}</p>\n\
<form method='post' action='/notifications/quiet-hours' class='quiet-hours-form'>{csrf}\
<label class='md-checkbox quiet-hours-switch'><input type='checkbox' name='enabled'{checked}> {on}</label>\
<label class='quiet-hours-time'>{from}<input type='time' name='start' value='{start}' required></label>\
<label class='quiet-hours-time'>{until}<input type='time' name='end' value='{end}' required></label>\
<button type='submit' class='btn btn-neutral'>{save}</button></form>",
        heading = pyfmt::escape(&ctx.t("Quiet hours")),
        subtitle = pyfmt::escape(&ctx.t("Routine messages sent during these hours wait, then go out together as one message per channel when they end. Anything that needs you, such as an approval or an escalation, still goes out at once.")),
        checked = if saved.is_some() { " checked" } else { "" },
        on = pyfmt::escape(&ctx.t("On")),
        from = pyfmt::escape(&ctx.t("From")),
        until = pyfmt::escape(&ctx.t("Until")),
        start = time(saved.map(|q| q.start), "22:00"),
        end = time(saved.map(|q| q.end), "08:00"),
        save = pyfmt::escape(&ctx.t("Save")),
    )
}

/// What the outbox is still trying to send, and what it gave up on.
fn outbox_html(ctx: &UiCtx, csrf: &str) -> String {
    let summary = outbox::Outbox {
        dir: ctx.state.repo_root.join("outputs").join("outbox"),
        quiet: None,
        told: None,
    }
    .summary();
    let status = if summary.retrying == 0 && summary.held == 0 {
        ctx.t("Nothing is waiting to be sent.")
    } else {
        ctx.tf(
            "Waiting to be sent: {retrying} to retry, {held} held for quiet hours.",
            &[("retrying", &summary.retrying.to_string()), ("held", &summary.held.to_string())],
        )
    };
    let failed = if summary.failed.is_empty() {
        String::new()
    } else {
        let items: String = summary
            .failed
            .iter()
            .rev()
            .map(|r| {
                let when = r.created_at.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M");
                let source = r.message.loop_name.as_deref().unwrap_or(&r.message.target.account);
                format!(
                    "<li><span class='outbox-when'>{when}</span> {} \u{2014} {}</li>",
                    pyfmt::escape(source),
                    pyfmt::escape(&ctx.tf(
                        "not sent after {n} tries ({error})",
                        &[("n", &r.tries.to_string()), ("error", r.last_error.as_deref().unwrap_or("?"))]
                    ))
                )
            })
            .collect();
        format!(
            "<ul class='outbox-failed'>{items}</ul>\
<form method='post' action='/notifications/outbox/clear' class='outbox-clear-form'>{csrf}\
<button type='submit' class='btn btn-neutral'>{}</button></form>",
            pyfmt::escape(&ctx.t("Clear"))
        )
    };
    format!(
        "<h3>{}</h3>\n<p class='section-subtitle'>{}</p>{failed}",
        pyfmt::escape(&ctx.t("Waiting to send")),
        pyfmt::escape(&status),
    )
}

/// Whether `cli` is installed under any of its binary names; `None` until probed.
pub(crate) fn cli_found(flags: &HashMap<String, Option<bool>>, cli: &str) -> Option<bool> {
    let seen: Vec<Option<bool>> = ai_cli_config::binary_candidates(cli)
        .iter()
        .map(|b| flags.get(*b).copied().flatten())
        .collect();
    if seen.contains(&Some(true)) {
        Some(true)
    } else if seen.contains(&None) {
        None
    } else {
        Some(false)
    }
}

/// The inline warning for an unrestricted CLI, naming every feature it affects;
/// only the selected CLI's is visible, the picker's script reveals the others.
fn ai_cli_warning(ctx: &UiCtx, cli: &str, visible: bool) -> Option<String> {
    let mut features: Vec<String> = Vec::new();
    let mut texts: Vec<&str> = Vec::new();
    for site in ai_cli::SITES {
        if let Some(w) = ai_cli_safety::warning(cli, site) {
            features.push(ai_cli::feature_label(ctx.lang, site));
            if !texts.contains(&w) {
                texts.push(w);
            }
        }
    }
    if features.is_empty() {
        return None;
    }
    // Codex's chat text extends its general one: say it once.
    let longer = texts.clone();
    texts.retain(|w| !longer.iter().any(|o| o != w && o.contains(w)));
    let affected = ctx.tf(
        "{cli} runs without a tool allowlist in: {features}.",
        &[("cli", &ai_cli::display_name(cli)), ("features", &features.join(", "))],
    );
    let paragraphs: String = std::iter::once(affected)
        .chain(texts.iter().map(|w| ai_cli::warning_text(ctx.lang, w)))
        .map(|p| format!("<p>{}</p>", pyfmt::escape(&p)))
        .collect();
    Some(format!(
        "<div class='flash flash-warning' data-ai-cli-warning='{}'{}>{paragraphs}</div>",
        pyfmt::escape(cli),
        if visible { "" } else { " hidden" }
    ))
}

/// A program name the login-shell probe may look up: it goes into the probe's
/// script unquoted.
fn probe_safe(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
        && !name.starts_with('-')
}

/// Whether the `acp` agent's program is installed; `None` while unknown. A path
/// is checked directly, a plain name through the recorded PATH probe.
fn acp_found(command: &[String], flags: &HashMap<String, Option<bool>>) -> Option<bool> {
    let program = command.first()?;
    if program.contains('/') {
        Some(std::path::Path::new(program).is_file())
    } else if probe_safe(program) {
        flags.get(program.as_str()).copied().flatten()
    } else {
        None
    }
}

/// "ACP agent": the command the `acp` CLI starts.
fn acp_agent_form(ctx: &UiCtx, csrf: &str, command: &[String]) -> String {
    format!(
        "<h3>{}</h3><p class='section-subtitle'>{}</p>\
<form method='post' action='/ai-cli/acp-agent' class='daemon-action-form single-field'>{csrf}\
<input type='text' name='command' value='{}' placeholder='npx @agentclientprotocol/claude-agent-acp' aria-label='{}' spellcheck='false' autocomplete='off'>\
<button type='submit' class='btn btn-neutral'>{}</button></form>",
        pyfmt::escape(&ctx.t("ACP agent")),
        pyfmt::escape(&ctx.t("The command that starts an agent speaking the Agent Client Protocol. Automation runs start it in the run's folder and send it one prompt. Chat, Inbox Triage and plugins stay on Claude Code. Leave it empty to remove it.")),
        pyfmt::escape(&command.join(" ")),
        pyfmt::escape(&ctx.t("ACP agent command")),
        pyfmt::escape(&ctx.t("Save")),
    )
}

fn ai_cli_panel(ctx: &UiCtx, csrf: &str, current: &str) -> String {
    let acp_command = ai_cli_config::acp_agent_command(&ctx.state.ai_cli_config_path());
    let mut binaries: Vec<&str> = ai_cli_config::VALID_CLIS
        .iter()
        .flat_map(|cli| ai_cli_config::binary_candidates(cli).iter().copied())
        .collect();
    if let Some(program) = acp_command.first().filter(|p| probe_safe(p)) {
        binaries.push(program);
    }
    let flags = cli_available(ctx, &binaries);
    let found = |cli: &str| {
        if cli == "acp" {
            acp_found(&acp_command, &flags)
        } else {
            cli_found(&flags, cli)
        }
    };
    let label = |cli: &str| {
        let mut text = ai_cli::display_name(cli);
        if ai_cli_safety::experimental(cli) {
            text.push_str(&format!(" ({})", ctx.t("experimental")));
        }
        if cli == "acp" && acp_command.is_empty() {
            text.push_str(&format!(" ({})", ctx.t("not set up")));
            return text;
        }
        match found(cli) {
            Some(true) => text.push_str(&format!(" ({})", ctx.t("installed"))),
            Some(false) => text.push_str(&format!(" ({})", ctx.t("not found on PATH"))),
            None => {}
        }
        text
    };
    let labels: Vec<(String, String)> = ai_cli_config::VALID_CLIS
        .iter()
        .map(|cli| (cli.to_string(), label(cli)))
        .collect();
    let warnings: String = ai_cli_config::VALID_CLIS
        .iter()
        .filter_map(|cli| ai_cli_warning(ctx, cli, *cli == current))
        .collect();
    let select = custom_select("cli", &labels, Some(current), None);
    let current_label = scope_label(&labels, current);
    let mut scope = Scope::new(ctx.lang);
    scope
        .var("select_html", select)
        .var("csrf_input", csrf)
        .var("warnings_html", warnings)
        .var(
            "usage_pause_html",
            format!(
                "{}{}{}{}{}",
                usage_pause_form(ctx, csrf, current),
                fallback_form(ctx, csrf, current, &labels, &found),
                review_form(ctx, csrf, &labels, &found),
                concurrency_form(ctx, csrf),
                orchestration_form(ctx, csrf)
            ),
        );
    scope.set("html.escape(cli_labels[current_cli])", pyfmt::escape(&current_label));
    let mut panel = render("settings_ai_cli_panel", &scope);
    let stored_fallback = ai_cli_config::fallback_cli(&ctx.state.ai_cli_config_path());
    if current == "acp" || stored_fallback.as_deref() == Some("acp") || !acp_command.is_empty() {
        let form = acp_agent_form(ctx, csrf, &acp_command);
        match panel.rfind("</section>") {
            Some(end) => panel.insert_str(end, &form),
            None => panel.push_str(&form),
        }
    }
    let roster = super::usage_roster::card(ctx);
    let utility = utility_model_card(ctx, csrf);
    if current == "claude" {
        format!(
            "<div class='grid'>{panel}{}{roster}{}{utility}</div>",
            super::claude_account::card(ctx),
            claude_accounts_card(ctx, csrf)
        )
    } else {
        format!("<div class='grid'>{panel}{roster}{utility}</div>")
    }
}

/// "Utility model": an OpenAI-compatible endpoint for short text, so the
/// selected CLI's quota goes to the work itself. The key lives in the Keychain.
fn utility_model_card(ctx: &UiCtx, csrf: &str) -> String {
    use loopx_core::utility_model;
    let stored = utility_model::load(&ctx.state.ai_cli_config_path());
    let has_key = crate::ui::voice::secret_store(ctx.state)
        .get(utility_model::KEY_ACCOUNT)
        .ok()
        .flatten()
        .is_some();
    let state = match &stored {
        Some(m) => ctx.tf("Short text goes to {model}.", &[("model", &m.model)]),
        None => ctx.t("Not set up: short text goes to the selected AI CLI."),
    };
    let key_placeholder = if has_key {
        ctx.t("Saved; leave empty to keep")
    } else {
        ctx.t("Optional")
    };
    format!(
        "<section class='card utility-model'><div class='section-header'>{icon}<h2>{title}</h2></div>\
<p class='section-subtitle'>{subtitle}</p>\
<form method='post' action='/ai-cli/utility-model' class='utility-model-form'>{csrf}\
<label><span>{url_label}</span><input type='url' name='base_url' value='{url}' placeholder='http://localhost:11434/v1' spellcheck='false' autocomplete='off'></label>\
<label><span>{model_label}</span><input type='text' name='model' value='{model}' spellcheck='false' autocomplete='off'></label>\
<label><span>{key_label}</span><input type='password' name='api_key' placeholder='{key_placeholder}' autocomplete='off'></label>\
<button type='submit' class='btn btn-neutral'>{save}</button></form>\
<p class='utility-model-state'>{state}</p></section>",
        icon = consts::ds("_SECTION_ICON_AI_CLI"),
        title = pyfmt::escape(&ctx.t("Utility model")),
        subtitle = pyfmt::escape(&ctx.t("An OpenAI-compatible endpoint, such as a local model server, for short text: release summaries, merge request title rewrites and review memory. The selected AI CLI's quota then goes to the work itself, and it takes over whenever the endpoint fails. Use https, or http on localhost. Clear the URL to remove it.")),
        url_label = pyfmt::escape(&ctx.t("Endpoint URL")),
        url = pyfmt::escape(stored.as_ref().map_or("", |m| m.base_url.as_str())),
        model_label = pyfmt::escape(&ctx.t("Model")),
        model = pyfmt::escape(stored.as_ref().map_or("", |m| m.model.as_str())),
        key_label = pyfmt::escape(&ctx.t("API key")),
        key_placeholder = pyfmt::escape(&key_placeholder),
        save = pyfmt::escape(&ctx.t("Save")),
        state = pyfmt::escape(&state),
    )
}

/// "Claude accounts": the account runs start on, the extra signed-in accounts a
/// run can move to when the one it is on reaches its usage limit, and the
/// switch that turns that on.
fn claude_accounts_card(ctx: &UiCtx, csrf: &str) -> String {
    let config = ai_cli_config::load_config(&ctx.state.ai_cli_config_path());
    let on = config.get("auto_switch_accounts") == Some(&serde_json::Value::Bool(true));
    let start = account_switch::primary(&config);
    let badge = |on: bool| {
        if on {
            format!("<span class='claude-acct-badge'>{}</span>", pyfmt::escape(&ctx.t("In use")))
        } else {
            String::new()
        }
    };
    let builtin = format!(
        "<li class='claude-acct-row is-builtin'><div class='claude-acct-id'><strong>{name}{badge}</strong><code>~/.claude</code></div></li>",
        name = pyfmt::escape(&ctx.t("Default")),
        badge = badge(start.config_dir.is_none()),
    );
    let rows: String = config
        .get("claude_accounts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|a| {
            let text = |key: &str| a.get(key).and_then(Value::as_str).unwrap_or("");
            let name = pyfmt::escape(text("name"));
            let enabled = a.get("enabled") != Some(&Value::Bool(false));
            format!(
                "<li class='claude-acct-row{off}'><div class='claude-acct-id'><strong>{name}{badge}</strong><code>{dir}</code></div>\
<div class='claude-acct-actions'>\
<form method='post' action='/ai-cli/accounts/enable' class='claude-acct-toggle'>{csrf}\
<input type='hidden' name='name' value='{name}'>{switch}</form>\
<form method='post' action='/ai-cli/accounts/remove' class='claude-acct-remove'>{csrf}\
<input type='hidden' name='name' value='{name}'>\
<button type='submit' class='btn btn-neutral'>{remove}</button></form></div></li>",
                off = if enabled { "" } else { " is-off" },
                badge = badge(start.config_dir.is_some() && start.name == text("name")),
                dir = pyfmt::escape(text("config_dir")),
                switch = md_switch(&ctx.tf("Use {name}", &[("name", text("name"))]), enabled),
                remove = pyfmt::escape(&ctx.t("Remove")),
            )
        })
        .collect();
    let primary = config.get("primary_account").and_then(Value::as_str).map(String::from);
    let start_options: Vec<(String, String)> = account_switch::accounts(&config)
        .into_iter()
        .skip(1)
        .map(|a| (a.name.clone(), a.name))
        .collect();
    let list = format!("<ul class='claude-acct-list'>{builtin}{rows}</ul>");
    format!(
        "<section class='card claude-accts'><div class='section-header'>{icon}<h2>{title}</h2></div>\
<p class='section-subtitle'>{subtitle}</p>\
<div class='claude-acct-prefs'>\
<form method='post' action='/ai-cli/accounts/primary' class='claude-acct-pref' onchange='this.requestSubmit()'>{csrf}\
<span class='claude-acct-pref-label'>{start_label}</span>{start_select}</form>\
<form method='post' action='/ai-cli/auto-switch' class='claude-acct-pref'>{csrf}\
<span class='claude-acct-pref-label' aria-hidden='true'>{switch_label}</span>{switch}</form></div>\
<h3 class='claude-acct-heading'>{accounts}</h3>{list}\
<h3 class='claude-acct-heading'>{add_heading}</h3>\
<form method='post' action='/ai-cli/accounts/add' class='claude-acct-add'>{csrf}\
<label><span>{name}</span><input type='text' name='name' required></label>\
<label><span>{folder}</span><input type='text' name='config_dir' placeholder='~/.claude-work' required></label>\
<button type='submit' class='btn btn-neutral'>{add}</button></form></section>",
        icon = consts::ds("_SECTION_ICON_AI_CLI"),
        title = pyfmt::escape(&ctx.t("Claude accounts")),
        subtitle = pyfmt::escape(&ctx.t("When a run reaches its usage limit, continue it on another signed-in account instead of pausing, with a short note about where it stopped. An automation pinned to its own account never switches. Add each other account by the config folder you signed it in with (its CLAUDE_CONFIG_DIR); the folder needs a .credentials.json so its usage can be read.")),
        start_label = pyfmt::escape(&ctx.t("Runs start on")),
        start_select = custom_select("primary_account", &start_options, primary.as_deref(), Some(&ctx.t("Default"))),
        switch_label = pyfmt::escape(&ctx.t("Switch accounts automatically")),
        switch = md_switch(&ctx.t("Switch accounts automatically"), on),
        accounts = pyfmt::escape(&ctx.t("Signed-in accounts")),
        add_heading = pyfmt::escape(&ctx.t("Add an account")),
        name = pyfmt::escape(&ctx.t("Name")),
        folder = pyfmt::escape(&ctx.t("Config folder")),
        add = pyfmt::escape(&ctx.t("Add account")),
    )
}

/// An on/off switch that saves its form as soon as it is flipped; it posts
/// `enabled=on` only while on.
fn md_switch(label: &str, on: bool) -> String {
    format!(
        "<label class='md-switch'><input type='checkbox' role='switch' name='enabled' aria-label='{}'{} onchange='this.form.requestSubmit()'><span class='md-switch-track' aria-hidden='true'></span></label>",
        pyfmt::escape(label),
        if on { " checked" } else { "" },
    )
}

/// "Pause scheduled runs above N% of the subscription's usage", and the pause in
/// force, if any (see `loopx_core::quota`).
fn usage_pause_form(ctx: &UiCtx, csrf: &str, current: &str) -> String {
    use loopx_core::quota;
    let config = ai_cli_config::load_config(&ctx.state.ai_cli_config_path());
    let selected = quota::pause_threshold(&config).map(|p| (p as i64).to_string());
    let options: Vec<(String, String)> = quota::PAUSE_PERCENT_CHOICES
        .iter()
        .map(|p| (p.to_string(), ctx.tf("Above {n}% used", &[("n", &p.to_string())])))
        .collect();
    let select = custom_select("pause_above_percent", &options, selected.as_deref(), Some(&ctx.t("Off")));
    let paused = quota::active_pause(&ctx.state.quota_pause_path(), current, chrono::Utc::now())
        .map(|p| {
            let until = p.until.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string();
            format!(
                "<div class='flash flash-warning'>{}</div>",
                pyfmt::escape(&ctx.tf(
                    "Scheduled runs are paused: {reason}. They resume after {until}.",
                    &[("reason", &p.reason), ("until", &until)]
                ))
            )
        })
        .unwrap_or_default();
    format!(
        "<h3>{}</h3><p class='section-subtitle'>{}</p>{paused}\
<form method='post' action='/ai-cli/usage-pause' class='daemon-action-form single-field'>{csrf}{select}\
<button type='submit' class='btn btn-neutral'>{}</button></form>",
        pyfmt::escape(&ctx.t("Subscription usage")),
        pyfmt::escape(&ctx.t("Pause scheduled runs while your Claude or Codex subscription's usage is above this, and resume after it resets, so automations never use up the quota you need. A usage-limit error from any CLI also pauses them for an hour. Run now always runs.")),
        pyfmt::escape(&ctx.t("Save")),
    )
}

/// "Fallback CLI": where scheduled runs go while the selected CLI is out of
/// quota. Only installed CLIs are offered, plus the stored one so it can be
/// seen and turned off.
fn fallback_form(
    ctx: &UiCtx,
    csrf: &str,
    current: &str,
    labels: &[(String, String)],
    found: &dyn Fn(&str) -> Option<bool>,
) -> String {
    let stored = ai_cli_config::fallback_cli(&ctx.state.ai_cli_config_path());
    let options: Vec<(String, String)> = labels
        .iter()
        .filter(|(cli, _)| {
            cli != current && (found(cli) == Some(true) || stored.as_deref() == Some(cli))
        })
        .cloned()
        .collect();
    let select = custom_select("fallback_cli", &options, stored.as_deref(), Some(&ctx.t("Off")));
    format!(
        "<h3>{}</h3><p class='section-subtitle'>{}</p>\
<form method='post' action='/ai-cli/fallback' class='daemon-action-form single-field'>{csrf}{select}\
<button type='submit' class='btn btn-neutral'>{}</button></form>",
        pyfmt::escape(&ctx.t("Fallback CLI")),
        pyfmt::escape(&ctx.t("When the selected CLI is paused for its usage, scheduled runs use this one instead. A run that reaches the selected CLI's limit part way through is run again once on it, with a note on where it stopped; its worktrees are kept. Run now is unchanged.")),
        pyfmt::escape(&ctx.t("Save")),
    )
}

/// Which CLI reviews a fix before its merge request opens; another model family
/// than the coder's catches different mistakes.
fn review_form(ctx: &UiCtx, csrf: &str, labels: &[(String, String)], found: &dyn Fn(&str) -> Option<bool>) -> String {
    let path = ctx.state.ai_cli_config_path();
    let stored = ai_cli_config::load_config(&path).get("review_cli").and_then(|v| v.as_str()).map(str::to_owned);
    let options: Vec<(String, String)> =
        labels
            .iter()
            .filter(|(cli, _)| ai_cli_config::REVIEW_CLIS.contains(&cli.as_str()))
            .filter(|(cli, _)| found(cli) == Some(true) || stored.as_deref() == Some(cli))
            .cloned()
            .collect();
    let select = custom_select("review_cli", &options, stored.as_deref(), Some(&ctx.t("Same as the selected CLI")));
    format!(
        "<h3>{}</h3><p class='section-subtitle'>{}</p>\
<form method='post' action='/ai-cli/review' class='daemon-action-form single-field'>{csrf}{select}\
<button type='submit' class='btn btn-neutral'>{}</button></form>",
        pyfmt::escape(&ctx.t("Review with")),
        pyfmt::escape(&ctx.t("The read-only review of a fix before its merge request opens. A different model from the one that wrote the fix catches different mistakes. Only Claude Code and Codex can review without editing files.")),
        pyfmt::escape(&ctx.t("Save")),
    )
}

/// "Running at once": how many GitLab issues, topics and loops may run side by
/// side (see `loopx_core::concurrency_config`).
fn concurrency_form(ctx: &UiCtx, csrf: &str) -> String {
    use loopx_core::concurrency_config::{load, MAX, MIN};
    let limits = load(&ctx.state.concurrency_config_path());
    let field = |name: &str, label: String, value: usize| {
        format!(
            "<label>{}<input type='number' name='{name}' value='{value}' min='{MIN}' max='{MAX}' step='1' required></label>",
            pyfmt::escape(&label)
        )
    };
    format!(
        "<h3>{}</h3><p class='section-subtitle'>{}</p>\
<form method='post' action='/ai-cli/concurrency' class='daemon-action-form concurrency-form'>{csrf}{}{}{}\
<button type='submit' class='btn btn-neutral'>{}</button></form>",
        pyfmt::escape(&ctx.t("Running at once")),
        pyfmt::escape(&ctx.t("How many agents may work side by side. The same issue or topic never runs twice at once, and issues of a project without worktrees always take turns. 1 runs them one by one.")),
        field("max_parallel_issues", ctx.t("Issue automation"), limits.issues),
        field("max_parallel_topics", ctx.t("Topics"), limits.topics),
        field("max_parallel_loops", ctx.t("Automations"), limits.loops),
        pyfmt::escape(&ctx.t("Save")),
    )
}

/// Orchestration: when a plan waits for approval, how many workers run at once and
/// what each may spend (see `loopx_core::orchestrate::config`).
fn orchestration_form(ctx: &UiCtx, csrf: &str) -> String {
    let s = loopx_core::orchestrate::config::load(&ctx.state.home_dir.join("orchestrate.json"));
    let field = |name: &str, label: String, value: String, min: &str, max: &str, step: &str| {
        format!(
            "<label>{}<input type='number' name='{name}' value='{value}' min='{min}' max='{max}' step='{step}' required></label>",
            pyfmt::escape(&label)
        )
    };
    format!(
        "<h3>{}</h3><p class='section-subtitle'>{}</p>\
<form method='post' action='/ai-cli/orchestration' class='daemon-action-form concurrency-form'>{csrf}{}{}{}{}{}\
<button type='submit' class='btn btn-neutral'>{}</button></form>",
        pyfmt::escape(&ctx.t("Orchestration")),
        pyfmt::escape(&ctx.t("A large coding task is split into subtasks that worker agents build in parallel, each in its own worktree. A plan with more subtasks, or a higher total budget, than set here waits for your approval.")),
        field("ask_above_workers", ctx.t("Ask above subtasks"), s.ask_above_workers.to_string(), "0", "10", "1"),
        field("ask_above_budget_usd", ctx.t("Ask above total (USD)"), s.ask_above_budget_usd.to_string(), "0", "100", "0.5"),
        field("max_parallel_workers", ctx.t("Workers at once"), s.max_parallel_workers.to_string(), "1", "10", "1"),
        field("worker_budget_usd", ctx.t("Budget per agent (USD)"), s.worker_budget_usd.to_string(), "0.5", "20", "0.5"),
        field("max_subtasks", ctx.t("Most subtasks"), s.max_subtasks.to_string(), "1", "10", "1"),
        pyfmt::escape(&ctx.t("Save")),
    )
}

fn scope_label(labels: &[(String, String)], current: &str) -> String {
    labels
        .iter()
        .find(|(c, _)| c == current)
        .map(|(_, l)| l.clone())
        .unwrap_or_default()
}

/// The Appearance tab's font buttons. The label goes through the translator
/// (catalog misses fall back to the English text); `system-ui` is the generic
/// keyword and must stay unquoted, a quoted name would be a font *named* so.
fn font_buttons(lang: i18n::Lang) -> String {
    let fallback = consts::ds("_FALLBACK_FONT_STACK");
    consts::list("dashboard_server", "_FONT_CHOICES")
        .iter()
        .map(|c| {
            let (key, label, name) = (
                c[0].as_str().unwrap_or(""),
                c[1].as_str().unwrap_or(""),
                c[2].as_str().unwrap_or(""),
            );
            let family = if name == "system-ui" {
                name.to_string()
            } else {
                format!("'{name}'")
            };
            format!(
                "<button type='button' class='pref-segmented-option' data-font-choice=\"{key}\" \
style=\"font-family: {family}, {fallback}\">{}</button>",
                pyfmt::escape(&i18n::t(lang, label, &[]))
            )
        })
        .collect()
}

fn appearance_panel(ctx: &UiCtx) -> String {
    let mode_buttons: String = [("light", "Light"), ("dark", "Dark"), ("auto", "Auto")]
        .iter()
        .map(|(mode, label)| {
            format!(
                "<button type='button' class='pref-segmented-option' data-color-mode-choice=\"{mode}\">{}</button>",
                pyfmt::escape(&ctx.t(label))
            )
        })
        .collect();
    let swatches: String = consts::list("dashboard_server", "_ACCENT_CHOICES")
        .iter()
        .map(|c| {
            let (key, label, nav) = (
                c[0].as_str().unwrap_or(""),
                c[1].as_str().unwrap_or(""),
                c[2].as_str().unwrap_or(""),
            );
            format!(
                "<button type='button' class='pref-swatch' data-accent-choice=\"{key}\">\
<span class='pref-swatch-preview'>\
<span class='pref-swatch-preview-nav' style='background:{nav}'></span>\
<span class='pref-swatch-preview-content'></span>\
</span>{}</button>",
                pyfmt::escape(&i18n::t(ctx.lang, label, &[]))
            )
        })
        .collect();
    let fonts = font_buttons(ctx.lang);
    let refresh: String = [
        ("5", ctx.tf("{n}s", &[("n", "5")])),
        ("11", ctx.tf("{n}s", &[("n", "11")])),
        ("30", ctx.tf("{n}s", &[("n", "30")])),
        ("60", ctx.tf("{n} min", &[("n", "1")])),
        ("300", ctx.tf("{n} min", &[("n", "5")])),
    ]
    .iter()
    .map(|(secs, label)| {
        format!(
            "<button type='button' class='pref-segmented-option' data-refresh-choice=\"{secs}\">{}</button>",
            pyfmt::escape(label)
        )
    })
    .collect();
    let mut scope = Scope::new(ctx.lang);
    scope
        .var("mode_buttons", mode_buttons)
        .var("swatch_buttons", swatches)
        .var("font_buttons", fonts)
        .var("refresh_buttons", refresh);
    render("settings_appearance_panel", &scope)
}

fn instructions_panel(ctx: &UiCtx, csrf: &str, current_cli: &str) -> String {
    let text = store::read_custom_instructions(&ctx.state.home_dir.join("instructions.md"));
    let subtitle = ctx.tf(
        "Include specific instructions in {cli}'s system prompt whenever the automation runs. \
Saved to {path} - read at the start of every run, on top of everything already in {spec}. \
For one automation only, add a file under {per_loop} (gitlab-issue.md, topic-monitor.md or inbox-triage.md).",
        &[
            ("cli", &pyfmt::escape(&ai_cli::display_name(current_cli))),
            ("path", "<code>~/.loopx/instructions.md</code>"),
            ("spec", "<code>instructions/</code>"),
            ("per_loop", "<code>~/.loopx/instructions/</code>"),
        ],
    );
    let mut scope = Scope::new(ctx.lang);
    scope
        .var("instructions_subtitle", subtitle)
        .var("csrf_input", csrf)
        .var("current_text", text);
    render("settings_instructions_panel", &scope) + &learned_preferences_card(ctx, csrf)
}

/// The preferences you accepted from your review notes (`loopx_core::user_memory`).
fn learned_preferences_card(ctx: &UiCtx, csrf: &str) -> String {
    let paths = loopx_core::user_memory::Paths {
        home: ctx.state.home_dir.clone(),
        memory_root: ctx.state.home_dir.join("memory"),
        approvals_dir: ctx.state.repo_root.join("outputs").join("approvals"),
        events_dir: ctx.state.events_dir.clone(),
        loops_root: ctx.state.repo_root.join("outputs").join("loops"),
    };
    let accepted = loopx_core::user_memory::preferences(&paths).accepted;
    let list = if accepted.is_empty() {
        format!("<p class='muted'>{}</p>", pyfmt::escape(&ctx.t("None yet.")))
    } else {
        let items: String = accepted
            .iter()
            .map(|p| {
                format!(
                    "<li class='preference-item'><span>{}</span>\
<form method='post' action='/settings/preferences/forget' class='preference-forget-form'>{csrf}\
<input type='hidden' name='id' value='{}'><button type='submit' class='btn btn-neutral'>{}</button></form></li>",
                    pyfmt::escape(&p.text),
                    pyfmt::escape(&p.id),
                    pyfmt::escape(&ctx.t("Remove")),
                )
            })
            .collect();
        format!("<ul class='preference-list'>{items}</ul>")
    };
    format!(
        "<section class='card learned-preferences-card'><div class='section-header'><h2>{}</h2></div>\
<p class='section-subtitle'>{}</p>{list}</section>",
        pyfmt::escape(&ctx.t("Learned preferences")),
        ctx.tf(
            "Once a week LoopX reads your review notes and proposes lasting preferences under Needs you. The ones you accept are kept in {path} with your projects and a record of past runs, and the automations read it with your instructions.",
            &[("path", "<code>~/.loopx/you/you.md</code>")]
        ),
    )
}

const VOICE_ICON: &str = "<svg class='icon' aria-hidden='true'><use href='#i-mic'/></svg>";

pub fn body(ctx: &UiCtx, flash: Option<&str>, flash_ok: bool, tab: &str) -> String {
    let csrf = ctx.csrf_input();
    let current_cli = loopx_core::ai_cli_config::get_selected_cli(&ctx.state.ai_cli_config_path());
    let icon = |name: &str| consts::ds(name);
    let tabs: Vec<(&str, String, &str, String)> = vec![
        ("appearance", ctx.t("Appearance"), icon("_SECTION_ICON_PREFERENCES"), appearance_panel(ctx)),
        ("notifications", ctx.t("Notifications"), icon("_SECTION_ICON_SLACK"), notifications_panel(ctx, &csrf)),
        ("ai-cli", "AI CLI".to_string(), icon("_SECTION_ICON_AI_CLI"), ai_cli_panel(ctx, &csrf, &current_cli)),
        ("instructions", ctx.t("Instructions"), icon("_SECTION_ICON_INSTRUCTIONS"), instructions_panel(ctx, &csrf, &current_cli)),
        ("voice", ctx.t("Voice"), VOICE_ICON, super::voice::panel(ctx, &csrf)),
    ];
    let active = if tabs.iter().any(|t| t.0 == tab) { tab } else { "notifications" };
    let buttons: String = tabs
        .iter()
        .map(|(key, label, icon, _)| {
            let on = *key == active;
            format!(
                "<button type='button' class='tab-button{}' data-tab-target='{key}' role='tab' aria-selected='{}'>{icon}{}</button>",
                if on { " is-active" } else { "" },
                if on { "true" } else { "false" },
                pyfmt::escape(label)
            )
        })
        .collect();
    let panels: String = tabs
        .iter()
        .map(|(key, _, _, panel)| {
            format!(
                "<div data-tab-panel='{key}'{}>{panel}</div>",
                if *key == active { "" } else { " hidden" }
            )
        })
        .collect();
    let mut scope = Scope::new(ctx.lang);
    scope
        .var("flash_html", flash_html(flash, flash_ok))
        .var("tab_buttons", buttons)
        .var("tab_panels", panels);
    render("settings_general_body", &scope)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::i18n::Lang;

    #[test]
    fn font_labels_are_translated_and_system_previews_in_the_generic_stack() {
        let fr = font_buttons(Lang::Fr);
        assert!(fr.contains(">Système</button>"), "{fr}");
        assert!(fr.contains(">Roboto</button>"), "missing key falls back to English");
        assert!(fr.contains("font-family: system-ui, "), "{fr}");
        assert!(!fr.contains("'system-ui'"));
        assert!(font_buttons(Lang::En).contains(">System</button>"));
    }

    #[test]
    fn the_slack_card_offers_the_message_templates_with_the_saved_one_selected() {
        let dir = tempfile::tempdir().unwrap();
        let slack = dir.path().join(".slack").join("config.json");
        std::fs::create_dir_all(slack.parent().unwrap()).unwrap();
        std::fs::write(&slack, r#"{"message_template": "classic"}"#).unwrap();
        let state = crate::ui::UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
        let req = crate::ui::UiRequest::get("/settings?tab=notifications");
        let ctx = UiCtx::new(&state, &req);
        let html = notifications_panel(&ctx, "<csrf>");
        assert!(html.contains("<option value='classic' selected>Classic</option>"), "{html}");
        assert!(html.contains("<option value='report'>Report</option>"), "{html}");
        assert!(html.contains("action='/notifications/message-template'"));
        assert!(html.contains("action='/notifications/message-template/test'"));
        // The picker, Save and the sample button share one line.
        let row = html.split("<div class='template-picker-row'>").nth(1).expect("picker row");
        let row = row.split("</form>\n</div>").next().unwrap();
        assert!(row.contains("name='message_template'") && row.contains("/notifications/message-template/test"), "{row}");
    }

    /// The AI CLI panel with `cli` selected and only `on_path` binaries installed.
    fn ai_panel_for(cli: &str, on_path: &[&str]) -> String {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("ai_cli.json"), format!(r#"{{"cli": "{cli}"}}"#)).unwrap();
        let mut state = crate::ui::UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
        state.cli_pinned = Some(on_path.iter().map(|s| s.to_string()).collect());
        let req = crate::ui::UiRequest::get("/settings?tab=ai-cli");
        let ctx = UiCtx::new(&state, &req);
        let current = loopx_core::ai_cli_config::get_selected_cli(&state.ai_cli_config_path());
        ai_cli_panel(&ctx, "", &current)
    }

    fn option_label<'a>(html: &'a str, cli: &str) -> &'a str {
        let start = html.find(&format!("<option value='{cli}'")).unwrap_or_else(|| panic!("no {cli} option: {html}"));
        let rest = &html[start..];
        let open = rest.find('>').unwrap() + 1;
        &rest[open..rest.find("</option>").unwrap()]
    }

    #[test]
    fn the_picker_lists_every_cli_and_tags_the_newer_ones_experimental() {
        let html = ai_panel_for("claude", &["claude", "codex", "gemini", "kimi", "agent", "grok"]);
        let picker = &html[..html.find("/ai-cli/usage-pause").unwrap()];
        assert_eq!(picker.matches("<option value=").count(), 7, "{html}");
        assert_eq!(option_label(&html, "acp"), "ACP agent (experimental) (not set up)");
        for (cli, name, experimental) in [
            ("claude", "Claude Code", false),
            ("codex", "Codex CLI", false),
            ("gemini", "Gemini CLI", true),
            ("kimi", "Kimi CLI", true),
            ("cursor", "Cursor CLI", true),
            ("grok", "Grok CLI", true),
        ] {
            let label = option_label(&html, cli);
            assert!(label.starts_with(name), "{label}");
            assert_eq!(label.contains("experimental"), experimental, "{label}");
            assert!(label.contains("installed"), "{label}");
        }
    }

    #[test]
    fn the_acp_agent_form_shows_once_acp_is_chosen_and_its_program_is_probed() {
        assert!(!ai_panel_for("claude", &["claude"]).contains("/ai-cli/acp-agent"));
        let html = ai_panel_for("acp", &["claude"]);
        let form = &html[html.find("action='/ai-cli/acp-agent'").unwrap()..];
        assert!(form.contains("name='command' value=''"), "{form}");

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("ai_cli.json"),
            r#"{"cli": "claude", "acp_agent_command": ["my-agent", "--acp"]}"#,
        )
        .unwrap();
        let mut state = crate::ui::UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
        state.cli_pinned = Some(vec!["claude".into(), "my-agent".into()]);
        let req = crate::ui::UiRequest::get("/settings?tab=ai-cli");
        let html = ai_cli_panel(&UiCtx::new(&state, &req), "", "claude");
        assert_eq!(option_label(&html, "acp"), "ACP agent (experimental) (installed)");
        assert!(html.contains("name='command' value='my-agent --acp'"), "{html}");
    }

    #[test]
    fn only_plain_program_names_reach_the_shell_probe() {
        assert!(probe_safe("claude-agent-acp"));
        assert!(probe_safe("npx"));
        for bad in ["", "a;rm", "$(x)", "a b", "-x", "a|b", "`x`"] {
            assert!(!probe_safe(bad), "{bad}");
        }
        let flags = HashMap::new();
        assert_eq!(acp_found(&["a;b".to_string()], &flags), None);
        assert_eq!(acp_found(&["/nonexistent/agent".to_string()], &flags), Some(false));
    }

    #[test]
    fn the_picker_says_which_clis_are_not_on_path() {
        // Cursor counts as installed under either of its binary names.
        let html = ai_panel_for("claude", &["claude", "cursor-agent"]);
        for cli in ["codex", "gemini", "kimi"] {
            assert!(option_label(&html, cli).ends_with("(not found on PATH)"), "{html}");
        }
        assert!(option_label(&html, "cursor").ends_with("(installed)"), "{html}");
        assert!(option_label(&html, "claude").ends_with("(installed)"), "{html}");
    }

    #[test]
    fn an_unrestricted_selection_shows_its_warning_naming_the_affected_features() {
        let html = ai_panel_for("gemini", &["claude"]);
        let start = html
            .find("data-ai-cli-warning='gemini'>")
            .unwrap_or_else(|| panic!("no visible gemini warning: {html}"));
        let shown = &html[start..start + html[start..].find("</div>").unwrap()];
        assert!(shown.contains("full tool access"), "{shown}");
        for feature in ["Issue automation", "Topic Monitor", "Inbox Triage", "Dashboard chat"] {
            assert!(shown.contains(feature), "{feature}: {shown}");
        }
        // The other unrestricted CLIs' warnings are present but hidden, for the
        // picker's script to reveal; claude has none.
        for cli in ["codex", "kimi", "cursor"] {
            assert!(html.contains(&format!("data-ai-cli-warning='{cli}' hidden>")), "{cli}: {html}");
        }
        assert!(!html.contains("data-ai-cli-warning='claude'"), "{html}");
    }

    #[test]
    fn the_claude_account_card_shows_only_while_claude_is_selected() {
        let claude = ai_panel_for("claude", &["claude"]);
        assert!(claude.contains("data-claude-account"), "{claude}");
        assert!(claude.starts_with("<div class='grid'>"), "two cards stack in a grid: {claude}");
        for cli in ["codex", "gemini", "kimi", "cursor", "grok"] {
            let html = ai_panel_for(cli, &["claude"]);
            assert!(!html.contains("data-claude-account"), "{cli}: {html}");
        }
    }

    #[test]
    fn the_usage_roster_shows_whichever_cli_is_selected() {
        for cli in ["claude", "codex", "gemini"] {
            let html = ai_panel_for(cli, &["claude"]);
            assert!(html.contains("data-usage-roster"), "{cli}: {html}");
            assert!(html.starts_with("<div class='grid'>"), "{cli}: {html}");
        }
    }

    #[test]
    fn claude_shows_no_warning() {
        let html = ai_panel_for("claude", &["claude"]);
        for cli in loopx_core::ai_cli_config::VALID_CLIS {
            assert!(!html.contains(&format!("data-ai-cli-warning='{cli}'>")), "{cli}: {html}");
        }
        assert!(html.contains("data-ai-cli-warning='codex' hidden>"), "{html}");
    }

    #[test]
    fn the_codex_warning_is_translated_and_names_its_session_log() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("ai_cli.json"), r#"{"cli": "codex"}"#).unwrap();
        let state = crate::ui::UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
        let req = crate::ui::UiRequest::get("/settings").with_header("cookie", "loop_lang=fr");
        let ctx = UiCtx::new(&state, &req);
        let html = ai_cli_panel(&ctx, "", "codex");
        assert!(html.contains("~/.codex/sessions"), "{html}");
        assert!(!html.contains("Codex gives the model a shell"), "{html}");
        let en = ai_panel_for("codex", &["claude"]);
        assert_eq!(en.matches("Codex gives the model a shell").count(), 1, "{en}");
        assert!(en.contains("saving projects"), "{en}");
    }
}
