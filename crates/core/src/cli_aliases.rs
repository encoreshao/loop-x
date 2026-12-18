//! Old-to-new `loopx` command spellings.
//!
//! One data table ([`ALIASES`]): old token prefix -> new token prefix plus an
//! argument rewrite. [`rewrite`] maps an old argv to the new one before clap
//! parses it; [`old_spellings`] lists the old spellings of a new command so
//! allow/deny lists can cover them. Removing the shim means deleting this file.
//!
//! Matching is on whole tokens; the longest `old` wins (ties: first row).
//! `--help` / `-h` anywhere after the old prefix switches the argument rewrite
//! to `Keep`, so help for the new command is shown with the other arguments
//! untouched.
//!
//! `gitlab --instance=<name> <verb> ...`: the flag is skipped while matching and
//! appended at the END of the rewritten argv (`issue get web#4 --instance=x`).
//! If no row matches, argv is returned unchanged.
//!
//! Bare-noun rows (`issues`, `risk`, ...) exist so [`old_spellings`] covers the
//! whole old noun for deny prefixes; they also rewrite stray old subcommands.

/// How the arguments after the old prefix become the arguments after the new prefix.
#[derive(Clone, Copy, Debug)]
pub enum ArgRewrite {
    /// Pass the rest through unchanged.
    Keep,
    /// `<instance> <pid> <iid> rest...` -> `<instance>:<pid>#<iid> rest...`
    IssueRef3,
    /// `<project> <iid> rest...` -> `<project>#<iid> rest...`
    IssueRef2,
    /// `<project> <iid> rest...` -> `<project>!<iid> rest...`
    MrRef2,
    Custom(fn(&[String]) -> Vec<String>),
}

#[derive(Debug)]
pub struct Alias {
    pub old: &'static [&'static str],
    pub new: &'static [&'static str],
    pub args: ArgRewrite,
}

macro_rules! row {
    ($old:expr => $new:expr) => {
        Alias {
            old: &$old,
            new: &$new,
            args: ArgRewrite::Keep,
        }
    };
    ($old:expr => $new:expr, $args:expr) => {
        Alias {
            old: &$old,
            new: &$new,
            args: $args,
        }
    };
}

use ArgRewrite::{Custom, IssueRef2, IssueRef3, MrRef2};

