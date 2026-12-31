//! One registered loop's run, right now. Ports `run-loop-now.sh`: resolve the
//! registry entry, give the run an identity, log to the per-run dated log, record
//! `running`/`idle`/`failed` status, emit `run.started`/`run.failed`, and run the
//! loop's entry point (`loopx _entry ...`) under its timeout in a login shell so
//! the user's PATH and `claude` auth are available.

use crate::account_switch;
use crate::ai_cli_safety::{self, CallSite};
use crate::bots::routines;
use crate::config::default_config_path as projects_config_path;
use crate::events::EventFields;
use crate::issue_runner::{self, RunCtx};
use crate::runner_util::{append_unified_log, emit_best_effort, repo_root, unified_log_path};
use crate::{
    ai_cli_config, loop_scheduler, loops_config, quota, slack_report, status, topic_runner,
};
use chrono::{Local, Utc};
use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Exit code of a timed-out run, like GNU `timeout`.
pub const TIMEOUT_EXIT_CODE: i32 = 124;
/// Exit code of a scheduled run its precheck found nothing to do for (`EX_TEMPFAIL`).
pub const PRECHECK_SKIPPED_EXIT: i32 = 75;
/// A runner that exits [`PRECHECK_SKIPPED_EXIT`] is skipped only when its last
/// output line starts with this; otherwise the exit is a failure.
pub const SKIP_MARKER: &str = "loopx: skipped:";
/// Exit code of a scheduled run held back near the AI subscription's usage limit.
pub const QUOTA_PAUSED_EXIT: i32 = 76;
/// How long a loop's `schedule.precheck` command may take.
const PRECHECK_TIMEOUT_SECONDS: f64 = 60.0;

#[derive(Debug, Clone)]
pub struct RunLoopOpts {
    pub root: PathBuf,
    /// The binary re-invoked as `<exe> _entry <entry_point> <run_id> ...`.
    pub exe: String,
    /// Wrap the entry in `zsh -i -l -c` (the real thing); tests turn it off.
    pub login_shell: bool,
    /// `caffeinate`, run as `-s -w <our pid>` so the Mac does not sleep mid-run
    /// while on AC power (lid closed included); on battery, or when it gets too
    /// hot, it sleeps as usual.
    pub caffeinate: Option<PathBuf>,
    /// Reads the Claude subscription's usage windows before a scheduled run,
    /// when the user set a pause threshold.
    pub usage_probe: Option<quota::UsageProbe>,
    /// Reads one account's usage when a run that hit its limit looks for
    /// another account to continue on.
    pub account_usage: Option<AccountUsageProbe>,
    /// Reads Codex's usage windows from a `CODEX_HOME` before a scheduled run.
    pub codex_usage: Option<crate::codex_usage::CodexUsageProbe>,
    /// Whether a CLI is installed, before a run moves to it; `None` assumes so.
    pub cli_installed: Option<fn(&str) -> bool>,
}

/// A seam: tests pass canned usage per account.
pub type AccountUsageProbe = fn(&account_switch::Account) -> Result<Vec<quota::Window>, String>;

impl RunLoopOpts {
    pub fn real() -> Self {
        Self {
            root: repo_root(),
            exe: std::env::current_exe()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "loopx".to_string()),
            // `LOOPX_NO_LOGIN_SHELL=1` runs the entry directly (tests, CI).
            login_shell: std::env::var_os("LOOPX_NO_LOGIN_SHELL").is_none()
                && (Path::new("/bin/zsh").exists() || Path::new("/usr/bin/zsh").exists()),
            caffeinate: Some(PathBuf::from("/usr/bin/caffeinate")).filter(|p| p.exists()),
            usage_probe: Some(quota::live_claude_usage),
            account_usage: Some(account_switch::live_usage),
            codex_usage: Some(crate::codex_usage::live_codex_usage),
            cli_installed: Some(installed_on_path),
        }
    }
}

fn installed_on_path(cli: &str) -> bool {
    let path = std::env::var("PATH").unwrap_or_default();
    ai_cli_config::resolve_binary(cli, &|name| {
        crate::doctor::find_on_path(name, &path).is_some()
    })
    .is_some()
}

/// The CLI a run of `cli` may move to when `cli` is out of quota: the
/// configured fallback, when it is installed and not paused itself.
fn usable_fallback(opts: &RunLoopOpts, cli: &str) -> Option<String> {
    let fallback = ai_cli_config::fallback_cli(&ai_cli_config::default_config_path())?;
    let installed = opts.cli_installed.is_none_or(|f| f(&fallback));
    let paused = quota::active_pause(&quota::pause_path(), &fallback, Utc::now()).is_some();
    (fallback != cli && installed && !paused).then_some(fallback)
}

fn stamp() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// The registry fields a run needs.
struct Entry {
    entry_point: String,
    timeout_seconds: f64,
    log_suffix: String,
    emit_run_events: bool,
    precheck: Option<String>,
    /// The loop's own AI CLI account folder (`ai_config_dir`), `~` expanded.
    ai_config_dir: Option<PathBuf>,
}

/// `~/x` under `$HOME`; anything else as is.
fn expand_home(dir: &str) -> PathBuf {
    match (dir.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(dir),
    }
}

