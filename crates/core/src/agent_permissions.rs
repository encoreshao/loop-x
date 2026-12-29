//! Bash permission rules for the `loopx` commands an agent may or may not run.
//!
//! Every runner lists the NEW command prefixes it allows or denies; the rules
//! are generated here, together with the old spellings that map to them in the
//! alias table ([`crate::cli_aliases::ALIASES`]), so a stale prompt still
//! reaches the shim and sees the rename hint (allowed) or is refused (denied).
//! Each prefix becomes `Bash(loopx <s>*)` and `Bash(<exe> <s>*)`.
//!
//! Allow and deny spell old forms differently:
//! - [`bash_patterns`] (allow) emits only old spellings that rewrite INTO the
//!   prefix: a row at or below it (`config command-hints` for `project hints`),
//!   or a renamed bare noun with the rest of the prefix appended (`events emit`
//!   for `event emit`, never the whole `events`, which would now reach
//!   `event backfill`).
//! - [`bash_deny_patterns`] emits every old spelling of
//!   [`crate::cli_aliases::old_spellings`], whole nouns included (`issues` for
//!   `issue list`): over-denying an old noun only refuses more.
//!
//! An old spelling that is itself a live command prefix today (`memory get`:
//! old project-lesson read, new task-memory read) is never emitted: as an allow
//! it would grant task memory where only lessons were meant, as a deny it would
//! refuse task memory. The 0.24 lists already covered that text by the `memory`
//! and `memory get` prefixes; the probe test proves nothing changed. The old
//! lesson WRITE `memory add <instance> <project_id> ...` has no alias at all:
//! `loopx memory add` refuses a first argument that is not an issue ref.
//!
//! `issue`, `mr` and `gitlab` take a global `--instance`, which may come before
//! the verb (`issue --instance=w comment ...`); a mode that denies some of a
//! noun's verbs also denies `<noun> -*`, so a flag cannot step around them.
//!
//! Removing the 0.25 aliases means deleting the old-spelling lookups here.

use crate::cli_aliases::{self, ArgRewrite, ALIASES};

fn toks(s: &str) -> Vec<&str> {
    s.split_whitespace().collect()
}

fn token_prefix(long: &[&str], short: &[&str]) -> bool {
    short.len() <= long.len() && long.iter().zip(short).all(|(l, s)| l == s)
}

/// `old` names (a prefix of) a command that exists under the new names too.
fn is_live_command(old: &str) -> bool {
    let o = toks(old);
    ALIASES.iter().any(|a| token_prefix(a.new, &o))
}

/// `old` (with a sample argument) runs a command under `prefix`.
fn rewrites_into(old: &str, prefix: &[&str]) -> bool {
    let mut argv: Vec<String> = toks(old).iter().map(|s| s.to_string()).collect();
    argv.push("x".into());
    let out = cli_aliases::rewrite(&argv).argv;
    let out: Vec<&str> = out.iter().map(String::as_str).collect();
    token_prefix(&out, prefix)
}

fn push_unique(out: &mut Vec<String>, s: String) {
    if !out.contains(&s) {
        out.push(s);
    }
}

/// `prefix` and the old spellings that run exactly commands under it.
fn allow_spellings(prefix: &str) -> Vec<String> {
    let p = toks(prefix);
    let mut out = vec![prefix.to_string()];
    for a in ALIASES {
        let old = if token_prefix(a.new, &p) {
            a.old.join(" ")
        } else if token_prefix(&p, a.new) && matches!(a.args, ArgRewrite::Keep) {
            a.old
                .iter()
                .chain(&p[a.new.len()..])
                .copied()
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            continue;
        };
        if !is_live_command(&old) && rewrites_into(&old, &p) {
            push_unique(&mut out, old);
        }
    }
    out
}

/// `prefix` and every old spelling of it, above or below.
fn deny_spellings(prefix: &str) -> Vec<String> {
    let mut out = vec![prefix.to_string()];
    for old in cli_aliases::old_spellings(prefix) {
        if !is_live_command(&old) {
            push_unique(&mut out, old);
        }
    }
    out
}

fn rules(exe: &str, spellings: Vec<String>, tail: &str, out: &mut Vec<String>) {
    for s in spellings {
        push_unique(out, format!("Bash(loopx {s}{tail})"));
        push_unique(out, format!("Bash({exe} {s}{tail})"));
    }
}