pub static ALIASES: &[Alias] = &[
    row!(["loop", "run"] => ["loop", "exec"]),
    row!(["loop", "ledger", "backfill"] => ["event", "backfill"]),
    row!(["ledger", "backfill"] => ["event", "backfill"]),
    row!(["loops", "names"] => ["loop", "list"]),
    row!(["loops", "entry-point"] => ["loop", "get"], Custom(|a| loops_get(a, "entry-point"))),
    row!(["loops", "timeout-seconds"] => ["loop", "get"], Custom(|a| loops_get(a, "timeout-seconds"))),
    row!(["loops", "log-suffix"] => ["loop", "get"], Custom(|a| loops_get(a, "log-suffix"))),
    row!(["loops", "emit-run-events"] => ["loop", "get"], Custom(|a| loops_get(a, "emit-run-events"))),
    row!(["loops", "bash-env"] => ["loop", "get"], Custom(|a| loops_get(a, "bash-env"))),
    row!(["ai-cli", "get"] => ["config", "get", "ai-cli"]),
    row!(["ai-cli", "set"] => ["config", "set", "ai-cli"]),
    row!(["metrics"] => ["report", "metrics"]),
    row!(["learning"] => ["report", "learning"]),
    row!(["cost", "report"] => ["report", "cost"]),
    row!(["cost", "extract-result-text"] => ["_cost", "extract-result-text"]),
    row!(["cost", "usage-json"] => ["_cost", "usage-json"]),
    row!(["config", "aliases"] => ["project", "list"]),
    row!(["config", "project"] => ["project", "get"]),
    row!(["config", "command-hints"] => ["project", "hints"]),
    row!(["config", "local-paths"] => ["config", "get", "local-paths"]),
    row!(["config", "worktree-root"] => ["config", "get", "worktree-root"]),
    row!(["config", "assignee"] => ["config", "get", "assignee"]),
    row!(["config", "instance"] => ["config", "get", "instance"]),
    // issues
    row!(["issues"] => ["issue"]),
    row!(["issues", "list"] => ["issue", "assigned"], Custom(issues_list)),
    row!(["issues", "comments"] => ["issue", "comments"], Custom(issues_comments)),
    row!(["issues", "comments", "mark-seen"] => ["issue", "comments"], Custom(issues_mark_seen)),
    row!(["issues", "images"] => ["issue", "images"], IssueRef3),
    row!(["risk"] => ["issue", "risk"]),
    row!(["risk", "score"] => ["issue", "risk"]),
    // gitlab verbs
    row!(["gitlab", "list-issues"] => ["issue", "list"], Custom(list_issues)),
    row!(["gitlab", "get-issue"] => ["issue", "get"], IssueRef2),
    row!(["gitlab", "cached-issue"] => ["issue", "get"], Custom(cached_issue)),
    row!(["gitlab", "post-issue-comment"] => ["issue", "comment"], IssueRef2),
    row!(["gitlab", "aggregate-issues"] => ["issue", "stats"], Custom(aggregate_issues)),
    row!(["gitlab", "get-mr"] => ["mr", "get"], MrRef2),
    row!(["gitlab", "get-diff"] => ["mr", "diff"], MrRef2),
    row!(["gitlab", "post-mr-comment"] => ["mr", "comment"], MrRef2),
    row!(["gitlab", "list-mrs"] => ["mr", "list"], Custom(list_mrs)),
    row!(["gitlab", "sync-issue"] => ["gitlab", "sync", "issue"], IssueRef2),
    row!(["gitlab", "sync-project"] => ["gitlab", "sync", "project"]),
    row!(["gitlab", "sync-group"] => ["gitlab", "sync", "group"]),
    row!(["gitlab", "list-instances"] => ["gitlab", "instances"]),
    row!(["gitlab", "list-projects"] => ["gitlab", "projects"]),
    row!(["gitlab", "project-info"] => ["project", "get"]),
    // runners / hidden plumbing
    row!(["mr-fix", "run"] => ["mr", "fix"]),
    row!(["mr-fix", "announce"] => ["_mr-fix", "announce"]),
    row!(["release-mr", "run"] => ["_job", "release-mr"]),
    row!(["inbox", "run"] => ["_job", "inbox"]),
    row!(["loopkit"] => ["_job", "loopkit"]),
    row!(["loopkit", "list"] => ["loop", "list"], Custom(|a| with_flag(a, "--kit"))),
    row!(["topic", "run"] => ["run", "topic-loop"]),
    // topic
    row!(["topic", "config", "names"] => ["topic", "list"]),
    row!(["topic", "config", "topic"] => ["topic", "get"]),
    row!(["topic", "seen", "get"] => ["topic", "seen"]),
    row!(["topic", "seen", "add"] => ["topic", "seen"], Custom(topic_seen_add)),
    // memory: task store (old memory-store) and project lessons (old memory)
    row!(["memory-store"] => ["memory"]),
    row!(["memory-store", "add"] => ["memory", "add"], Custom(memory_store_add)),
    row!(["memory-store", "get"] => ["memory", "get"], IssueRef2),
    row!(["memory", "get"] => ["project", "lesson", "list"], Custom(lesson_list)),
    row!(["memory", "add"] => ["project", "lesson", "add"], Custom(lesson_add)),
    // small renames
    row!(["events"] => ["event"]),
    row!(["messages"] => ["message"]),
    row!(["notify-loop"] => ["notify"], Custom(notify_loop)),
    row!(["status", "write"] => ["status", "set"]),
    row!(["status", "topic"] => ["status", "set"], Custom(status_topic)),
    row!(["timer", "cancel"] => ["timer", "remove"]),
    row!(["worktree", "new"] => ["worktree", "add"]),
    row!(["secrets"] => ["secret"]),
    row!(["secrets", "delete"] => ["secret", "remove"]),
    row!(["mcp", "add-playwright"] => ["mcp", "add", "playwright"]),
    row!(["mcp", "secret", "delete"] => ["mcp", "secret", "remove"]),
    row!(["auth", "google", "start"] => ["auth", "google", "login"]),
    row!(["auth", "linkedin", "start"] => ["auth", "linkedin", "login"]),
    row!(["linkedin-login"] => ["auth", "linkedin", "login"], Custom(linkedin_login)),
    row!(["approvals"] => ["approval"]),
    row!(["approvals", "show"] => ["approval", "get"]),
    row!(["webhook", "setup"] => ["webhook", "install"]),
    row!(["webhook", "off"] => ["webhook", "uninstall"]),
];

