//! Dashboard run control: start a loop run detached ("Run now") and stop one
//! ("Stop", a `killpg` of the pid recorded in the status file). Mirrors
//! `trigger_manual_run`, `trigger_topic_monitor_run`, `trigger_inbox_triage_run`,
//! `_process_alive`, `_kill_process_group`, `stop_gitlab_loop` and
//! `stop_topic_loop` of `bin/web/dashboard_server.py`. The launcher is the
//! `loopx run <loop>` command (what `run-loop-now.sh` became); it is passed in so
//! tests can substitute a fake.

use crate::status;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A valid pid recorded in a status file: a positive integer other than 1.
/// (Python would happily `killpg(0)`; here such values count as "no process".)
pub fn recorded_pid(status: &Value) -> Option<i64> {
    status
        .get("pid")
        .and_then(Value::as_i64)
        .filter(|p| *p > 1 && *p <= i64::from(i32::MAX))
}

/// `_process_alive`: reaps the pid if it is our own exited child (so a finished
/// run is not mistaken for a live zombie), else a plain existence check.
#[cfg(unix)]
pub fn process_alive(pid: i64) -> bool {
    let Ok(pid) = i32::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    let mut wstatus = 0;
    let r = unsafe { libc::waitpid(pid, &mut wstatus, libc::WNOHANG) };
    if r == 0 {
        return true;
    }
    if r == pid {
        return false;
    }
    // ECHILD: not our child.
    match unsafe { libc::kill(pid, 0) } {
        0 => true,
        _ => std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM),
    }
}

#[cfg(not(unix))]
pub fn process_alive(_pid: i64) -> bool {
    false
}

/// `_kill_process_group`: SIGTERM the whole group (every run is launched in its
/// own session, so its pid is its pgid), escalating to SIGKILL if it is still
/// alive after `wait`.
#[cfg(unix)]
pub fn kill_process_group(pid: i64, wait: Duration, poll: Duration) {
    let Ok(pid) = i32::try_from(pid) else { return };
    if pid <= 1 {
        return;
    }
    if unsafe { libc::killpg(pid, libc::SIGTERM) } != 0
        && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    {
        return;
    }
    let deadline = Instant::now() + wait;
    while Instant::now() < deadline {
        if !process_alive(i64::from(pid)) {
            return;
        }
        std::thread::sleep(poll);
    }
    unsafe {
        libc::killpg(pid, libc::SIGKILL);
    }
}

#[cfg(not(unix))]
pub fn kill_process_group(_pid: i64, _wait: Duration, _poll: Duration) {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopOutcome {
    /// No run was in progress.
    NoRun,
    /// A stale "running" state was cleared (no live process).
    ClearedStale,
    Stopped,
}

fn stop_with(status: &Value, status_path: &Path, wait: Duration) -> bool {
    let pid = recorded_pid(status);
    let stale = pid.is_none_or(|p| !process_alive(p));
    if let (false, Some(p)) = (stale, pid) {
        kill_process_group(p, wait, Duration::from_millis(100));
    }
    let _ = status::write_status(status_path, "stopped", &[]);
    stale
}

/// `stop_gitlab_loop`.
pub fn stop_gitlab_loop(status_path: &Path) -> StopOutcome {
    stop_gitlab_loop_with(status_path, Duration::from_secs(2))
}

pub fn stop_gitlab_loop_with(status_path: &Path, wait: Duration) -> StopOutcome {
    let status = status::read_status(status_path);
    if status.get("state").and_then(Value::as_str) != Some("running") {
        return StopOutcome::NoRun;
    }
    if stop_with(&status, status_path, wait) {
        StopOutcome::ClearedStale
    } else {
        StopOutcome::Stopped
    }
}

/// `stop_topic_loop`: acts when either the loop-level status or any topic entry
/// says "running", and flips every running topic entry to "stopped".
pub fn stop_topic_loop(status_path: &Path, topic_status_path: &Path) -> StopOutcome {
    stop_topic_loop_with(status_path, topic_status_path, Duration::from_secs(2))
}

pub fn stop_topic_loop_with(
    status_path: &Path,
    topic_status_path: &Path,
    wait: Duration,
) -> StopOutcome {
    let status = status::read_status(status_path);
    let topics = status::read_topic_status(topic_status_path);
    let running: Vec<String> = topics["topics"]
        .as_object()
        .map(|m| {
            m.iter()
                .filter(|(_, e)| e.get("state").and_then(Value::as_str) == Some("running"))
                .map(|(k, _)| k.clone())
                .collect()
        })
        .unwrap_or_default();
    if status.get("state").and_then(Value::as_str) != Some("running") && running.is_empty() {
        return StopOutcome::NoRun;
    }
    let stale = stop_with(&status, status_path, wait);
    for name in running {
        let _ = status::write_topic_status(topic_status_path, &name, "stopped", &[]);
    }
    if stale {
        StopOutcome::ClearedStale
    } else {
        StopOutcome::Stopped
    }
}

/// Marks every loop status that says `running` but whose recorded process is
/// gone as `failed`: a run killed outright never writes its own result.
/// Statuses with no pid are left alone. Returns how many were settled.
pub fn settle_dead_runs(home: &Path) -> usize {
    status_paths(home)
        .iter()
        .filter(|path| {
            let status = status::read_status(path);
            status.get("state").and_then(Value::as_str) == Some("running")
                && recorded_pid(&status).is_some_and(|p| !process_alive(p))
                && status::write_status(path, "failed", &[]).is_ok()
        })
        .count()
}

fn status_paths(home: &Path) -> Vec<PathBuf> {
    let outputs = home.join("outputs");
    let mut paths = vec![outputs.join("status.json")];
    if let Ok(dir) = std::fs::read_dir(outputs.join("status")) {
        paths.extend(
            dir.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "json")),
        );
    }
    paths
}