fn resolve_entry(loop_name: &str) -> Result<Entry, String> {
    let entry = loops_config::get_loop(loop_name, &loops_config::default_config_path(), None)
        .map_err(|e| e.to_string())?;
    let missing = |k: &str| format!("Loop '{loop_name}' is missing required registry field '{k}'");
    let entry_point = entry
        .get("entry_point")
        .ok_or_else(|| missing("entry_point"))
        .map(loops_config::py_str)?;
    let timeout_raw = entry
        .get("timeout_seconds")
        .ok_or_else(|| missing("timeout_seconds"))
        .map(loops_config::py_str)?;
    let timeout_seconds: f64 = timeout_raw.trim().parse().map_err(|_| {
        format!("Loop '{loop_name}' has a non-numeric timeout_seconds: {timeout_raw}")
    })?;
    Ok(Entry {
        entry_point,
        timeout_seconds,
        log_suffix: entry
            .get("log_suffix")
            .map_or(String::new(), loops_config::py_str),
        emit_run_events: entry
            .get("emit_run_events")
            .is_some_and(loops_config::py_truthy),
        precheck: entry
            .get("schedule")
            .and_then(|s| s.get("precheck"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(String::from),
        ai_config_dir: entry
            .get("ai_config_dir")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(expand_home),
    })
}

/// Which AI CLI call site a registry entry point runs.
fn call_site(entry_point: &str) -> CallSite {
    match entry_point {
        "bin.topic_monitor_runner" | "topic-loop" => CallSite::TopicMonitor,
        "bin.inbox_triage_runner" | "inbox-triage-loop" => CallSite::InboxTriage,
        other
            if other.starts_with(crate::custom_loops::ENTRY_PREFIX)
                || crate::loop_plugins::module_for_entry(other).is_some() =>
        {
            CallSite::Plugin
        }
        _ => CallSite::GitlabLoop,
    }
}

fn fresh_run_id() -> String {
    format!("run_{}", Utc::now().format("%Y%m%d_%H%M%S"))
}

/// The CLI a run really uses: a custom automation only runs on one that can be
/// held to its tool command.
fn cli_for(custom: bool, cli: &str) -> String {
    if custom {
        crate::loop_plugins::custom::custom_cli(cli).to_string()
    } else {
        cli.to_string()
    }
}

/// Whether the run already reported its own end to the loop's targets.
fn already_told(root: &Path, loop_name: &str, run_id: &str) -> bool {
    let path = root
        .join("outputs/loops")
        .join(loop_name)
        .join("last-run.json");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .is_some_and(|v| v["run_id"] == run_id && v.get("notified").is_some())
}

/// Tells the Bot whose routine `loop_name` is why its run failed, unless the run did.
/// A run the user stops never gets here: that ends this process too. `false` when it is
/// no Bot's routine.
fn tell_bot(root: &Path, loop_name: &str, run_id: &str, why: &str) -> bool {
    let bots = crate::bots::Bots {
        repo_root: root.to_path_buf(),
        ..crate::bots::Bots::live()
    };
    let store = crate::custom_loops::Store::live();
    crate::loop_plugins::custom::tell_failure(&bots, &store, loop_name, run_id, why)
}

/// The one Slack message for a loop run that failed outright.
pub fn failed_report(loop_name: &str, status: &str, detail: &str) -> slack_report::Report {
    slack_report::alert(
        &crate::loops_config::display_name(loop_name),
        slack_report::State::Failed,
        status,
        detail,
    )
}

/// Run `loop_name` to completion; the return value is the process exit code.
pub fn run_loop_now(opts: &RunLoopOpts, loop_name: &str, extra_args: &[String]) -> i32 {
    // `loopx run gitlab-loop` (the issue loop's old id) still runs it.
    let loop_name = crate::loops_config::canonical_loop_name(loop_name);
    let unified = unified_log_path(&opts.root);
    let entry = match resolve_entry(loop_name) {
        Ok(e) => e,
        Err(msg) => {
            // Before anything else that could fail, so a bad registry entry is
            // never a silent exit with nothing logged and no alert.
            append_unified_log(
                &format!(
                    "[{}] ---- {loop_name} ---- FAILED to resolve its loop registry entry: {msg} ----",
                    stamp()
                ),
                &unified,
            );
            let why = format!("Its loop registry entry could not be resolved: {msg}");
            if !tell_bot(&opts.root, loop_name, &fresh_run_id(), routines::FAILED) {
                slack_report::send(&failed_report(loop_name, "Could not start", &why), None);
            }
            return 1;
        }
    };

    // Only the scheduler's own runs are gated; "Run now" always runs.
    let scheduled = matches!(
        std::env::var("LOOPX_RUN_REASON").as_deref(),
        Ok("scheduled" | "catch-up" | "event")
    );
    // A loop on its own account has its own limits: the shared pause and usage
    // check are about the account runs start on.
    let own_account = entry.ai_config_dir.is_some();
    let custom = entry
        .entry_point
        .starts_with(crate::custom_loops::ENTRY_PREFIX);
    let selected = cli_for(custom, &ai_cli_config::selected_cli());
    let mut fallback: Option<String> = None;
    if scheduled && !own_account {
        if let Some(why) = quota_pause(opts, &selected) {
            match usable_fallback(opts, &selected).filter(|f| cli_for(custom, f) == *f) {
                Some(cli) => {
                    append_unified_log(
                        &format!(
                            "[{}] ---- {loop_name} ---- {selected} paused: {why}; running on the fallback CLI {cli} ----",
                            stamp()
                        ),
                        &unified,
                    );
                    fallback = Some(cli);
                }
                None => {
                    append_unified_log(
                        &format!("[{}] ---- {loop_name} ---- paused: {why} ----", stamp()),
                        &unified,
                    );
                    // Due again once the pause lifts, instead of losing today's slot.
                    loop_scheduler::forget_attempt(
                        loop_name,
                        &loop_scheduler::default_state_path(),
                    );
                    return QUOTA_PAUSED_EXIT;
                }
            }
        }
    }
    // The CLI the run is on now; it changes once when the run moves to the fallback.
    let ran_on = std::cell::RefCell::new(fallback.clone().unwrap_or_else(|| selected.clone()));
    if let Some(command) = entry.precheck.as_deref().filter(|_| scheduled) {
        if let Some(why) = failed_precheck(opts, command) {
            append_unified_log(
                &format!("[{}] ---- {loop_name} ---- skipped: {why} ----", stamp()),
                &unified,
            );
            return PRECHECK_SKIPPED_EXIT;
        }
    }
    // Until this function returns, except while the Mac is too hot.
    let _awake = opts.caffeinate.clone().map(|caffeinate| {
        let (name, log) = (loop_name.to_string(), unified.clone());
        crate::power::AwakeGuard::start(caffeinate, move |line| {
            append_unified_log(&format!("[{}] ---- {name} ---- {line} ----", stamp()), &log);
        })
    });

    let run_id = fresh_run_id();
    std::env::set_var("LOOP_RUN_ID", &run_id);
    let history = opts.root.join("outputs").join("history");
    let _ = std::fs::create_dir_all(&history);
    let _ = std::fs::create_dir_all(opts.root.join("outputs").join("topic-monitor"));
    let date_stamp = Local::now().format("%Y-%m-%d").to_string();
    let log_name = format!("{date_stamp}{}.log", entry.log_suffix);
    let log_path = history.join(&log_name);
    append_unified_log(
        &format!("[{}] ---- {loop_name} ---- run started ----", stamp()),
        &unified,
    );

    // Gemini, Kimi, Cursor and Codex run without a tool allowlist: say so once,
    // in the log and on the run-start event.
    let warning = ai_cli_safety::warning(&ran_on.borrow(), call_site(&entry.entry_point));
    if let Some(w) = warning {
        append_unified_log(&format!("[{}] WARNING: {w}", stamp()), &unified);
    }

    let status_path = loop_scheduler::status_path_for_loop(loop_name, Some(&opts.root));
    let previous = status::read_status(&status_path);
    // Where this run's output starts in the day's (shared) log.
    let log_start = std::cell::Cell::new(std::fs::metadata(&log_path).map_or(0, |m| m.len()));
    let events_dir = None::<&Path>;
    let alert = |report: &slack_report::Report| {
        if !custom {
            slack_report::send(report, None);
        } else if !already_told(&opts.root, loop_name, &run_id) {
            // Only where the user chose, and only when the run could not say so itself.
            crate::connectors_config::notify_loop_report(loop_name, report);
        }
    };
    let fail = |exit: i32| {
        if custom {
            let why = match exit {
                TIMEOUT_EXIT_CODE => routines::TIME_LIMIT,
                _ => routines::FAILED,
            };
            tell_bot(&opts.root, loop_name, &run_id, why);
        }
        let failures = repeated_failures(&previous, exit) + 1;
        let output = run_output(&log_path, log_start.get());
        if let Some(until) = (!own_account)
            .then(|| limit_pause(&output, &ran_on.borrow()))
            .flatten()
        {
            append_unified_log(
                &format!(
                    "[{}] ---- {loop_name} ---- run ended (exit {exit}): hit the AI CLI usage limit; scheduled runs paused until {until} ----",
                    stamp()
                ),
                &unified,
            );
            alert(&failed_report(
                loop_name,
                "Paused: AI CLI usage limit",
                &format!("Scheduled runs resume after {until}. \"Run now\" still works."),
            ));
            if scheduled {
                loop_scheduler::forget_attempt(loop_name, &loop_scheduler::default_state_path());
            }
        } else if failures > 1 {
            append_unified_log(
                &format!(
                    "[{}] ---- {loop_name} ---- run FAILED (exit {exit}): failed the same way {failures} runs in a row; Slack alert held back ----",
                    stamp()
                ),
                &unified,
            );
        } else {
            let (why, headline, detail) = if quota::sign_in_lapsed(&output) {
                let cli = ran_on.borrow().clone();
                (
                    ": the AI CLI is not signed in",
                    "Sign-in needed".to_string(),
                    format!(
                        "The AI CLI ({cli}) is not signed in or its sign-in expired. Open Terminal, run `{cli}` and sign in again; scheduled runs keep failing until then."
                    ),
                )
            } else {
                (
                    "",
                    format!("Failed (exit {exit})"),
                    format!("See outputs/history/{log_name} for the run's log."),
                )
            };
            append_unified_log(
                &format!(
                    "[{}] ---- {loop_name} ---- run FAILED (exit {exit}){why} ----",
                    stamp()
                ),
                &unified,
            );
            alert(&failed_report(loop_name, &headline, &detail));
        }
        let _ = status::write_status(
            &status_path,
            "failed",
            &[
                ("last_exit_code", json!(exit)),
                ("consecutive_failures", json!(failures)),
                ("last_log", json!(log_name)),
                ("last_log_offset", json!(log_start.get())),
            ],
        );
        if entry.emit_run_events {
            emit_best_effort(
                "run.failed",
                Some(&run_id),
                EventFields {
                    data: Some(json!({"exit_code": exit})),
                    ..Default::default()
                },
                events_dir,
            );
        }
        exit
    };

    if entry.emit_run_events {
        // "dashboard" when the extras carry a scoped single-issue run (the chat
        // tool's alias+issue_iid pair); otherwise a scheduled run.
        let trigger = if extra_args.len() == 2 {
            "dashboard"
        } else {
            "scheduled"
        };
        let mut data = json!({"trigger": trigger, "ai_cli": *ran_on.borrow()});
        if let Some(w) = warning {
            data["warning"] = json!(w);
        }
        if fallback.is_some() {
            data["fallback"] = json!(true);
        }
        emit_best_effort(
            "run.started",
            Some(&run_id),
            EventFields {
                data: Some(data),
                ..Default::default()
            },
            events_dir,
        );
    }

    // Our pid is also the run's process-group id (every caller launches us in a
    // new session), so the dashboard's Stop button can killpg() the whole tree
    // below us: this process, the login shell, the runner and the CLI.
    if let Err(e) = status::write_status(
        &status_path,
        "running",
        &[
            ("pid", json!(std::process::id())),
            // The dashboard shows what a run wrote so far.
            ("last_log", json!(log_name)),
            ("last_log_offset", json!(log_start.get())),
        ],
    ) {
        eprintln!("loopx: could not write status: {e}");
        return fail(1);
    }

    let log_file = match OpenOptions::new().create(true).append(true).open(&log_path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("loopx: cannot open {}: {e}", log_path.display());
            return fail(1);
        }
    };
    let mut args = vec![
        "_entry".to_string(),
        entry.entry_point.clone(),
        run_id.clone(),
    ];
    args.extend(extra_args.iter().cloned());
    // Set after the login shell's rc files, so a profile can't point the CLI
    // back at the default account.
    let cli = selected.clone();
    // Claude Code spawned anywhere below this run uses the account chosen here.
    let start = account_switch::primary(&ai_cli_config::load_config(
        &ai_cli_config::default_config_path(),
    ));
    let fixed = format!("{}=1", account_switch::ACCOUNT_FIXED_ENV);
    let start_env: Vec<String> = start
        .config_dir
        .iter()
        .map(|d| format!("CLAUDE_CONFIG_DIR={}", d.display()))
        .chain([fixed.clone()])
        .collect();
    let mut account = match (
        &entry.ai_config_dir,
        crate::agents::capabilities(&cli).config_dir_env,
    ) {
        (Some(dir), Some(var)) => vec![format!("{var}={}", dir.display()), fixed.clone()],
        (Some(_), None) => {
            append_unified_log(
                &format!("[{}] WARNING: {loop_name} has its own AI CLI account, but {cli} can't switch accounts; using its default one", stamp()),
                &unified,
            );
            start_env
        }
        _ => start_env,
    };
    let on_cli = |cli: &str| format!("{}={cli}", ai_cli_config::CLI_OVERRIDE_ENV);
    if let Some(cli) = &fallback {
        account.push(on_cli(cli));
    }
    // A run that hits its usage limit continues on another signed-in account,
    // at most once per account, with a handoff note instead of its old session;
    // then, once, on the fallback CLI.
    let mut switched: Vec<String> = Vec::new();
    let mut tried = vec![start];
    let exit = loop {
        if custom {
            // What an earlier attempt told its Bot says nothing about this one.
            crate::custom_loops::gate::clear_told(&opts.root, loop_name, &run_id);
        }
        let env_args = if switched.is_empty() {
            &account
        } else {
            &switched
        };
        let mut command = if opts.login_shell {
            let mut c = Command::new("zsh");
            c.args(["-i", "-l", "-c", "exec \"$@\"", "zsh", "/usr/bin/env"])
                .args(env_args)
                .arg(&opts.exe)
                .args(&args);
            c
        } else {
            let mut c = Command::new("/usr/bin/env");
            c.args(env_args).arg(&opts.exe).args(&args);
            c
        };
        command.current_dir(&opts.root);
        command.stdin(Stdio::null());
        match (log_file.try_clone(), log_file.try_clone()) {
            (Ok(out), Ok(err)) => {
                command.stdout(out).stderr(err);
            }
            _ => return fail(1),
        }
        let exit = match run_with_timeout(&mut command, entry.timeout_seconds) {
            Ok(code) => code,
            Err(e) => {
                eprintln!("loopx: could not start the loop: {e}");
                1
            }
        };
        if exit == 0 || own_account {
            break exit;
        }
        let output = run_output(&log_path, log_start.get());
        let limited = exit == QUOTA_PAUSED_EXIT || quota::limit_hit(&output);
        let next = (cli == "claude" && fallback.is_none())
            .then(|| switch_target(opts, limited, &tried))
            .flatten();
        let Some(next) = next else {
            let to = match (&fallback, limited) {
                (None, true) => {
                    usable_fallback(opts, &ran_on.borrow()).filter(|f| cli_for(custom, f) == *f)
                }
                _ => None,
            };
            let Some(to) = to else {
                break exit;
            };
            let from = ran_on.borrow().clone();
            let handoffs_dir = opts.root.join("outputs").join("handoffs").join(&run_id);
            let note_path = handoffs_dir.join(crate::cli_fallback::NOTE_FILE);
            let projects = crate::config::Config::load(&crate::config::default_config_path()).ok();
            let checkout = |alias: &str| {
                let project = projects.as_ref()?.project(alias).ok()?;
                project
                    .get("local_path")
                    .and_then(Value::as_str)
                    .filter(|p| !p.is_empty())
                    .map(PathBuf::from)
            };
            let note = crate::cli_fallback::handoff_note(&crate::cli_fallback::Handoff {
                loop_name,
                run_id: &run_id,
                from_cli: &from,
                to_cli: &to,
                log_tail: &output,
                log_path: &log_path,
                handoffs_dir: &handoffs_dir,
                checkout: &checkout,
            });
            let written = std::fs::create_dir_all(&handoffs_dir)
                .and_then(|_| std::fs::write(&note_path, note));
            if let Err(e) = written {
                eprintln!("loopx: could not write the fallback handoff note: {e}");
                break exit;
            }
            limit_pause(&output, &from);
            append_unified_log(
                &format!(
                    "[{}] ---- {loop_name} ---- {from} hit its usage limit; continuing on the fallback CLI {to} ----",
                    stamp()
                ),
                &unified,
            );
            if entry.emit_run_events {
                emit_best_effort(
                    "run.cli_switched",
                    Some(&run_id),
                    EventFields {
                        data: Some(json!({"from": from, "to": to, "reason": "usage_limit"})),
                        ..Default::default()
                    },
                    events_dir,
                );
            }
            log_start.set(std::fs::metadata(&log_path).map_or(0, |m| m.len()));
            switched = if switched.is_empty() {
                account.clone()
            } else {
                switched.clone()
            };
            switched.retain(|a| !a.starts_with("LOOPX_HANDOFF_NOTE="));
            switched.push(on_cli(&to));
            switched.push(format!("LOOPX_HANDOFF_NOTE={}", note_path.display()));
            *ran_on.borrow_mut() = to.clone();
            fallback = Some(to);
            continue;
        };
        let note_path = opts
            .root
            .join("outputs")
            .join("handoffs")
            .join(&run_id)
            .join(account_switch::NOTE_FILE);
        let from = tried.last().cloned().unwrap_or_else(|| tried[0].clone());
        let note = account_switch::handoff_note(&account_switch::Handoff {
            loop_name,
            run_id: &run_id,
            from: &from,
            to: &next,
            log_tail: &output,
            log_path: &log_path,
        });
        if let Some(dir) = note_path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&note_path, note) {
            eprintln!("loopx: could not write the account handoff note: {e}");
            break exit;
        }
        append_unified_log(
            &format!(
                "[{}] ---- {loop_name} ---- account `{}` hit its usage limit; continuing on `{}` ----",
                stamp(),
                from.name,
                next.name
            ),
            &unified,
        );
        log_start.set(std::fs::metadata(&log_path).map_or(0, |m| m.len()));
        switched = match &next.config_dir {
            Some(dir) => vec![format!("CLAUDE_CONFIG_DIR={}", dir.display())],
            None => vec!["-u".into(), "CLAUDE_CONFIG_DIR".into()],
        };
        switched.push(format!("LOOPX_HANDOFF_NOTE={}", note_path.display()));
        switched.push(fixed.clone());
        tried.push(next);
    };
    if exit == QUOTA_PAUSED_EXIT {
        // The runner already put its work off and said so; no account or CLI was left.
        let _ = status::write_status(&status_path, "idle", &[("last_exit_code", json!(exit))]);
        append_unified_log(
            &format!(
                "[{}] ---- {loop_name} ---- run ended: the AI CLI usage limit put work off until the next run ----",
                stamp()
            ),
            &unified,
        );
        return QUOTA_PAUSED_EXIT;
    }
    if exit == PRECHECK_SKIPPED_EXIT
        && !ends_with_skip_marker(&run_output(&log_path, log_start.get()))
    {
        // Never hand 75 on: the queue would record this failure as skipped.
        return match fail(exit) {
            PRECHECK_SKIPPED_EXIT => 1,
            code => code,
        };
    }
    if exit == PRECHECK_SKIPPED_EXIT {
        let _ = status::write_status(&status_path, "idle", &[("last_exit_code", json!(exit))]);
        append_unified_log(
            &format!(
                "[{}] ---- {loop_name} ---- skipped: nothing to do ----",
                stamp()
            ),
            &unified,
        );
        return PRECHECK_SKIPPED_EXIT;
    }
    if exit != 0 {
        return fail(exit);
    }
    let _ = status::write_status(&status_path, "idle", &[("last_exit_code", json!(0))]);
    append_unified_log(
        &format!(
            "[{}] ---- {loop_name} ---- run finished (exit 0) ----",
            stamp()
        ),
        &unified,
    );
    0
}