fn s(x: &str) -> String {
    x.to_string()
}

fn is_flag(x: &str) -> bool {
    x.starts_with('-')
}

/// Join the first `n` positionals with `f`; leave the rest. `None` if there are
/// fewer than `n` or any is a flag.
fn join_ref(a: &[String], n: usize, f: impl Fn(&[String]) -> String) -> Option<Vec<String>> {
    if a.len() < n || a[..n].iter().any(|x| is_flag(x)) {
        return None;
    }
    let mut out = vec![f(&a[..n])];
    out.extend_from_slice(&a[n..]);
    Some(out)
}

fn ref3(a: &[String]) -> Option<Vec<String>> {
    join_ref(a, 3, |t| format!("{}:{}#{}", t[0], t[1], t[2]))
}

fn apply(rule: ArgRewrite, rest: &[String]) -> Vec<String> {
    let help = rest.iter().any(|x| x == "--help" || x == "-h");
    let out = if help {
        None
    } else {
        match rule {
            ArgRewrite::Keep => None,
            IssueRef3 => ref3(rest),
            IssueRef2 => join_ref(rest, 2, |t| format!("{}#{}", t[0], t[1])),
            MrRef2 => join_ref(rest, 2, |t| format!("{}!{}", t[0], t[1])),
            Custom(f) => Some(f(rest)),
        }
    };
    out.unwrap_or_else(|| rest.to_vec())
}

fn with_flag(a: &[String], flag: &str) -> Vec<String> {
    let mut o = a.to_vec();
    o.push(s(flag));
    o
}

fn loops_get(a: &[String], field: &str) -> Vec<String> {
    match a.split_first() {
        Some((name, rest)) => {
            let mut o = vec![name.clone(), s(field)];
            o.extend_from_slice(rest);
            o
        }
        None => vec![],
    }
}

/// Old `issues list`: no args = configured user and aliases; two or more =
/// `<user> <alias>...`; exactly one is a usage error there, so here it is passed
/// on as a project (the new command rejects or accepts it on its own terms).
fn issues_list(a: &[String]) -> Vec<String> {
    if a.len() >= 2 {
        let mut o = vec![s("--user")];
        o.extend_from_slice(a);
        o
    } else {
        a.to_vec()
    }
}

fn issues_comments(a: &[String]) -> Vec<String> {
    match ref3(a) {
        Some(mut o) => {
            if o.len() >= 2 {
                let ex = o.remove(1);
                if !ex.is_empty() {
                    o.insert(1, s("--exclude-author"));
                    o.insert(2, ex);
                }
            }
            o
        }
        None => a.to_vec(),
    }
}

fn issues_mark_seen(a: &[String]) -> Vec<String> {
    match ref3(a) {
        Some(mut o) => {
            o.insert(1, s("--mark-seen"));
            o
        }
        None => a.to_vec(),
    }
}

fn cached_issue(a: &[String]) -> Vec<String> {
    match join_ref(a, 2, |t| format!("{}#{}", t[0], t[1])) {
        Some(mut o) => {
            o.insert(1, s("--cached"));
            o
        }
        None => a.to_vec(),
    }
}

