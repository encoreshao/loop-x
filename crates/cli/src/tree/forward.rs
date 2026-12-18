//! Nouns not typed yet hand their arguments to today's handlers, keyed by the
//! OLD spelling. When `main` rewrote an old spelling, that original argv runs
//! as typed (so every old form behaves exactly as before); a new spelling typed
//! directly has its renamed verb mapped back ([`REVERSE`]). Tasks 3b-3d replace
//! these forwards with typed subcommands and this file goes away.

use super::Rest;
use crate::{
    accounting_cmds, approvals_cmd, auth_cmd, doctor_cmd, events_cmd, git_cmds, gitlab_cmd,
    issues_cmd, loop_cmd, mcp_cmd, messages_cmd, mr_fix_cmd, notify_cmd, review_cmd, run_cmds,
    screenshot_cmd, secrets_cmd, serve_cmd, shared_cmd, slack_cmd, status_cmd, timer_cmd,
    topic_cmd, update_cmd, watch_cmd, webhook_cmd,
};
use std::process::ExitCode;

/// New prefix -> old prefix, for renames that keep the arguments as they are.
const REVERSE: &[(&[&str], &[&str])] = &[
    (&["event", "backfill"], &["ledger", "backfill"]),
    (&["event"], &["events"]),
    (&["message"], &["messages"]),
    (&["memory"], &["memory-store"]),
    (&["status", "set"], &["status", "write"]),
    (&["timer", "remove"], &["timer", "cancel"]),
    (&["worktree", "add"], &["worktree", "new"]),
    (&["secret", "remove"], &["secrets", "delete"]),
    (&["secret"], &["secrets"]),
    (&["mcp", "add", "playwright"], &["mcp", "add-playwright"]),
    (&["mcp", "secret", "remove"], &["mcp", "secret", "delete"]),
    (&["auth", "google", "login"], &["auth", "google", "start"]),
    (
        &["auth", "linkedin", "login"],
        &["auth", "linkedin", "start"],
    ),
    (&["approval", "get"], &["approvals", "show"]),
    (&["approval"], &["approvals"]),
    (&["webhook", "install"], &["webhook", "setup"]),
    (&["webhook", "uninstall"], &["webhook", "off"]),
    (&["gitlab", "instances"], &["gitlab", "list-instances"]),
    (&["gitlab", "projects"], &["gitlab", "list-projects"]),
    (&["mr", "fix"], &["mr-fix", "run"]),
    (&["topic", "list"], &["topic", "config", "names"]),
    (&["topic", "get"], &["topic", "config", "topic"]),
    (&["issue", "risk"], &["risk", "score"]),
    (&["issue"], &["issues"]),
];

pub fn forward(legacy: Option<Vec<String>>, noun: &str, rest: Rest) -> ExitCode {
    let argv = legacy.unwrap_or_else(|| reverse(rest.after(noun)));
    old(&argv)
}

fn starts(argv: &[String], prefix: &[&str]) -> bool {
    prefix.len() <= argv.len() && prefix.iter().zip(argv).all(|(p, a)| p == a)
}

/// A directly typed new spelling as the old handler expects it.
fn reverse(argv: Vec<String>) -> Vec<String> {
    // `auth linkedin login --account <id> --browser`: the old `linkedin-login <id>`.
    if starts(&argv, &["auth", "linkedin", "login"]) && argv.iter().any(|a| a == "--browser") {
        let account = argv
            .iter()
            .position(|a| a == "--account")
            .and_then(|i| argv.get(i + 1));
        return std::iter::once("linkedin-login".to_string())
            .chain(account.cloned())
            .collect();
    }
    let best = REVERSE
        .iter()
        .filter(|(new, _)| starts(&argv, new))
        .max_by_key(|(new, _)| new.len());
    match best {
        Some((new, old)) => old
            .iter()
            .map(|s| s.to_string())
            .chain(argv[new.len()..].iter().cloned())
            .collect(),
        None => argv,
    }
}

fn usage(msg: &str) -> ExitCode {
    eprintln!("{msg}");
    ExitCode::from(2)
}

