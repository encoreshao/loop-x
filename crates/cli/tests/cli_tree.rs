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
    "app",
    "_entry",
    "scheduler",
    "mcp-launch",
    "_chat-eval-stub",
    "_agent-hook",
    "_acp",
    "_node-shim",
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
    for group in ["Everyday:", "Connectors and setup:", "Used by loops:"] {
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
        &["memory", "add", "g", "123", "first lesson", "7", "a,b"],
    );
    assert!(o.status.success(), "{}", err(&o));
    assert!(
        err(&o).contains("is now 'project lesson add'"),
        "{}",
        err(&o)
    );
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