/// `<project> [state] [labels...] [flags]`: flags (`--assignee=U`, `--author=U`)
/// are kept verbatim; the first extra positional is the state, the rest labels.
fn project_filters(a: &[String], labels: bool) -> Vec<String> {
    let Some((project, rest)) = a.split_first() else {
        return vec![];
    };
    let mut o = vec![project.clone()];
    let mut flags = vec![];
    let mut pos = 0;
    for x in rest {
        if is_flag(x) {
            flags.push(x.clone());
        } else if pos == 0 {
            o.push(s("--state"));
            o.push(x.clone());
            pos += 1;
        } else if labels {
            o.push(s("--label"));
            o.push(x.clone());
        } else {
            o.push(x.clone());
        }
    }
    o.extend(flags);
    o
}

fn list_issues(a: &[String]) -> Vec<String> {
    project_filters(a, true)
}

fn list_mrs(a: &[String]) -> Vec<String> {
    project_filters(a, false)
}

fn aggregate_issues(a: &[String]) -> Vec<String> {
    match a {
        [p, days, rest @ ..] if !is_flag(days) => {
            let mut o = vec![p.clone(), s("--days"), days.clone()];
            o.extend_from_slice(rest);
            o
        }
        _ => a.to_vec(),
    }
}

fn topic_seen_add(a: &[String]) -> Vec<String> {
    match a {
        [topic, url, rest @ ..] if !is_flag(topic) => {
            let mut o = vec![topic.clone(), s("--add"), url.clone()];
            if let Some((title, more)) = rest.split_first() {
                o.push(s("--title"));
                o.push(title.clone());
                o.extend_from_slice(more);
            }
            o
        }
        _ => a.to_vec(),
    }
}

/// `<alias> <iid> <lesson> [tags] [category]`
fn memory_store_add(a: &[String]) -> Vec<String> {
    let Some(mut o) = join_ref(a, 2, |t| format!("{}#{}", t[0], t[1])) else {
        return a.to_vec();
    };
    // o = [ref, lesson?, tags?, category?, extra...]
    let tail: Vec<String> = o.split_off(o.len().min(2));
    let mut it = tail.into_iter();
    if let Some(tags) = it.next().filter(|t| !t.is_empty()) {
        o.push(s("--tags"));
        o.push(tags);
    }
    if let Some(cat) = it.next().filter(|c| !c.is_empty()) {
        o.push(s("--category"));
        o.push(cat);
    }
    o.extend(it);
    o
}

/// Old project-lessons form: `<instance> <project_id> ...` where the first token is
/// not a ref (no `#`, `:`) and not a flag. New `memory get|add` always starts with a `<project>#<iid>`.
fn old_lesson_form(rest: &[String], min: usize) -> bool {
    rest.len() >= min && !is_flag(&rest[0]) && !rest[0].contains('#') && !rest[0].contains(':')
}

fn lesson_list(a: &[String]) -> Vec<String> {
    join_ref(a, 2, |t| format!("{}:{}", t[0], t[1])).unwrap_or_else(|| a.to_vec())
}

/// `<instance> <pid> <lesson> [issue_iid] [tags]`
fn lesson_add(a: &[String]) -> Vec<String> {
    let Some(mut o) = join_ref(a, 2, |t| format!("{}:{}", t[0], t[1])) else {
        return a.to_vec();
    };
    let tail: Vec<String> = o.split_off(o.len().min(2));
    let mut it = tail.into_iter();
    if let Some(iid) = it.next().filter(|t| !t.is_empty()) {
        o.push(s("--from-issue"));
        o.push(iid);
    }
    if let Some(tags) = it.next().filter(|t| !t.is_empty()) {
        o.push(s("--tags"));
        o.push(tags);
    }
    o.extend(it);
    o
}

fn notify_loop(a: &[String]) -> Vec<String> {
    match a.split_first() {
        Some((l, rest)) if !is_flag(l) => {
            let mut o = vec![s("--loop"), l.clone()];
            o.extend_from_slice(rest);
            o
        }
        _ => a.to_vec(),
    }
}