/// The old top-level dispatch, for the nouns that still forward.
fn old(argv: &[String]) -> ExitCode {
    let Some((noun, rest)) = argv.split_first() else {
        return usage("Usage: loopx <command> [args...]");
    };
    let sub = rest.first().map(String::as_str);
    let tail = rest.get(1..).unwrap_or(&[]);
    match noun.as_str() {
        "serve" => serve_cmd::run(rest),
        "doctor" => doctor_cmd::run(rest),
        "update" => update_cmd::run(rest),
        "watch" => watch_cmd::run(rest),
        "run" => run_cmds::run(rest),
        "review" => review_cmd::run(rest),
        "approvals" => approvals_cmd::run(rest),
        "auth" => auth_cmd::run(rest),
        "secrets" => secrets_cmd::run(rest),
        "mcp" => mcp_cmd::run(rest),
        "slack" => slack_cmd::run(rest),
        "webhook" => webhook_cmd::run(rest),
        "shared" => shared_cmd::run(rest),
        "timer" => timer_cmd::run(rest),
        "screenshot" => screenshot_cmd::run(rest),
        "gitlab" => gitlab_cmd::run(rest),
        "memory-store" => accounting_cmds::memory_store(rest),
        "events" => events_cmd::run(rest),
        "ledger" => events_cmd::ledger(rest),
        "loop" => loop_cmd::run(rest),
        "notify" => notify_cmd::run(rest),
        "notify-loop" => accounting_cmds::notify_loop(rest),
        "status" => status_cmd::run(rest),
        "messages" => messages_cmd::run(rest),
        "risk" => accounting_cmds::risk(rest),
        "mr-fix" => mr_fix_cmd::run(rest),
        "linkedin-login" => match rest {
            [account] => linkedin_login(account),
            _ => usage("Usage: loopx auth linkedin login --account <id> --browser"),
        },
        "worktree" => match sub {
            Some("new") => git_cmds::worktree_new(tail),
            _ => usage("Usage: loopx worktree add <repo_path> <default_branch> <issue_iid> <worktree_root> [--linked <home_alias>]"),
        },
        "mr" => match sub {
            Some("open") => git_cmds::mr_open(tail),
            Some("push") => git_cmds::mr_push(tail),
            _ => usage("Usage: loopx mr <open|push|fix> ..."),
        },
        "topic" => match sub {
            Some("run") if tail.is_empty() => run_cmds::topic_run(&[]),
            Some("run") if tail.iter().any(|a| a == "--help" || a == "-h") => {
                println!("Usage: loopx run topic-loop");
                ExitCode::SUCCESS
            }
            Some("config") => topic_cmd::config(tail),
            Some("seen") => topic_cmd::seen(tail),
            Some("report") => topic_cmd::report(tail),
            _ => usage("Usage: loopx topic <list|get|seen|report> ..."),
        },
        "issues" => match sub {
            Some("list") => issues_cmd::list(tail),
            Some("comments") => issues_cmd::comments(tail),
            Some("images") => issues_cmd::images(tail),
            _ => usage("Usage: loopx issue <list|assigned|get|comments|images|comment|stats|risk> ..."),
        },
        other => usage(&format!("loopx: unknown command '{other}'")),
    }
}

fn linkedin_login(account_id: &str) -> ExitCode {
    use loopx_core::linkedin_browser::{interactive_login, SIGN_IN_TIMEOUT};
    if !loopx_core::connectors_config::is_valid_id(account_id) {
        eprintln!("invalid connector id: {account_id}");
        return ExitCode::from(2);
    }
    println!("Sign in to LinkedIn in the Chrome window that opened...");
    match interactive_login(account_id, SIGN_IN_TIMEOUT) {
        Ok(()) => {
            println!("LinkedIn connected ({account_id})");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("LinkedIn sign-in did not complete: {}", e.class_name());
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reverse_maps_renamed_verbs_back() {
        assert_eq!(
            reverse(v(&["timer", "remove", "t1"])),
            v(&["timer", "cancel", "t1"])
        );
        assert_eq!(
            reverse(v(&["issue", "risk", "--title", "t"])),
            v(&["risk", "score", "--title", "t"])
        );
        assert_eq!(
            reverse(v(&[
                "auth",
                "linkedin",
                "login",
                "--account",
                "li",
                "--browser"
            ])),
            v(&["linkedin-login", "li"])
        );
        assert_eq!(
            reverse(v(&["auth", "linkedin", "login", "--account", "li"])),
            v(&["auth", "linkedin", "start", "--account", "li"])
        );
        // `run topic-loop` was already valid: untouched.
        assert_eq!(
            reverse(v(&["run", "topic-loop"])),
            v(&["run", "topic-loop"])
        );
        assert_eq!(reverse(v(&["gitlab", "whoami"])), v(&["gitlab", "whoami"]));
    }
}