/// The account a run that just ended should continue on, when auto switching
/// is on, it was `limited` by its account's usage limit, and another
/// untried account has room under the pause threshold (90% when none is set).
fn switch_target(
    opts: &RunLoopOpts,
    limited: bool,
    tried: &[account_switch::Account],
) -> Option<account_switch::Account> {
    if !limited {
        return None;
    }
    let config = ai_cli_config::load_config(&ai_cli_config::default_config_path());
    account_switch::next_account(&config, tried, &opts.account_usage?)
}

/// "14:30" (local) for a pause's end.
fn local_hm(t: chrono::DateTime<Utc>) -> String {
    t.with_timezone(&Local).format("%H:%M").to_string()
}

/// Why a scheduled run should not start: an active pause for the selected CLI,
/// or (Claude, opted in) a usage window above the threshold, which starts one.
/// An unreadable usage check never holds a run back.
fn quota_pause(opts: &RunLoopOpts, cli: &str) -> Option<String> {
    let path = quota::pause_path();
    let now = Utc::now();
    if let Some(p) = quota::active_pause(&path, cli, now) {
        return Some(format!("{}, until {}", p.reason, local_hm(p.until)));
    }
    let config = ai_cli_config::load_config(&ai_cli_config::default_config_path());
    let threshold = quota::pause_threshold(&config)?;
    let usage = match cli {
        "claude" => {
            let start = account_switch::primary(&config);
            match start.config_dir {
                None => (opts.usage_probe?)(),
                Some(_) => (opts.account_usage?)(&start),
            }
        }
        "codex" => (opts.codex_usage?)(&crate::codex_usage::default_codex_home()),
        _ => return None,
    };
    let windows = match usage {
        Ok(w) => w,
        Err(e) => {
            eprintln!("loopx: usage check skipped: {e}");
            return None;
        }
    };
    let pause = quota::pause_for(
        cli,
        quota::over_threshold(&windows, threshold)?,
        threshold,
        now,
    );
    let _ = quota::write_pause(&path, &pause);
    Some(format!("{}, until {}", pause.reason, local_hm(pause.until)))
}

/// The line a runner prints last before exiting [`PRECHECK_SKIPPED_EXIT`].
pub fn skip_line(why: &str) -> String {
    format!("{SKIP_MARKER} {why}")
}

fn ends_with_skip_marker(output: &str) -> bool {
    output
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .is_some_and(|l| l.trim_start().starts_with(SKIP_MARKER))
}

/// The last 64 KB this run wrote to the day's log, from `start`.
fn run_output(log_path: &Path, start: u64) -> String {
    use std::io::{Read, Seek, SeekFrom};
    const TAIL: u64 = 64 * 1024;
    let read = || -> std::io::Result<Vec<u8>> {
        let mut f = std::fs::File::open(log_path)?;
        let len = f.metadata()?.len();
        f.seek(SeekFrom::Start(start.max(len.saturating_sub(TAIL))))?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        Ok(buf)
    };
    read().map_or_else(
        |_| String::new(),
        |b| String::from_utf8_lossy(&b).into_owned(),
    )
}

/// When this run's output says the AI CLI hit its usage limit: pause scheduled
/// runs for [`quota::DEFAULT_PAUSE_MINUTES`] and return when they resume.
fn limit_pause(output: &str, cli: &str) -> Option<String> {
    if !quota::limit_hit(output) {
        return None;
    }
    let pause = quota::Pause {
        cli: cli.to_string(),
        until: Utc::now() + chrono::Duration::minutes(quota::DEFAULT_PAUSE_MINUTES),
        reason: "the AI CLI reported its usage limit".into(),
    };
    let _ = quota::write_pause(&quota::pause_path(), &pause);
    Some(local_hm(pause.until))
}

/// How many runs in a row before this one failed with `exit`, from the status
/// the last run left: a repeat is counted rather than alerted again.
fn repeated_failures(previous: &Value, exit: i32) -> i64 {
    let same = previous.get("state").and_then(Value::as_str) == Some("failed")
        && previous.get("last_exit_code").and_then(Value::as_i64) == Some(i64::from(exit));
    if !same {
        return 0;
    }
    previous
        .get("consecutive_failures")
        .and_then(Value::as_i64)
        .unwrap_or(1)
}

