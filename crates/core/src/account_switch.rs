//! Moving a Claude Code run to another signed-in account when the one it is on
//! reaches its usage limit. Each extra account is its own `CLAUDE_CONFIG_DIR`;
//! runs start on the chosen account (`primary_account`), the default one (no
//! variable) unless another is chosen.

use crate::quota::Window;
use serde_json::Value;
use std::path::PathBuf;

/// A run's handoff note, in `outputs/handoffs/<run_id>`.
pub const NOTE_FILE: &str = "account-switch.md";

/// One signed-in Claude account on this machine.
#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub name: String,
    /// `CLAUDE_CONFIG_DIR`; `None` is the default account.
    pub config_dir: Option<PathBuf>,
}

/// The default account followed by `ai_cli.json`'s `claude_accounts`, minus
/// those turned off (`"enabled": false`).
pub fn accounts(ai_cli_config: &serde_json::Map<String, Value>) -> Vec<Account> {
    let text = |v: &Value, key: &str| {
        v.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    let mut out = vec![Account {
        name: "Default".into(),
        config_dir: None,
    }];
    let registered = ai_cli_config
        .get("claude_accounts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for entry in registered.filter(|e| e.get("enabled") != Some(&Value::Bool(false))) {
        if let (Some(name), Some(dir)) = (text(entry, "name"), text(entry, "config_dir")) {
            out.push(Account {
                name,
                config_dir: Some(expand_home(&dir)),
            });
        }
    }
    out
}

/// The account runs start on: `primary_account` while it is registered and
/// on, else the default one.
pub fn primary(ai_cli_config: &serde_json::Map<String, Value>) -> Account {
    let mut all = accounts(ai_cli_config);
    let wanted = ai_cli_config.get("primary_account").and_then(Value::as_str);
    match all
        .iter()
        .skip(1)
        .position(|a| Some(a.name.as_str()) == wanted)
    {
        Some(i) => all.swap_remove(i + 1),
        None => all.swap_remove(0),
    }
}

/// Set on a process whose Claude account its parent already chose (a pinned
/// loop, or a run moved to another account), so nothing below it re-applies
/// the start account.
pub const ACCOUNT_FIXED_ENV: &str = "LOOPX_CLAUDE_ACCOUNT_FIXED";

/// Gives `cmd` the start account's `CLAUDE_CONFIG_DIR`, unless its account is
/// already decided: by `cmd` itself, by this process's environment, or by a
/// parent that set [`ACCOUNT_FIXED_ENV`].
pub fn apply_start_account(cmd: &mut std::process::Command) {
    if cfg!(test) {
        return;
    }
    let path = crate::ai_cli_config::default_config_path();
    apply_start_account_with(
        cmd,
        &crate::ai_cli_config::load_config(&path),
        &|k: &str| std::env::var_os(k),
    );
}

fn apply_start_account_with(
    cmd: &mut std::process::Command,
    ai_cli_config: &serde_json::Map<String, Value>,
    process_env: &dyn Fn(&str) -> Option<std::ffi::OsString>,
) {
    let decided = [CONFIG_DIR_ENV, ACCOUNT_FIXED_ENV];
    if cmd.get_envs().any(|(k, _)| decided.iter().any(|d| k == *d))
        || decided.iter().any(|d| process_env(d).is_some())
    {
        return;
    }
    if let Some(dir) = primary(ai_cli_config).config_dir {
        cmd.env(CONFIG_DIR_ENV, dir);
    }
}

const CONFIG_DIR_ENV: &str = "CLAUDE_CONFIG_DIR";

/// Whether `dir` is `~/.claude`, the folder of the default account.
pub fn is_default_dir(dir: &str) -> bool {
    let dir = dir.trim().trim_end_matches('/');
    match std::env::var_os("HOME") {
        Some(home) => expand_home(dir) == PathBuf::from(home).join(".claude"),
        None => dir == "~/.claude",
    }
}

/// `~/x` under `$HOME`; anything else as is.
pub(crate) fn expand_home(dir: &str) -> PathBuf {
    match (dir.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(dir),
    }
}

/// The account with the most room left: every window under `threshold`, the
/// lowest fullest-window wins, ties go to the earlier one. An account whose
/// usage could not be read is skipped, since its room is unknown.
pub fn pick_next(
    candidates: &[(Account, Result<Vec<Window>, String>)],
    threshold: f64,
) -> Option<&Account> {
    let mut best: Option<(&Account, f64)> = None;
    for (account, usage) in candidates {
        let Ok(windows) = usage else { continue };
        let fullest = windows.iter().map(|w| w.used_percent).fold(0.0, f64::max);
        if fullest >= threshold || best.is_some_and(|(_, b)| fullest >= b) {
            continue;
        }
        best = Some((account, fullest));
    }
    best.map(|(a, _)| a)
}

/// The account to continue on after `tried` hit their limit: auto switching
/// is on and an untried account has room under the pause threshold (90% when
/// none is set).
pub fn next_account(
    ai_cli_config: &serde_json::Map<String, Value>,
    tried: &[Account],
    probe: &dyn Fn(&Account) -> Result<Vec<Window>, String>,
) -> Option<Account> {
    if ai_cli_config.get("auto_switch_accounts") != Some(&Value::Bool(true)) {
        return None;
    }
    let threshold = crate::quota::pause_threshold(ai_cli_config).unwrap_or(90.0);
    let candidates: Vec<_> = accounts(ai_cli_config)
        .into_iter()
        .filter(|a| !tried.contains(a))
        .map(|a| {
            let usage = probe(&a);
            (a, usage)
        })
        .collect();
    pick_next(&candidates, threshold).cloned()
}

/// The registered account whose folder is `config_dir` (`None`: the default).
pub fn account_for_dir(
    ai_cli_config: &serde_json::Map<String, Value>,
    config_dir: Option<&std::path::Path>,
) -> Account {
    accounts(ai_cli_config)
        .into_iter()
        .find(|a| a.config_dir.as_deref() == config_dir)
        .unwrap_or(Account {
            name: config_dir.map_or("Default".into(), |d| d.display().to_string()),
            config_dir: config_dir.map(std::path::Path::to_path_buf),
        })
}

/// The live usage probe for one account: the default account through Claude
/// Code's own sign-in, any other through the token in its config folder.
pub fn live_usage(account: &Account) -> Result<Vec<Window>, String> {
    match &account.config_dir {
        None => crate::quota::live_claude_usage(),
        Some(dir) => crate::quota::claude_usage_for_dir(
            &crate::connectors::http::UreqClient::default(),
            crate::quota::USAGE_URL,
            dir,
        ),
    }
}

/// What the new account's run is told about the run that hit the limit.
pub struct Handoff<'a> {
    pub loop_name: &'a str,
    pub run_id: &'a str,
    pub from: &'a Account,
    pub to: &'a Account,
    /// This run's log so far; only its tail is kept.
    pub log_tail: &'a str,
    /// The day's log file, for anything the tail cut off.
    pub log_path: &'a std::path::Path,
}