/// Quitting the LoopX app: empties the run queue, kills every run in progress
/// (queued or started directly) and marks its status `stopped`. Returns how
/// many live runs were stopped.
pub fn stop_all_runs(home: &Path, queue: &Path) -> usize {
    use crate::run_queue::{stop_entry, RunQueue};
    let queue = RunQueue::new(queue);
    let now = crate::loop_scheduler::isoformat(chrono::Local::now().naive_local());
    let snap = queue.snapshot(0);
    // Waiting entries first, so the worker cannot start one as a running one dies.
    for e in snap.queued.iter().chain(&snap.running) {
        let _ = stop_entry(&queue, &e.id, &now);
    }
    let mut stopped = snap.running.len();
    for path in status_paths(home) {
        let status = status::read_status(&path);
        if status.get("state").and_then(Value::as_str) == Some("running")
            && !stop_with(&status, &path, Duration::from_secs(3))
        {
            stopped += 1;
        }
    }
    let topics_path = home
        .join("outputs")
        .join("topic-monitor")
        .join("status.json");
    let topics = status::read_topic_status(&topics_path);
    for (name, entry) in topics["topics"].as_object().into_iter().flatten() {
        if entry.get("state").and_then(Value::as_str) == Some("running") {
            let _ = status::write_topic_status(&topics_path, name, "stopped", &[]);
        }
    }
    stopped
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TriggerOutcome {
    AlreadyRunning,
    /// Waiting in the run queue behind this many other runs.
    Queued(usize),
    /// The launcher could not be started (carries the path shown to the user).
    LauncherMissing(String),
    Started,
}

/// What "Run now" runs: `cmd` is the command prefix (e.g. `["/path/loopx",
/// "run"]`), the loop name is appended; `cwd` is the checkout.
pub struct Launcher<'a> {
    pub cmd: &'a [String],
    pub cwd: &'a Path,
    /// Shown in the "not found" message when `cmd` is empty.
    pub fallback_path: &'a Path,
    /// The run queue file: when set, a manual run is queued (ahead of scheduled
    /// work) and the queue worker started, instead of launching `cmd` directly.
    pub queue: Option<&'a Path>,
}

/// `subprocess.Popen(..., start_new_session=True)` with every stdio detached.
pub fn launch_detached(launcher: &Launcher, loop_name: &str) -> TriggerOutcome {
    launch_detached_with(launcher, &[loop_name])
}

