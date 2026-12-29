//! The `loopx` command tree: grouped top-level help, real `--help` on every
//! subcommand, and the new `loop`/`report`/`config`/`project` spellings
//! printing exactly what the old ones print. Real subprocesses, scratch homes.

use std::path::Path;
use std::process::{Command, Output};

/// The visible top-level names, in help order (mirrors `tree::HELP_GROUPS`).
const VISIBLE: &[&str] = &[
    "serve",
    "doctor",
    "update",
    "watch",
    "run",
    "review",
    "loop",
    "report",
    "config",
    "project",
    "issue",
    "mr",
    "approval",
    "auth",
    "secret",
    "mcp",
    "slack",
    "webhook",
    "shared",
    "timer",
    "screenshot",
    "gitlab",
    "worktree",
    "memory",
    "event",
    "notify",
    "topic",
    "status",
    "message",
];

const HIDDEN: &[&str] = &[
    "queue-worker",
    "chat-tool",
    "automation-tool",
    "bot-tool",
    "app",
    "_entry",
    "scheduler",
    "mcp-launch",
    "_chat-eval-stub",
    "_agent-hook",
    "_acp",
    "_node-shim",
    "_sheet-text",
    "_cost",
    "_job",
    "_mr-fix",
];

fn lx(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_loopx"))
        .args(args)
        .stdin(std::process::Stdio::null())
        .env("LOOP_ENGINEERING_HOME", home.join("loopx"))
        .env("HOME", home.join("home"))
        .env("LOOPX_ROOT", home.join("root"))
        .env("LOOP_UPDATE_DIR", home.join("update"))
        .env("LOOP_EVENTS_DIR", home.join("events"))
        .current_dir(home)
        .output()
        .unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

fn sandbox() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("loopx")).unwrap();
    std::fs::create_dir_all(d.path().join("home")).unwrap();
    d
}

fn write(home: &Path, name: &str, body: &str) {
    std::fs::write(home.join("loopx").join(name), body).unwrap();
}

/// The first word of each line that starts with exactly two spaces.
fn listed(help: &str) -> Vec<String> {
    help.lines()
        .filter(|l| l.starts_with("  ") && !l.starts_with("   "))
        .filter_map(|l| l.split_whitespace().next())
        .filter(|w| !w.starts_with('-'))
        .map(str::to_string)
        .collect()
}

/// `old` and `new` print the same stdout and exit code; `old` names `new` on stderr.
fn same(home: &Path, old: &[&str], new: &[&str], hint: &str) {
    let o = lx(home, old);
    let n = lx(home, new);
    assert_eq!(out(&o), out(&n), "stdout of {old:?} vs {new:?}");
    assert_eq!(o.status.code(), n.status.code(), "{}\n{}", err(&o), err(&n));
    assert!(
        err(&o).contains(&format!("is now '{hint}'")),
        "{old:?} stderr: {}",
        err(&o)
    );
    assert!(!err(&n).contains("is now"), "{new:?} stderr: {}", err(&n));
}

#[test]
fn top_help_lists_each_visible_command_once() {
    let d = sandbox();
    let o = lx(d.path(), &["--help"]);
    assert!(o.status.success(), "{}", err(&o));
    let help = out(&o);
    let words = listed(&help);
    for name in VISIBLE {
        let n = words.iter().filter(|w| w == name).count();
        assert_eq!(n, 1, "{name} listed {n} times in:\n{help}");
    }
    for name in HIDDEN {
        assert!(
            !words.iter().any(|w| w == name),
            "hidden {name} listed in:\n{help}"
        );
    }
    for group in [
        "Everyday:",
        "Connectors and setup:",
        "Used by loops:",
        "For your agents:",
    ] {
        assert!(help.contains(group), "{group} missing in:\n{help}");
    }
}

/// Walk `noun [verb [verb]]` as `--help` lists them.
fn walk(home: &Path, path: &mut Vec<String>, seen: &mut usize) {
    let args: Vec<&str> = path.iter().map(String::as_str).chain(["--help"]).collect();
    let o = lx(home, &args);
    let help = out(&o);
    assert!(o.status.success(), "{args:?}: {}", err(&o));
    let usage = format!("Usage: loopx {}", path.join(" "));
    assert!(help.starts_with(&usage), "{args:?} help:\n{help}");
    *seen += 1;
    let Some((_, commands)) = help.split_once("\nCommands:\n") else {
        return;
    };
    let section = commands.split("\n\n").next().unwrap_or("");
    for verb in listed(section) {
        assert_ne!(verb, "help", "{path:?} has a help subcommand");
        path.push(verb);
        walk(home, path, seen);
        path.pop();
    }
}

#[test]
fn every_subcommand_has_real_help() {
    let d = sandbox();
    let mut seen = 0;
    for noun in VISIBLE {
        walk(d.path(), &mut vec![noun.to_string()], &mut seen);
    }
    // loop (11) + report (3) + config (3) + project (4 + lesson's 2) at least.
    assert!(seen > VISIBLE.len() + 20, "only {seen} help pages");
    let o = lx(d.path(), &["loop", "get", "--help"]);
    assert!(out(&o).contains("entry-point"), "{}", out(&o));
}

const LOOPS: &str = r#"[
  {"name": "alpha", "entry_point": "bin.a", "timeout_seconds": 60, "log_suffix": "-a", "emit_run_events": true},
  {"name": "beta", "entry_point": "bin.b", "timeout_seconds": 30}
]"#;

#[test]
fn loop_list_matches_loops_names() {
    let d = sandbox();
    write(d.path(), "loops.json", LOOPS);
    same(
        d.path(),
        &["loops", "names"],
        &["loop", "list"],
        "loop list",
    );
    assert!(out(&lx(d.path(), &["loop", "list"])).starts_with("alpha\nbeta\n"));
    for field in [
        "entry-point",
        "timeout-seconds",
        "log-suffix",
        "emit-run-events",
        "bash-env",
    ] {
        same(
            d.path(),
            &["loops", field, "alpha"],
            &["loop", "get", "alpha", field],
            "loop get",
        );
    }
    same(
        d.path(),
        &["loops", "entry-point", "nope"],
        &["loop", "get", "nope", "entry-point"],
        "loop get",
    );
    same(
        d.path(),
        &["loopkit", "list"],
        &["loop", "list", "--kit"],
        "loop list",
    );
    assert_eq!(
        lx(d.path(), &["loop", "get", "alpha", "bogus"])
            .status
            .code(),
        Some(2)
    );
}

const PROJECTS: &str = r#"{
  "gitlab_instance": "g",
  "assignee_username": "someone",
  "worktree_root": "/tmp/wt",
  "projects": {
    "web": {"project_id": 123, "local_path": "/w", "target_branch": "main",
            "install_cmd": "make", "lint_cmd": "", "test_cmd": "make test"},
    "api": {"project_id": "grp/api", "local_path": "/a"}
  }
}"#;

#[test]
fn project_get_matches_config_project() {
    let d = sandbox();
    write(d.path(), "projects.json", PROJECTS);
    same(
        d.path(),
        &["config", "project", "web"],
        &["project", "get", "web"],
        "project get",
    );
    same(
        d.path(),
        &["config", "project", "nope"],
        &["project", "get", "nope"],
        "project get",
    );
    same(
        d.path(),
        &["config", "command-hints", "web"],
        &["project", "hints", "web"],
        "project hints",
    );
    assert!(out(&lx(d.path(), &["project", "get", "web"])).contains("\"hints\""));
}

#[test]
fn project_list_matches_config_aliases() {
    let d = sandbox();
    write(d.path(), "projects.json", PROJECTS);
    same(
        d.path(),
        &["config", "aliases"],
        &["project", "list"],
        "project list",
    );
    assert_eq!(out(&lx(d.path(), &["project", "list"])), "web\napi\n");
    for key in ["local-paths", "worktree-root", "assignee", "instance"] {
        same(
            d.path(),
            &["config", key],
            &["config", "get", key],
            &format!("config get {key}"),
        );
    }
}

