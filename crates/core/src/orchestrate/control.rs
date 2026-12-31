//! Starting, approving, stopping, resuming and cleaning up runs; the CLI and the chat
//! both go through here. Each start or restart launches one detached coordinator.

use super::config::Settings;
use super::coordinator::{Env, Verify};
use super::record::{self, Phase, Record, SubStatus};
use crate::agent_activity;
use crate::config::{changes_code, use_worktree, Config};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The longest task a run accepts.
pub const MAX_TASK_CHARS: usize = 8_000;

pub struct StartRequest<'a> {
    pub task: &'a str,
    pub project: &'a str,
    /// Always wait for approval of the plan.
    pub ask: bool,
    /// Never wait for approval.
    pub yes: bool,
}

/// Starts the coordinator for a run: `id` → its pid.
pub type LaunchFn<'a> = dyn Fn(&str) -> Result<i64, String> + 'a;

/// The project's checkout and target branch when `req` can run, else why not.
pub fn check(config: &Config, req: &StartRequest) -> Result<(String, String), String> {
    let task = req.task.trim();
    if task.is_empty() {
        return Err("Describe the task to orchestrate".into());
    }
    if task.chars().count() > MAX_TASK_CHARS {
        return Err(format!("The task is over {MAX_TASK_CHARS} characters"));
    }
    let project = config.project(req.project).map_err(|e| e.to_string())?;
    if !changes_code(&project) {
        return Err(format!(
            "{} has no local checkout to change code in",
            req.project
        ));
    }
    if !use_worktree(&project) {
        return Err(format!(
            "{} works in its checkout (use_worktree is off); orchestration needs a worktree per worker",
            req.project
        ));
    }
    let text = |k: &str| {
        project
            .get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let repo_path = text("local_path");
    crate::worktree::check_checkout(&repo_path).map_err(|p| format!("{}: {p:?}", req.project))?;
    let default_branch = text("target_branch");
    if default_branch.is_empty() {
        return Err(format!(
            "{} has no target_branch in projects.json",
            req.project
        ));
    }
    Ok((repo_path, default_branch))
}

/// What one agent may spend: only Claude reports its cost and takes a cap.
pub fn spend_limit(cli: &str, budget_usd: f64) -> String {
    if cli == "claude" {
        format!("Each agent may spend up to ${budget_usd:.2}.")
    } else {
        "The budget per agent is not enforced on this AI CLI; each agent stops after an hour."
            .into()
    }
}

/// Checks the request against the project and writes a new run, phase `planning`.
pub fn create(
    runs_dir: &Path,
    config: &Config,
    req: &StartRequest,
    cli: &str,
) -> Result<Record, String> {
    // The others can neither keep the planner read-only nor workers from pushing.
    if !matches!(cli, "claude" | "codex") {
        return Err(
            "Orchestration runs on Claude Code or Codex: select one under Settings → AI CLI".into(),
        );
    }
    let (repo_path, default_branch) = check(config, req)?;
    let task = req.task.trim();
    let id = record::new_id(chrono::Local::now());
    let now = record::now_stamp();
    let r = Record {
        integration_branch: record::integration_branch(&id),
        id,
        task: task.to_string(),
        project: req.project.to_string(),
        repo_path,
        default_branch,
        cli: cli.to_string(),
        phase: Phase::Planning,
        ask: req.ask && !req.yes,
        approved: req.yes,
        pid: None,
        base: None,
        integration_worktree: None,
        plan: vec![],
        subtasks: Default::default(),
        verify: None,
        mr_url: None,
        cost_usd: 0.0,
        error: None,
        created_at: now.clone(),
        updated_at: now,
    };
    record::create(runs_dir, &r).map_err(|e| e.to_string())?;
    Ok(r)
}

/// Launches the coordinator for `id` and records its pid.
pub fn launch(runs_dir: &Path, id: &str, launch: &LaunchFn) -> Result<Record, String> {
    let pid = launch(id)?;
    record::update(runs_dir, id, |r| r.pid = Some(pid)).map_err(|e| e.to_string())
}

/// The user approved the plan: the next launch works it.
pub fn approve(runs_dir: &Path, id: &str) -> Result<Record, String> {
    let r = record::load(runs_dir, id).map_err(|e| e.to_string())?;
    if r.phase != Phase::AwaitingApproval {
        return Err(format!(
            "{id} is {}, not waiting for approval",
            r.phase.as_str()
        ));
    }
    record::update(runs_dir, id, |r| r.approved = true).map_err(|e| e.to_string())
}

fn finished(p: Phase) -> bool {
    matches!(
        p,
        Phase::Delivered | Phase::NeedsYou | Phase::Failed | Phase::Stopped
    )
}

/// Stops the coordinator's process group (every agent of the run is in it). The run
/// is `stopped` only once its process is proven gone.
pub fn stop(
    runs_dir: &Path,
    id: &str,
    alive: &dyn Fn(i64) -> bool,
    kill: &dyn Fn(i64),
) -> Result<Record, String> {
    let r = record::load(runs_dir, id).map_err(|e| e.to_string())?;
    if finished(r.phase) {
        return Err(format!("{id} is already {}", r.phase.as_str()));
    }
    if let Some(pid) = r.pid.filter(|p| alive(*p)) {
        kill(pid);
        if alive(pid) {
            return Err(format!(
                "stop unknown: process {pid} of {id} is still running"
            ));
        }
    }
    let r = record::update(runs_dir, id, |r| {
        if !finished(r.phase) {
            r.phase = Phase::Stopped;
        }
    })
    .map_err(|e| e.to_string())?;
    agent_activity::finish_group(&agent_activity::path(None), id);
    record::emit("stopped", &r, serde_json::json!({}), None);
    Ok(r)
}

/// Makes a stopped, interrupted or failed run startable again; the caller launches it.
pub fn resume(runs_dir: &Path, id: &str, alive: &dyn Fn(i64) -> bool) -> Result<Record, String> {
    let r = record::load(runs_dir, id).map_err(|e| e.to_string())?;
    if !matches!(r.phase, Phase::Stopped | Phase::Interrupted | Phase::Failed) {
        return Err(format!(
            "{id} is {}; only a stopped, interrupted or failed run resumes",
            r.phase.as_str()
        ));
    }
    if r.pid.is_some_and(alive) {
        return Err(format!("{id} is still running"));
    }
    record::update(runs_dir, id, |r| {
        r.phase = Phase::Interrupted;
        r.error = None;
    })
    .map_err(|e| e.to_string())
}

/// Marks runs whose coordinator died without finishing as `interrupted`.
pub fn settle_dead(runs_dir: &Path, alive: &dyn Fn(i64) -> bool) -> usize {
    record::list(runs_dir)
        .into_iter()
        .filter(|r| r.phase.is_active() && !r.pid.is_some_and(alive))
        .filter(|r| {
            // The coordinator may have finished since the list was read.
            let mut settled = false;
            let _ = record::update(runs_dir, &r.id, |r| {
                if r.phase.is_active() {
                    r.phase = Phase::Interrupted;
                    settled = true;
                }
            });
            if settled {
                agent_activity::finish_group(&agent_activity::path(None), &r.id);
            }
            settled
        })
        .count()
}

/// Stops every run in progress (quitting the app).
pub fn stop_all(runs_dir: &Path, alive: &dyn Fn(i64) -> bool, kill: &dyn Fn(i64)) -> usize {
    record::list(runs_dir)
        .into_iter()
        .filter(|r| r.phase.is_active())
        .filter(|r| stop(runs_dir, &r.id, alive, kill).is_ok())
        .count()
}

/// Removes a finished run's worktrees and local branches (the pushed integration branch
/// stays on the remote). A worktree with uncommitted changes is kept unless `force`;
/// returns what could not be removed.
pub fn clean(
    runs_dir: &Path,
    id: &str,
    force: bool,
    alive: &dyn Fn(i64) -> bool,
) -> Result<Vec<String>, String> {
    let r = record::load(runs_dir, id).map_err(|e| e.to_string())?;
    if !finished(r.phase) && r.phase != Phase::Interrupted && r.phase != Phase::AwaitingApproval {
        return Err(format!("{id} is {}; stop it first", r.phase.as_str()));
    }
    if r.pid.is_some_and(alive) {
        return Err(format!("{id} is still running"));
    }
    let mut kept = vec![];
    let mut remove = |wt: &str, branch: &str| {
        if let Err(e) = crate::worktree::remove_orch_worktree(&r.repo_path, wt, branch, force) {
            kept.push(e.message);
        }
    };
    for st in r.subtasks.values() {
        if let Some(wt) = &st.worktree {
            remove(wt, &st.branch);
        }
    }
    if let Some(wt) = &r.integration_worktree {
        remove(wt, &r.integration_branch);
    }
    Ok(kept)
}

/// Counts for a status line.
pub fn counts(r: &Record) -> [(SubStatus, usize); 7] {
    use SubStatus::*;
    [
        Queued, Running, Succeeded, Failed, NeedsHuman, Skipped, Conflict,
    ]
    .map(|s| (s, r.subtasks.values().filter(|x| x.status == s).count()))
}

pub fn runs_dir() -> PathBuf {
    record::runs_dir(&crate::config::home_dir())
}

/// Whether any process of group `pgid` (a coordinator and every agent it started) is alive.
pub fn group_alive(pgid: i64) -> bool {
    let Ok(pgid) = i32::try_from(pgid) else {
        return false;
    };
    if pgid <= 1 {
        return false;
    }
    // Our own group is alive, and its children are not ours to reap here: another thread is waiting
    // for each of them, and would find it gone.
    if pgid == unsafe { libc::getpgrp() } {
        return true;
    }
    // Our own exited children in the group (the dashboard launched it) are zombies until reaped.
    let mut status = 0;
    while unsafe { libc::waitpid(-pgid, &mut status, libc::WNOHANG) } > 0 {}
    let rc = unsafe { libc::killpg(pgid, 0) };
    rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// SIGTERM to the whole group, then SIGKILL to whatever is left after `wait`.
pub fn kill_group_within(pgid: i64, wait: Duration) {
    let Ok(id) = i32::try_from(pgid) else {
        return;
    };
    if id <= 1 {
        return;
    }
    let gone_within = |limit: Duration| {
        let deadline = std::time::Instant::now() + limit;
        while std::time::Instant::now() < deadline {
            if !group_alive(pgid) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        !group_alive(pgid)
    };
    unsafe { libc::killpg(id, libc::SIGTERM) };
    if !gone_within(wait) {
        unsafe { libc::killpg(id, libc::SIGKILL) };
        gone_within(Duration::from_secs(1));
    }
}

pub fn kill_group(pgid: i64) {
    kill_group_within(pgid, Duration::from_secs(5));
}

/// Runs the coordinator of `id` with the environment `make_env` builds for its
/// project; a run whose environment cannot be built fails instead of staying in planning.
pub fn run_coordinator(
    runs_dir: &Path,
    id: &str,
    make_env: impl FnOnce(&str) -> Result<Env, String>,
) -> Phase {
    let project = match record::load(runs_dir, id) {
        Ok(r) => r.project,
        Err(_) => return Phase::Failed,
    };
    match make_env(&project) {
        Ok(env) => super::coordinator::run(id, &env),
        Err(e) => {
            let failed = record::update(runs_dir, id, |r| {
                if !finished(r.phase) {
                    r.phase = Phase::Failed;
                    r.error = Some(format!("the coordinator could not start: {e}"));
                }
            });
            if let Ok(r) = failed {
                record::emit("failed", &r, serde_json::json!({"error": e}), None);
            }
            Phase::Failed
        }
    }
}

pub fn verify_result(passed: bool, output: &str) -> Verify {
    let output = match (output.trim().is_empty(), passed) {
        (false, _) => output.to_string(),
        (true, true) => "No test_cmd or lint_cmd is configured for this project.".into(),
        (true, false) => "The project's checks failed without printing anything.".into(),
    };
    Verify { ok: passed, output }
}

/// Launches `loopx orchestrate run <id>` detached, its output in the run's log dir.
pub fn real_launch(runs_dir: &Path, exe: &str) -> impl Fn(&str) -> Result<i64, String> {
    let (runs_dir, exe) = (runs_dir.to_path_buf(), exe.to_string());
    move |id: &str| {
        let logs = record::logs_dir(&runs_dir, id).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&logs).map_err(|e| e.to_string())?;
        let argv = vec![
            exe.clone(),
            "orchestrate".into(),
            "run".into(),
            id.to_string(),
        ];
        crate::agent_spawn::spawn_agent(
            &argv,
            &crate::runner_util::repo_root(),
            &logs.join("coordinator.log"),
        )
    }
}

/// The real coordinator environment: configured worktree root, settings, agents,
/// the project's checks and delivery to its code host.
pub fn real_env(runs_dir: PathBuf, project: &str) -> Result<Env, String> {
    let config = Config::load(&crate::config::default_config_path()).map_err(|e| e.to_string())?;
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let root =
        crate::worktree::expand_home(&config.worktree_root().map_err(|e| e.to_string())?, &home);
    let loop_dir = crate::runner_util::repo_root();
    let settings: Settings = super::config::current();
    let alias = project.to_string();
    Ok(Env {
        runs_dir,
        loop_dir: loop_dir.clone(),
        worktree_root: root,
        settings,
        events_dir: None,
        agent: super::agent::real_agent(crate::issue_runner::RunCtx::new(loop_dir)),
        verify: Box::new(move |dir: &Path| {
            let v = crate::loop_verifiers::ProjectCommandsVerifier::new(
                "orchestrate",
                &alias,
                "orchestrate",
                30.0 * 60.0,
            )
            .with_work_dir(dir.to_path_buf())
            .check();
            verify_result(v.passed, &v.output)
        }),
        deliver: Box::new(super::deliver::deliver),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        assert!(Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap()
            .status
            .success());
    }

    fn config(d: &Path, project: serde_json::Value) -> Config {
        let p = d.join("projects.json");
        std::fs::write(
            &p,
            serde_json::json!({"worktree_root": d.join("wt"), "projects": {"demo": project}})
                .to_string(),
        )
        .unwrap();
        Config::load(&p).unwrap()
    }

    fn checkout(d: &Path) -> String {
        let repo = d.join("repo");
        std::fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-q"]);
        git(
            &repo,
            &["remote", "add", "origin", "https://example.invalid/x.git"],
        );
        repo.display().to_string()
    }

    fn req<'a>(task: &'a str) -> StartRequest<'a> {
        StartRequest {
            task,
            project: "demo",
            ask: false,
            yes: false,
        }
    }

    #[test]
    fn a_run_is_refused_before_anything_is_spent() {
        let d = tempfile::tempdir().unwrap();
        let runs = d.path().join("runs");
        let repo = checkout(d.path());
        let ok = serde_json::json!({"local_path": repo, "target_branch": "main"});
        let c = config(d.path(), ok.clone());
        assert!(create(&runs, &c, &req("  "), "claude")
            .unwrap_err()
            .contains("Describe"));
        assert!(create(&runs, &c, &req(&"x".repeat(MAX_TASK_CHARS + 1)), "claude").is_err());
        let other = StartRequest {
            project: "nope",
            ..req("t")
        };
        assert!(create(&runs, &c, &other, "claude").is_err());
        let off = config(
            d.path(),
            serde_json::json!({"local_path": repo, "target_branch": "main", "use_worktree": false}),
        );
        assert!(create(&runs, &off, &req("t"), "claude")
            .unwrap_err()
            .contains("use_worktree"));
        let none = config(d.path(), serde_json::json!({"target_branch": "main"}));
        assert!(create(&runs, &none, &req("t"), "claude")
            .unwrap_err()
            .contains("no local checkout"));
        let nobranch = config(d.path(), serde_json::json!({"local_path": repo}));
        assert!(create(&runs, &nobranch, &req("t"), "claude")
            .unwrap_err()
            .contains("target_branch"));
        assert!(record::list(&runs).is_empty());

        let quoted = "Add `export`; don't \"break\" $(things)";
        let r = create(
            &runs,
            &c,
            &StartRequest {
                yes: true,
                ask: true,
                ..req(quoted)
            },
            "claude",
        )
        .unwrap();
        assert_eq!(r.task, quoted, "kept as data, verbatim");
        assert!(r.approved && !r.ask, "--yes wins over --ask");
        assert_eq!(r.default_branch, "main");
        assert_eq!(r.cli, "claude");
        let again = create(&runs, &c, &req("second run on the same project"), "claude").unwrap();
        assert_ne!(again.id, r.id);
        assert_ne!(again.integration_branch, r.integration_branch);
    }

    fn put(runs: &Path, id: &str, phase: Phase, pid: Option<i64>) {
        let mut r = record::sample(id);
        r.phase = phase;
        r.pid = pid;
        record::create(runs, &r).unwrap();
    }

    #[test]
    fn stop_needs_proof_and_resume_needs_a_dead_process() {
        let d = tempfile::tempdir().unwrap();
        let runs = d.path();
        let id = "20261220-141503-a3f9";
        put(runs, id, Phase::Working, Some(4242));
        let live = RefCell::new(true);
        let killed = RefCell::new(vec![]);
        let stubborn = |_: i64| {};
        let e = stop(runs, id, &|_| *live.borrow(), &stubborn).unwrap_err();
        assert!(e.contains("stop unknown"), "{e}");
        assert_eq!(record::load(runs, id).unwrap().phase, Phase::Working);
        assert!(resume(runs, id, &|_| true).is_err());
        let kill = |p: i64| {
            killed.borrow_mut().push(p);
            *live.borrow_mut() = false;
        };
        assert_eq!(
            stop(runs, id, &|_| *live.borrow(), &kill).unwrap().phase,
            Phase::Stopped
        );
        assert_eq!(*killed.borrow(), [4242]);
        assert!(
            stop(runs, id, &|_| false, &kill).is_err(),
            "already stopped"
        );
        assert!(approve(runs, id).is_err());
        assert_eq!(
            resume(runs, id, &|_| false).unwrap().phase,
            Phase::Interrupted
        );
    }

    #[test]
    fn dead_coordinators_are_settled_and_approval_needs_the_gate() {
        let d = tempfile::tempdir().unwrap();
        let runs = d.path();
        put(runs, "20261220-000001-0001", Phase::Working, Some(1));
        put(runs, "20261220-000002-0002", Phase::Planning, None);
        put(runs, "20261220-000003-0003", Phase::Integrating, Some(7));
        put(runs, "20261220-000004-0004", Phase::AwaitingApproval, None);
        put(runs, "20261220-000005-0005", Phase::Delivered, Some(1));
        assert_eq!(settle_dead(runs, &|p| p == 7), 2);
        let phase = |id: &str| record::load(runs, id).unwrap().phase;
        assert_eq!(phase("20261220-000001-0001"), Phase::Interrupted);
        assert_eq!(phase("20261220-000003-0003"), Phase::Integrating);
        assert_eq!(phase("20261220-000004-0004"), Phase::AwaitingApproval);
        assert!(approve(runs, "20261220-000004-0004").unwrap().approved);
        assert_eq!(
            stop_all(runs, &|_| false, &|_| {}),
            1,
            "only the live integrating run"
        );
    }

    #[test]
    fn asking_about_our_own_group_leaves_our_children_to_whoever_waits_for_them() {
        let mut child = std::process::Command::new("true").spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(group_alive(i64::from(unsafe { libc::getpgrp() })));
        assert!(child.wait().expect("still ours to wait for").success());
    }

    #[test]
    fn stop_kills_a_real_detached_group_even_when_its_agent_ignores_term() {
        let d = tempfile::tempdir().unwrap();
        let id = "20261220-141503-a3f9";
        let argv: Vec<String> = ["sh", "-c", "trap '' TERM; sleep 30"]
            .map(String::from)
            .into();
        let pgid = crate::agent_spawn::spawn_agent(&argv, d.path(), &d.path().join("log")).unwrap();
        put(d.path(), id, Phase::Working, Some(pgid));
        std::thread::sleep(Duration::from_millis(300));
        assert!(group_alive(pgid));
        let r = stop(d.path(), id, &group_alive, &|p| {
            kill_group_within(p, Duration::from_millis(300))
        })
        .unwrap();
        assert_eq!(r.phase, Phase::Stopped);
        assert!(!group_alive(pgid));
    }

    #[test]
    fn settling_never_overwrites_a_run_that_just_finished() {
        let d = tempfile::tempdir().unwrap();
        let runs = d.path();
        let id = "20261220-141503-a3f9";
        put(runs, id, Phase::Integrating, Some(77));
        let finishes = |_: i64| {
            record::update(runs, id, |r| r.phase = Phase::Delivered).unwrap();
            false
        };
        settle_dead(runs, &finishes);
        assert_eq!(record::load(runs, id).unwrap().phase, Phase::Delivered);
    }

    #[test]
    fn claude_and_codex_run_orchestrations() {
        let d = tempfile::tempdir().unwrap();
        let repo = checkout(d.path());
        let c = config(
            d.path(),
            serde_json::json!({"local_path": repo, "target_branch": "main"}),
        );
        let runs = d.path().join("runs");
        let e = create(&runs, &c, &req("t"), "gemini").unwrap_err();
        assert!(e.contains("Claude"), "{e}");
        assert_eq!(create(&runs, &c, &req("t"), "codex").unwrap().cli, "codex");
    }

    #[test]
    fn a_coordinator_that_cannot_start_fails_its_run() {
        let d = tempfile::tempdir().unwrap();
        let id = "20261220-141503-a3f9";
        put(d.path(), id, Phase::Planning, Some(4242));
        let phase = run_coordinator(d.path(), id, |project| {
            assert_eq!(project, "demo");
            Err("No project config".into())
        });
        assert_eq!(phase, Phase::Failed);
        let r = record::load(d.path(), id).unwrap();
        assert_eq!(r.phase, Phase::Failed);
        assert!(r
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("No project config"));
    }

    #[test]
    fn checks_that_fail_silently_are_not_reported_as_missing() {
        assert!(verify_result(true, "").output.contains("No test_cmd"));
        let failed = verify_result(false, " ");
        assert!(
            !failed.ok && failed.output.contains("failed"),
            "{}",
            failed.output
        );
        assert_eq!(verify_result(false, "boom").output, "boom");
    }

    #[test]
    fn launch_records_the_pid() {
        let d = tempfile::tempdir().unwrap();
        put(d.path(), "20261220-141503-a3f9", Phase::Planning, None);
        let r = launch(d.path(), "20261220-141503-a3f9", &|id: &str| {
            assert_eq!(id, "20261220-141503-a3f9");
            Ok(99)
        })
        .unwrap();
        assert_eq!(r.pid, Some(99));
        assert!(launch(
            d.path(),
            "20261220-141503-a3f9",
            &|_: &str| Err("no".into())
        )
        .is_err());
    }
}