fn status_topic(a: &[String]) -> Vec<String> {
    match a {
        [name, state, rest @ ..] if !is_flag(name) && !is_flag(state) => {
            let mut o = vec![state.clone(), s("--topic"), name.clone()];
            o.extend_from_slice(rest);
            o
        }
        _ => a.to_vec(),
    }
}

fn linkedin_login(a: &[String]) -> Vec<String> {
    match a.split_first() {
        Some((acc, rest)) if !is_flag(acc) => {
            let mut o = vec![s("--account"), acc.clone(), s("--browser")];
            o.extend_from_slice(rest);
            o
        }
        _ => with_flag(a, "--browser"),
    }
}

/// Extra applicability guard for rows whose old spelling collides with a new one.
fn applies(a: &Alias, rest: &[String]) -> bool {
    match a.old {
        ["memory", "get"] => old_lesson_form(rest, 2),
        ["memory", "add"] => old_lesson_form(rest, 3),
        // Only the bare form ran the loop; `topic run <extra|--help>` keeps its own answers.
        ["topic", "run"] => rest.is_empty(),
        _ => true,
    }
}

pub struct Rewritten {
    pub argv: Vec<String>,
    pub notice: Option<String>,
}

/// Rewrite an old-spelling argv (program name excluded) to the new one.
pub fn rewrite(argv: &[String]) -> Rewritten {
    let (core, instance): (Vec<String>, Option<String>) =
        if argv.len() >= 2 && argv[0] == "gitlab" && argv[1].starts_with("--instance=") {
            let mut c = vec![argv[0].clone()];
            c.extend_from_slice(&argv[2..]);
            (c, Some(argv[1].clone()))
        } else {
            (argv.to_vec(), None)
        };
    let mut best: Option<&Alias> = None;
    for a in ALIASES {
        let n = a.old.len();
        if n > core.len() || !a.old.iter().zip(&core).all(|(o, t)| o == t) {
            continue;
        }
        if !applies(a, &core[n..]) {
            continue;
        }
        if best.is_none_or(|b| n > b.old.len()) {
            best = Some(a);
        }
    }
    let Some(a) = best else {
        return Rewritten {
            argv: argv.to_vec(),
            notice: None,
        };
    };
    let mut out: Vec<String> = a.new.iter().map(|x| s(x)).collect();
    out.extend(apply(a.args, &core[a.old.len()..]));
    out.extend(instance);
    // A bare-noun rename (`events` -> `event`) names the subcommand too.
    let sub = match (a.args, a.old.len()) {
        (ArgRewrite::Keep, 1) => core.get(1).filter(|x| !is_flag(x)).map(|x| format!(" {x}")),
        _ => None,
    }
    .unwrap_or_default();
    Rewritten {
        argv: out,
        notice: Some(format!(
            "loopx: '{}{sub}' is now '{}{sub}'",
            a.old.join(" "),
            a.new.join(" ")
        )),
    }
}

fn token_prefix(long: &[&str], short: &[&str]) -> bool {
    short.len() <= long.len() && long.iter().zip(short).all(|(l, s)| l == s)
}