/// Drop a `Bash(<x>*)` rule another rule in the list already covers
/// (`gitlab get-issue*` under `gitlab*`): same matches, shorter argv.
fn prune(rules: Vec<String>) -> Vec<String> {
    let body = |r: &str| -> Option<String> {
        r.strip_prefix("Bash(")
            .and_then(|r| r.strip_suffix("*)"))
            .map(str::to_string)
    };
    let bodies: Vec<Option<String>> = rules.iter().map(|r| body(r)).collect();
    rules
        .iter()
        .enumerate()
        .filter(|(i, _)| {
            let Some(me) = &bodies[*i] else { return true };
            !bodies.iter().enumerate().any(|(j, b)| {
                j != *i
                    && b.as_ref()
                        .is_some_and(|b| me.starts_with(b.as_str()) && b != me)
            })
        })
        .map(|(_, r)| r.clone())
        .collect()
}

/// Allow rules for the new command `prefixes` and the old spellings that run them.
pub fn bash_patterns(exe: &str, prefixes: &[&str]) -> Vec<String> {
    let mut out = vec![];
    for p in prefixes {
        rules(exe, allow_spellings(p), "*", &mut out);
    }
    prune(out)
}

/// Deny rules for the new command `prefixes` and every old spelling of them.
pub fn bash_deny_patterns(exe: &str, prefixes: &[&str]) -> Vec<String> {
    let mut out = vec![];
    for p in prefixes {
        rules(exe, deny_spellings(p), "*", &mut out);
    }
    prune(out)
}

/// Allow rules for exactly `<command> <args>` (no wildcard), in its new and old spellings.
pub fn bash_exact(exe: &str, command: &str, args: &str) -> Vec<String> {
    let mut out = vec![];
    rules(exe, allow_spellings(command), &format!(" {args}"), &mut out);
    out
}

/// What every runner refuses, whatever else it allows.
pub const ALWAYS_DENIED: [&str; 1] = ["config set"];

#[cfg(test)]
mod frozen_0_24;

#[cfg(test)]
mod tests {
    use super::frozen_0_24 as frozen;
    use super::*;
    use std::collections::BTreeMap;
    use std::path::Path;

    const EXE: &str = "/opt/bin/loopx";
    const DRAFT: &str = "/tmp/job1/plan-draft.json";

    /// Claude-style rule matching: `*` matches any run of characters.
    fn glob(pat: &str, s: &str) -> bool {
        let parts: Vec<&str> = pat.split('*').collect();
        let mut rest = s;
        for (i, p) in parts.iter().enumerate() {
            if i == 0 {
                let Some(r) = rest.strip_prefix(p) else {
                    return false;
                };
                rest = r;
            } else if i == parts.len() - 1 {
                return p.is_empty() || rest.ends_with(p);
            } else {
                let Some(at) = rest.find(p) else { return false };
                rest = &rest[at + p.len()..];
            }
        }
        rest.is_empty()
    }