#[test]
fn config_get_ai_cli_matches_ai_cli_get() {
    let d = sandbox();
    write(d.path(), "ai_cli.json", r#"{"cli": "codex"}"#);
    same(
        d.path(),
        &["ai-cli", "get"],
        &["config", "get", "ai-cli"],
        "config get ai-cli",
    );
    let o = lx(d.path(), &["config", "set", "ai-cli", "nope"]);
    let old = lx(d.path(), &["ai-cli", "set", "nope"]);
    assert_eq!(o.status.code(), old.status.code());
    let o = lx(d.path(), &["config", "set", "ai-cli", "claude"]);
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(out(&lx(d.path(), &["config", "get", "ai-cli"])), "claude\n");
    let o = lx(d.path(), &["config", "set", "assignee", "x"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(err(&o).contains("read-only"), "{}", err(&o));
}

#[test]
fn report_learning_rejects_unknown_flag() {
    let d = sandbox();
    std::fs::create_dir_all(d.path().join("events")).unwrap();
    let o = lx(d.path(), &["report", "learning", "--bogus"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    let ev = d.path().join("events");
    let ev = ev.to_str().unwrap();
    same(
        d.path(),
        &["learning", "--days", "3", "--events-dir", ev],
        &["report", "learning", "--days", "3", "--events-dir", ev],
        "report learning",
    );
    same(
        d.path(),
        &["metrics", "--days", "3", "--events-dir", ev],
        &["report", "metrics", "--days", "3", "--events-dir", ev],
        "report metrics",
    );
    same(
        d.path(),
        &["cost", "report", "--days", "3", "--events-dir", ev],
        &["report", "cost", "--days", "3", "--events-dir", ev],
        "report cost",
    );
    same(
        d.path(),
        &["metrics", "--days", "x"],
        &["report", "metrics", "--days", "x"],
        "report metrics",
    );
}

#[test]
fn project_lesson_list_matches_memory_get() {
    let d = sandbox();
    write(d.path(), "projects.json", PROJECTS);
    let o = lx(
        d.path(),
        &[
            "project",
            "lesson",
            "add",
            "g:123",
            "first lesson",
            "--from-issue",
            "7",
            "--tags",
            "a,b",
        ],
    );
    assert!(o.status.success(), "{}", err(&o));
    let o = lx(
        d.path(),
        &[
            "project",
            "lesson",
            "add",
            "web",
            "second",
            "--from-issue",
            "8",
            "--tags",
            "c",
        ],
    );
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(out(&o), "OK\n");
    same(
        d.path(),
        &["memory", "get", "g", "123"],
        &["project", "lesson", "list", "g:123"],
        "project lesson list",
    );
    let by_alias = out(&lx(d.path(), &["project", "lesson", "list", "web"]));
    assert_eq!(by_alias, out(&lx(d.path(), &["memory", "get", "g", "123"])));
    assert!(by_alias.contains("first lesson") && by_alias.contains("second"));
    assert!(by_alias.contains("\"issue_iid\": 8"), "{by_alias}");
}

#[test]
fn old_lesson_write_points_to_project_lesson_add_and_writes_nothing() {
    let d = sandbox();
    write(d.path(), "projects.json", PROJECTS);
    let before = files(d.path());
    for args in [
        &["memory", "add", "g", "123", "first lesson", "7", "a,b"][..],
        &["memory", "add", "g", "123", "first lesson"],
        &["memory", "add", "web", "first lesson"],
    ] {
        let o = lx(d.path(), args);
        assert_eq!(o.status.code(), Some(1), "{args:?}: {}", err(&o));
        assert_eq!(out(&o), "", "{args:?}");
        assert_eq!(
            err(&o),
            "loopx: 'memory add' takes an issue ref: task memory is 'loopx memory add <alias>#<iid> <lesson>'; project lessons moved to 'loopx project lesson add <project> <lesson>'\n",
            "{args:?}"
        );
    }
    assert_eq!(files(d.path()), before, "nothing written");
    let lessons = out(&lx(d.path(), &["project", "lesson", "list", "g:123"]));
    assert!(!lessons.contains("first lesson"), "{lessons}");
    // A real issue ref still records task memory.
    let o = lx(d.path(), &["memory", "add", "web#4", "a lesson"]);
    assert!(o.status.success(), "{}", err(&o));
}

#[test]
fn hidden_plumbing_still_runs() {
    let d = sandbox();
    let f = d.path().join("cli.json");
    std::fs::write(&f, r#"{"result": "hello", "total_cost_usd": 0.1}"#).unwrap();
    let f = f.to_str().unwrap();
    same(
        d.path(),
        &["cost", "extract-result-text", "--cli-output-file", f],
        &["_cost", "extract-result-text", "--cli-output-file", f],
        "_cost extract-result-text",
    );
    same(
        d.path(),
        &["loopkit", "nope", "r1"],
        &["_job", "loopkit", "nope", "r1"],
        "_job loopkit nope",
    );
    same(
        d.path(),
        &["release-mr", "run", "bad id!"],
        &["_job", "release-mr", "bad id!"],
        "_job release-mr",
    );
    let no_sheet = lx(d.path(), &["_sheet-text", f, f]);
    assert_eq!(no_sheet.status.code(), Some(1), "{}", err(&no_sheet));
}

#[test]
fn old_spellings_of_forwarded_nouns_still_reach_their_handlers() {
    let d = sandbox();
    // A one-token old `issues comments` is no reference: the new command's usage error.
    let o = lx(d.path(), &["issues", "comments", "only-one"]);
    assert!(err(&o).contains("is now 'issue comments'"), "{}", err(&o));
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    // risk score: the old handler's output through `issue risk`.
    let o = lx(
        d.path(),
        &["risk", "score", "--title", "t", "--description", "d"],
    );
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).starts_with('{'), "{}", out(&o));
    let n = lx(
        d.path(),
        &["issue", "risk", "--title", "t", "--description", "d"],
    );
    assert_eq!(out(&o), out(&n), "{}", err(&n));
    // timer cancel -> timer remove, typed directly too.
    let o = lx(d.path(), &["timer", "cancel", "nope"]);
    let n = lx(d.path(), &["timer", "remove", "nope"]);
    assert_eq!(o.status.code(), n.status.code(), "{}\n{}", err(&o), err(&n));
    assert_eq!(out(&o), out(&n));
}

#[test]
fn loop_cost_prints_the_run_ledger_report() {
    let d = sandbox();
    let ev = d.path().join("events");
    std::fs::create_dir_all(&ev).unwrap();
    let o = lx(
        d.path(),
        &["loop", "cost", "--events-dir", ev.to_str().unwrap()],
    );
    assert!(o.status.success(), "{}", err(&o));
    // Byte for byte what `loop_cmd::cmd_cost` printed at the base commit
    // (the `-0.00` of an empty ledger included).
    assert_eq!(
        out(&o),
        "Loop Cost Report\n\nRuns                  0\nEstimated Cost       $-0.00\n"
    );
    assert!(!err(&o).contains("is now"), "{}", err(&o));
}

/// `~/.gitlab/config.json`: what the old `gitlab project-info|list-projects` read.
const GITLAB: &str = r#"{
  "default_instance": "g",
  "instances": {"g": {"url": "https://gitlab.example.invalid"}},
  "projects": {
    "web": {"project_id": "123", "instance": "g", "bundle": "team-web", "description": "The web app"},
    "ops": {"project_id": "grp/ops", "instance": "g"}
  }
}"#;

const PROJECTS_STR_ID: &str = r#"{
  "gitlab_instance": "g",
  "projects": {"web": {"project_id": "123", "local_path": "/w", "target_branch": "main"}}
}"#;

fn gitlab_fixture(home: &Path) {
    let dir = home.join("home").join(".gitlab");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config.json"), GITLAB).unwrap();
}

fn json(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap_or_else(|e| panic!("{e}: {s}"))
}

#[test]
fn project_get_is_superset_of_project_info() {
    let d = sandbox();
    gitlab_fixture(d.path());
    write(d.path(), "projects.json", PROJECTS_STR_ID);
    // What `gitlab project-info web` printed at the base commit.
    let info = serde_json::json!({"project_id": "123", "instance": "g", "bundle": "team-web"});
    let o = lx(d.path(), &["project", "get", "web"]);
    assert!(o.status.success(), "{}", err(&o));
    let got = json(&out(&o));
    for (k, v) in info.as_object().unwrap() {
        assert_eq!(&got[k], v, "{k} in {got}");
    }
    // Today's `config project` keys are still there.
    assert_eq!(got["local_path"], "/w");
    assert!(got["hints"].is_object(), "{got}");
    same(
        d.path(),
        &["gitlab", "project-info", "web"],
        &["project", "get", "web"],
        "project get",
    );
    // No gitlab entry: bundle is null, project_id stays.
    let d = sandbox();
    write(d.path(), "projects.json", PROJECTS_STR_ID);
    let got = json(&out(&lx(d.path(), &["project", "get", "web"])));
    assert_eq!(got["bundle"], serde_json::Value::Null, "{got}");
    assert_eq!(got["project_id"], "123");
}

#[test]
fn project_get_resolves_gitlab_config_only_alias() {
    let d = sandbox();
    gitlab_fixture(d.path());
    write(d.path(), "projects.json", PROJECTS_STR_ID);
    let o = lx(d.path(), &["project", "get", "ops"]);
    assert!(o.status.success(), "{}", err(&o));
    let got = json(&out(&o));
    assert_eq!(got["project_id"], "grp/ops");
    assert_eq!(got["instance"], "g");
    assert_eq!(got["bundle"], serde_json::Value::Null);
    // With no projects.json at all, too.
    let d = sandbox();
    gitlab_fixture(d.path());
    let o = lx(d.path(), &["project", "get", "ops"]);
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(json(&out(&o))["project_id"], "grp/ops");
    // Unknown everywhere: still an error.
    assert_eq!(
        lx(d.path(), &["project", "get", "nope"]).status.code(),
        Some(1)
    );
}

#[test]
fn gitlab_projects_matches_old_list_projects() {
    let d = sandbox();
    gitlab_fixture(d.path());
    same(
        d.path(),
        &["gitlab", "list-projects"],
        &["gitlab", "projects"],
        "gitlab projects",
    );
    let o = lx(d.path(), &["gitlab", "projects"]);
    assert!(o.status.success(), "{}", err(&o));
    // The old human table, verbatim.
    assert_eq!(
        out(&o),
        "Available project aliases:\n  - web\n    Project ID: 123\n    Instance: g\n    Description: The web app\n\n  - ops\n    Project ID: grp/ops\n    Instance: g\n    Description: No description\n\n"
    );
}

/// A synced issue in the sandbox's gitlab cache (`~/.gitlab/cache/g/projects/123/issues/42.json`).
fn seed_issue(home: &Path) {
    let dir = home.join("home/.gitlab/cache/g/projects/123/issues");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("42.json"),
        r#"{"iid": 42, "title": "Cached", "notes": [
            {"id": 1, "body": "from pm", "author": {"username": "pm"}},
            {"id": 2, "body": "from bot", "author": {"username": "bot"}}],
          "_notes": {"loop_last_seen_note_id": "0"}}"#,
    )
    .unwrap();
}