/// Every old spelling whose new command is `new_prefix`, below it, or above it
/// (token boundary), for allow/deny pattern generation.
pub fn old_spellings(new_prefix: &str) -> Vec<String> {
    let p: Vec<&str> = new_prefix.split_whitespace().collect();
    let mut out: Vec<String> = vec![];
    for a in ALIASES {
        if token_prefix(a.new, &p) || token_prefix(&p, a.new) {
            let o = a.old.join(" ");
            if !out.contains(&o) {
                out.push(o);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }
    fn rw(a: &[&str]) -> Vec<String> {
        rewrite(&v(a)).argv
    }

    #[test]
    fn loop_cost_stays_a_loop_verb() {
        let r = rewrite(&v(&["loop", "cost", "--events-dir", "e"]));
        assert_eq!(r.argv, v(&["loop", "cost", "--events-dir", "e"]));
        assert!(r.notice.is_none());
    }

    #[test]
    fn every_spec_row_rewrites() {
        let rows: &[(&[&str], &[&str])] = &[
            (
                &["memory-store", "add", "web", "42", "fix x", "a,b", "bug"],
                &[
                    "memory",
                    "add",
                    "web#42",
                    "fix x",
                    "--tags",
                    "a,b",
                    "--category",
                    "bug",
                ],
            ),
            (
                &["memory-store", "add", "web", "42", "fix x"],
                &["memory", "add", "web#42", "fix x"],
            ),
            (
                &["memory-store", "get", "web", "42"],
                &["memory", "get", "web#42"],
            ),
            (&["memory-store", "list", "web"], &["memory", "list", "web"]),
            (&["memory-store", "graph"], &["memory", "graph"]),
            (
                &["gitlab", "get-issue", "web", "42"],
                &["issue", "get", "web#42"],
            ),
            (
                &["gitlab", "cached-issue", "web", "42"],
                &["issue", "get", "web#42", "--cached"],
            ),
            (
                &["gitlab", "post-issue-comment", "web", "42", "hi"],
                &["issue", "comment", "web#42", "hi"],
            ),
            (&["gitlab", "get-mr", "web", "7"], &["mr", "get", "web!7"]),
            (
                &["gitlab", "get-diff", "web", "7"],
                &["mr", "diff", "web!7"],
            ),
            (
                &["gitlab", "post-mr-comment", "web", "7", "hi"],
                &["mr", "comment", "web!7", "hi"],
            ),
            (
                &[
                    "gitlab",
                    "list-issues",
                    "web",
                    "opened",
                    "bug",
                    "ui",
                    "--assignee=me",
                    "--author=you",
                ],
                &[
                    "issue",
                    "list",
                    "web",
                    "--state",
                    "opened",
                    "--label",
                    "bug",
                    "--label",
                    "ui",
                    "--assignee=me",
                    "--author=you",
                ],
            ),
            (&["gitlab", "list-issues", "web"], &["issue", "list", "web"]),
            (
                &["gitlab", "list-mrs", "web", "merged", "--author=u"],
                &["mr", "list", "web", "--state", "merged", "--author=u"],
            ),
            (
                &["gitlab", "aggregate-issues", "web", "14"],
                &["issue", "stats", "web", "--days", "14"],
            ),
            (
                &["gitlab", "aggregate-issues", "web"],
                &["issue", "stats", "web"],
            ),
            (
                &["gitlab", "sync-issue", "web", "4"],
                &["gitlab", "sync", "issue", "web#4"],
            ),
            (
                &["gitlab", "sync-project", "web"],
                &["gitlab", "sync", "project", "web"],
            ),
            (
                &["gitlab", "sync-group", "g/x"],
                &["gitlab", "sync", "group", "g/x"],
            ),
            (&["gitlab", "list-instances"], &["gitlab", "instances"]),
            (&["gitlab", "list-projects"], &["gitlab", "projects"]),
            (
                &["gitlab", "project-info", "web"],
                &["project", "get", "web"],
            ),
            (
                &["issues", "comments", "gitlab", "123", "42", "bot"],
                &[
                    "issue",
                    "comments",
                    "gitlab:123#42",
                    "--exclude-author",
                    "bot",
                ],
            ),
            (
                &["issues", "comments", "gitlab", "123", "42"],
                &["issue", "comments", "gitlab:123#42"],
            ),
            (
                &["issues", "comments", "mark-seen", "gitlab", "123", "42"],
                &["issue", "comments", "gitlab:123#42", "--mark-seen"],
            ),
            (
                &["issues", "images", "gitlab", "123", "9"],
                &["issue", "images", "gitlab:123#9"],
            ),
            (&["issues", "list"], &["issue", "assigned"]),
            (
                &["issues", "list", "me", "web", "api"],
                &["issue", "assigned", "--user", "me", "web", "api"],
            ),
            (
                &["risk", "score", "--title", "T", "--description", "D"],
                &["issue", "risk", "--title", "T", "--description", "D"],
            ),
            (
                &["memory", "get", "gitlab", "123"],
                &["project", "lesson", "list", "gitlab:123"],
            ),
            (
                &["memory", "add", "gitlab", "123", "lesson", "42", "a,b"],
                &[
                    "project",
                    "lesson",
                    "add",
                    "gitlab:123",
                    "lesson",
                    "--from-issue",
                    "42",
                    "--tags",
                    "a,b",
                ],
            ),
            (
                &["memory", "add", "gitlab", "123", "lesson"],
                &["project", "lesson", "add", "gitlab:123", "lesson"],
            ),
            (
                &["notify-loop", "topic-loop", "hi"],
                &["notify", "--loop", "topic-loop", "hi"],
            ),
            (&["loops", "names"], &["loop", "list"]),
            (
                &["loops", "timeout-seconds", "x"],
                &["loop", "get", "x", "timeout-seconds"],
            ),
            (
                &["loops", "entry-point", "x"],
                &["loop", "get", "x", "entry-point"],
            ),
            (
                &["loops", "log-suffix", "x"],
                &["loop", "get", "x", "log-suffix"],
            ),
            (
                &["loops", "emit-run-events", "x"],
                &["loop", "get", "x", "emit-run-events"],
            ),
            (
                &["loops", "bash-env", "x"],
                &["loop", "get", "x", "bash-env"],
            ),
            (&["ai-cli", "get"], &["config", "get", "ai-cli"]),
            (
                &["ai-cli", "set", "codex"],
                &["config", "set", "ai-cli", "codex"],
            ),
            (&["config", "aliases"], &["project", "list"]),
            (&["config", "project", "web"], &["project", "get", "web"]),
            (
                &["config", "command-hints", "web"],
                &["project", "hints", "web"],
            ),
            (
                &["config", "local-paths"],
                &["config", "get", "local-paths"],
            ),
            (
                &["config", "worktree-root"],
                &["config", "get", "worktree-root"],
            ),
            (&["config", "assignee"], &["config", "get", "assignee"]),
            (&["config", "instance"], &["config", "get", "instance"]),
            (
                &["status", "write", "running", "--loop", "x"],
                &["status", "set", "running", "--loop", "x"],
            ),
            (
                &["status", "topic", "ai", "done"],
                &["status", "set", "done", "--topic", "ai"],
            ),
            (
                &["topic", "seen", "add", "ai", "u", "t"],
                &["topic", "seen", "ai", "--add", "u", "--title", "t"],
            ),
            (&["topic", "seen", "get", "ai"], &["topic", "seen", "ai"]),
            (&["topic", "config", "names"], &["topic", "list"]),
            (&["topic", "config", "topic", "ai"], &["topic", "get", "ai"]),
            (&["topic", "run"], &["run", "topic-loop"]),
            (&["timer", "cancel", "7"], &["timer", "remove", "7"]),
            (
                &["worktree", "new", "a", "b", "c", "d"],
                &["worktree", "add", "a", "b", "c", "d"],
            ),
            (
                &["linkedin-login", "acc1"],
                &[
                    "auth",
                    "linkedin",
                    "login",
                    "--account",
                    "acc1",
                    "--browser",
                ],
            ),
            (&["loop", "run", "x.yaml"], &["loop", "exec", "x.yaml"]),
            (&["cost", "report"], &["report", "cost"]),
            (&["loop", "ledger", "backfill"], &["event", "backfill"]),
            (&["ledger", "backfill"], &["event", "backfill"]),
            (&["metrics"], &["report", "metrics"]),
            (&["learning"], &["report", "learning"]),
            (
                &["cost", "extract-result-text"],
                &["_cost", "extract-result-text"],
            ),
            (&["cost", "usage-json"], &["_cost", "usage-json"]),
            (&["mr-fix", "run", "a:p!1"], &["mr", "fix", "a:p!1"]),
            (
                &["mr-fix", "announce", "plan"],
                &["_mr-fix", "announce", "plan"],
            ),
            (&["release-mr", "run", "j"], &["_job", "release-mr", "j"]),
            (&["inbox", "run", "r"], &["_job", "inbox", "r"]),
            (&["loopkit", "plug", "r"], &["_job", "loopkit", "plug", "r"]),
            (&["loopkit", "list"], &["loop", "list", "--kit"]),
            (&["events", "emit"], &["event", "emit"]),
            (&["events", "list"], &["event", "list"]),
            (&["messages", "read"], &["message", "read"]),
            (&["secrets", "list"], &["secret", "list"]),
            (&["secrets", "delete", "k"], &["secret", "remove", "k"]),
            (&["mcp", "add-playwright"], &["mcp", "add", "playwright"]),
            (
                &["mcp", "secret", "delete", "k"],
                &["mcp", "secret", "remove", "k"],
            ),
            (&["auth", "google", "start"], &["auth", "google", "login"]),
            (
                &["auth", "linkedin", "start"],
                &["auth", "linkedin", "login"],
            ),
            (&["approvals", "show", "1"], &["approval", "get", "1"]),
            (&["approvals", "list"], &["approval", "list"]),
            (&["webhook", "setup"], &["webhook", "install"]),
            (&["webhook", "off"], &["webhook", "uninstall"]),
        ];
        for (old, new) in rows {
            assert_eq!(rw(old), v(new), "old: {old:?}");
            assert!(rewrite(&v(old)).notice.is_some(), "no notice for {old:?}");
        }
    }

    #[test]
    fn topic_run_with_arguments_is_not_rewritten() {
        for a in [&["topic", "run", "a"][..], &["topic", "run", "--help"]] {
            let r = rewrite(&v(a));
            assert_eq!(r.argv, v(a));
            assert!(r.notice.is_none());
        }
    }

    #[test]
    fn new_spellings_pass_through() {
        for a in [
            &["issue", "get", "web#1"][..],
            &["mr", "open", "x"],
            &["notify", "hi"],
            &["memory", "get", "web#1"],
            &["memory", "add", "web#1", "lesson"],
            &["config", "get", "ai-cli"],
            &["gitlab", "whoami"],
            &["gitlab", "cache", "get-issue", "x"],
            &["topic", "report", "x", "{}"],
            &[],
        ] {
            let r = rewrite(&v(a));
            assert_eq!(r.argv, v(a));
            assert_eq!(r.notice, None);
        }
    }

    #[test]
    fn notice_names_old_and_new() {
        assert_eq!(
            rewrite(&v(&["events", "emit"])).notice.as_deref(),
            Some("loopx: 'events emit' is now 'event emit'")
        );
    }

    #[test]
    fn help_flag_on_old_spelling_is_rewritten() {
        let r = rewrite(&v(&["memory-store", "--help"]));
        assert_eq!(r.argv, v(&["memory", "--help"]));
        assert!(r.notice.is_some());
        assert_eq!(rw(&["notify-loop", "-h"]), v(&["notify", "-h"]));
    }

    #[test]
    fn instance_flag_is_kept_at_the_end() {
        assert_eq!(
            rw(&["gitlab", "--instance=x", "get-issue", "web", "4"]),
            v(&["issue", "get", "web#4", "--instance=x"])
        );
        assert_eq!(
            rw(&["gitlab", "--instance=x", "whoami"]),
            v(&["gitlab", "--instance=x", "whoami"])
        );
    }

    #[test]
    fn longest_match_wins() {
        assert_eq!(
            rw(&["issues", "comments", "mark-seen", "g", "1", "2"]),
            v(&["issue", "comments", "g:1#2", "--mark-seen"])
        );
        assert_eq!(rw(&["issues", "other", "x"]), v(&["issue", "other", "x"]));
    }

    #[test]
    fn old_spellings_cover_merged_nouns() {
        let s = old_spellings("issue");
        for want in [
            "issues",
            "risk",
            "gitlab get-issue",
            "gitlab post-issue-comment",
        ] {
            assert!(s.iter().any(|x| x == want), "missing {want}");
        }
        let c = old_spellings("config get");
        assert!(c.iter().any(|x| x == "ai-cli get"));
        assert!(!c.iter().any(|x| x == "config aliases"));
        assert!(!old_spellings("mr").iter().any(|x| x == "issues"));
    }
}