/// [`launch_detached`] with `args` (the loop name and any extras) appended to `cmd`.
#[cfg(unix)]
fn launch_detached_with(launcher: &Launcher, extra: &[&str]) -> TriggerOutcome {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let Some((program, args)) = launcher.cmd.split_first() else {
        return TriggerOutcome::LauncherMissing(launcher.fallback_path.display().to_string());
    };
    let mut command = Command::new(program);
    command
        .args(args)
        .args(extra)
        .current_dir(launcher.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    match command.spawn() {
        // The server never waits on it; `process_alive` reaps it later.
        Ok(child) => {
            std::mem::forget(child);
            TriggerOutcome::Started
        }
        Err(_) => TriggerOutcome::LauncherMissing(program.clone()),
    }
}

#[cfg(not(unix))]
fn launch_detached_with(launcher: &Launcher, _extra: &[&str]) -> TriggerOutcome {
    TriggerOutcome::LauncherMissing(launcher.fallback_path.display().to_string())
}

/// Starts `loop_name`: through the run queue when the launcher has one, else
/// directly. The worker is `cmd[0] queue-worker`; it exits at once when another
/// worker is already draining the queue.
fn start_run(launcher: &Launcher, loop_name: &str) -> TriggerOutcome {
    use crate::run_queue::{Enqueued, Reason, RunQueue};
    let Some(path) = launcher.queue else {
        return launch_detached(launcher, loop_name);
    };
    let Some(program) = launcher.cmd.first() else {
        return launch_detached(launcher, loop_name);
    };
    let queue = RunQueue::new(path);
    let now = crate::loop_scheduler::isoformat(chrono::Local::now().naive_local());
    let (position, running) = match queue.enqueue(loop_name, Reason::Manual, &now) {
        Ok(Enqueued::Queued { position, .. }) => (position, queue.snapshot(0).running.len()),
        // The scheduler had queued it: now it is asked for, and waits its turn.
        Ok(Enqueued::Coalesced {
            asked_for: true, ..
        }) => {
            let snap = queue.snapshot(0);
            let position = snap.queued.iter().position(|e| {
                e.args.is_empty()
                    && e.loop_name == crate::loops_config::canonical_loop_name(loop_name)
            });
            (position.unwrap_or(0), snap.running.len())
        }
        Ok(Enqueued::Coalesced { .. }) => return TriggerOutcome::AlreadyRunning,
        Err(_) => return launch_detached(launcher, loop_name),
    };
    let worker = Launcher {
        cmd: std::slice::from_ref(program),
        cwd: launcher.cwd,
        fallback_path: launcher.fallback_path,
        queue: None,
    };
    if let TriggerOutcome::LauncherMissing(p) = launch_detached(&worker, "queue-worker") {
        return TriggerOutcome::LauncherMissing(p);
    }
    match position + running {
        0 => TriggerOutcome::Started,
        ahead => TriggerOutcome::Queued(ahead),
    }
}

/// `trigger_manual_run`: refuse while the loop's status says "running".
pub fn trigger_manual_run(
    status_path: &Path,
    loop_name: &str,
    launcher: &Launcher,
) -> TriggerOutcome {
    let status = status::read_status(status_path);
    if status.get("state").and_then(Value::as_str) == Some("running") {
        return TriggerOutcome::AlreadyRunning;
    }
    start_run(launcher, loop_name)
}

/// One GitLab issue, now: `issue-loop <alias> <iid>` (the runner's scoped
/// single-issue mode). Refused while the GitLab loop's status says "running".
/// Always launched directly: queue entries carry only a loop name.
pub fn trigger_issue_run(
    status_path: &Path,
    alias: &str,
    issue_iid: i64,
    launcher: &Launcher,
) -> TriggerOutcome {
    let status = status::read_status(status_path);
    if status.get("state").and_then(Value::as_str) == Some("running") {
        return TriggerOutcome::AlreadyRunning;
    }
    launch_detached_with(launcher, &["issue-loop", alias, &issue_iid.to_string()])
}

/// `trigger_topic_monitor_run`: refuse while any topic is running.
pub fn trigger_topic_monitor_run(
    topic_status_path: &Path,
    loop_name: &str,
    launcher: &Launcher,
) -> TriggerOutcome {
    let topics = status::read_topic_status(topic_status_path);
    let any_running = topics["topics"].as_object().is_some_and(|m| {
        m.values()
            .any(|e| e.get("state").and_then(Value::as_str) == Some("running"))
    });
    if any_running {
        return TriggerOutcome::AlreadyRunning;
    }
    start_run(launcher, loop_name)
}

/// `trigger_inbox_triage_run`: refuse only while the loop-level status says
/// "running" AND its recorded pid is still alive.
pub fn trigger_inbox_triage_run(
    status_path: &Path,
    loop_name: &str,
    launcher: &Launcher,
) -> TriggerOutcome {
    let status = status::read_status(status_path);
    let alive = recorded_pid(&status).is_some_and(process_alive);
    if status.get("state").and_then(Value::as_str) == Some("running") && alive {
        return TriggerOutcome::AlreadyRunning;
    }
    start_run(launcher, loop_name)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use serde_json::json;
    use std::process::{Command, Stdio};

    fn sleeper() -> std::process::Child {
        use std::os::unix::process::CommandExt;
        Command::new("sleep")
            .arg("30")
            .stdin(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap()
    }

    #[test]
    #[allow(clippy::zombie_processes)]
    fn stopping_all_runs_kills_queued_direct_and_topic_runs() {
        use crate::run_queue::{Reason, RunQueue};
        let home = tempfile::tempdir().unwrap();
        let queue = RunQueue::new(home.path().join("run_queue.json"));
        let queued_run = sleeper();
        let direct_run = sleeper();
        queue
            .enqueue("a-loop", Reason::Manual, "2026-12-08T10:00:00")
            .unwrap();
        queue
            .enqueue("b-loop", Reason::Manual, "2026-12-08T10:00:01")
            .unwrap();
        let started = queue.claim_next("2026-12-08T10:00:02", 1).unwrap().unwrap();
        queue
            .set_pid(&started.id, i64::from(queued_run.id()))
            .unwrap();
        let path =
            |loop_name| crate::loop_scheduler::status_path_for_loop(loop_name, Some(home.path()));
        status::write_status(
            &path("issue-loop"),
            "running",
            &[("pid", json!(direct_run.id()))],
        )
        .unwrap();
        status::write_status(&path("idle-loop"), "idle", &[]).unwrap();
        let topics = home.path().join("outputs/topic-monitor/status.json");
        status::write_topic_status(&topics, "rust", "running", &[]).unwrap();

        assert_eq!(stop_all_runs(home.path(), queue.path()), 2);

        assert!(!process_alive(i64::from(queued_run.id())));
        assert!(!process_alive(i64::from(direct_run.id())));
        let snap = queue.snapshot(0);
        assert!(snap.queued.is_empty(), "{:?}", snap.queued);
        assert_eq!(status::read_status(&path("issue-loop"))["state"], "stopped");
        assert_eq!(status::read_status(&path("idle-loop"))["state"], "idle");
        assert_eq!(
            status::read_topic_status(&topics)["topics"]["rust"]["state"],
            "stopped"
        );
    }

    #[test]
    fn recorded_pid_rejects_nonsense() {
        assert_eq!(recorded_pid(&json!({"pid": 4242})), Some(4242));
        for bad in [
            json!({}),
            json!({"pid": 0}),
            json!({"pid": 1}),
            json!({"pid": -5}),
            json!({"pid": "7"}),
        ] {
            assert_eq!(recorded_pid(&bad), None);
        }
    }

    #[test]
    fn stop_without_a_running_state_does_nothing() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("status.json");
        assert_eq!(stop_gitlab_loop(&p), StopOutcome::NoRun);
        status::write_status(&p, "idle", &[]).unwrap();
        assert_eq!(stop_gitlab_loop(&p), StopOutcome::NoRun);
        assert_eq!(status::read_status(&p)["state"], "idle");
    }

    #[test]
    fn a_stale_running_state_is_cleared() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("status.json");
        // A pid that is not running: a child we already reaped.
        let mut done = Command::new("true").spawn().unwrap();
        let dead = i64::from(done.id());
        done.wait().unwrap();
        status::write_status(&p, "running", &[("pid", json!(dead))]).unwrap();
        assert_eq!(stop_gitlab_loop(&p), StopOutcome::ClearedStale);
        assert_eq!(status::read_status(&p)["state"], "stopped");
        status::write_status(&p, "running", &[]).unwrap();
        assert_eq!(stop_gitlab_loop(&p), StopOutcome::ClearedStale);
    }

    #[test]
    #[allow(clippy::zombie_processes)]
    fn the_sweep_fails_only_running_loops_whose_recorded_process_is_gone() {
        let home = tempfile::tempdir().unwrap();
        let path =
            |loop_name| crate::loop_scheduler::status_path_for_loop(loop_name, Some(home.path()));
        let mut done = Command::new("true").spawn().unwrap();
        let dead = i64::from(done.id());
        done.wait().unwrap();
        let live = sleeper();
        status::write_status(
            &path("issue-loop"),
            "running",
            &[("pid", json!(dead)), ("current_step", json!("analyzing"))],
        )
        .unwrap();
        status::write_status(&path("dead-loop"), "running", &[("pid", json!(dead))]).unwrap();
        status::write_status(&path("live-loop"), "running", &[("pid", json!(live.id()))]).unwrap();
        status::write_status(&path("no-pid-loop"), "running", &[]).unwrap();
        status::write_status(&path("idle-loop"), "idle", &[("pid", json!(dead))]).unwrap();

        assert_eq!(settle_dead_runs(home.path()), 2);

        for (name, state) in [
            ("issue-loop", "failed"),
            ("dead-loop", "failed"),
            ("live-loop", "running"),
            ("no-pid-loop", "running"),
            ("idle-loop", "idle"),
        ] {
            assert_eq!(status::read_status(&path(name))["state"], state, "{name}");
        }
        unsafe { libc::killpg(live.id() as i32, libc::SIGKILL) };
    }

    #[test]
    #[allow(clippy::zombie_processes)]
    fn stop_kills_the_recorded_process_group() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("status.json");
        let child = sleeper();
        status::write_status(&p, "running", &[("pid", json!(child.id()))]).unwrap();
        assert!(process_alive(i64::from(child.id())));
        assert_eq!(
            stop_gitlab_loop_with(&p, Duration::from_secs(5)),
            StopOutcome::Stopped
        );
        assert_eq!(status::read_status(&p)["state"], "stopped");
        // Reaped by process_alive's waitpid: it is gone.
        assert!(!process_alive(i64::from(child.id())));
    }

    #[test]
    fn stopping_the_topic_loop_flips_running_topics() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("status.json");
        let t = d.path().join("topics.json");
        assert_eq!(stop_topic_loop(&p, &t), StopOutcome::NoRun);
        status::write_topic_status(&t, "a", "running", &[]).unwrap();
        status::write_topic_status(&t, "b", "idle", &[]).unwrap();
        status::write_status(&p, "idle", &[]).unwrap();
        assert_eq!(stop_topic_loop(&p, &t), StopOutcome::ClearedStale);
        let doc = status::read_topic_status(&t);
        assert_eq!(doc["topics"]["a"]["state"], "stopped");
        assert_eq!(doc["topics"]["b"]["state"], "idle");
        assert_eq!(status::read_status(&p)["state"], "stopped");
    }

    #[test]
    fn a_manual_run_is_queued_ahead_of_scheduled_work_and_starts_the_worker() {
        use crate::run_queue::{Reason, RunQueue};
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let marker = d.path().join("worker");
        // The worker is started as `<cmd[0]> queue-worker`.
        let script = d.path().join("fake-loopx");
        std::fs::write(
            &script,
            format!("#!/bin/sh\necho \"$1\" > {}\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cmd: Vec<String> = vec![script.display().to_string(), "run".to_string()];
        let qpath = d.path().join("run_queue.json");
        let launcher = Launcher {
            cmd: &cmd,
            cwd: d.path(),
            fallback_path: d.path(),
            queue: Some(&qpath),
        };
        let status = d.path().join("status.json");
        let queue = RunQueue::new(&qpath);
        queue
            .enqueue("scheduled-one", Reason::Scheduled, "2026-10-27T10:00:00")
            .unwrap();

        // Nothing runs yet and a manual run outranks the scheduled one: it starts next.
        assert_eq!(
            trigger_manual_run(&status, "rss-loop", &launcher),
            TriggerOutcome::Started
        );
        let queued: Vec<String> = queue
            .snapshot(5)
            .queued
            .iter()
            .map(|e| e.loop_name.clone())
            .collect();
        assert_eq!(queued, ["rss-loop", "scheduled-one"]);
        for _ in 0..100 {
            if marker.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(
            std::fs::read_to_string(&marker).unwrap().trim(),
            "queue-worker"
        );

        // A second manual run for another loop waits behind the first; the same loop is a no-op.
        assert_eq!(
            trigger_manual_run(&status, "other", &launcher),
            TriggerOutcome::Queued(1)
        );
        assert_eq!(
            trigger_manual_run(&status, "rss-loop", &launcher),
            TriggerOutcome::AlreadyRunning
        );

        // One the scheduler queued (and may be holding back) starts on request.
        std::fs::remove_file(&marker).unwrap();
        assert_eq!(
            trigger_manual_run(&status, "scheduled-one", &launcher),
            TriggerOutcome::Started
        );
        for _ in 0..100 {
            if marker.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(marker.exists(), "the worker was not started");
    }

    #[test]
    fn an_issue_run_starts_the_loop_scoped_to_that_issue_unless_one_is_running() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("status.json");
        let marker = d.path().join("started");
        let cmd: Vec<String> = [
            "sh".to_string(),
            "-c".to_string(),
            format!("echo \"$@\" > {}", marker.display()),
            "sh".to_string(),
        ]
        .to_vec();
        // A queue is configured, but a scoped run cannot go through it (entries
        // carry only a loop name), so it is launched directly.
        let queue = d.path().join("run_queue.json");
        let launcher = Launcher {
            cmd: &cmd,
            cwd: d.path(),
            fallback_path: d.path(),
            queue: Some(&queue),
        };
        status::write_status(&p, "running", &[]).unwrap();
        assert_eq!(
            trigger_issue_run(&p, "app", 42, &launcher),
            TriggerOutcome::AlreadyRunning
        );
        assert!(!marker.exists());
        status::write_status(&p, "idle", &[]).unwrap();
        assert_eq!(
            trigger_issue_run(&p, "app", 42, &launcher),
            TriggerOutcome::Started
        );
        for _ in 0..100 {
            if marker.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(
            std::fs::read_to_string(&marker).unwrap().trim(),
            "issue-loop app 42"
        );
        assert!(!queue.exists());
    }

    #[test]
    fn triggers_refuse_while_running_and_report_a_missing_launcher() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("status.json");
        let t = d.path().join("topics.json");
        let marker = d.path().join("started");
        let cmd: Vec<String> = [
            "sh".to_string(),
            "-c".to_string(),
            format!("echo \"$1\" > {}", marker.display()),
            "sh".to_string(),
        ]
        .to_vec();
        let launcher = Launcher {
            cmd: &cmd,
            cwd: d.path(),
            fallback_path: d.path(),
            queue: None,
        };
        status::write_status(&p, "running", &[]).unwrap();
        assert_eq!(
            trigger_manual_run(&p, "issue-loop", &launcher),
            TriggerOutcome::AlreadyRunning
        );
        assert!(!marker.exists());
        status::write_status(&p, "idle", &[]).unwrap();
        assert_eq!(
            trigger_manual_run(&p, "rss-loop", &launcher),
            TriggerOutcome::Started
        );
        for _ in 0..100 {
            if marker.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(std::fs::read_to_string(&marker).unwrap().trim(), "rss-loop");

        status::write_topic_status(&t, "a", "running", &[]).unwrap();
        assert_eq!(
            trigger_topic_monitor_run(&t, "topic-loop", &launcher),
            TriggerOutcome::AlreadyRunning
        );

        // Inbox: "running" with a dead pid does not block.
        let mut done = Command::new("true").spawn().unwrap();
        let dead = done.id();
        done.wait().unwrap();
        status::write_status(&p, "running", &[("pid", json!(dead))]).unwrap();
        let none: Vec<String> = Vec::new();
        let missing = Launcher {
            cmd: &none,
            cwd: d.path(),
            fallback_path: Path::new("/x/run-loop-now.sh"),
            queue: None,
        };
        assert_eq!(
            trigger_inbox_triage_run(&p, "inbox-triage-loop", &missing),
            TriggerOutcome::LauncherMissing("/x/run-loop-now.sh".into())
        );
        let mut live = sleeper();
        status::write_status(&p, "running", &[("pid", json!(live.id()))]).unwrap();
        assert_eq!(
            trigger_inbox_triage_run(&p, "inbox-triage-loop", &launcher),
            TriggerOutcome::AlreadyRunning
        );
        let _ = live.kill();
        let _ = live.wait();
    }
}