/// Runs a loop's precheck in the checkout; `Some(reason)` when it says there is
/// nothing to do (any non-zero exit, a timeout, or a command that cannot start).
fn failed_precheck(opts: &RunLoopOpts, command: &str) -> Option<String> {
    let mut c = if opts.login_shell {
        let mut c = Command::new("zsh");
        c.args(["-l", "-c", command]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", command]);
        c
    };
    let out_path = opts
        .root
        .join("outputs")
        .join(format!(".precheck-{}.out", std::process::id()));
    let started = (|| {
        let _ = std::fs::create_dir_all(opts.root.join("outputs"));
        let out = std::fs::File::create(&out_path)?;
        c.current_dir(&opts.root)
            .stdin(Stdio::null())
            .stdout(out.try_clone()?)
            .stderr(out)
            // Its own group, so a timeout kills the precheck and not this run.
            .process_group(0)
            .spawn()
    })();
    let exit = match started {
        Ok(child) => wait_or_kill(child, PRECHECK_TIMEOUT_SECONDS),
        Err(e) => {
            let _ = std::fs::remove_file(&out_path);
            return Some(format!("its precheck could not start: {e}"));
        }
    };
    let tail = std::fs::read_to_string(&out_path).unwrap_or_default();
    let _ = std::fs::remove_file(&out_path);
    let tail = tail.trim();
    let tail: String = tail
        .char_indices()
        .rev()
        .nth(399)
        .map_or(tail, |(i, _)| &tail[i..])
        .to_string();
    match exit {
        Some(0) => None,
        Some(code) if tail.is_empty() => Some(format!("its precheck exited {code}")),
        Some(code) => Some(format!("its precheck exited {code}: {tail}")),
        None => Some(format!(
            "its precheck took longer than {PRECHECK_TIMEOUT_SECONDS}s"
        )),
    }
}

/// The child's exit code, or `None` after killing its group at the deadline.
fn wait_or_kill(mut child: std::process::Child, timeout_seconds: f64) -> Option<i32> {
    let deadline = Instant::now() + Duration::from_secs_f64(timeout_seconds);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(exit_code(status)),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                unsafe {
                    libc::killpg(child.id() as i32, libc::SIGKILL);
                }
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Wait for `command`, killing its whole process group after `timeout_seconds`
/// (exit 124). The child stays in our process group so a dashboard Stop
/// (`killpg` of our pid) reaches it too.
fn run_with_timeout(command: &mut Command, timeout_seconds: f64) -> std::io::Result<i32> {
    let mut child = command.spawn()?;
    let deadline = Instant::now() + Duration::from_secs_f64(timeout_seconds.max(0.0));
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(exit_code(status));
        }
        if Instant::now() >= deadline {
            terminate_tree(&mut child);
            return Ok(TIMEOUT_EXIT_CODE);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(unix)]
fn exit_code(status: std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}

#[cfg(not(unix))]
fn exit_code(status: std::process::ExitStatus) -> i32 {
    status.code().unwrap_or(1)
}

#[cfg(unix)]
fn terminate_tree(child: &mut std::process::Child) {
    // SIGTERM the whole group (the child, the CLI it started, ...). We are in
    // that group too, so ignore the signal ourselves first.
    unsafe {
        libc::signal(libc::SIGTERM, libc::SIG_IGN);
        libc::killpg(libc::getpgrp(), libc::SIGTERM);
    }
    let grace = Instant::now() + Duration::from_secs(10);
    while Instant::now() < grace {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(not(unix))]
fn terminate_tree(child: &mut std::process::Child) {
    let _ = child.kill();
    let _ = child.wait();
}

// ---- entry dispatch ---------------------------------------------------------

/// Registry entry points that run in this binary.
pub fn run_entry(entry_point: &str, argv: &[String]) -> i32 {
    let root = repo_root();
    crate::bundled::seed(&root);
    match entry_point {
        "bin.gitlab_loop_runner" | "issue-loop" => {
            let ctx = RunCtx::new(root);
            issue_runner::main(&ctx.clone(), argv, issue_runner::cli_invoker(ctx))
        }
        "bin.topic_monitor_runner" | "topic-loop" => {
            let ctx = topic_runner::TopicCtx {
                outbox: Some(crate::outbox::Outbox::at(&root)),
                ..topic_runner::TopicCtx::new(root)
            };
            topic_runner::main(&ctx.clone(), argv, topic_runner::cli_invoker(ctx))
        }
        "bin.inbox_triage_runner" | "inbox-triage-loop" => {
            crate::inbox_runner::main(&crate::inbox_runner::InboxCtx::new(root), argv, None)
        }
        "bin.mr_autofix" | "mr-autofix-loop" => crate::mr_autofix::main(argv),
        other => match crate::loop_plugins::custom::run_entry(other, argv)
            .or_else(|| crate::loop_plugins::run_entry(other, argv))
        {
            Some(code) => code,
            None => {
                eprintln!("loopx: entry point '{other}' has no runner in this binary");
                1
            }
        },
    }
}

/// Helper used by `loopx doctor`-style checks: which AI CLI the runs will use.
pub fn selected_cli_summary() -> Value {
    json!({
        "ai_cli": ai_cli_config::selected_cli(),
        "projects_config": projects_config_path().display().to_string(),
    })
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_failed_gitlab_run_is_titled_gitlab() {
        assert_eq!(failed_report("issue-loop", "Failed", "x").title, "Issues");
    }

    #[test]
    fn a_failed_run_is_a_failed_report() {
        let text =
            slack_report::plain_text(&failed_report("topic-loop", "Failed (exit 3)", "See log."));
        assert_eq!(
            text,
            "*Topic Monitor* :x: Failed (exit 3)\nSee log.\n\n_LoopX_"
        );
    }

    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Mutex;

    #[test]
    fn call_site_treats_the_topic_loop_alias_as_the_topic_monitor() {
        for ep in ["bin.topic_monitor_runner", "topic-loop"] {
            assert_eq!(call_site(ep), CallSite::TopicMonitor, "{ep}");
        }
        for ep in ["bin.gitlab_loop_runner", "issue-loop"] {
            assert_eq!(call_site(ep), CallSite::GitlabLoop, "{ep}");
        }
        for ep in ["bin.inbox_triage_runner", "inbox-triage-loop"] {
            assert_eq!(call_site(ep), CallSite::InboxTriage, "{ep}");
        }
        for ep in [
            "bin.loop_plugins.rss_watch",
            "meeting-prep-loop",
            "rss-watch-loop",
        ] {
            assert_eq!(call_site(ep), CallSite::Plugin, "{ep}");
        }
    }

    // The run mutates process-wide env (LOOP_RUN_ID, LOOP_ENGINEERING_HOME).
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn fake_exe(dir: &Path, body: &str) -> String {
        let p = dir.join("fake-loopx");
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p.display().to_string()
    }

    fn setup(dir: &Path, emit: bool, timeout: i64) {
        std::fs::write(
            dir.join("loops.json"),
            json!([{
                "name": "issue-loop", "entry_point": "bin.gitlab_loop_runner",
                "timeout_seconds": timeout, "log_suffix": "-x", "emit_run_events": emit,
                "enabled": true, "schedule": {"frequency": "daily", "hour": 1, "minute": 0}
            }])
            .to_string(),
        )
        .unwrap();
    }

    fn with_env<R>(dir: &Path, f: impl FnOnce() -> R) -> R {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("LOOP_ENGINEERING_HOME", dir);
        std::env::set_var("LOOP_EVENTS_DIR", dir.join("events"));
        std::env::set_var("HOME", dir);
        f()
    }

    fn opts(dir: &Path, exe: String) -> RunLoopOpts {
        RunLoopOpts {
            root: dir.to_path_buf(),
            exe,
            login_shell: false,
            caffeinate: None,
            usage_probe: None,
            account_usage: None,
            codex_usage: None,
            cli_installed: None,
        }
    }

    #[test]
    fn a_custom_run_is_checked_on_the_cli_it_really_uses() {
        assert_eq!(cli_for(true, "kimi"), "claude");
        assert_eq!(cli_for(true, "codex"), "codex");
        assert_eq!(cli_for(false, "kimi"), "kimi");
        let d = tempfile::tempdir().unwrap();
        setup_custom(d.path());
        std::fs::write(d.path().join("ai_cli.json"), r#"{"cli": "kimi"}"#).unwrap();
        let until = (Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
        std::fs::write(
            d.path().join("quota_pause.json"),
            json!({"cli": "claude", "until": until, "reason": "limit"}).to_string(),
        )
        .unwrap();
        let o = opts(d.path(), fake_exe(d.path(), "exit 0"));
        let code = with_env(d.path(), || {
            std::env::set_var("LOOPX_RUN_REASON", "scheduled");
            let code = run_loop_now(&o, "custom-a", &[]);
            std::env::remove_var("LOOPX_RUN_REASON");
            code
        });
        assert_eq!(code, QUOTA_PAUSED_EXIT);
    }

    fn setup_custom(dir: &Path) {
        std::fs::write(
            dir.join("loops.json"),
            json!([{"name": "custom-a", "label": "A", "entry_point": "custom:custom-a",
                "timeout_seconds": 30, "log_suffix": "-custom-a", "enabled": true,
                "custom": {"instructions": "x", "tools": ["mail.search"], "budget_usd": 1.0}}])
            .to_string(),
        )
        .unwrap();
    }

    #[test]
    fn a_failed_custom_run_is_told_once() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("outputs/loops/custom-a");
        std::fs::create_dir_all(&dir).unwrap();
        let last = dir.join("last-run.json");
        assert!(!already_told(d.path(), "custom-a", "run_2"));
        std::fs::write(&last, r#"{"run_id": "run_1", "notified": true}"#).unwrap();
        assert!(
            !already_told(d.path(), "custom-a", "run_2"),
            "an older run's report"
        );
        std::fs::write(&last, r#"{"run_id": "run_2", "notified": false}"#).unwrap();
        assert!(already_told(d.path(), "custom-a", "run_2"));
    }

    /// Runs `custom-a`, the routine of a Bot unless `bot` is off, on a child that
    /// does `body`; the exit code and what the conversation got.
    fn routine_run(bot: bool, body: &str) -> (i32, Vec<Value>) {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        setup_custom(dir);
        let clis = r#"{"cli": "claude", "fallback_cli": "codex"}"#;
        std::fs::write(dir.join("ai_cli.json"), clis).unwrap();
        let bots = crate::bots::Bots {
            home: dir.to_path_buf(),
            repo_root: dir.to_path_buf(),
        };
        let mia = crate::bots::BotDraft {
            name: "Mia".into(),
            job: "x".into(),
            tools: vec!["mail.search".into()],
            budget_usd: 1.0,
            office_id: None,
            color: None,
        };
        let mia = bots.create(&mia, Utc::now()).unwrap();
        let mut loops: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("loops.json")).unwrap())
                .unwrap();
        // Nowhere to send, so that no test can reach a real place.
        loops[0]["custom"]["off_reason"] = json!("no_target");
        if bot {
            loops[0]["custom"]["bot"] = json!(mia.id);
        }
        if body == "bad entry" {
            loops[0]["timeout_seconds"] = json!("soon");
        }
        std::fs::write(dir.join("loops.json"), loops.to_string()).unwrap();
        let exe = match body {
            "no exe" => dir.join("missing").display().to_string(),
            body => fake_exe(dir, body),
        };
        let code = with_env(dir, || run_loop_now(&opts(dir, exe), "custom-a", &[]));
        let told = crate::bots::conversation::store(&bots, &mia.id).read_messages();
        assert!(bot || !bots.output_dir(&mia.id).exists());
        (code, told)
    }

    #[test]
    fn a_routine_whose_process_dies_tells_its_bot_once() {
        for body in [
            "exit 3",
            "kill -9 $$",
            "kill -TERM $$",
            "no exe",
            // The runner's skip code without its skip line is a failure.
            "exit 75",
            "bad entry",
        ] {
            let (exit, told) = routine_run(true, body);
            assert_ne!(exit, 0, "{body}");
            assert_eq!(told.len(), 1, "{body}: {told:?}");
            let text = told[0]["text"].as_str().unwrap();
            assert!(text.contains("could not finish"), "{body}: {text}");
            assert_eq!(told[0]["tools"][0]["ok"], false);
        }
        for body in ["exit 3", "kill -9 $$"] {
            assert!(routine_run(false, body).1.is_empty());
        }
    }

    #[test]
    fn a_routine_that_told_its_bot_or_succeeded_is_not_told_again() {
        let told = "d=outputs/loops/custom-a/usage; mkdir -p $d; : > $d/$3.told; exit 1";
        for body in [told, "exit 0"] {
            assert_eq!(routine_run(true, body).1, Vec::<Value>::new(), "{body}");
        }
    }

    #[test]
    fn what_an_earlier_attempt_told_does_not_hide_a_later_one() {
        // On the first CLI it tells its Bot of the usage limit; then it runs again.
        let attempts = |then: &str| {
            format!(
                "d=outputs/loops/custom-a/usage\n\
                 if [ \"$LOOPX_AI_CLI\" != codex ]; then mkdir -p $d; : > $d/$3.told; \
                 echo 'Claude AI usage limit reached'; exit 1; fi\n\
                 {then}"
            )
        };
        let (code, told) = routine_run(true, &attempts("kill -9 $$"));
        assert_eq!((code, told.len()), (137, 1), "{told:?}");
        let (code, told) = routine_run(true, &attempts(": > $d/$3.told; exit 1"));
        assert_eq!((code, told.len()), (1, 0), "{told:?}");
        assert_eq!(routine_run(true, &attempts("exit 0")), (0, Vec::new()));
    }

    fn pause_file(dir: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(dir.join("quota_pause.json")).unwrap())
            .unwrap()
    }

    fn attempted(dir: &Path) -> bool {
        loop_scheduler::read_state(&dir.join("loop_scheduler_state.json"))
            .contains_key("issue-loop")
    }

    fn mark_attempted(dir: &Path) {
        std::fs::write(
            dir.join("loop_scheduler_state.json"),
            r#"{"issue-loop": {"last_attempted_date": "2026-10-31"}}"#,
        )
        .unwrap();
    }

    fn usage_93() -> Result<Vec<crate::quota::Window>, String> {
        Ok(vec![crate::quota::Window {
            label: "5-hour",
            used_percent: 93.0,
            resets_at: Some(Utc::now() + chrono::Duration::hours(2)),
        }])
    }

    fn usage_40() -> Result<Vec<crate::quota::Window>, String> {
        Ok(vec![crate::quota::Window {
            label: "5-hour",
            used_percent: 40.0,
            resets_at: None,
        }])
    }

    fn usage_unknown() -> Result<Vec<crate::quota::Window>, String> {
        Err("no Claude Code sign-in found".into())
    }

    fn use_account(dir: &Path, account: &str) {
        let mut loops: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("loops.json")).unwrap())
                .unwrap();
        loops[0]["ai_config_dir"] = json!(account);
        std::fs::write(dir.join("loops.json"), loops.to_string()).unwrap();
    }

    #[test]
    fn a_loop_on_its_own_account_runs_with_that_config_dir_and_skips_the_shared_pause() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), false, 30);
        use_account(d.path(), "~/.claude-bot");
        std::fs::write(
            d.path().join("ai_cli.json"),
            r#"{"cli": "claude", "pause_above_percent": 90}"#,
        )
        .unwrap();
        let seen = d.path().join("seen");
        let mut o = opts(
            d.path(),
            fake_exe(
                d.path(),
                &format!(
                    "echo \"$CLAUDE_CONFIG_DIR|$CODEX_HOME\" > {}",
                    seen.display()
                ),
            ),
        );
        // The shared usage check is about the default account: not this loop's.
        o.usage_probe = Some(usage_93);
        let code = with_env(d.path(), || {
            with_reason("scheduled", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, 0);
        assert_eq!(
            std::fs::read_to_string(&seen).unwrap().trim(),
            format!("{}|", d.path().join(".claude-bot").display())
        );
        assert!(!d.path().join("quota_pause.json").exists());

        // Codex reads its account from CODEX_HOME.
        std::fs::write(d.path().join("ai_cli.json"), r#"{"cli": "codex"}"#).unwrap();
        use_account(d.path(), "/srv/codex-bot");
        let code = with_env(d.path(), || {
            with_reason("manual", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, 0);
        // Only CODEX_HOME is ours to set; CLAUDE_CONFIG_DIR is whatever we inherited.
        let seen = std::fs::read_to_string(&seen).unwrap();
        assert!(seen.trim().ends_with("|/srv/codex-bot"), "{seen}");
    }

    fn usage_of_the_work_account(
        a: &account_switch::Account,
    ) -> Result<Vec<crate::quota::Window>, String> {
        assert!(
            a.config_dir.is_some(),
            "the full default account is never probed"
        );
        usage_40()
    }

    #[test]
    fn a_run_that_hits_the_limit_continues_on_the_next_account_with_a_handoff_note() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), false, 30);
        let work = d.path().join("work");
        std::fs::write(
            d.path().join("ai_cli.json"),
            format!(
                r#"{{"cli": "claude", "pause_above_percent": 90, "auto_switch_accounts": true,
                    "claude_accounts": [{{"name": "work", "config_dir": "{}"}}]}}"#,
                work.display()
            ),
        )
        .unwrap();
        let seen = d.path().join("seen");
        let mut o = opts(
            d.path(),
            fake_exe(
                d.path(),
                &format!(
                    "if [ -z \"$CLAUDE_CONFIG_DIR\" ]; then echo 'Claude AI usage limit reached'; exit 1; fi\n\
                     echo \"$CLAUDE_CONFIG_DIR|$LOOPX_HANDOFF_NOTE\" > {}",
                    seen.display()
                ),
            ),
        );
        o.account_usage = Some(usage_of_the_work_account);
        let code = with_env(d.path(), || {
            std::env::remove_var("CLAUDE_CONFIG_DIR");
            with_reason("scheduled", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, 0);
        let seen = std::fs::read_to_string(&seen).unwrap();
        let (dir, note) = seen.trim().split_once('|').unwrap();
        assert_eq!(dir, work.display().to_string());
        let note = std::fs::read_to_string(note).unwrap();
        assert!(note.contains("Account switch handoff"), "{note}");
        assert!(note.contains("usage limit reached"), "{note}");
        assert!(!d.path().join("quota_pause.json").exists());
    }

    fn usage_95(_: &account_switch::Account) -> Result<Vec<crate::quota::Window>, String> {
        Ok(vec![crate::quota::Window {
            label: "5-hour",
            used_percent: 95.0,
            resets_at: None,
        }])
    }

    fn switching_setup(d: &Path) -> PathBuf {
        setup(d, false, 30);
        let work = d.join("work");
        std::fs::write(
            d.join("ai_cli.json"),
            format!(
                r#"{{"cli": "claude", "auto_switch_accounts": true,
                    "claude_accounts": [{{"name": "work", "config_dir": "{}"}}]}}"#,
                work.display()
            ),
        )
        .unwrap();
        work
    }

    #[test]
    fn when_every_other_account_is_full_the_run_ends_and_pauses_as_before() {
        let d = tempfile::tempdir().unwrap();
        switching_setup(d.path());
        let mut o = opts(
            d.path(),
            fake_exe(d.path(), "echo 'Claude AI usage limit reached'; exit 1"),
        );
        o.account_usage = Some(usage_95);
        let code = with_env(d.path(), || {
            std::env::remove_var("CLAUDE_CONFIG_DIR");
            with_reason("scheduled", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, 1);
        assert!(d.path().join("quota_pause.json").exists());
        assert!(!d.path().join("outputs/handoffs").exists());
    }

    #[test]
    fn a_second_account_that_also_hits_the_limit_is_not_switched_back_to_or_retried() {
        let d = tempfile::tempdir().unwrap();
        switching_setup(d.path());
        let runs = d.path().join("runs");
        let mut o = opts(
            d.path(),
            fake_exe(
                d.path(),
                &format!(
                    "echo run >> {}; echo 'Claude AI usage limit reached'; exit 1",
                    runs.display()
                ),
            ),
        );
        o.account_usage = Some(usage_of_the_work_account);
        let code = with_env(d.path(), || {
            std::env::remove_var("CLAUDE_CONFIG_DIR");
            with_reason("scheduled", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, 1);
        // Once on the default account, once on `work`, then it stops.
        assert_eq!(std::fs::read_to_string(&runs).unwrap().lines().count(), 2);
        assert!(d.path().join("quota_pause.json").exists());
    }

    fn primary_setup(d: &Path) -> PathBuf {
        setup(d, false, 30);
        let work = d.join("work");
        std::fs::write(
            d.join("ai_cli.json"),
            format!(
                r#"{{"cli": "claude", "pause_above_percent": 90, "auto_switch_accounts": true,
                    "primary_account": "work",
                    "claude_accounts": [{{"name": "work", "config_dir": "{}"}}]}}"#,
                work.display()
            ),
        )
        .unwrap();
        work
    }

    fn usage_93_if_work(a: &account_switch::Account) -> Result<Vec<crate::quota::Window>, String> {
        if a.config_dir.is_some() {
            usage_93()
        } else {
            usage_40()
        }
    }

    #[test]
    fn a_run_starts_on_the_chosen_account_and_its_usage_gates_scheduled_runs() {
        let d = tempfile::tempdir().unwrap();
        let work = primary_setup(d.path());
        let seen = d.path().join("seen");
        let mut o = opts(
            d.path(),
            fake_exe(
                d.path(),
                &format!("echo \"$CLAUDE_CONFIG_DIR\" > {}", seen.display()),
            ),
        );
        o.usage_probe = Some(usage_40);
        o.account_usage = Some(usage_93_if_work);
        let code = with_env(d.path(), || {
            std::env::remove_var("CLAUDE_CONFIG_DIR");
            with_reason("scheduled", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(
            code, QUOTA_PAUSED_EXIT,
            "the default account's room doesn't count"
        );
        assert!(!seen.exists());

        std::fs::remove_file(d.path().join("quota_pause.json")).unwrap();
        let code = with_env(d.path(), || {
            std::env::remove_var("CLAUDE_CONFIG_DIR");
            with_reason("manual", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, 0);
        assert_eq!(
            std::fs::read_to_string(&seen).unwrap().trim(),
            work.display().to_string()
        );
    }

    #[test]
    fn a_run_on_the_chosen_account_that_hits_the_limit_continues_on_the_default_one() {
        let d = tempfile::tempdir().unwrap();
        let work = primary_setup(d.path());
        let seen = d.path().join("seen");
        let mut o = opts(
            d.path(),
            fake_exe(
                d.path(),
                &format!(
                    "if [ -n \"$CLAUDE_CONFIG_DIR\" ]; then echo 'Claude AI usage limit reached'; exit 1; fi\n\
                     echo \"default|$LOOPX_HANDOFF_NOTE\" > {}",
                    seen.display()
                ),
            ),
        );
        o.account_usage = Some(usage_93_if_work);
        let code = with_env(d.path(), || {
            std::env::set_var("CLAUDE_CONFIG_DIR", &work);
            let code = with_reason("manual", || run_loop_now(&o, "issue-loop", &[]));
            std::env::remove_var("CLAUDE_CONFIG_DIR");
            code
        });
        assert_eq!(code, 0);
        let seen = std::fs::read_to_string(&seen).unwrap();
        let note = seen.trim().strip_prefix("default|").unwrap();
        let note = std::fs::read_to_string(note).unwrap();
        assert!(note.contains("work") && note.contains("Default"), "{note}");
    }

    #[test]
    fn a_limit_hit_on_a_loops_own_account_does_not_pause_the_others() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), false, 30);
        use_account(d.path(), "/srv/claude-bot");
        std::fs::write(d.path().join("ai_cli.json"), r#"{"cli": "claude"}"#).unwrap();
        let o = opts(
            d.path(),
            fake_exe(d.path(), "echo 'Claude AI usage limit reached'; exit 1"),
        );
        let code = with_env(d.path(), || {
            with_reason("scheduled", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, 1);
        assert!(!d.path().join("quota_pause.json").exists());
    }

    #[test]
    fn event_reason_respects_the_quota_pause() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), true, 30);
        std::fs::write(
            d.path().join("ai_cli.json"),
            r#"{"cli": "claude", "pause_above_percent": 90}"#,
        )
        .unwrap();
        let marker = d.path().join("ran");
        let mut o = opts(
            d.path(),
            fake_exe(d.path(), &format!("touch {}", marker.display())),
        );
        o.usage_probe = Some(usage_93);
        let code = with_env(d.path(), || {
            with_reason("event", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, QUOTA_PAUSED_EXIT);
        assert!(!marker.exists(), "an event run waits for the reset too");
    }

    #[test]
    fn a_scheduled_run_over_the_usage_threshold_pauses_and_waits_for_the_reset() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), true, 30);
        std::fs::write(
            d.path().join("ai_cli.json"),
            r#"{"cli": "claude", "pause_above_percent": 90}"#,
        )
        .unwrap();
        mark_attempted(d.path());
        let marker = d.path().join("ran");
        let mut o = opts(
            d.path(),
            fake_exe(d.path(), &format!("touch {}", marker.display())),
        );
        o.usage_probe = Some(usage_93);
        let code = with_env(d.path(), || {
            with_reason("scheduled", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, QUOTA_PAUSED_EXIT);
        assert!(!marker.exists(), "the agent never started");
        let pause = pause_file(d.path());
        assert_eq!(pause["cli"], "claude");
        assert_eq!(pause["reason"], "5-hour usage at 93% (pausing at 90%)");
        assert!(
            !attempted(d.path()),
            "the slot runs again once the limit resets"
        );
        let unified = std::fs::read_to_string(d.path().join("logs/loop-engineering.log")).unwrap();
        assert!(
            unified.contains("paused: 5-hour usage at 93% (pausing at 90%), until"),
            "{unified}"
        );

        // The next scheduled run skips on the pause without asking again.
        o.usage_probe = Some(usage_40);
        let code = with_env(d.path(), || {
            with_reason("catch-up", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, QUOTA_PAUSED_EXIT);
        // "Run now" always runs.
        let code = with_env(d.path(), || {
            with_reason("manual", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, 0);
        assert!(marker.exists());
    }

    #[test]
    fn usage_under_the_threshold_unknown_or_switched_off_runs() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), false, 30);
        for (config, probe) in [
            (
                r#"{"cli": "claude", "pause_above_percent": 90}"#,
                usage_40 as quota::UsageProbe,
            ),
            (
                r#"{"cli": "claude", "pause_above_percent": 90}"#,
                usage_unknown,
            ),
            (r#"{"cli": "claude"}"#, usage_93),
            (r#"{"cli": "codex", "pause_above_percent": 90}"#, usage_93),
        ] {
            std::fs::write(d.path().join("ai_cli.json"), config).unwrap();
            let mut o = opts(d.path(), fake_exe(d.path(), "exit 0"));
            o.usage_probe = Some(probe);
            let code = with_env(d.path(), || {
                with_reason("scheduled", || run_loop_now(&o, "issue-loop", &[]))
            });
            assert_eq!(code, 0, "{config}");
            assert!(!d.path().join("quota_pause.json").exists(), "{config}");
        }
    }

    #[test]
    fn a_run_whose_cli_sign_in_lapsed_says_to_sign_in_again() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), false, 30);
        let exe = fake_exe(
            d.path(),
            "echo 'Invalid API key · Please run /login'; exit 1",
        );
        let code = with_env(d.path(), || {
            run_loop_now(&opts(d.path(), exe), "issue-loop", &[])
        });
        assert_eq!(code, 1);
        let unified = std::fs::read_to_string(d.path().join("logs/loop-engineering.log")).unwrap();
        assert!(
            unified.contains("run FAILED (exit 1): the AI CLI is not signed in"),
            "{unified}"
        );
        assert!(!d.path().join("quota_pause.json").exists());
    }

    #[test]
    fn a_run_that_hits_the_cli_usage_limit_pauses_scheduled_runs() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), false, 30);
        std::fs::write(d.path().join("ai_cli.json"), r#"{"cli": "codex"}"#).unwrap();
        mark_attempted(d.path());
        let exe = fake_exe(
            d.path(),
            "echo \"ERROR: You've hit your usage limit. Try again later.\"; exit 1",
        );
        let code = with_env(d.path(), || {
            with_reason("scheduled", || {
                run_loop_now(&opts(d.path(), exe), "issue-loop", &[])
            })
        });
        assert_eq!(code, 1);
        let pause = pause_file(d.path());
        assert_eq!(pause["cli"], "codex");
        assert_eq!(pause["reason"], "the AI CLI reported its usage limit");
        assert!(!attempted(d.path()));
        let unified = std::fs::read_to_string(d.path().join("logs/loop-engineering.log")).unwrap();
        assert!(
            unified.contains("hit the AI CLI usage limit; scheduled runs paused until"),
            "{unified}"
        );
        assert!(!unified.contains("run FAILED"), "{unified}");
    }

    fn setup_with_schedule(dir: &Path, schedule: Value) {
        std::fs::write(
            dir.join("loops.json"),
            json!([{
                "name": "issue-loop", "entry_point": "bin.gitlab_loop_runner",
                "timeout_seconds": 30, "log_suffix": "-x", "emit_run_events": true,
                "enabled": true, "schedule": schedule
            }])
            .to_string(),
        )
        .unwrap();
    }

    fn with_reason<R>(reason: &str, f: impl FnOnce() -> R) -> R {
        std::env::set_var("LOOPX_RUN_REASON", reason);
        let out = f();
        std::env::remove_var("LOOPX_RUN_REASON");
        out
    }

    #[test]
    fn a_failing_precheck_skips_a_scheduled_run_without_starting_the_agent() {
        let d = tempfile::tempdir().unwrap();
        setup_with_schedule(
            d.path(),
            json!({"frequency": "daily", "hour": 1, "minute": 0,
                   "precheck": "echo nothing to do; exit 1"}),
        );
        let marker = d.path().join("ran");
        let exe = fake_exe(d.path(), &format!("touch {}", marker.display()));
        let code = with_env(d.path(), || {
            with_reason("scheduled", || {
                run_loop_now(&opts(d.path(), exe), "issue-loop", &[])
            })
        });
        assert_eq!(code, PRECHECK_SKIPPED_EXIT);
        assert!(!marker.exists(), "the agent never started");
        let unified = std::fs::read_to_string(d.path().join("logs/loop-engineering.log")).unwrap();
        assert!(
            unified.contains("skipped: its precheck exited 1: nothing to do"),
            "{unified}"
        );
        assert!(
            !d.path().join("events").exists(),
            "no run.started/run.failed"
        );
        assert!(
            !d.path().join("outputs/status.json").exists(),
            "the last real run's status is left alone"
        );
    }

    #[test]
    fn a_passing_precheck_or_a_manual_run_goes_ahead() {
        let d = tempfile::tempdir().unwrap();
        for (precheck, reason) in [("true", "catch-up"), ("exit 1", "manual")] {
            setup_with_schedule(
                d.path(),
                json!({"frequency": "daily", "hour": 1, "minute": 0, "precheck": precheck}),
            );
            let marker = d.path().join(format!("ran-{reason}"));
            let exe = fake_exe(d.path(), &format!("touch {}", marker.display()));
            let code = with_env(d.path(), || {
                with_reason(reason, || {
                    run_loop_now(&opts(d.path(), exe), "issue-loop", &[])
                })
            });
            assert_eq!(code, 0, "{reason}");
            assert!(marker.exists(), "{reason}");
        }
    }

    #[test]
    fn the_run_keeps_the_mac_awake_until_it_exits() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), false, 30);
        let args_file = d.path().join("caffeinate-args");
        let caffeinate = d.path().join("caffeinate");
        std::fs::write(
            &caffeinate,
            format!("#!/bin/sh\necho \"$@\" > {}\n", args_file.display()),
        )
        .unwrap();
        std::fs::set_permissions(&caffeinate, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut o = opts(d.path(), fake_exe(d.path(), "sleep 0.3"));
        o.caffeinate = Some(caffeinate);
        assert_eq!(
            with_env(d.path(), || run_loop_now(&o, "issue-loop", &[])),
            0
        );
        let args = std::fs::read_to_string(&args_file).unwrap();
        assert_eq!(args.trim(), format!("-s -w {}", std::process::id()));
    }

    #[test]
    fn a_skip_line_is_recognised_only_as_the_last_line() {
        let line = skip_line("no pending events");
        assert!(ends_with_skip_marker(&format!("starting\n{line}\n\n")));
        assert!(!ends_with_skip_marker(&format!("{line}\npanicked\n")));
        assert!(!ends_with_skip_marker(""));
    }

    #[test]
    fn exit_75_without_the_skip_marker_is_a_failure() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), false, 30);
        let exe = fake_exe(
            d.path(),
            &format!(
                "echo '{SKIP_MARKER} early'; echo 'then it crashed'; exit {PRECHECK_SKIPPED_EXIT}"
            ),
        );
        let code = with_env(d.path(), || {
            run_loop_now(&opts(d.path(), exe), "issue-loop", &[])
        });
        assert_ne!(code, PRECHECK_SKIPPED_EXIT);
        assert_ne!(code, 0);
        let st = status::read_status(&d.path().join("outputs/status.json"));
        assert_eq!(st["state"], "failed", "{st}");
        let log = std::fs::read_to_string(d.path().join("logs/loop-engineering.log")).unwrap();
        assert!(log.contains("FAILED"), "{log}");
        assert!(!log.contains("skipped: nothing to do"), "{log}");
    }

    #[test]
    fn a_runner_that_finds_nothing_to_do_is_skipped_not_failed() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), false, 30);
        let exe = fake_exe(
            d.path(),
            &format!("echo '{SKIP_MARKER} no pending events'; exit {PRECHECK_SKIPPED_EXIT}"),
        );
        let code = with_env(d.path(), || {
            run_loop_now(&opts(d.path(), exe), "issue-loop", &[])
        });
        assert_eq!(code, PRECHECK_SKIPPED_EXIT);
        let st = status::read_status(&d.path().join("outputs/status.json"));
        assert_eq!(st["state"], "idle");
        assert!(
            st.get("consecutive_failures").is_none_or(|v| v.is_null()),
            "{st}"
        );
        let log = std::fs::read_to_string(d.path().join("logs/loop-engineering.log")).unwrap();
        assert!(log.contains("skipped: nothing to do"), "{log}");
        assert!(!log.contains("FAILED"), "{log}");
    }

    #[test]
    fn a_repeat_of_the_same_failure_is_counted_not_alerted_again() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), false, 30);
        let status_path = d.path().join("outputs/status.json");
        let run = |body: &str| {
            let exe = fake_exe(d.path(), body);
            with_env(d.path(), || {
                run_loop_now(&opts(d.path(), exe), "issue-loop", &[])
            })
        };
        let log = || std::fs::read_to_string(d.path().join("logs/loop-engineering.log")).unwrap();

        assert_eq!(run("exit 3"), 3);
        assert_eq!(status::read_status(&status_path)["consecutive_failures"], 1);
        assert!(!log().contains("Slack alert held back"));

        assert_eq!(run("exit 3"), 3);
        assert_eq!(status::read_status(&status_path)["consecutive_failures"], 2);
        assert!(
            log().contains("failed the same way 2 runs in a row; Slack alert held back"),
            "{}",
            log()
        );

        // A different failure is news again.
        assert_eq!(run("exit 4"), 4);
        assert_eq!(status::read_status(&status_path)["consecutive_failures"], 1);
        assert_eq!(log().matches("Slack alert held back").count(), 1);

        // A success resets the count.
        assert_eq!(run("exit 0"), 0);
        assert_eq!(run("exit 4"), 4);
        assert_eq!(status::read_status(&status_path)["consecutive_failures"], 1);
    }

    #[test]
    fn successful_run_records_status_logs_and_events() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), true, 30);
        let exe = fake_exe(d.path(), "echo \"args: $@\"; echo oops >&2");
        // The issue loop's old id still runs it, logged under the new one.
        let code = with_env(d.path(), || {
            run_loop_now(
                &opts(d.path(), exe),
                "gitlab-loop",
                &["web".into(), "7".into()],
            )
        });
        assert_eq!(code, 0);
        let st = status::read_status(&d.path().join("outputs/status.json"));
        assert_eq!(st["state"], "idle");
        assert_eq!(st["last_exit_code"], 0);
        let logs: Vec<_> = std::fs::read_dir(d.path().join("outputs/history"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(logs.len(), 1);
        assert!(logs[0]
            .file_name()
            .unwrap()
            .to_string_lossy()
            .ends_with("-x.log"));
        let log = std::fs::read_to_string(&logs[0]).unwrap();
        assert!(
            log.contains("args: _entry bin.gitlab_loop_runner run_"),
            "{log}"
        );
        assert!(log.contains(" web 7"));
        assert!(log.contains("oops"), "stderr goes to the same log");
        let unified = std::fs::read_to_string(d.path().join("logs/loop-engineering.log")).unwrap();
        assert!(unified.contains("---- issue-loop ---- run started ----"));
        assert!(unified.contains("run finished (exit 0)"));
        let events = std::fs::read_to_string(
            std::fs::read_dir(d.path().join("events"))
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path(),
        )
        .unwrap();
        assert!(events.contains("\"run.started\""));
        assert!(
            events.contains("\"trigger\": \"dashboard\""),
            "two extras = dashboard"
        );
        assert!(!events.contains("run.failed"));
    }

    #[test]
    fn unrestricted_cli_warns_in_the_log_and_run_started_event() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), true, 30);
        std::fs::write(d.path().join("ai_cli.json"), r#"{"cli": "gemini"}"#).unwrap();
        let exe = fake_exe(d.path(), "true");
        let code = with_env(d.path(), || {
            run_loop_now(&opts(d.path(), exe), "issue-loop", &[])
        });
        assert_eq!(code, 0);
        let unified = std::fs::read_to_string(d.path().join("logs/loop-engineering.log")).unwrap();
        let warning =
            crate::ai_cli_safety::warning("gemini", crate::ai_cli_safety::CallSite::GitlabLoop)
                .unwrap();
        assert_eq!(unified.matches(warning).count(), 1, "{unified}");
        let events = read_events(d.path());
        assert!(events.contains("\"warning\""), "{events}");
        assert!(events.contains(warning), "{events}");
    }

    #[test]
    fn restricted_cli_has_no_warning() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), true, 30);
        std::fs::write(d.path().join("ai_cli.json"), r#"{"cli": "claude"}"#).unwrap();
        let exe = fake_exe(d.path(), "true");
        with_env(d.path(), || {
            run_loop_now(&opts(d.path(), exe), "issue-loop", &[])
        });
        let unified = std::fs::read_to_string(d.path().join("logs/loop-engineering.log")).unwrap();
        assert!(!unified.contains("full tool access"), "{unified}");
        assert!(!read_events(d.path()).contains("\"warning\""));
    }

    fn not_installed(_: &str) -> bool {
        false
    }

    #[test]
    fn a_paused_scheduled_run_goes_to_the_fallback_cli() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), true, 30);
        std::fs::write(
            d.path().join("ai_cli.json"),
            r#"{"cli": "claude", "pause_above_percent": 90, "fallback_cli": "codex"}"#,
        )
        .unwrap();
        let seen = d.path().join("seen");
        let mut o = opts(
            d.path(),
            fake_exe(
                d.path(),
                &format!("echo \"$LOOPX_AI_CLI\" > {}", seen.display()),
            ),
        );
        o.usage_probe = Some(usage_93);
        let code = with_env(d.path(), || {
            with_reason("scheduled", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, 0);
        assert_eq!(std::fs::read_to_string(&seen).unwrap().trim(), "codex");
        assert_eq!(
            pause_file(d.path())["cli"],
            "claude",
            "the pause still holds claude"
        );
        let events = read_events(d.path());
        assert!(events.contains(r#""ai_cli": "codex""#), "{events}");
        assert!(events.contains(r#""fallback": true"#), "{events}");
        let unified = std::fs::read_to_string(d.path().join("logs/loop-engineering.log")).unwrap();
        assert!(
            unified.contains("running on the fallback CLI codex"),
            "{unified}"
        );

        // A fallback that is not installed leaves the run paused.
        o.cli_installed = Some(not_installed);
        let code = with_env(d.path(), || {
            with_reason("scheduled", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, QUOTA_PAUSED_EXIT);
    }

    #[test]
    fn a_runner_that_put_an_issue_off_for_the_limit_continues_on_the_fallback_cli() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), true, 30);
        std::fs::write(
            d.path().join("ai_cli.json"),
            r#"{"cli": "claude", "fallback_cli": "codex"}"#,
        )
        .unwrap();
        let seen = d.path().join("seen");
        let o = opts(
            d.path(),
            fake_exe(
                d.path(),
                &format!(
                    "if [ -z \"$LOOPX_AI_CLI\" ]; then echo 'deferred'; exit {QUOTA_PAUSED_EXIT}; fi\n\
                     echo \"$LOOPX_AI_CLI|$LOOPX_HANDOFF_NOTE\" > {}",
                    seen.display()
                ),
            ),
        );
        let code = with_env(d.path(), || {
            std::env::remove_var("LOOPX_AI_CLI");
            with_reason("manual", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, 0);
        let seen = std::fs::read_to_string(&seen).unwrap();
        let (cli, note) = seen.trim().split_once('|').unwrap();
        assert_eq!(cli, "codex");
        assert!(std::fs::read_to_string(note)
            .unwrap()
            .contains("AI CLI fallback handoff"));
    }

    #[test]
    fn a_runner_that_put_work_off_with_nowhere_to_go_is_paused_not_failed() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), true, 30);
        let o = opts(
            d.path(),
            fake_exe(
                d.path(),
                &format!("echo deferred; exit {QUOTA_PAUSED_EXIT}"),
            ),
        );
        let code = with_env(d.path(), || {
            with_reason("manual", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, QUOTA_PAUSED_EXIT);
        let unified = std::fs::read_to_string(unified_log_path(d.path())).unwrap();
        assert!(!unified.contains("run FAILED"), "{unified}");
    }

    #[test]
    fn a_run_that_hits_the_limit_continues_once_on_the_fallback_cli_with_a_handoff_note() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), true, 30);
        std::fs::write(
            d.path().join("ai_cli.json"),
            r#"{"cli": "claude", "fallback_cli": "codex"}"#,
        )
        .unwrap();
        let seen = d.path().join("seen");
        let o = opts(
            d.path(),
            fake_exe(
                d.path(),
                &format!(
                    "if [ -z \"$LOOPX_AI_CLI\" ]; then echo 'Claude AI usage limit reached'; exit 1; fi\n\
                     echo \"$LOOPX_AI_CLI|$LOOPX_HANDOFF_NOTE\" > {}",
                    seen.display()
                ),
            ),
        );
        let code = with_env(d.path(), || {
            std::env::remove_var("LOOPX_AI_CLI");
            with_reason("manual", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, 0);
        let seen = std::fs::read_to_string(&seen).unwrap();
        let (cli, note) = seen.trim().split_once('|').unwrap();
        assert_eq!(cli, "codex");
        let note = std::fs::read_to_string(note).unwrap();
        assert!(note.contains("AI CLI fallback handoff"), "{note}");
        assert!(note.contains("usage limit reached"), "{note}");
        assert_eq!(pause_file(d.path())["cli"], "claude");
        let events = read_events(d.path());
        assert!(events.contains("run.cli_switched"), "{events}");

        // The fallback hitting its limit too ends the run: one switch only.
        let calls = d.path().join("calls");
        let o = opts(
            d.path(),
            fake_exe(
                d.path(),
                &format!(
                    "echo x >> {}; echo 'usage limit reached'; exit 1",
                    calls.display()
                ),
            ),
        );
        let code = with_env(d.path(), || {
            with_reason("manual", || run_loop_now(&o, "issue-loop", &[]))
        });
        assert_eq!(code, 1);
        assert_eq!(std::fs::read_to_string(&calls).unwrap().lines().count(), 2);
    }

    fn read_events(dir: &Path) -> String {
        std::fs::read_to_string(
            std::fs::read_dir(dir.join("events"))
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path(),
        )
        .unwrap()
    }

    #[test]
    fn failing_run_is_marked_failed_and_alerted() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), true, 30);
        let exe = fake_exe(d.path(), "exit 3");
        let code = with_env(d.path(), || {
            run_loop_now(&opts(d.path(), exe), "issue-loop", &[])
        });
        assert_eq!(code, 3);
        let st = status::read_status(&d.path().join("outputs/status.json"));
        assert_eq!(st["state"], "failed");
        assert_eq!(st["last_exit_code"], 3);
        let last_log = st["last_log"].as_str().unwrap();
        assert!(
            last_log.ends_with("-x.log") && !last_log.contains('/'),
            "{st}"
        );
        assert_eq!(st["last_log_offset"], 0);
        let unified = std::fs::read_to_string(d.path().join("logs/loop-engineering.log")).unwrap();
        assert!(unified.contains("run FAILED (exit 3)"));
        let events = std::fs::read_to_string(
            std::fs::read_dir(d.path().join("events"))
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path(),
        )
        .unwrap();
        assert!(events.contains("\"run.failed\"") && events.contains("\"exit_code\": 3"));
        assert!(events.contains("\"trigger\": \"scheduled\""));
    }

    #[test]
    fn unknown_loop_fails_before_anything_else() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), false, 30);
        let code = with_env(d.path(), || {
            run_loop_now(&opts(d.path(), "/bin/true".into()), "no-such-loop", &[])
        });
        assert_eq!(code, 1);
        let unified = std::fs::read_to_string(d.path().join("logs/loop-engineering.log")).unwrap();
        assert!(unified.contains("FAILED to resolve its loop registry entry"));
        assert!(!d.path().join("outputs/status.json").exists());
    }

    #[test]
    fn run_events_are_skipped_when_the_loop_does_not_emit_them() {
        let d = tempfile::tempdir().unwrap();
        setup(d.path(), false, 30);
        let exe = fake_exe(d.path(), "exit 0");
        with_env(d.path(), || {
            run_loop_now(&opts(d.path(), exe), "issue-loop", &[])
        });
        assert!(!d.path().join("events").exists());
    }

    static CODEX_HOME_SEEN: Mutex<Option<PathBuf>> = Mutex::new(None);

    fn codex_92(home: &Path) -> Result<Vec<crate::quota::Window>, String> {
        *CODEX_HOME_SEEN.lock().unwrap() = Some(home.to_path_buf());
        Ok(vec![crate::quota::Window {
            label: "weekly",
            used_percent: 92.0,
            resets_at: Some("2099-01-01T00:00:00Z".parse().unwrap()),
        }])
    }

    fn codex_50(_: &Path) -> Result<Vec<crate::quota::Window>, String> {
        Ok(vec![crate::quota::Window {
            label: "weekly",
            used_percent: 50.0,
            resets_at: Some("2099-01-01T00:00:00Z".parse().unwrap()),
        }])
    }

    fn codex_unreadable(_: &Path) -> Result<Vec<crate::quota::Window>, String> {
        Err(crate::codex_usage::NO_USAGE.into())
    }

    fn codex_opts(dir: &Path, probe: crate::codex_usage::CodexUsageProbe) -> RunLoopOpts {
        std::fs::write(
            dir.join("ai_cli.json"),
            r#"{"cli": "codex", "pause_above_percent": 90}"#,
        )
        .unwrap();
        let mut o = opts(dir, "unused".into());
        o.codex_usage = Some(probe);
        o
    }

    #[test]
    fn codex_run_pauses_above_the_threshold() {
        let d = tempfile::tempdir().unwrap();
        let o = codex_opts(d.path(), codex_92);
        let why = with_env(d.path(), || quota_pause(&o, "codex"));
        assert!(why.is_some_and(|w| w.contains("weekly usage at 92%")));
        let pause = pause_file(d.path());
        assert_eq!(pause["cli"], "codex");
        assert_eq!(
            pause["until"]
                .as_str()
                .unwrap()
                .parse::<chrono::DateTime<Utc>>()
                .unwrap(),
            "2099-01-01T00:00:00Z"
                .parse::<chrono::DateTime<Utc>>()
                .unwrap()
        );
    }

    #[test]
    fn codex_run_below_the_threshold_runs() {
        let d = tempfile::tempdir().unwrap();
        let o = codex_opts(d.path(), codex_50);
        assert_eq!(with_env(d.path(), || quota_pause(&o, "codex")), None);
        assert!(!d.path().join("quota_pause.json").exists());
    }

    #[test]
    fn codex_probe_error_never_blocks() {
        let d = tempfile::tempdir().unwrap();
        let o = codex_opts(d.path(), codex_unreadable);
        assert_eq!(with_env(d.path(), || quota_pause(&o, "codex")), None);
    }

    #[test]
    fn codex_reads_the_codex_home_in_use() {
        let d = tempfile::tempdir().unwrap();
        let o = codex_opts(d.path(), codex_92);
        let seen = with_env(d.path(), || {
            let before = std::env::var_os("CODEX_HOME");
            std::env::set_var("CODEX_HOME", "/srv/codex-work");
            quota_pause(&o, "codex");
            let with_var = CODEX_HOME_SEEN.lock().unwrap().take();
            std::fs::remove_file(d.path().join("quota_pause.json")).unwrap();
            std::env::remove_var("CODEX_HOME");
            quota_pause(&o, "codex");
            let without = CODEX_HOME_SEEN.lock().unwrap().take();
            if let Some(v) = before {
                std::env::set_var("CODEX_HOME", v);
            }
            (with_var, without)
        });
        assert_eq!(seen.0, Some(PathBuf::from("/srv/codex-work")));
        assert_eq!(seen.1, Some(d.path().join(".codex")));
    }
}