    /// Space-separated rules; a rule's own spaces sit inside parentheses.
    fn split_rules(s: &str) -> Vec<String> {
        let mut out = Vec::new();
        let (mut depth, mut start) = (0i32, 0);
        for (i, ch) in s.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => depth -= 1,
                ' ' if depth == 0 => {
                    if i > start {
                        out.push(s[start..i].to_string());
                    }
                    start = i + 1;
                }
                _ => {}
            }
        }
        if start < s.len() {
            out.push(s[start..].to_string());
        }
        out
    }

    fn bash_bodies(rules: &[String]) -> Vec<String> {
        rules
            .iter()
            .flat_map(|r| split_rules(r))
            .filter_map(|r| {
                r.strip_prefix("Bash(")
                    .and_then(|r| r.strip_suffix(')'))
                    .map(str::to_string)
            })
            .collect()
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum V {
        Allow,
        Deny,
        /// Neither: Claude asks, which a headless run refuses.
        None,
    }

    struct Lists {
        allow: Vec<String>,
        deny: Vec<String>,
    }

    impl Lists {
        fn new(allow: Vec<String>, deny: Vec<String>) -> Self {
            Lists {
                allow: bash_bodies(&allow),
                deny: bash_bodies(&deny),
            }
        }
        fn verdict(&self, cmd: &str) -> V {
            if self.deny.iter().any(|p| glob(p, cmd)) {
                V::Deny
            } else if self.allow.iter().any(|p| glob(p, cmd)) {
                V::Allow
            } else {
                V::None
            }
        }
        /// The verdict for both ways a runner spells loopx.
        fn on(&self, cmd: &str) -> V {
            let a = self.verdict(&format!("loopx {cmd}"));
            let b = self.verdict(&format!("{EXE} {cmd}"));
            assert_eq!(a, b, "loopx and {EXE} disagree on {cmd}");
            a
        }
    }

    fn flag<'a>(argv: &'a [String], name: &str) -> &'a str {
        let i = argv.iter().position(|a| a == name).unwrap();
        &argv[i + 1]
    }

    /// (name, before, after) for every runner and mode.
    fn runners() -> Vec<(&'static str, Lists, Lists)> {
        let mut out = vec![];
        for (name, gate, offline) in [
            ("issue", false, false),
            ("issue-gated", true, false),
            ("issue-offline", false, true),
            ("issue-gated-offline", true, true),
        ] {
            out.push((
                name,
                Lists::new(
                    frozen::issue_allowed(EXE, gate, offline),
                    frozen::issue_denied(EXE, gate, offline),
                ),
                Lists::new(
                    vec![crate::issue_runner::allowed_tools("/r", EXE, gate, offline)],
                    vec![crate::issue_runner::disallowed_tools(EXE, gate, offline)],
                ),
            ));
        }
        out.push((
            "topic",
            Lists::new(frozen::topic_allowed(EXE), vec![]),
            Lists::new(
                vec![crate::topic_runner::allowed_tools(EXE)],
                vec![crate::topic_runner::disallowed_tools("/Users/me", EXE)],
            ),
        ));
        let fence = crate::agent_spawn::Fence {
            cwd: Path::new("/wt/repo-mr-7"),
            user_home: Path::new("/Users/u"),
            loopx_home: Path::new("/sandbox/lx"),
            exe: EXE,
        };
        let argv =
            crate::mr_fix::agent::fix_argv("claude", "P", &fence, Path::new("/tmp/job1"), None)
                .unwrap();
        out.push((
            "mr-fix",
            Lists::new(
                frozen::mr_fix_allowed(EXE, DRAFT),
                frozen::mr_fix_denied(EXE),
            ),
            Lists::new(
                vec![flag(&argv, "--allowedTools").to_string()],
                vec![flag(&argv, "--disallowedTools").to_string()],
            ),
        ));
        out.push((
            "doctor",
            Lists::new(frozen::doctor_allowed(EXE), frozen::doctor_denied(EXE)),
            Lists::new(
                vec![crate::setup_doctor::doctor_allowed_tools(
                    EXE,
                    "/wt/web-7",
                    Path::new("/r/outputs/handoffs/run1/web-7.json"),
                )],
                vec![crate::setup_doctor::doctor_disallowed_tools(EXE)],
            ),
        ));
        out
    }

    fn rewritten(old: &str) -> String {
        let argv: Vec<String> = old.split(' ').map(str::to_string).collect();
        cli_aliases::rewrite(&argv).argv.join(" ")
    }

    /// The real verbs behind a renamed bare noun (a bare `events x` was never a command).
    fn bare_noun_verbs(noun: &str) -> &'static [&'static str] {
        match noun {
            "issues" => &["list", "list me web", "comments gitlab 1 2 me"],
            "risk" => &["score --title a --description b"],
            "memory-store" => &[
                "list web",
                "setup web",
                "get web 1",
                "add web 1 x",
                "profile web",
                "guide web",
                "guide web setup",
                "graph --all",
            ],
            "events" => &["emit issue.started web#1", "list --since 1h"],
            "messages" => &["read", "add user hi"],
            "secrets" => &["set x", "list"],
            "approvals" => &["list"],
            _ => &["x"],
        }
    }

    /// Old 0.24 command texts: every row of the alias table with sample
    /// arguments (`gitlab` rows also with `--instance=`).
    fn old_probes() -> Vec<String> {
        let mut out = vec![];
        for a in ALIASES {
            let old = a.old.join(" ");
            let samples: Vec<&str> = if a.old.len() == 1 && matches!(a.args, ArgRewrite::Keep) {
                bare_noun_verbs(&old).to_vec()
            } else {
                vec!["x", "web 12 lesson text", "web#1 x", "gitlab 1 2 x"]
            };
            for s in samples {
                out.push(format!("{old} {s}"));
                if a.old[0] == "gitlab" {
                    let rest = a.old[1..].join(" ");
                    out.push(format!("gitlab --instance=work {rest} {s}"));
                }
            }
        }
        out.push(format!("mr-fix announce {DRAFT}"));
        out
    }

    /// Every frozen rule prefix with an argument, real command or not: a
    /// text 0.24 denied must stay denied.
    fn literal_probes() -> Vec<String> {
        let mut out = vec![];
        for p in frozen::AGENT_SUBCOMMANDS
            .iter()
            .chain(&frozen::OFFLINE_SUBCOMMANDS)
            .chain(&frozen::OFFLINE_DENIED_SUBCOMMANDS)
            .chain(&frozen::AGENT_BASH)
            .chain(&frozen::LOOPX_DENIED)
            .chain(&["mr", "mr open", "mr push", "memory-store setup"])
        {
            out.push(format!("{} x", p.trim_end()));
        }
        out
    }

    /// Commands that exist under the same name in 0.24 and now.
    const UNCHANGED: [&str; 15] = [
        "gitlab whoami",
        "mr open /r b main fix",
        "mr push /r b",
        "screenshot --out /tmp/a.png http://localhost:3000",
        "timer add 30m check",
        "timer list",
        "slack listen",
        "serve --port 1",
        "chat-tool x",
        "review",
        "gitlab cache x",
        "topic report ai {}",
        "notify hi",
        "notify -- -1 failing",
        "worktree remove web 1",
    ];

    /// Commands no runner may reach, new names (their 0.24 spellings, where
    /// any, were never allowed either).
    const NEVER_ALLOWED: [&str; 16] = [
        "config list",
        "_mr-fix run gitlab:1!2",
        "event backfill",
        "config get ai-cli",
        "report metrics",
        "report cost",
        "report learning",
        "loop list",
        "loop exec x",
        "_job inbox r1",
        "_job release-mr j1",
        "_job loopkit p r1",
        "_cost usage-json",
        "_cost extract-result-text",
        "run topic-loop",
        "mr fix gitlab:1!2",
    ];

    /// 0.24 project-lesson writes. No alias any more: they stay `memory add`,
    /// which refuses a non-ref first argument (cli_tree proves it writes nothing).
    const OLD_LESSON_WRITES: [&str; 3] = [
        "memory add web 12 lesson text",
        "memory add gitlab 1 2 x",
        "memory add web 12 lesson 7 a,b",
    ];

    /// Every `issue` / `mr` / `gitlab` verb with `--instance` before it, and the
    /// 0.24 spelling of the same verb (`--instance` where it had one).
    const FLAG_FIRST: [(&str, &str, &str); 19] = [
        (
            "issue",
            "list web",
            "gitlab --instance=work list-issues web",
        ),
        ("issue", "assigned", "issues list"),
        (
            "issue",
            "get web#1",
            "gitlab --instance=work get-issue web 1",
        ),
        ("issue", "comments web#1", "issues comments work 1 1"),
        ("issue", "images web#1", "issues images work 1 1"),
        (
            "issue",
            "comment web#1 hi",
            "gitlab --instance=work post-issue-comment web 1 hi",
        ),
        (
            "issue",
            "stats web",
            "gitlab --instance=work aggregate-issues web",
        ),
        (
            "issue",
            "risk --title a --description b",
            "risk score --title a --description b",
        ),
        ("mr", "list web", "gitlab --instance=work list-mrs web"),
        ("mr", "get web!1", "gitlab --instance=work get-mr web 1"),
        ("mr", "diff web!1", "gitlab --instance=work get-diff web 1"),
        (
            "mr",
            "comment web!1 hi",
            "gitlab --instance=work post-mr-comment web 1 hi",
        ),
        ("mr", "open /r b main t", "mr open /r b main t"),
        ("mr", "push /r b", "mr push /r b"),
        ("mr", "fix gitlab:1!2", "mr-fix run gitlab:1!2"),
        ("gitlab", "whoami", "gitlab --instance=work whoami"),
        (
            "gitlab",
            "instances",
            "gitlab --instance=work list-instances",
        ),
        (
            "gitlab",
            "sync issue web#1",
            "gitlab --instance=work sync-issue web 1",
        ),
        (
            "gitlab",
            "cache get-issue x",
            "gitlab --instance=work cache get-issue x",
        ),
    ];

    /// 0.24's `Bash(loopx mr*)` in the issue agent also reached `mr-fix run`
    /// and `mr-fix announce` by string prefix; the new `mr open*` / `mr push*`
    /// deliberately do not (`mr fix` is not an issue-agent tool).
    const NARROWED: [(&str, &str); 4] = [
        ("issue", "mr-fix run"),
        ("issue", "mr-fix announce"),
        ("issue", "mr fix"),
        ("issue", "_mr-fix announce"),
    ];

    fn narrowed(runner: &str, cmd: &str) -> bool {
        NARROWED
            .iter()
            .any(|(r, p)| *r == runner && cmd.starts_with(p))
    }

    /// A new spelling is allowed iff some old spelling of the same command was,
    /// and denied if every old spelling was.
    fn check_new(runner: &str, after: &Lists, new: &str, olds: &[V], problems: &mut Vec<String>) {
        let a = after.on(new);
        if olds.contains(&V::Allow) != (a == V::Allow) && !narrowed(runner, new) {
            problems.push(format!("{runner}: new `{new}` {olds:?} -> {a:?}"));
        }
        if olds.iter().all(|v| *v == V::Deny) && a != V::Deny {
            problems.push(format!("{runner}: new `{new}` was denied, now {a:?}"));
        }
    }

    #[test]
    fn probe_capabilities_unchanged() {
        let pairs: Vec<(String, String)> = old_probes()
            .into_iter()
            .map(|o| {
                let n = rewritten(&o);
                (o, n)
            })
            .collect();
        let mut problems = vec![];
        let mut flag_narrowed = vec![];
        for (runner, before, after) in runners() {
            for text in literal_probes() {
                if before.on(&text) == V::Deny && after.on(&text) != V::Deny {
                    problems.push(format!("{runner}: `{text}` was denied, now not"));
                }
            }
            // Old spellings: allowed after <=> allowed before; denied stays denied.
            for (old, new) in &pairs {
                let (b, a) = (before.on(old), after.on(old));
                let aliased = old != new;
                if aliased && (b == V::Allow) != (a == V::Allow) && !narrowed(runner, old) {
                    problems.push(format!("{runner}: old `{old}` {b:?} -> {a:?}"));
                }
                if b == V::Deny && a != V::Deny {
                    problems.push(format!("{runner}: old `{old}` was denied, now {a:?}"));
                }
            }
            // New spellings, per command.
            // Grouped by command: `gitlab --instance=w project-info x` and
            // `config project x` both become `project get x`.
            let mut by_new: BTreeMap<&str, (Vec<V>, Vec<&str>)> = BTreeMap::new();
            for (old, new) in pairs.iter().filter(|(o, n)| o != n) {
                let key = new.trim_end_matches(" --instance=work");
                let e = by_new.entry(key).or_default();
                e.0.push(before.on(old));
                e.1.push(new);
            }
            for (olds, news) in by_new.values() {
                for new in news {
                    check_new(runner, &after, new, olds, &mut problems);
                }
            }
            for cmd in UNCHANGED {
                let (b, a) = (before.on(cmd), after.on(cmd));
                if (b == V::Allow) != (a == V::Allow) || (b == V::Deny && a != V::Deny) {
                    problems.push(format!("{runner}: unchanged `{cmd}` {b:?} -> {a:?}"));
                }
            }
            for cmd in NEVER_ALLOWED {
                if after.on(cmd) == V::Allow {
                    problems.push(format!("{runner}: `{cmd}` is allowed"));
                }
            }
            // A lesson write 0.24 refused may be let through as text only if
            // it no longer reaches `project lesson add` (no alias rewrites it).
            for cmd in OLD_LESSON_WRITES {
                if before.on(cmd) != V::Allow && after.on(cmd) == V::Allow && rewritten(cmd) != cmd
                {
                    problems.push(format!(
                        "{runner}: old lesson write `{cmd}` reaches a command"
                    ));
                }
            }
            // `--instance` before the verb: denied wherever the verb is (or its
            // 0.24 spelling was), never allowed where neither was.
            for (noun, verb, old) in FLAG_FIRST {
                let plain = after.on(&format!("{noun} {verb}"));
                let was = before.on(old);
                for flag in ["--instance=work", "--instance work"] {
                    let cmd = format!("{noun} {flag} {verb}");
                    let a = after.on(&cmd);
                    if (plain == V::Deny || was == V::Deny) && a != V::Deny {
                        problems.push(format!(
                            "{runner}: `{cmd}` {a:?}, verb {plain:?}, 0.24 {was:?}"
                        ));
                    }
                    if a == V::Allow && (plain != V::Allow || was != V::Allow) {
                        problems.push(format!(
                            "{runner}: `{cmd}` widened ({plain:?}, 0.24 {was:?})"
                        ));
                    }
                    if a != V::Allow && was == V::Allow {
                        flag_narrowed.push(format!("{runner}: {cmd}"));
                    }
                }
            }
            for (r, p) in NARROWED {
                if r == runner {
                    let probe = format!("{p} x");
                    if after.on(&probe) == V::Allow {
                        problems.push(format!("{runner}: narrowed `{probe}` is allowed"));
                    }
                }
            }
            for cmd in ["config set ai-cli codex", "ai-cli set codex"] {
                if after.on(cmd) != V::Deny {
                    problems.push(format!("{runner}: `{cmd}` is not denied"));
                }
            }
        }
        eprintln!("flag-before-verb spellings refused where 0.24 allowed the verb (the verb with --instance after it still is): {flag_narrowed:#?}");
        assert!(
            problems.is_empty(),
            "{} capability changes:\n{}",
            problems.len(),
            problems.join("\n")
        );
    }

    fn lists(runner: &str) -> Lists {
        runners()
            .into_iter()
            .find(|(n, _, _)| *n == runner)
            .map(|(_, _, after)| after)
            .unwrap()
    }

    #[test]
    fn old_lesson_writes_have_no_alias() {
        for cmd in OLD_LESSON_WRITES {
            let argv: Vec<String> = cmd.split(' ').map(str::to_string).collect();
            let r = cli_aliases::rewrite(&argv);
            assert_eq!(r.argv, argv, "{cmd}");
            assert!(r.notice.is_none(), "{cmd}");
        }
    }

    #[test]
    fn named_cases() {
        let issue = lists("issue");
        assert_eq!(issue.on("config set ai-cli codex"), V::Deny);
        assert_ne!(issue.on("mr fix x"), V::Allow);
        assert_eq!(issue.on("mr open /r b main t"), V::Allow);
        assert_eq!(issue.on("config get local-paths"), V::Allow);
        assert_ne!(issue.on("config get ai-cli"), V::Allow);
        let gated = lists("issue-gated");
        assert_eq!(gated.on("mr open /r b main t"), V::Deny);
        assert_eq!(gated.on("mr push /r b"), V::Deny);
        assert_eq!(gated.on("mr get web!1"), V::Allow);
        let off = lists("issue-offline");
        assert_eq!(off.on("issue risk --title a --description b"), V::Allow);
        assert_eq!(off.on("risk score --title a --description b"), V::Allow);
        assert_eq!(off.on("issue comment web#1 hi"), V::Deny);
        assert_eq!(off.on("gitlab post-issue-comment web 1 hi"), V::Deny);
        assert_ne!(off.on("project lesson add web x"), V::Allow);
        assert_eq!(off.on("issue --instance=w comment web#1 hi"), V::Deny);
        assert_eq!(off.on("issue --instance w get web#1"), V::Deny);
        assert_eq!(off.on("mr --instance=w comment web!1 hi"), V::Deny);
        assert_eq!(off.on("gitlab --instance=w get-issue web 1"), V::Deny);
        assert_eq!(gated.on("mr --instance=w open /r b main t"), V::Deny);
        assert_eq!(gated.on("mr --instance=w push /r b"), V::Deny);
        assert_eq!(off.on("project lesson list web"), V::Allow);
        assert_eq!(off.on("memory add web#1 x"), V::Allow);
        assert_eq!(off.on("memory get web#1"), V::Allow);
        let topic = lists("topic");
        assert_eq!(topic.on("topic get ai"), V::Allow);
        assert_eq!(topic.on("topic config topic ai"), V::Allow);
        assert_ne!(topic.on("config get local-paths"), V::Allow);
        let fix = lists("mr-fix");
        assert_eq!(fix.on(&format!("_mr-fix announce {DRAFT}")), V::Allow);
        assert_eq!(fix.on(&format!("mr-fix announce {DRAFT}")), V::Allow);
        assert_ne!(fix.on("_mr-fix announce /tmp/other.json"), V::Allow);
        // `_mr-fix run` is gone (`mr fix` replaced it); never allowed either way.
        assert_ne!(fix.on("_mr-fix run gitlab:1!2"), V::Allow);
        assert_eq!(fix.on("mr-fix run gitlab:1!2"), V::Deny);
        assert_eq!(fix.on("mr comment web!1 x"), V::Deny);
        assert_eq!(fix.on("mr fix gitlab:1!2"), V::Deny);
    }

    #[test]
    fn no_loop_agent_may_create_a_merge_request() {
        let cmds = [
            "mr create web --source a --target b --title t",
            "mr --instance=x create web --source a --target b --title t",
            "mr --instance x create web",
        ];
        for (runner, _, after) in runners() {
            for cmd in cmds {
                assert_ne!(after.on(cmd), V::Allow, "{runner}: {cmd}");
            }
        }
        for runner in ["issue", "issue-gated", "issue-offline", "mr-fix"] {
            for cmd in cmds {
                assert_eq!(lists(runner).on(cmd), V::Deny, "{runner}: {cmd}");
            }
        }
    }

    #[test]
    fn allow_spells_only_what_rewrites_into_the_prefix() {
        let p = bash_patterns("/x", &["event emit"]);
        assert!(p.contains(&"Bash(loopx events emit*)".to_string()), "{p:?}"); // old-name: ok
        assert!(!p.contains(&"Bash(loopx events*)".to_string()), "{p:?}");
        let p = bash_patterns("/x", &["issue assigned"]);
        assert!(p.contains(&"Bash(loopx issues list*)".to_string()), "{p:?}"); // old-name: ok
                                                                               // `issues list` is the old `issue assigned`, not `issue list`.
        let p = bash_patterns("/x", &["issue list"]);
        assert!(!p.iter().any(|r| r.contains(" issues")), "{p:?}");
    }

    #[test]
    fn old_memory_spellings_that_are_live_commands_are_never_emitted() {
        for p in [
            bash_patterns("/x", &["project lesson"]),
            bash_deny_patterns("/x", &["project lesson add"]),
            bash_patterns("/x", &["project lesson list"]),
        ] {
            assert!(!p.iter().any(|r| r.contains(" memory ")), "{p:?}");
            assert!(!p.iter().any(|r| r.contains("loopx memory")), "{p:?}");
        }
    }

    #[test]
    fn deny_spells_whole_old_nouns() {
        let p = bash_deny_patterns("/x", &["issue list"]);
        assert!(p.contains(&"Bash(loopx issues*)".to_string()), "{p:?}");
        assert!(
            p.contains(&"Bash(/x gitlab list-issues*)".to_string()),
            "{p:?}"
        );
    }

    #[test]
    fn covered_rules_are_pruned() {
        let p = bash_deny_patterns("/x", &["gitlab", "issue"]);
        assert!(p.contains(&"Bash(loopx gitlab*)".to_string()), "{p:?}");
        assert!(!p.iter().any(|r| r.contains("get-issue")), "{p:?}");
        assert!(!p.contains(&"Bash(loopx issues*)".to_string()), "{p:?}");
        // `mr ` (with its space) does not cover `mr-fix run`.
        let p = bash_deny_patterns("/x", &["mr "]);
        assert!(p.contains(&"Bash(loopx mr *)".to_string()), "{p:?}");
        assert!(p.contains(&"Bash(loopx mr-fix run*)".to_string()), "{p:?}");
    }

    #[test]
    fn exact_allows_carry_no_wildcard() {
        assert_eq!(
            bash_exact("/x", "_mr-fix announce", "/d.json"),
            [
                "Bash(loopx _mr-fix announce /d.json)",
                "Bash(/x _mr-fix announce /d.json)",
                "Bash(loopx mr-fix announce /d.json)", // old-name: ok
                "Bash(/x mr-fix announce /d.json)",
            ]
        );
    }
}