/// Lines of log tail a note carries, so reading it stays cheap.
const NOTE_LOG_LINES: usize = 60;

/// The note, built from what loopx already has on disk, so the account that is
/// out of room spends nothing writing it.
pub fn handoff_note(h: &Handoff) -> String {
    let lines: Vec<&str> = h.log_tail.lines().collect();
    let tail = lines[lines.len().saturating_sub(NOTE_LOG_LINES)..].join("\n");
    format!(
        "# Account switch handoff\n\n\
         Loop `{loop_name}`, run `{run_id}`. The run was on the Claude account `{from}`, which \
         reached its usage limit and stopped. You are the same run continuing on account `{to}`.\n\n\
         This is a fresh session with no memory of what happened. Before doing anything, check the \
         current state (the worktree and branch, open merge requests, comments already posted, \
         events already emitted) and continue from there. Do not redo work that is already \
         visible in that state, and do not repeat a comment or merge request that already exists.\n\n\
         ## Where the previous account stopped\n\n\
         The last {n} lines of its output (the full log is `{log}`):\n\n```\n{tail}\n```\n",
        loop_name = h.loop_name,
        run_id = h.run_id,
        from = h.from.name,
        to = h.to.name,
        n = lines.len().min(NOTE_LOG_LINES),
        log = h.log_path.display(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acct(name: &str) -> Account {
        Account {
            name: name.into(),
            config_dir: Some(PathBuf::from(format!("/a/{name}"))),
        }
    }

    fn win(label: &'static str, used: f64) -> Window {
        Window {
            label,
            used_percent: used,
            resets_at: None,
        }
    }

    #[test]
    fn picks_the_account_with_the_most_room_left() {
        let c = vec![
            (
                acct("a"),
                Ok(vec![win("5-hour", 60.0), win("weekly", 10.0)]),
            ),
            (
                acct("b"),
                Ok(vec![win("5-hour", 20.0), win("weekly", 30.0)]),
            ),
            (acct("c"), Ok(vec![win("5-hour", 85.0)])),
        ];
        // b's fullest window is 30%, a's is 60%, c's is 85%.
        assert_eq!(pick_next(&c, 90.0).unwrap().name, "b");
    }

    #[test]
    fn skips_accounts_at_the_threshold_or_with_unreadable_usage() {
        let c = vec![
            (acct("a"), Ok(vec![win("5-hour", 90.0)])),
            (acct("b"), Err("no sign-in".into())),
            (acct("c"), Ok(vec![win("weekly", 95.0)])),
        ];
        assert!(pick_next(&c, 90.0).is_none());
    }

    #[test]
    fn a_tie_goes_to_the_earlier_account() {
        let c = vec![
            (acct("a"), Ok(vec![win("5-hour", 40.0)])),
            (acct("b"), Ok(vec![win("5-hour", 40.0)])),
        ];
        assert_eq!(pick_next(&c, 90.0).unwrap().name, "a");
    }

    #[test]
    fn accounts_lists_the_default_first_then_the_registered_ones() {
        let cfg = serde_json::json!({"claude_accounts": [
            {"name": "work", "config_dir": "/w"},
            {"name": "", "config_dir": "/skipped"},
            {"name": "no dir"}
        ]});
        let got = accounts(cfg.as_object().unwrap());
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].config_dir, None);
        assert_eq!(got[1].name, "work");
        assert_eq!(got[1].config_dir, Some(PathBuf::from("/w")));
    }

    #[test]
    fn runs_start_on_the_chosen_account_while_it_is_on_and_on_the_default_otherwise() {
        let cfg = |extra: serde_json::Value| {
            let mut c = serde_json::json!({"claude_accounts": [
                {"name": "work", "config_dir": "/w"},
                {"name": "off", "config_dir": "/o", "enabled": false}
            ]});
            c.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            c
        };
        let start = |c: serde_json::Value| primary(c.as_object().unwrap()).name;
        assert_eq!(start(cfg(serde_json::json!({}))), "Default");
        assert_eq!(
            start(cfg(serde_json::json!({"primary_account": "work"}))),
            "work"
        );
        assert_eq!(
            start(cfg(serde_json::json!({"primary_account": "off"}))),
            "Default"
        );
        assert_eq!(
            start(cfg(serde_json::json!({"primary_account": "gone"}))),
            "Default"
        );
    }

    #[test]
    fn a_new_process_gets_the_start_account_unless_its_account_is_already_decided() {
        let cfg = serde_json::json!({
            "primary_account": "work",
            "claude_accounts": [{"name": "work", "config_dir": "/w"}]
        });
        let cfg = cfg.as_object().unwrap();
        let dir_of = |cmd: &std::process::Command| {
            cmd.get_envs()
                .find(|(k, _)| *k == "CLAUDE_CONFIG_DIR")
                .and_then(|(_, v)| v.map(PathBuf::from))
        };
        let nothing = |_: &str| None;

        let mut cmd = std::process::Command::new("claude");
        apply_start_account_with(&mut cmd, cfg, &nothing);
        assert_eq!(dir_of(&cmd), Some(PathBuf::from("/w")));

        let mut pinned = std::process::Command::new("claude");
        pinned.env("CLAUDE_CONFIG_DIR", "/pinned");
        apply_start_account_with(&mut pinned, cfg, &nothing);
        assert_eq!(dir_of(&pinned), Some(PathBuf::from("/pinned")));

        let mut default = std::process::Command::new("claude");
        default.env_remove("CLAUDE_CONFIG_DIR");
        apply_start_account_with(&mut default, cfg, &nothing);
        assert_eq!(dir_of(&default), None);

        for var in ["CLAUDE_CONFIG_DIR", ACCOUNT_FIXED_ENV] {
            let inherited = |k: &str| (k == var).then(|| std::ffi::OsString::from("1"));
            let mut cmd = std::process::Command::new("claude");
            apply_start_account_with(&mut cmd, cfg, &inherited);
            assert_eq!(dir_of(&cmd), None, "{var}");
        }

        let mut cmd = std::process::Command::new("claude");
        apply_start_account_with(&mut cmd, &serde_json::Map::new(), &nothing);
        assert_eq!(dir_of(&cmd), None, "the default account needs no variable");
    }

    #[test]
    fn a_turned_off_account_is_never_used() {
        let cfg = serde_json::json!({"claude_accounts": [
            {"name": "off", "config_dir": "/o", "enabled": false},
            {"name": "on", "config_dir": "/n", "enabled": true}
        ]});
        let names: Vec<_> = accounts(cfg.as_object().unwrap())
            .into_iter()
            .map(|a| a.name)
            .collect();
        assert_eq!(names, ["Default", "on"]);
    }

    #[test]
    fn the_note_names_both_accounts_and_keeps_only_the_log_tail() {
        let log: String = (1..=200).map(|i| format!("line {i}\n")).collect();
        let (from, to) = (acct("a"), acct("b"));
        let note = handoff_note(&Handoff {
            loop_name: "gitlab-issue-loop",
            run_id: "run_1",
            from: &from,
            to: &to,
            log_tail: &log,
            log_path: std::path::Path::new("/r/outputs/history/2026-11-02.log"),
        });
        assert!(note.contains("gitlab-issue-loop") && note.contains("run_1"));
        assert!(note.contains("`a`") && note.contains("`b`"));
        assert!(note.contains("line 200") && note.contains("line 141"));
        assert!(!note.contains("line 140\n"), "older lines are cut");
        assert!(note.contains("/r/outputs/history/2026-11-02.log"));
        assert!(
            note.contains("check the current state"),
            "the new run is told to verify, not redo"
        );
    }
}