#[test]
fn issue_get_cached_matches_cached_issue() {
    let d = sandbox();
    // The fixture's `web` names a bundle that is not configured: use a plain alias.
    let dir = d.path().join("home/.gitlab");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("config.json"),
        r#"{"default_instance": "g", "instances": {"g": {"url": "https://gitlab.example.invalid", "token": "t"}},
           "projects": {"web": {"project_id": "123", "instance": "g"}}}"#,
    )
    .unwrap();
    seed_issue(d.path());
    same(
        d.path(),
        &["gitlab", "cached-issue", "web", "42"],
        &["issue", "get", "web#42", "--cached"],
        "issue get",
    );
    same(
        d.path(),
        &["gitlab", "--instance=g", "cached-issue", "123", "42"],
        &["issue", "get", "g:123#42", "--cached"],
        "issue get",
    );
    let o = lx(d.path(), &["issue", "get", "web#42", "--cached"]);
    assert!(
        out(&o).contains("\"title\": \"Cached\""),
        "{}{}",
        out(&o),
        err(&o)
    );
    // A cache miss is exit 1 either way.
    same(
        d.path(),
        &["gitlab", "cached-issue", "web", "43"],
        &["issue", "get", "web#43", "--cached"],
        "issue get",
    );
    let o = lx(d.path(), &["issue", "get", "web#43", "--cached"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(err(&o).contains("No cache for 123#43"), "{}", err(&o));
}

#[test]
fn gitlab_cache_get_issue_miss_prints_null() {
    let d = sandbox();
    let o = lx(d.path(), &["gitlab", "cache", "get-issue", "g", "123", "9"]);
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(out(&o), "null\n");
    assert!(!err(&o).contains("is now"), "{}", err(&o));
    seed_issue(d.path());
    let o = lx(
        d.path(),
        &["gitlab", "cache", "get-issue", "g", "123", "42"],
    );
    assert!(out(&o).contains("\"iid\": 42"), "{}", out(&o));
}

#[test]
fn issue_risk_matches_risk_score() {
    let d = sandbox();
    same(
        d.path(),
        &[
            "risk",
            "score",
            "--title",
            "Rotate the db password",
            "--description",
            "migration",
        ],
        &[
            "issue",
            "risk",
            "--title",
            "Rotate the db password",
            "--description",
            "migration",
        ],
        "issue risk",
    );
    // The old command exited 1 on a missing flag; clap's usage error is 2.
    assert_ne!(
        lx(d.path(), &["issue", "risk", "--title", "t"])
            .status
            .code(),
        Some(0)
    );
}

#[test]
fn mr_fix_rejects_alias_ref() {
    let d = sandbox();
    let o = lx(d.path(), &["mr", "fix", "web!3"]);
    assert_ne!(o.status.code(), Some(0));
    assert!(
        err(&o).contains("is not a valid merge request reference (account:project!iid)"),
        "{}",
        err(&o)
    );
    same(
        d.path(),
        &["mr-fix", "run", "web!3"],
        &["mr", "fix", "web!3"],
        "mr fix",
    );
}

#[test]
fn worktree_add_usage_matches_worktree_new() {
    let d = sandbox();
    // The handler's own usage error: exit 1, as `worktree new` always was.
    let o = lx(d.path(), &["worktree", "add"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(err(&o).contains("worktree add"), "{}", err(&o));
    assert!(!err(&o).contains("worktree new"), "{}", err(&o));
    let old = lx(d.path(), &["worktree", "new"]);
    assert_eq!(old.status.code(), Some(1), "{}", err(&old));
    assert!(err(&old).contains("is now 'worktree add'"), "{}", err(&old));
    assert_eq!(out(&o), out(&old));
}

#[test]
fn issue_comments_three_positional_alias_hint() {
    let d = sandbox();
    seed_issue(d.path());
    same(
        d.path(),
        &["issues", "comments", "g", "123", "42"],
        &["issue", "comments", "g:123#42"],
        "issue comments",
    );
    same(
        d.path(),
        &["issues", "comments", "g", "123", "42", "bot"],
        &["issue", "comments", "g:123#42", "--exclude-author", "bot"],
        "issue comments",
    );
    let o = lx(
        d.path(),
        &["issue", "comments", "g:123#42", "--exclude-author", "bot"],
    );
    assert!(
        out(&o).contains("from pm") && !out(&o).contains("from bot"),
        "{}",
        out(&o)
    );
    same(
        d.path(),
        &["issues", "comments", "mark-seen", "g", "123", "42"],
        &["issue", "comments", "g:123#42", "--mark-seen"],
        "issue comments",
    );
    // The watermark moved: nothing unseen is left.
    assert_eq!(
        out(&lx(d.path(), &["issue", "comments", "g:123#42"])),
        "[]\n"
    );
    // A bare alias without `#iid` is a usage error.
    assert_eq!(
        lx(d.path(), &["issue", "get", "web"]).status.code(),
        Some(2)
    );
}

#[test]
fn issue_images_without_a_synced_copy_matches_old() {
    let d = sandbox();
    same(
        d.path(),
        &["issues", "images", "g", "123", "9"],
        &["issue", "images", "g:123#9"],
        "issue images",
    );
    assert_eq!(
        lx(d.path(), &["issue", "images", "g:123#9"]).status.code(),
        Some(1)
    );
}

#[test]
fn gitlab_instances_matches_list_instances() {
    let d = sandbox();
    gitlab_fixture(d.path());
    same(
        d.path(),
        &["gitlab", "list-instances"],
        &["gitlab", "instances"],
        "gitlab instances",
    );
    assert!(out(&lx(d.path(), &["gitlab", "instances"])).starts_with("Default instance:"));
}

#[test]
fn mr_open_and_push_keep_their_positionals() {
    let d = sandbox();
    let o = lx(d.path(), &["mr", "push", "/nowhere", "not-a-loop-branch"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    let o = lx(d.path(), &["mr", "open", "/nowhere"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
}

// ---- Task 3c: memory, event, notify, topic, status, message, timer ----

/// Every file under `dir` (relative path -> content), timestamps blanked.
fn files(dir: &Path) -> std::collections::BTreeMap<String, String> {
    fn scrub(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(m) => {
                for (k, x) in m.iter_mut() {
                    if k.contains("time")
                        || k.ends_with("_at")
                        || k == "event_id"
                        || k == "ts"
                        || k == "pid"
                    {
                        *x = serde_json::Value::Null;
                    } else {
                        scrub(x);
                    }
                }
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(scrub),
            _ => {}
        }
    }
    fn walk(base: &Path, dir: &Path, into: &mut std::collections::BTreeMap<String, String>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, into);
            } else if let Ok(text) = std::fs::read_to_string(&p) {
                if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&text) {
                    scrub(&mut v);
                    let rel = p.strip_prefix(base).unwrap().to_string_lossy().to_string();
                    into.insert(rel, v.to_string());
                    continue;
                }
                let text = text
                    .lines()
                    .map(|l| match serde_json::from_str::<serde_json::Value>(l) {
                        Ok(mut v) => {
                            scrub(&mut v);
                            v.to_string()
                        }
                        Err(_) => l.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let rel = p.strip_prefix(base).unwrap().to_string_lossy().to_string();
                into.insert(rel, text);
            }
        }
    }
    let mut m = std::collections::BTreeMap::new();
    walk(dir, dir, &mut m);
    m
}

#[test]
fn memory_add_then_get_roundtrip_new_names() {
    let d = sandbox();
    write(d.path(), "projects.json", PROJECTS);
    let o = lx(
        d.path(),
        &[
            "memory",
            "add",
            "web#4",
            "remember x",
            "--tags",
            "a",
            "--category",
            "c",
        ],
    );
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).contains("\"action\": \"created\""), "{}", out(&o));
    let g = lx(d.path(), &["memory", "get", "web#4"]);
    assert!(out(&g).contains("remember x"), "{}", out(&g));
    let l = lx(d.path(), &["memory", "list", "web"]);
    assert!(out(&l).contains("remember x"), "{}", out(&l));
    // An <instance>:<project_id> reference has no alias to keep memory under.
    let o = lx(d.path(), &["memory", "get", "g:123#4"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(err(&o).contains("alias"), "{}", err(&o));
}

#[test]
fn memory_store_old_form_same_stdout() {
    let d = sandbox();
    write(d.path(), "projects.json", PROJECTS);
    let o = lx(
        d.path(),
        &[
            "memory-store",
            "add",
            "web",
            "5",
            "old lesson",
            "a,b",
            "bug",
        ],
    );
    assert!(o.status.success(), "{}", err(&o));
    assert!(err(&o).contains("is now 'memory add'"), "{}", err(&o));
    same(
        d.path(),
        &["memory-store", "get", "web", "5"],
        &["memory", "get", "web#5"],
        "memory get",
    );
    same(
        d.path(),
        &["memory-store", "list", "web"],
        &["memory", "list", "web"],
        "memory list",
    );
    same(
        d.path(),
        &["memory-store", "graph", "--all"],
        &["memory", "graph", "--all"],
        "memory graph",
    );
    same(
        d.path(),
        &["memory-store", "add", "web", "abc", "x"],
        &["memory", "add", "web#5", "x", "--bogus"],
        "memory add",
    );
}

#[test]
fn event_emit_writes_same_line_as_events_emit() {
    let (a, b) = (sandbox(), sandbox());
    let args = |verb: &[&str], d: &Path| {
        let ev = d.join("events");
        let mut v: Vec<String> = verb.iter().map(|s| s.to_string()).collect();
        v.extend(
            [
                "--type",
                "issue.started",
                "--run-id",
                "r1",
                "--project",
                "web",
                "--issue-iid",
                "3",
                "--data",
                "{\"k\":1}",
                "--events-dir",
            ]
            .map(String::from),
        );
        v.push(ev.to_string_lossy().to_string());
        v
    };
    let run = |d: &Path, verb: &[&str]| {
        let v = args(verb, d);
        lx(d, &v.iter().map(String::as_str).collect::<Vec<_>>())
    };
    let o = run(a.path(), &["events", "emit"]);
    let n = run(b.path(), &["event", "emit"]);
    assert!(
        o.status.success() && n.status.success(),
        "{}{}",
        err(&o),
        err(&n)
    );
    assert!(err(&o).contains("is now 'event emit'"), "{}", err(&o));
    assert_eq!(out(&o), out(&n));
    let (fa, fb) = (
        files(&a.path().join("events")),
        files(&b.path().join("events")),
    );
    assert!(!fa.is_empty());
    assert_eq!(
        fa.values().collect::<Vec<_>>(),
        fb.values().collect::<Vec<_>>()
    );
    assert!(fa
        .values()
        .any(|t| t.contains("issue.started") && t.contains("\"k\":1")));
    same(
        a.path(),
        &[
            "events",
            "list",
            "--run-id",
            "r1",
            "--events-dir",
            a.path().join("events").to_str().unwrap(),
        ],
        &[
            "event",
            "list",
            "--run-id",
            "r1",
            "--events-dir",
            a.path().join("events").to_str().unwrap(),
        ],
        "event list",
    );
    // Missing --type is the handler's error (exit 1), not clap's.
    let o = lx(a.path(), &["event", "emit", "--run-id", "r1"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
}

#[test]
fn event_backfill_matches_ledger_backfill() {
    let d = sandbox();
    let (r, e) = (d.path().join("results"), d.path().join("events"));
    std::fs::create_dir_all(&r).unwrap();
    std::fs::create_dir_all(&e).unwrap();
    let (r, e) = (r.to_str().unwrap(), e.to_str().unwrap());
    same(
        d.path(),
        &["ledger", "backfill", "--results-dir", r, "--events-dir", e],
        &["event", "backfill", "--results-dir", r, "--events-dir", e],
        "event backfill",
    );
    assert!(out(&lx(
        d.path(),
        &["event", "backfill", "--results-dir", r, "--events-dir", e]
    ))
    .starts_with("Backfilled "));
}

#[test]
fn notify_loop_flag_matches_notify_loop() {
    let d = sandbox();
    same(
        d.path(),
        &["notify-loop", "topic-loop", "hi there"],
        &["notify", "--loop", "topic-loop", "hi there"],
        "notify",
    );
    // No connector in the sandbox: nothing was sent, exit 1, as before.
    let n = lx(d.path(), &["notify", "--loop", "topic-loop", "hi"]);
    assert_eq!(n.status.code(), Some(1), "{}", err(&n));
    // A text that starts with `-` passes through, with or without `--`.
    for argv in [
        vec!["notify", "--loop", "topic-loop", "-- dashed"],
        vec!["notify", "--loop", "topic-loop", "--", "-dashed"],
    ] {
        let o = lx(d.path(), &argv);
        assert!(
            !err(&o).contains("unexpected argument"),
            "{argv:?}: {}",
            err(&o)
        );
    }
}

#[test]
fn notify_help_and_dashed_text() {
    let d = sandbox();
    let o = lx(d.path(), &["notify", "--help"]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).starts_with("Usage: loopx notify"), "{}", out(&o));
    assert!(
        out(&o).contains("--urgent") && out(&o).contains("--"),
        "{}",
        out(&o)
    );
    // Held batch run: the same text whatever the message looks like.
    for argv in [
        vec!["notify", "--", "-starts with a dash"],
        vec!["notify", "--urgent", "--bundle=b", "--", "--x"],
        vec!["notify", "-x dash"],
    ] {
        let o = Command::new(env!("CARGO_BIN_EXE_loopx"))
            .args(&argv)
            .env("LOOP_ENGINEERING_HOME", d.path().join("loopx"))
            .env("HOME", d.path().join("home"))
            .env("LOOPX_ROOT", d.path().join("root"))
            .env("LOOP_UPDATE_DIR", d.path().join("update"))
            .env("LOOP_EVENTS_DIR", d.path().join("events"))
            .env(loopx_core::slack_report::HOLD_ENV, "1")
            .output()
            .unwrap();
        assert!(o.status.success(), "{argv:?}: {}", err(&o));
        assert!(out(&o).starts_with("Held:"), "{argv:?}: {}", out(&o));
    }
    // Old `notify` with no text and no hold: its usage, exit 1.
    let o = lx(d.path(), &["notify"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
}

#[test]
fn topic_seen_add_then_list() {
    let d = sandbox();
    let o = lx(
        d.path(),
        &[
            "topic",
            "seen",
            "ai",
            "--add",
            "https://x.test/1",
            "--title",
            "A title",
        ],
    );
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(out(&o), "OK\n");
    let l = lx(d.path(), &["topic", "seen", "ai"]);
    assert!(out(&l).contains("https://x.test/1"), "{}", out(&l));
    same(
        d.path(),
        &["topic", "seen", "get", "ai"],
        &["topic", "seen", "ai"],
        "topic seen",
    );
    same(
        d.path(),
        &["topic", "seen", "add", "ai", "https://x.test/2", "T2"],
        &[
            "topic",
            "seen",
            "ai",
            "--add",
            "https://x.test/2",
            "--title",
            "T2",
        ],
        "topic seen",
    );
    // An add with no title is the handler's usage error.
    let o = lx(d.path(), &["topic", "seen", "ai", "--add", "u"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
}

#[test]
fn topic_list_get_report_match_old() {
    let d = sandbox();
    write(
        d.path(),
        "topics.json",
        r#"{"topics": {"ai": {"description": "d"}}}"#,
    );
    same(
        d.path(),
        &["topic", "config", "names"],
        &["topic", "list"],
        "topic list",
    );
    same(
        d.path(),
        &["topic", "config", "topic", "ai"],
        &["topic", "get", "ai"],
        "topic get",
    );
    let o = lx(
        d.path(),
        &[
            "topic",
            "report",
            "ai",
            "{\"summary\": \"s\", \"items\": []}",
        ],
    );
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).starts_with("Saved the ai briefing"), "{}", out(&o));
    assert!(!err(&o).contains("is now"));
}

#[test]
fn status_set_topic_writes_same_file_as_status_topic() {
    let (a, b) = (sandbox(), sandbox());
    let o = lx(
        a.path(),
        &[
            "status",
            "topic",
            "ai",
            "running",
            "--current-step",
            "reading",
        ],
    );
    let n = lx(
        b.path(),
        &[
            "status",
            "set",
            "running",
            "--topic",
            "ai",
            "--current-step",
            "reading",
        ],
    );
    assert!(
        o.status.success() && n.status.success(),
        "{}{}",
        err(&o),
        err(&n)
    );
    assert!(err(&o).contains("is now 'status set'"), "{}", err(&o));
    let (fa, fb) = (
        files(&a.path().join("loopx")),
        files(&b.path().join("loopx")),
    );
    assert!(fa.keys().any(|k| k.ends_with("status.json")), "{fa:?}");
    assert_eq!(fa, fb);
    // Plain loop status: `write` and `set` agree too.
    let o = lx(
        a.path(),
        &["status", "write", "idle", "--loop", "x", "--exit-code", "3"],
    );
    let n = lx(
        b.path(),
        &["status", "set", "idle", "--loop", "x", "--exit-code", "3"],
    );
    assert_eq!(o.status.code(), n.status.code());
    assert_eq!(
        files(&a.path().join("loopx")),
        files(&b.path().join("loopx"))
    );
    // A non-integer is the handler's error (exit 1).
    let n = lx(b.path(), &["status", "set", "idle", "--pid", "abc"]);
    assert_eq!(n.status.code(), Some(1), "{}", err(&n));
}

#[test]
fn message_add_and_read_match_messages() {
    let (a, b) = (sandbox(), sandbox());
    let o = lx(a.path(), &["messages", "add", "user", "hello there"]);
    let n = lx(b.path(), &["message", "add", "user", "-hello there"]);
    assert!(
        o.status.success() && n.status.success(),
        "{}{}",
        err(&o),
        err(&n)
    );
    assert!(err(&o).contains("is now 'message add'"), "{}", err(&o));
    let r = lx(a.path(), &["message", "read"]);
    assert!(out(&r).contains("hello there"), "{}", out(&r));
    let r = lx(b.path(), &["message", "read"]);
    assert!(out(&r).contains("-hello there"), "{}", out(&r));
}

#[test]
fn timer_remove_matches_timer_cancel() {
    let d = sandbox();
    same(
        d.path(),
        &["timer", "cancel", "nope"],
        &["timer", "remove", "nope"],
        "timer remove",
    );
    let o = lx(
        d.path(),
        &["timer", "add", "30m", "stretch", "legs", "--urgent"],
    );
    assert!(o.status.success(), "{}", err(&o));
    assert!(
        out(&o).contains("urgent reminder \"stretch legs\""),
        "{}",
        out(&o)
    );
    let l = lx(d.path(), &["timer", "list", "--json"]);
    let id = json(&out(&l))[0]["id"].as_str().unwrap().to_string();
    let r = lx(d.path(), &["timer", "remove", &id]);
    assert_eq!(out(&r), format!("Cancelled {id}.\n"), "{}", err(&r));
    assert_eq!(
        out(&lx(d.path(), &["timer", "list"])),
        "No timers are waiting.\n"
    );
}

#[test]
fn topic_run_still_runs_the_topic_loop() {
    // An empty sandbox has no topics, so the loop ends at once without any AI CLI;
    // `topic run` must do exactly what `run topic-loop` does.
    let d = sandbox();
    let o = lx(d.path(), &["topic", "run"]);
    let n = lx(d.path(), &["run", "topic-loop"]);
    assert!(err(&o).contains("is now 'run topic-loop'"), "{}", err(&o));
    assert!(!err(&o).contains("unknown command"), "{}", err(&o));
    assert_eq!(o.status.code(), n.status.code(), "{}\n{}", err(&o), err(&n));
    assert_eq!(out(&o), out(&n));
    assert_eq!(
        err(&o).replace("loopx: 'topic run' is now 'run topic-loop'\n", ""),
        err(&n)
    );
}

#[test]
fn topic_run_extra_arg_is_usage_error() {
    let d = sandbox();
    let o = lx(d.path(), &["topic", "run", "ai"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    assert_eq!(out(&o), "");
    assert_eq!(err(&o), "Usage: loopx topic <list|get|seen|report> ...\n");
}

#[test]
fn topic_run_help_matches_base() {
    let d = sandbox();
    for flag in ["--help", "-h"] {
        let o = lx(d.path(), &["topic", "run", flag]);
        assert!(o.status.success(), "{}", err(&o));
        assert_eq!(out(&o), "Usage: loopx run topic-loop\n");
        assert_eq!(err(&o), "");
    }
}

/// `lx` with the file-backed secret store inside the sandbox (never the real Keychain).
fn lxk(home: &Path, args: &[&str], stdin: &str) -> Output {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_loopx"))
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .env("LOOP_ENGINEERING_HOME", home.join("loopx"))
        .env("HOME", home.join("home"))
        .env("LOOPX_ROOT", home.join("root"))
        .env("LOOP_UPDATE_DIR", home.join("update"))
        .env("LOOP_EVENTS_DIR", home.join("events"))
        .env(
            "LOOPX_KEYCHAIN",
            format!("file:{}", home.join("keys").display()),
        )
        .current_dir(home)
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn same_k(home: &Path, old: &[&str], new: &[&str], stdin: &str, hint: &str) {
    let o = lxk(home, old, stdin);
    let n = lxk(home, new, stdin);
    assert_eq!(out(&o), out(&n), "stdout of {old:?} vs {new:?}");
    assert_eq!(o.status.code(), n.status.code(), "{}\n{}", err(&o), err(&n));
    assert!(err(&o).contains(&format!("is now '{hint}'")), "{}", err(&o));
}

#[test]
fn secret_list_matches_secrets_list() {
    let d = sandbox();
    let g = d.path().join("home/g.json");
    std::fs::write(&g, r#"{"instances":{"a":{"token":"plain-token"}}}"#).unwrap();
    let s = d.path().join("home/s.json");
    std::fs::write(&s, "{}").unwrap();
    let (g, s) = (g.to_str().unwrap(), s.to_str().unwrap());
    let args = ["--gitlab-config", g, "--slack-config", s];
    let old: Vec<&str> = ["secrets", "list"].into_iter().chain(args).collect();
    let new: Vec<&str> = ["secret", "list"].into_iter().chain(args).collect();
    same_k(d.path(), &old, &new, "", "secret list");
    // set then remove round-trip, old and new spellings.
    let set = lxk(d.path(), &["secret", "set", "acct"], "v\n");
    assert!(set.status.success(), "{}", err(&set));
    same_k(
        d.path(),
        &["secrets", "delete", "acct"],
        &["secret", "remove", "acct"],
        "",
        "secret remove",
    );
}

#[test]
fn secret_migrate_moves_all_three_files_and_keeps_no_copy() {
    let d = sandbox();
    let write = |rel: &str, text: &str| {
        let p = d.path().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        p
    };
    let files = [
        write(
            "home/.gitlab/config.json",
            r#"{"instances":{"a":{"token":"plain-1"}}}"#,
        ),
        write("home/.slack/config.json", r#"{"webhook_url":"plain-2"}"#),
        write(
            "loopx/mail_oauth.json",
            r#"{"google":{"client_id":"id","client_secret":"plain-3"}}"#,
        ),
    ];
    let refused = lxk(d.path(), &["secret", "migrate"], "");
    assert!(!refused.status.success());
    assert!(
        err(&refused).contains("3 plaintext secret(s)"),
        "{}",
        err(&refused)
    );
    let done = lxk(d.path(), &["secret", "migrate", "--yes"], "");
    assert!(done.status.success(), "{}", err(&done));
    assert!(!out(&done).contains("plain-"), "{}", out(&done));
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        assert!(
            text.contains("keychain:") && !text.contains("plain-"),
            "{text}"
        );
        for e in std::fs::read_dir(f.parent().unwrap()).unwrap() {
            let name = e.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!name.contains(".bak"), "{name}");
        }
    }
    let list = out(&lxk(d.path(), &["secret", "list"], ""));
    assert_eq!(list.matches("reference (resolves)").count(), 3, "{list}");
}

#[test]
fn gitlab_tokens_come_from_the_secret_store_only() {
    let d = sandbox();
    let whoami = |env: &[(&str, &str)]| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_loopx"));
        c.args(["gitlab", "whoami"])
            .env("LOOP_ENGINEERING_HOME", d.path().join("loopx"))
            .env("HOME", d.path().join("home"))
            .env(
                "LOOPX_KEYCHAIN",
                format!("file:{}", d.path().join("keys").display()),
            )
            .current_dir(d.path());
        for (k, v) in env {
            c.env(k, v);
        }
        let o = c.output().unwrap();
        assert!(!o.status.success());
        err(&o)
    };
    let e = whoami(&[
        ("GITLAB_URL", "http://127.0.0.1:9"),
        ("GITLAB_TOKEN", "env-token"),
    ]);
    assert!(e.contains("GitLab configuration not found"), "{e}");
    // A config in the current folder may belong to a checkout: refused, not changed.
    let local = d.path().join("gitlab_config.json");
    let text =
        r#"{"default":"w","instances":{"w":{"url":"http://127.0.0.1:9","token":"plain-token"}}}"#;
    std::fs::write(&local, text).unwrap();
    let e = whoami(&[]);
    assert!(
        e.contains("gitlab_config.json") && e.contains("instances.w.token is plain text"),
        "{e}"
    );
    assert!(!e.contains("plain-token"), "{e}");
    assert_eq!(std::fs::read_to_string(&local).unwrap(), text);
}

#[test]
fn approval_get_matches_approvals_show() {
    let d = sandbox();
    let dir = d.path().join("root/outputs/approvals");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("a1.json"),
        r#"{"id":"a1","status":"pending","kind":"x","expires_at":"2999-01-01T00:00:00+00:00"}"#,
    )
    .unwrap();
    same(
        d.path(),
        &["approvals", "show", "a1"],
        &["approval", "get", "a1"],
        "approval get",
    );
    same(
        d.path(),
        &["approvals", "list"],
        &["approval", "list"],
        "approval list",
    );
    let n = lx(d.path(), &["approval", "get", "a1"]);
    assert!(out(&n).contains("\"id\": \"a1\""), "{}", out(&n));
    let m = lx(d.path(), &["approval", "get", "missing"]);
    assert_eq!(m.status.code(), Some(1));
    let r = lx(
        d.path(),
        &["approval", "request-changes", "a1", "--notes", "-x"],
    );
    assert_ne!(r.status.code(), Some(2), "{}", err(&r));
}

#[test]
fn webhook_status_matches_webhook_setup_status() {
    let d = sandbox();
    let off = lxk(d.path(), &["webhook", "status"], "");
    assert!(
        out(&off).starts_with("Off: run `loopx webhook install`"),
        "{}",
        out(&off)
    );
    let on = lxk(d.path(), &["webhook", "install"], "");
    assert!(on.status.success(), "{}", err(&on));
    assert!(err(&lxk(d.path(), &["webhook", "setup"], "")).contains("is now 'webhook install'"));
    let st = lxk(d.path(), &["webhook", "status"], "");
    assert!(out(&st).starts_with("On:"), "{}", out(&st));
    let un = lxk(d.path(), &["webhook", "off"], "");
    assert!(err(&un).contains("is now 'webhook uninstall'"));
    assert!(out(&un).starts_with("Off:"), "{}", out(&un));
}

#[test]
fn auth_google_browser_flag_rejected() {
    let d = sandbox();
    let o = lx(d.path(), &["auth", "google", "login", "--browser"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    assert_eq!(out(&o), "");
    // linkedin --browser needs an account and nothing else.
    let o = lx(d.path(), &["auth", "linkedin", "login", "--browser"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    let o = lx(d.path(), &["linkedin-login"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    let o = lx(
        d.path(),
        &[
            "auth",
            "linkedin",
            "login",
            "--account",
            "bad id!",
            "--browser",
        ],
    );
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    assert!(err(&o).contains("invalid connector id"), "{}", err(&o));
}

#[test]
fn mcp_list_matches() {
    let d = sandbox();
    let o = lxk(d.path(), &["mcp", "list"], "");
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).contains("loopx mcp add playwright"), "{}", out(&o));
    same_k(
        d.path(),
        &["mcp", "add-playwright"],
        &["mcp", "add", "playwright"],
        "",
        "mcp add playwright",
    );
    same_k(
        d.path(),
        &["mcp", "secret", "delete", "k"],
        &["mcp", "secret", "remove", "k"],
        "",
        "mcp secret remove",
    );
    let bad = lx(d.path(), &["mcp", "add", "nope"]);
    assert_eq!(bad.status.code(), Some(2));
}

#[test]
fn old_auth_start_still_prints_the_authorization_url() {
    let d = sandbox();
    let o = lxk(d.path(), &["auth", "google", "start", "--port", "1"], "");
    let n = lxk(d.path(), &["auth", "google", "login", "--port", "1"], "");
    assert_eq!(o.status.code(), n.status.code());
    assert!(
        err(&o).contains("is now 'auth google login'"),
        "{}",
        err(&o)
    );
}

#[test]
fn app_and_launcher_argv_still_parse() {
    let d = sandbox();
    // Scratch dirs, no launchctl: what the app's `slack` calls pass.
    let a = d.path().join("agents");
    let l = d.path().join("launchd");
    let (a, l) = (a.to_str().unwrap(), l.to_str().unwrap());
    for verb in ["status", "pause", "resume", "restart", "uninstall"] {
        let o = lx(
            d.path(),
            &["slack", verb, "--launch-agents-dir", a, "--launchd-dir", l],
        );
        assert_ne!(
            o.status.code(),
            Some(2).filter(|_| err(&o).contains("Usage: loopx slack <")),
            "{verb}: {}",
            err(&o)
        );
        assert!(
            !err(&o).contains("unexpected argument"),
            "{verb}: {}",
            err(&o)
        );
    }
    let o = lx(
        d.path(),
        &[
            "slack",
            "install",
            "--yes",
            "--real-launchd",
            "--launch-agents-dir",
            a,
            "--launchd-dir",
            l,
        ],
    );
    assert!(!err(&o).contains("unexpected argument"), "{}", err(&o));
    let o = lx(d.path(), &["slack", "listen", "--account", "nope"]);
    assert!(!err(&o).contains("unexpected argument"), "{}", err(&o));
    // `serve [--port N] [--no-legacy]`: parsed (a bad port is the only refusal).
    let o = lx(d.path(), &["serve", "--port", "x", "--no-legacy"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    let o = lx(d.path(), &["scheduler", "status", "--json"]);
    assert!(!err(&o).contains("unexpected argument"), "{}", err(&o));
    let o = lx(
        d.path(),
        &[
            "app",
            "launched",
            "--launch-agents-dir",
            a,
            "--launchd-dir",
            l,
        ],
    );
    assert!(!err(&o).contains("unexpected argument"), "{}", err(&o));
}

#[test]
fn everyday_commands_accept_their_old_flags() {
    let d = sandbox();
    let o = lx(d.path(), &["doctor", "--json"]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).trim_start().starts_with('{'));
    let o = lx(
        d.path(),
        &[
            "update",
            "status",
            "--state-dir",
            d.path().join("u").to_str().unwrap(),
        ],
    );
    assert!(o.status.success(), "{}", err(&o));
    let o = lx(d.path(), &["update"]);
    assert_eq!(o.status.code(), Some(2));
    let o = lx(
        d.path(),
        &[
            "watch",
            "--lines",
            "3",
            "--events-dir",
            d.path().join("ev").to_str().unwrap(),
        ],
    );
    assert!(
        out(&o).contains("Nothing is running"),
        "{}{}",
        out(&o),
        err(&o)
    );
    // run: extras (hyphens included) reach the runner; an unknown loop is its own error.
    let o = lx(d.path(), &["run", "no-such-loop", "--force", "-x"]);
    assert_ne!(
        o.status.code(),
        Some(2).filter(|_| err(&o).contains("unexpected")),
        "{}",
        err(&o)
    );
    assert!(!err(&o).contains("unexpected argument"), "{}", err(&o));
    let o = lx(d.path(), &["run"]);
    assert_eq!(o.status.code(), Some(2));
    // review tools / config, shared.
    let o = lx(d.path(), &["review", "config"]);
    assert!(
        out(&o).contains("No .loopx/review.yaml found"),
        "{}{}",
        out(&o),
        err(&o)
    );
    let o = lx(d.path(), &["review", "skill"]);
    assert!(out(&o).starts_with("---\nname: loopx-review"));
    let o = lx(d.path(), &["review", "--format", "bogus"]);
    assert_eq!(o.status.code(), Some(2));
    let o = lx(d.path(), &["shared", "status"]);
    assert!(out(&o).starts_with("Shared folder:"), "{}", err(&o));
}

#[test]
fn screenshot_keeps_its_forms() {
    let d = sandbox();
    let o = lx(d.path(), &["screenshot", "--help"]);
    let h = out(&o);
    for f in [
        "--url",
        "--out",
        "--serve",
        "--window",
        "--viewport",
        "--timeout-s",
        "check",
        "serve",
    ] {
        assert!(h.contains(f), "{f} missing from:\n{h}");
    }
    let o = lx(d.path(), &["screenshot", "serve", "stop"]);
    assert!(o.status.success(), "{}", err(&o));
    let o = lx(
        d.path(),
        &[
            "screenshot",
            "--url",
            "http://example.com/",
            "--out",
            "o.png",
        ],
    );
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("must be on this machine"), "{}", err(&o));
    let o = lx(d.path(), &["screenshot", "--window"]);
    assert_eq!(o.status.code(), Some(1));
    let o = lx(d.path(), &["screenshot", "check"]);
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn run_loop_help_flag_is_passed_to_the_runner() {
    let d = sandbox();
    // What the runner does with these extras on an unknown loop, no flag involved.
    let base = lx(d.path(), &["run", "no-such-loop", "--force"]);
    for flag in ["--help", "-h"] {
        let o = lx(d.path(), &["run", "no-such-loop", flag]);
        assert!(
            !out(&o).contains("Usage: loopx run"),
            "{flag}: clap help swallowed it"
        );
        assert!(!err(&o).contains("Usage: loopx run"), "{flag}: {}", err(&o));
        assert_eq!(o.status.code(), base.status.code(), "{flag}: {}", err(&o));
        assert_eq!(out(&o), out(&base));
        assert_eq!(err(&o).replace(flag, "--force"), err(&base));
    }
}

#[test]
fn run_bare_help_is_clap_help() {
    let d = sandbox();
    for flag in ["--help", "-h"] {
        let o = lx(d.path(), &["run", flag]);
        assert!(o.status.success(), "{}", err(&o));
        assert!(out(&o).starts_with("Usage: loopx run"), "{}", out(&o));
    }
}

#[test]
fn clap_errors_keep_a_usage_line() {
    let d = sandbox();
    let o = lx(d.path(), &["issue", "get"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(err(&o).contains("Usage: loopx issue get"), "{}", err(&o));
    // clap words a missing option value without a usage line; we add one.
    let o = lx(d.path(), &["slack", "listen", "--account"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(err(&o).contains("Usage: loopx slack listen"), "{}", err(&o));
}

/// A `code_host` (GitHub) project in projects.json and a GitLab-config-only
/// alias: the reference leaves must key on exactly the `instance` and
/// `project_id` that `project get` prints, as the old 3-positional forms did.
#[test]
fn reference_leaves_resolve_hosted_and_gitlab_only_aliases_like_project_get() {
    let d = sandbox();
    gitlab_fixture(d.path());
    write(
        d.path(),
        "projects.json",
        r#"{"gitlab_instance": "g", "projects": {
             "gh": {"local_path": "/h", "code_host": {"account": "github-work", "repo": "o/r"}}}}"#,
    );
    write(
        d.path(),
        "connectors.json",
        r#"[{"id": "github-work", "type": "github", "settings": {}}]"#,
    );
    // Seed issue 4 with notes under each alias's own cache key, so a leaf that
    // resolved to the wrong instance or project_id reads `[]` and fails.
    for dir in [
        d.path()
            .join("loopx/data/github/github-work/projects/o__r/issues"),
        d.path()
            .join("home/.gitlab/cache/g/projects/grp__ops/issues"),
    ] {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("4.json"),
            r#"{"iid": 4, "title": "Seeded", "notes": [
                {"id": 1, "body": "first note", "author": {"username": "pm"}},
                {"id": 2, "body": "second note", "author": {"username": "pm"}}],
              "_notes": {"loop_last_seen_note_id": "0"}}"#,
        )
        .unwrap();
    }
    for alias in ["gh", "ops"] {
        let o = lx(d.path(), &["project", "get", alias]);
        assert!(o.status.success(), "{}", err(&o));
        let got = json(&out(&o));
        let inst = got["instance"].as_str().unwrap().to_string();
        let pid = got["project_id"].as_str().unwrap().to_string();
        let issue = format!("{alias}#4");
        let o = lx(d.path(), &["issue", "comments", &issue]);
        assert!(o.status.success(), "{alias}: {}", err(&o));
        assert!(out(&o).contains("second note"), "{alias}: {}", out(&o));
        same(
            d.path(),
            &["issues", "comments", &inst, &pid, "4"],
            &["issue", "comments", &issue],
            "issue comments",
        );
        same(
            d.path(),
            &["issues", "comments", "mark-seen", &inst, &pid, "4"],
            &["issue", "comments", &issue, "--mark-seen"],
            "issue comments",
        );
        same(
            d.path(),
            &["issues", "images", &inst, &pid, "4"],
            &["issue", "images", &issue],
            "issue images",
        );
        let o = lx(
            d.path(),
            &[
                "project",
                "lesson",
                "add",
                alias,
                &format!("lesson for {alias}"),
            ],
        );
        assert!(o.status.success(), "{alias}: {}", err(&o));
        same(
            d.path(),
            &["memory", "get", &inst, &pid],
            &["project", "lesson", "list", alias],
            "project lesson list",
        );
        let o = lx(d.path(), &["project", "lesson", "list", alias]);
        assert!(
            out(&o).contains(&format!("lesson for {alias}")),
            "{}",
            out(&o)
        );
    }
}

/// An `<instance>:<project_id>` reference names its instance: a different
/// `--instance` is a usage error (exit 2), the same one is accepted.
#[test]
fn instance_flag_contradicting_the_reference_is_a_usage_error() {
    let d = sandbox();
    let dir = d.path().join("home/.gitlab");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("config.json"),
        r#"{"default_instance": "g", "instances": {"g": {"url": "https://gitlab.example.invalid", "token": "t"}}}"#,
    )
    .unwrap();
    seed_issue(d.path());
    for args in [
        &["issue", "get", "g:123#42", "--cached", "--instance=x"][..],
        &["issue", "--instance=x", "get", "g:123#42", "--cached"],
        &["issue", "comments", "g:123#42", "--instance=x"],
        &["issue", "images", "g:123#42", "--instance=x"],
        &["issue", "stats", "g:123", "--instance=x"],
        &["mr", "get", "g:123!7", "--instance=x"],
        &["gitlab", "sync", "issue", "g:123#42", "--instance=x"],
    ] {
        let o = lx(d.path(), args);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", err(&o));
        assert_eq!(out(&o), "", "{args:?}");
        assert!(
            err(&o).contains("--instance=x contradicts 'g:123"),
            "{args:?}: {}",
            err(&o)
        );
    }
    let same_instance = lx(
        d.path(),
        &["issue", "get", "g:123#42", "--cached", "--instance=g"],
    );
    assert!(same_instance.status.success(), "{}", err(&same_instance));
    assert_eq!(
        out(&same_instance),
        out(&lx(d.path(), &["issue", "get", "g:123#42", "--cached"]))
    );
    let o = lx(d.path(), &["issue", "comments", "g:123#42", "--instance=g"]);
    assert!(o.status.success(), "{}", err(&o));
}

/// An alias reference resolves to one instance: a different `--instance` on
/// the leaves that resolve it is a usage error too, the same one is accepted.
#[test]
fn instance_flag_contradicting_an_alias_reference_is_a_usage_error() {
    let d = sandbox();
    let dir = d.path().join("home/.gitlab");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("config.json"),
        r#"{"default_instance": "g", "instances": {"g": {"url": "https://gitlab.example.invalid", "token": "t"}},
           "projects": {"web": {"project_id": "123", "instance": "g"}}}"#,
    )
    .unwrap();
    seed_issue(d.path());
    for args in [
        &["issue", "comments", "web#42", "--instance=x"][..],
        &["issue", "comments", "web#42", "--mark-seen", "--instance=x"],
        &["issue", "images", "web#42", "--instance=x"],
    ] {
        let o = lx(d.path(), args);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", err(&o));
        assert_eq!(out(&o), "", "{args:?}");
        assert!(
            err(&o).contains("--instance=x contradicts 'web', which is on instance 'g'"),
            "{args:?}: {}",
            err(&o)
        );
    }
    let o = lx(d.path(), &["issue", "comments", "web#42", "--instance=g"]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).contains("from pm"), "{}", out(&o));
}

/// `mr fix` replaced the hidden `_mr-fix run`, and `loop ledger backfill`
/// reaches `event backfill` through the alias alone.
#[test]
fn dead_hidden_spellings_are_gone_and_loop_ledger_backfill_still_works() {
    let d = sandbox();
    let o = lx(d.path(), &["_mr-fix", "run", "a:p!1"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    assert!(
        err(&o).contains("unrecognized subcommand 'run'"),
        "{}",
        err(&o)
    );
    let o = lx(d.path(), &["loop", "ledger"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    assert!(
        err(&o).contains("unrecognized subcommand 'ledger'"),
        "{}",
        err(&o)
    );
    let (r, e) = (d.path().join("results"), d.path().join("events"));
    std::fs::create_dir_all(&r).unwrap();
    std::fs::create_dir_all(&e).unwrap();
    let (r, e) = (r.to_str().unwrap(), e.to_str().unwrap());
    same(
        d.path(),
        &[
            "loop",
            "ledger",
            "backfill",
            "--results-dir",
            r,
            "--events-dir",
            e,
        ],
        &["event", "backfill", "--results-dir", r, "--events-dir", e],
        "event backfill",
    );
}

#[test]
fn automation_tool_does_nothing_but_call_an_allowed_tool() {
    let d = sandbox();
    std::fs::create_dir_all(d.path().join("loopx")).unwrap();
    std::fs::write(
        d.path().join("loopx/loops.json"),
        r#"[{"name": "custom-a", "entry_point": "custom:custom-a", "enabled": false,
             "custom": {"instructions": "x", "tools": ["mail.search"], "budget_usd": 1.0}}]"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        let mut all = vec!["automation-tool"];
        all.extend(args);
        lx(d.path(), &all)
    };
    // Everything chat can do besides `call`.
    for action in [
        "status",
        "daemon-enable",
        "daemon-list",
        "run-now",
        "run-issue",
        "project-save",
        "topic-save",
        "loop-enable",
        "history-delete",
        "memory",
        "connector-list",
    ] {
        let o = run(&["custom-a", action, "x"]);
        assert_eq!(o.status.code(), Some(1), "{action}");
        assert!(err(&o).contains("Usage:"), "{action}: {}", err(&o));
    }
    assert!(err(&run(&["rss-watch-loop", "call", "mail.search", "{}"]))
        .contains("no custom automation"));
    // Outside a run it does nothing even for an allowed tool.
    assert!(
        out(&run(&["custom-a", "call", "mail.search", "{}"])).contains("inside an automation run")
    );
}

#[test]
fn bot_tool_does_nothing_but_call_an_allowed_tool() {
    let d = sandbox();
    let folder = d.path().join("loopx/bots/bot-mia");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("bot.json"),
        r#"{"id": "bot-mia", "name": "Mia", "job": "x", "tools": ["mail.search"],
            "budget_usd": 0.5, "office_id": null, "created_at": "2026-12-28T08:00:00.000Z",
            "last_read_at": null}"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        let mut all = vec!["bot-tool"];
        all.extend(args);
        lx(d.path(), &all)
    };
    // Everything chat can do besides `call`.
    for action in [
        "status",
        "daemon-enable",
        "daemon-list",
        "run-now",
        "run-issue",
        "project-save",
        "topic-save",
        "loop-enable",
        "history-delete",
        "memory",
        "connector-list",
    ] {
        let o = run(&["bot-mia", action, "x"]);
        assert_eq!(o.status.code(), Some(1), "{action}");
        assert!(err(&o).contains("Usage:"), "{action}: {}", err(&o));
    }
    for id in ["bot-rex", "../bot-mia", "custom-a"] {
        assert!(err(&run(&[id, "call", "mail.search", "{}"])).contains("no Bot"));
    }
    // Outside a reply it does nothing even for an allowed tool.
    assert!(
        out(&run(&["bot-mia", "call", "mail.search", "{}"])).contains("while the Bot is replying")
    );
    assert!(!d.path().join("root/outputs/bots").exists());
}

#[test]
fn a_bots_routine_uses_only_what_its_bot_may_use_and_reports_to_it() {
    let d = sandbox();
    let folder = d.path().join("loopx/bots/bot-mia");
    std::fs::create_dir_all(&folder).unwrap();
    let bot = |tool: &str| {
        let bot = serde_json::json!({"id": "bot-mia", "name": "Mia", "job": "x", "tools": [tool],
            "budget_usd": 0.5, "office_id": null, "created_at": "2026-12-28T08:00:00.000Z",
            "last_read_at": null});
        std::fs::write(folder.join("bot.json"), bot.to_string()).unwrap();
    };
    // The second one has no tools, so it ends before any AI CLI starts.
    write(
        d.path(),
        "loops.json",
        r#"[{"name": "custom-a", "label": "A", "entry_point": "custom:custom-a", "enabled": false,
             "custom": {"instructions": "x", "tools": ["mail.search"], "budget_usd": 1.0,
                        "bot": "bot-mia"}},
            {"name": "custom-b", "label": "B", "entry_point": "custom:custom-b", "enabled": false,
             "custom": {"instructions": "x", "tools": [], "budget_usd": 1.0, "bot": "bot-mia"}}]"#,
    );
    let search = || {
        let o = Command::new(env!("CARGO_BIN_EXE_loopx"))
            .args(["automation-tool", "custom-a", "call", "mail.search"])
            .arg(r#"{"query": "x"}"#)
            .stdin(std::process::Stdio::null())
            .env("LOOP_ENGINEERING_HOME", d.path().join("loopx"))
            .env("HOME", d.path().join("home"))
            .env("LOOPX_ROOT", d.path().join("root"))
            .env("LOOP_RUN_ID", "run_1")
            .current_dir(d.path())
            .output()
            .unwrap();
        out(&o)
    };
    bot("mail.search");
    let allowed = search();
    assert!(allowed.contains("No mailbox connector"), "{allowed}");
    bot("web.search");
    assert!(search().contains("its Bot may not use it"));

    let o = lx(d.path(), &["_entry", "custom:custom-b", "run_1"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    let messages = d.path().join("root/outputs/bots/bot-mia/messages.json");
    let messages = std::fs::read_to_string(messages).unwrap();
    assert!(messages.contains("could not finish"), "{messages}");
    assert!(err(&o).contains("cannot run"), "the log has the reason");

    std::fs::remove_dir_all(&folder).unwrap();
    assert!(search().contains("deleted"));
    assert!(!folder.exists());
}

#[cfg(unix)]
const HANG: &str = "exec sleep 60";

/// Starts `loopx run <name>` for a routine of the Bot Mia, or without `bot` for a
/// plain automation, on a fake CLI that does `then`. In its own process group, as
/// every real run is.
#[cfg(unix)]
fn run_with_fake(d: &Path, timeout: f64, bot: bool, then: &str) -> std::process::Child {
    use std::os::unix::{fs::PermissionsExt, process::CommandExt};
    let folder = d.join("loopx/bots/bot-mia");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("bot.json"),
        r#"{"id": "bot-mia", "name": "Mia", "job": "x", "tools": ["mail.search"], "budget_usd": 0.5,
            "office_id": null, "created_at": "2026-12-28T08:00:00.000Z", "last_read_at": null}"#,
    )
    .unwrap();
    let mut entry = serde_json::json!({"name": "custom-a", "label": "Morning mail",
        "entry_point": "custom:custom-a", "enabled": false, "timeout_seconds": timeout,
        "log_suffix": "-custom-a", "notify": [],
        "custom": {"instructions": "x", "tools": ["mail.search"], "budget_usd": 1.0}});
    if bot {
        entry["custom"]["bot"] = "bot-mia".into();
    }
    write(d, "loops.json", &serde_json::json!([entry]).to_string());
    let bin = d.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let claude = bin.join("claude");
    let started = d.join("started");
    let script = format!("#!/bin/sh\ntouch '{}'\n{then}\n", started.display());
    std::fs::write(&claude, script).unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    Command::new(env!("CARGO_BIN_EXE_loopx"))
        .args(["run", "custom-a"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        // Only the fake CLI can be found.
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("LOOPX_NO_LOGIN_SHELL", "1")
        .env("LOOP_ENGINEERING_HOME", d.join("loopx"))
        .env("HOME", d.join("home"))
        .env("LOOPX_ROOT", d.join("root"))
        .env("LOOP_UPDATE_DIR", d.join("update"))
        .env("LOOP_EVENTS_DIR", d.join("events"))
        .current_dir(d)
        .process_group(0)
        .spawn()
        .unwrap()
}

#[cfg(unix)]
fn told_mia(d: &Path) -> Vec<serde_json::Value> {
    std::fs::read_to_string(d.join("root/outputs/bots/bot-mia/messages.json"))
        .map_or_else(|_| Vec::new(), |t| serde_json::from_str(&t).unwrap())
}

#[cfg(unix)]
#[test]
fn a_routine_that_runs_out_of_time_tells_its_bot() {
    let d = sandbox();
    let code = run_with_fake(d.path(), 4.0, true, HANG)
        .wait()
        .unwrap()
        .code();
    assert_eq!(code, Some(124));
    assert!(d.path().join("started").exists(), "the fake CLI ran");
    let told = told_mia(d.path());
    assert_eq!(told.len(), 1, "{told:?}");
    let text = told[0]["text"].as_str().unwrap();
    assert!(text.contains("ran out of time"), "{text}");
    assert_eq!(told[0]["tools"][0]["ok"], false, "{told:?}");

    // Any other automation ends as it always did, and no Bot hears of it.
    let d = sandbox();
    let code = run_with_fake(d.path(), 4.0, false, HANG)
        .wait()
        .unwrap()
        .code();
    assert_eq!(code, Some(124));
    assert!(d.path().join("started").exists());
    assert!(!d.path().join("root/outputs/bots").exists());
}

#[cfg(unix)]
#[test]
fn a_routine_the_user_stops_tells_its_bot_nothing() {
    let d = sandbox();
    let mut run = run_with_fake(d.path(), 60.0, true, HANG);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !d.path().join("started").exists() {
        assert!(std::time::Instant::now() < deadline, "it never started");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // What the Stop button does.
    let group = run.id() as libc::pid_t;
    unsafe { libc::killpg(group, libc::SIGTERM) };
    run.wait().unwrap();
    // The entry process, which outlives it for a moment, writes the run's record.
    while unsafe { libc::killpg(group, 0) } == 0 {
        assert!(std::time::Instant::now() < deadline, "it never ended");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(told_mia(d.path()), Vec::<serde_json::Value>::new());
}

#[cfg(unix)]
#[test]
fn a_routine_that_ends_by_itself_tells_its_bot_once() {
    for (then, code, ok, says) in [
        ("echo '{\"result\": \"No mail\"}'", 0, true, "No mail"),
        ("exit 3", 1, false, "could not finish"),
        // The whole run dies with it.
        ("kill -9 $PPID; sleep 1", 137, false, "could not finish"),
    ] {
        let d = sandbox();
        let exit = run_with_fake(d.path(), 60.0, true, then).wait().unwrap();
        let told = told_mia(d.path());
        assert_eq!(exit.code(), Some(code), "{then}: {told:?}");
        assert_eq!(told.len(), 1, "{then}: {told:?}");
        assert_eq!(told[0]["tools"][0]["ok"], ok);
        let text = told[0]["text"].as_str().unwrap();
        assert!(text.contains(says), "{then}: {text}");
    }
}

/// The log of today's runs of `custom-a`.
#[cfg(unix)]
fn log_of_a(d: &Path) -> String {
    std::fs::read_dir(d.join("root/outputs/history"))
        .unwrap()
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
        .collect()
}

#[cfg(unix)]
#[test]
fn the_log_of_a_bots_routine_holds_only_the_kind_of_failure() {
    let reported = "echo '{\"is_error\": true, \"result\": \"mail zebra\"}'";
    for (then, says) in [
        (reported, "reported an error"),
        ("echo 'mail zebra'; exit 3", "exited 3"),
        ("echo 'mail zebra' >&2; exit 3", "exited 3"),
        ("echo 'mail zebra'", "nothing readable"),
    ] {
        let d = sandbox();
        run_with_fake(d.path(), 60.0, true, then).wait().unwrap();
        let log = log_of_a(d.path());
        assert!(
            log.contains(says) && !log.contains("zebra"),
            "{then}: {log}"
        );
        // Any other automation still logs what the CLI said.
        let d = sandbox();
        run_with_fake(d.path(), 60.0, false, then).wait().unwrap();
        assert!(log_of_a(d.path()).contains("zebra"), "{then}");
    }
}

#[cfg(unix)]
#[test]
fn a_bots_routine_still_shows_a_usage_limit_and_a_lapsed_sign_in() {
    let d = sandbox();
    let limit = "echo 'mail zebra: Claude AI usage limit reached' >&2; exit 1";
    run_with_fake(d.path(), 60.0, true, limit).wait().unwrap();
    assert!(!log_of_a(d.path()).contains("zebra"));
    assert!(d.path().join("loopx/quota_pause.json").exists());

    let d = sandbox();
    let sign_in = "echo 'mail zebra: Please run /login' >&2; exit 1";
    run_with_fake(d.path(), 60.0, true, sign_in).wait().unwrap();
    assert!(!log_of_a(d.path()).contains("zebra"));
    let unified = std::fs::read_to_string(d.path().join("root/logs/loop-engineering.log")).unwrap();
    assert!(unified.contains("not signed in"), "{unified}");
}

/// `loopx mr create ...` with `stdin`, against the config in `home`.
fn mr_create(root: &Path, project: &str, stdin: &str) -> Output {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_loopx"))
        .args(["mr", "create", project])
        .args([
            "--source",
            "feat",
            "--target",
            "main",
            "--title",
            "Say \"hi\"",
        ])
        .env("LOOP_ENGINEERING_HOME", root.join("loopx"))
        .env("HOME", root.join("home"))
        .env(
            "LOOPX_KEYCHAIN",
            format!("file:{}", root.join("keys").display()),
        )
        .current_dir(root)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    child.wait_with_output().unwrap()
}

#[test]
fn mr_create_reads_the_description_from_stdin() {
    use std::io::{Read, Write};
    let d = sandbox();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
        loop {
            let n = s.read(&mut buf).unwrap_or(0);
            got.extend_from_slice(&buf[..n]);
            if n == 0 || got.ends_with(b"}") {
                break;
            }
        }
        let body = r#"{"iid":3,"web_url":"https://g.test/mr/3"}"#;
        write!(s, "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        String::from_utf8(got).unwrap()
    });
    std::fs::create_dir_all(d.path().join("home/.gitlab")).unwrap();
    let config = serde_json::json!({
        "default": "w", "instances": {"w": {"url": url, "token": "plain-mr-token"}},
        "projects": {"web": {"project_id": "g/web", "instance": "w"}}
    });
    let path = d.path().join("home/.gitlab/config.json");
    std::fs::write(&path, config.to_string()).unwrap();
    let text = "Closes #4\n\n- \"quoted\" and `code`\n- caf\u{e9} \u{1f389}\n";
    let o = mr_create(d.path(), "web", text);
    assert!(o.status.success(), "{}", err(&o));
    let printed: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(printed["web_url"], "https://g.test/mr/3");
    let request = server.join().unwrap();
    let (head, body) = request.split_once("\r\n\r\n").unwrap();
    assert!(head.contains("/projects/g%2Fweb/merge_requests"), "{head}");
    assert!(
        head.to_lowercase()
            .contains("private-token: plain-mr-token"),
        "{head}"
    );
    let sent: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(sent["description"], text);
    assert_eq!(sent["title"], "Say \"hi\"");
    assert!(!std::fs::read_to_string(&path)
        .unwrap()
        .contains("plain-mr-token"));
}

#[test]
fn mr_create_on_a_github_project_is_refused() {
    let d = sandbox();
    std::fs::create_dir_all(d.path().join("loopx")).unwrap();
    std::fs::write(
        d.path().join("loopx/projects.json"),
        r#"{"projects":{"hub":{"code_host":{"account":"gh","repo":"octo/web"}}}}"#,
    )
    .unwrap();
    let o = mr_create(d.path(), "hub", "x");
    assert!(!o.status.success());
    assert!(err(&o).contains("only for GitLab projects"), "{}", err(&o));
}
