//! The coordinator process (`loopx orchestrate run <id>`): plan, gate, work, integrate,
//! verify, deliver. The record on disk is the only state, so a stopped or crashed run
//! resumes from wherever it got to. Agents run on threads of this process, so stopping
//! its process group stops every one of them.

use super::agent::{self, AgentFn, Call, Role};
use super::config::Settings;
use super::plan;
use super::record::{self, Phase, Record, SubState, SubStatus};
use super::report::{self, Outcome, Settlement};
use crate::issue_runner::{AgentError, AgentOutput};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;

/// The checks' result on the integration worktree.
#[derive(Debug, Clone, PartialEq)]
pub struct Verify {
    pub ok: bool,
    pub output: String,
}

pub type VerifyFn = dyn Fn(&Path) -> Verify + Send + Sync;
/// Pushes the integration branch and opens the draft MR: `(record, title, body)` → URL.
pub type DeliverFn = dyn Fn(&Record, &str, &str) -> Result<String, String> + Send + Sync;

/// Everything a run needs; tests swap the agent, the checks and delivery.
pub struct Env {
    pub runs_dir: PathBuf,
    /// Where `instructions/loopx/` is read from.
    pub loop_dir: PathBuf,
    pub worktree_root: String,
    pub settings: Settings,
    pub events_dir: Option<PathBuf>,
    pub agent: Box<AgentFn>,
    pub verify: Box<VerifyFn>,
    pub deliver: Box<DeliverFn>,
}

const VERIFY_OUTPUT_CHARS: usize = 4_000;

/// Runs (or resumes) orchestration `id` until it delivers, fails, or waits for
/// approval, and returns the phase it ended in. Any error fails the run with its reason.
pub fn run(id: &str, env: &Env) -> Phase {
    // One coordinator per run: a double Approve or resume must not start the same workers twice.
    let Some(_held) = hold_run_lock(&env.runs_dir, id) else {
        return record::load(&env.runs_dir, id).map_or(Phase::Failed, |r| r.phase);
    };
    match run_inner(id, env) {
        Ok(p) => p,
        Err(e) => {
            let r = record::update(&env.runs_dir, id, |r| {
                r.phase = Phase::Failed;
                r.error = Some(e.clone());
            });
            if let Ok(r) = r {
                record::emit("failed", &r, json!({"error": e}), env.events_dir.as_deref());
            }
            Phase::Failed
        }
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn wt_err(e: crate::worktree::Failure) -> String {
    e.message
}

pub fn coordinator_lock_path(runs_dir: &Path, id: &str) -> std::path::PathBuf {
    runs_dir.join(format!("{id}.lock"))
}

/// A child forked by another thread holds a copy of a just-closed lock until it execs,
/// so a free lock can look taken for a moment: try for a second before giving up.
fn hold_run_lock(runs_dir: &Path, id: &str) -> Option<crate::loop_scheduler::PollLock> {
    let path = coordinator_lock_path(runs_dir, id);
    for _ in 0..20 {
        if let Some(held) = crate::loop_scheduler::try_lock_poll(&path) {
            return Some(held);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    None
}

/// Below this, a retry could not do useful work.
const MIN_RETRY_BUDGET_USD: f64 = 0.1;

fn run_inner(id: &str, env: &Env) -> Result<Phase, String> {
    let r = record::load(&env.runs_dir, id).map_err(err)?;
    match r.phase {
        Phase::Delivered | Phase::NeedsYou | Phase::Failed | Phase::Stopped => return Ok(r.phase),
        Phase::AwaitingApproval if !r.approved => return Ok(r.phase),
        _ => {}
    }
    // Stop kills the whole group: the detached wrapper's, which this process inherits.
    let pid = i64::from(unsafe { libc::getpgrp() });
    let mut r = record::update(&env.runs_dir, id, |r| {
        r.pid = Some(pid);
        r.error = None;
        if matches!(r.phase, Phase::Interrupted | Phase::AwaitingApproval) {
            r.phase = if r.plan.is_empty() {
                Phase::Planning
            } else {
                Phase::Working
            };
        }
    })
    .map_err(err)?;
    if r.plan.is_empty() {
        r = plan_run(&r, env)?;
    }
    // Checked on every start, not only after planning: a coordinator that died
    // between saving the plan and recording the gate must not skip it.
    if plan::gate_needed(r.plan.len(), &env.settings, r.ask, r.approved) {
        let r = record::update(&env.runs_dir, id, |r| r.phase = Phase::AwaitingApproval)
            .map_err(err)?;
        record::emit(
            "awaiting_approval",
            &r,
            json!({"subtasks": r.plan.len()}),
            env.events_dir.as_deref(),
        );
        return Ok(Phase::AwaitingApproval);
    }
    if r.phase != Phase::Working {
        record::update(&env.runs_dir, id, |r| r.phase = Phase::Working).map_err(err)?;
    }
    work(id, env)?;
    finish(id, env)
}

// ---- planning ---------------------------------------------------------------

fn plan_run(r: &Record, env: &Env) -> Result<Record, String> {
    let base = match &r.base {
        Some(b) => b.clone(),
        None => {
            crate::worktree::fetch_orch_base(&r.repo_path, &r.default_branch).map_err(wt_err)?
        }
    };
    let integ = crate::worktree::new_orch_worktree(
        &r.repo_path,
        &env.worktree_root,
        &r.id,
        &r.integration_branch,
        &base,
    )
    .map_err(wt_err)?;
    report::exclude_loopx_dir(Path::new(&integ)).map_err(err)?;
    record::update(&env.runs_dir, &r.id, |r| {
        r.base = Some(base.clone());
        r.integration_worktree = Some(integ.clone());
    })
    .map_err(err)?;

    let first = agent::planner_prompt(
        &env.loop_dir,
        &r.task,
        Path::new(&integ),
        env.settings.max_subtasks,
    );
    let mut prompt = first.clone();
    let mut subtasks = None;
    let mut problems = vec![];
    for _ in 0..2 {
        let text = match call(
            env,
            &r.id,
            Role::Planner,
            "plan",
            &prompt,
            Path::new(&integ),
            env.settings.worker_budget_usd,
        ) {
            Ok(o) => o.text,
            Err(e) => return Err(format!("the planner failed: {}", e.message)),
        };
        match plan::parse_and_validate(agent::extract_json(&text), env.settings.max_subtasks) {
            Ok(p) => {
                subtasks = Some(p);
                break;
            }
            Err(errs) => {
                prompt = agent::planner_retry_prompt(&first, &errs);
                problems = errs;
            }
        }
    }
    let Some(plan) = subtasks else {
        return Err(format!(
            "the planner's plan was refused twice: {}",
            problems.join("; ")
        ));
    };
    let r = record::update(&env.runs_dir, &r.id, |r| {
        let id = r.id.clone();
        r.subtasks = plan
            .iter()
            .map(|s| {
                (
                    s.id.clone(),
                    SubState {
                        status: SubStatus::Queued,
                        attempts: 0,
                        pid: None,
                        branch: record::sub_branch(&id, &s.id),
                        worktree: None,
                        cost_usd: 0.0,
                        report: None,
                        session: None,
                        out_of_scope: vec![],
                        note: None,
                    },
                )
            })
            .collect();
        r.plan = plan.clone();
    })
    .map_err(err)?;
    record::emit(
        "planned",
        &r,
        json!({"subtasks": r.plan.len()}),
        env.events_dir.as_deref(),
    );
    Ok(r)
}

/// One agent call, its cost added to the run.
fn call(
    env: &Env,
    id: &str,
    role: Role,
    task: &str,
    prompt: &str,
    dir: &Path,
    max_budget_usd: f64,
) -> Result<AgentOutput, AgentError> {
    let out = (env.agent)(&Call {
        role,
        run_id: id,
        task,
        prompt,
        dir,
        max_budget_usd,
    });
    let cost = match &out {
        Ok(o) => o.cost_usd,
        Err(e) => e.cost_usd,
    };
    if let Some(c) = cost {
        let _ = record::update(&env.runs_dir, id, |r| r.cost_usd += c);
    }
    out
}

// ---- working ----------------------------------------------------------------

struct Finished {
    sub: String,
    result: Result<AgentOutput, AgentError>,
}

fn work(id: &str, env: &Env) -> Result<(), String> {
    let r = record::load(&env.runs_dir, id).map_err(err)?;
    let integ = r
        .integration_worktree
        .clone()
        .ok_or("the run has a plan but no integration worktree")?;
    // A coordinator stopped mid-merge leaves MERGE_HEAD behind; merging on top of it
    // would fail every later subtask.
    if git(&integ, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]).is_ok() {
        git(&integ, &["merge", "--abort"])?;
    }
    // Workers a dead coordinator left running died with it.
    for (sub, st) in &r.subtasks {
        if st.status == SubStatus::Running {
            settle_one(env, id, &integ, sub, None)?;
        }
    }
    std::thread::scope(|scope| -> Result<(), String> {
        let (tx, rx) = mpsc::channel::<Finished>();
        let mut running = 0usize;
        loop {
            let r = record::load(&env.runs_dir, id).map_err(err)?;
            let room = env.settings.max_parallel_workers.saturating_sub(running);
            for sub in plan::ready(&r.plan, &r.subtasks).into_iter().take(room) {
                // Retries share the subtask's one budget, so the approval estimate
                // (subtasks × budget per agent) stays a ceiling.
                let st = &r.subtasks[&sub];
                let budget = env.settings.worker_budget_usd - st.cost_usd;
                if st.attempts > 0 && budget < MIN_RETRY_BUDGET_USD {
                    let note = format!(
                        "spent its ${:.2} budget over {} attempts",
                        env.settings.worker_budget_usd, st.attempts
                    );
                    fail_unstarted(env, id, &sub, &note)?;
                    continue;
                }
                let (prompt, wt) = match start_worker(env, &r, &sub) {
                    Ok(started) => started,
                    Err(e) => {
                        fail_unstarted(env, id, &sub, &format!("the worker could not start: {e}"))?;
                        continue;
                    }
                };
                running += 1;
                let tx = tx.clone();
                scope.spawn(move || {
                    // A panicking call must still report back, or `recv` below waits forever.
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        call(env, id, Role::Worker, &sub, &prompt, Path::new(&wt), budget)
                    }))
                    .unwrap_or_else(|_| {
                        Err(AgentError {
                            message: "the agent call panicked".into(),
                            ..Default::default()
                        })
                    });
                    let _ = tx.send(Finished { sub, result });
                });
            }
            if running == 0 {
                return Ok(());
            }
            let done = rx.recv().map_err(err)?;
            running -= 1;
            settle_one(env, id, &integ, &done.sub, Some(done.result))?;
        }
    })
}

fn fail_unstarted(env: &Env, id: &str, sub: &str, note: &str) -> Result<(), String> {
    let r = record::load(&env.runs_dir, id).map_err(err)?;
    let skipped = plan::dependents(&r.plan, sub);
    record::update(&env.runs_dir, id, |r| {
        if let Some(st) = r.subtasks.get_mut(sub) {
            st.status = SubStatus::Failed;
            st.note = Some(note.to_string());
        }
        for d in &skipped {
            if let Some(dst) = r
                .subtasks
                .get_mut(d)
                .filter(|d| d.status == SubStatus::Queued)
            {
                dst.status = SubStatus::Skipped;
                dst.note = Some(format!("depends on `{sub}`, which did not merge"));
            }
        }
    })
    .map_err(err)?;
    Ok(())
}

/// Creates (or resets, for a retry) the worker's worktree off the integration branch
/// as it is now, and marks the subtask running.
fn start_worker(env: &Env, r: &Record, sub: &str) -> Result<(String, String), String> {
    let st = &r.subtasks[sub];
    let s = r
        .plan
        .iter()
        .find(|s| s.id == sub)
        .ok_or("unknown subtask")?;
    let wt = crate::worktree::new_orch_worktree(
        &r.repo_path,
        &env.worktree_root,
        &format!("{}-{sub}", r.id),
        &st.branch,
        &r.integration_branch,
    )
    .map_err(wt_err)?;
    if st.attempts > 0 {
        crate::worktree::reset_orch_worktree(&wt, &r.integration_branch).map_err(wt_err)?;
    }
    let _ = std::fs::remove_file(report::report_path(Path::new(&wt)));
    report::exclude_loopx_dir(Path::new(&wt)).map_err(err)?;
    let prompt = agent::worker_prompt(&env.loop_dir, &r.task, s, Path::new(&wt), &st.branch);
    let r = record::update(&env.runs_dir, &r.id, |r| {
        let st = r.subtasks.get_mut(sub).expect("subtask");
        st.status = SubStatus::Running;
        st.attempts += 1;
        st.worktree = Some(wt.clone());
        st.note = None;
    })
    .map_err(err)?;
    record::emit(
        "worker_started",
        &r,
        json!({"subtask": sub, "attempt": r.subtasks[sub].attempts}),
        env.events_dir.as_deref(),
    );
    Ok((prompt, wt))
}

/// Settles a worker whose agent call returned (`Some`) or whose process died with a
/// previous coordinator (`None`).
fn settle_one(
    env: &Env,
    id: &str,
    integ: &str,
    sub: &str,
    result: Option<Result<AgentOutput, AgentError>>,
) -> Result<(), String> {
    let r = record::load(&env.runs_dir, id).map_err(err)?;
    let st = r.subtasks[sub].clone();
    let wt = st.worktree.clone().unwrap_or_default();
    let (why, session, cost) = match &result {
        None => (
            "lost: the coordinator stopped while it ran".to_string(),
            None,
            None,
        ),
        Some(Ok(o)) => (
            "it finished without a report or a commit".to_string(),
            o.session.as_ref().map(|s| s.to_event_data()),
            o.cost_usd,
        ),
        Some(Err(e)) => (
            format!("the agent failed: {}", e.message),
            e.session.as_ref().map(|s| s.to_event_data()),
            e.cost_usd,
        ),
    };
    let rep = if wt.is_empty() {
        None
    } else {
        report::read_report(Path::new(&wt))
    };
    let has_commits = !wt.is_empty()
        && git(
            &wt,
            &[
                "rev-list",
                "--count",
                &format!("{}..HEAD", r.integration_branch),
            ],
        )
        .is_ok_and(|n| n.trim() != "0");
    let mut skip = false;
    let (status, report_value, note, out_of_scope) =
        match report::settle(rep, has_commits, st.attempts, &why) {
            Settlement::Merge(rep) => {
                let s = r
                    .plan
                    .iter()
                    .find(|s| s.id == sub)
                    .ok_or("unknown subtask")?;
                let files = report::changed_files(Path::new(&wt), &r.integration_branch);
                let oos = report::out_of_scope(&files, &s.may_edit);
                match merge_sub(env, &r, integ, s, &st.branch) {
                    Ok(()) => {
                        if let Err(e) = crate::worktree::remove_orch_worktree(
                            &r.repo_path,
                            &wt,
                            &st.branch,
                            false,
                        ) {
                            eprintln!("orchestrate: kept {wt}: {}", e.message);
                        }
                        (SubStatus::Succeeded, rep.map(|r| json!(r)), None, oos)
                    }
                    Err(e) => {
                        skip = true;
                        (SubStatus::Conflict, rep.map(|r| json!(r)), Some(e), oos)
                    }
                }
            }
            Settlement::Final(rep) => {
                skip = true;
                let status = if rep.outcome == Outcome::NeedsHuman {
                    SubStatus::NeedsHuman
                } else {
                    SubStatus::Failed
                };
                (status, Some(json!(rep)), None, vec![])
            }
            Settlement::Retry(why) => (SubStatus::Queued, None, Some(why), vec![]),
            Settlement::CircuitBreak(why) => {
                skip = true;
                (SubStatus::Failed, None, Some(why), vec![])
            }
        };
    let skipped = if skip {
        plan::dependents(&r.plan, sub)
    } else {
        vec![]
    };
    let r = record::update(&env.runs_dir, id, |r| {
        let st = r.subtasks.get_mut(sub).expect("subtask");
        st.status = status;
        st.report = report_value;
        st.note = note;
        st.out_of_scope = out_of_scope;
        if let Some(c) = cost {
            st.cost_usd += c;
        }
        if session.is_some() {
            st.session = session;
        }
        for d in &skipped {
            if let Some(dst) = r
                .subtasks
                .get_mut(d)
                .filter(|d| d.status == SubStatus::Queued)
            {
                dst.status = SubStatus::Skipped;
                dst.note = Some(format!("depends on `{sub}`, which did not merge"));
            }
        }
    })
    .map_err(err)?;
    record::emit(
        "worker_settled",
        &r,
        json!({"subtask": sub, "status": status, "skipped": skipped}),
        env.events_dir.as_deref(),
    );
    Ok(())
}

/// Merges a worker's branch into the integration worktree; on a conflict the
/// integrator gets one try, else the merge is aborted.
fn merge_sub(
    env: &Env,
    r: &Record,
    integ: &str,
    s: &record::Subtask,
    branch: &str,
) -> Result<(), String> {
    let msg = format!("Merge subtask {}: {}", s.id, s.title);
    let before = git(integ, &["rev-parse", "HEAD"])?.trim().to_string();
    if git(
        integ,
        &["merge", "--no-ff", "--no-edit", "-m", &msg, branch],
    )
    .is_ok()
    {
        return Ok(());
    }
    let conflicts: Vec<String> = git(integ, &["diff", "--name-only", "--diff-filter=U"])
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect();
    // Whatever a failed merge or the integrator left (a merge commit, stray files) must
    // not ship in the merge request.
    let roll_back = || {
        if git(integ, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]).is_ok() {
            let _ = git(integ, &["merge", "--abort"]);
        }
        let _ = git(integ, &["reset", "-q", "--hard", &before]);
        let _ = git(integ, &["clean", "-fdq"]);
    };
    if conflicts.is_empty() {
        roll_back();
        return Err(format!("merging {branch} failed"));
    }
    let prompt = agent::integrator_prompt(&env.loop_dir, &r.task, s, Path::new(integ), &conflicts);
    let resolved = call(
        env,
        &r.id,
        Role::Integrator,
        "merge",
        &prompt,
        Path::new(integ),
        env.settings.worker_budget_usd,
    );
    let merging = || git(integ, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]).is_ok();
    let merged = !merging()
        && git(integ, &["merge-base", "--is-ancestor", branch, "HEAD"]).is_ok()
        && git(integ, &["status", "--porcelain"]).is_ok_and(|s| s.trim().is_empty());
    if merged {
        return Ok(());
    }
    roll_back();
    let why = match resolved {
        Err(e) => format!("the integrator failed: {}", e.message),
        Ok(_) => "the integrator could not resolve it".to_string(),
    };
    Err(format!("merge conflict in {}; {why}", conflicts.join(", ")))
}

// ---- verify and deliver -----------------------------------------------------

fn finish(id: &str, env: &Env) -> Result<Phase, String> {
    let r = record::update(&env.runs_dir, id, |r| r.phase = Phase::Integrating).map_err(err)?;
    let integ = r.integration_worktree.clone().unwrap_or_default();
    let merged = r
        .subtasks
        .values()
        .filter(|s| s.status == SubStatus::Succeeded)
        .count();
    if merged == 0 {
        let reasons: Vec<String> = r
            .plan
            .iter()
            .map(|s| {
                let st = &r.subtasks[&s.id];
                let why = st.note.clone().unwrap_or_else(|| {
                    serde_json::to_value(st.status)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_string))
                        .unwrap_or_default()
                });
                format!("{}: {why}", s.id)
            })
            .collect();
        return Err(format!("no subtask merged ({})", reasons.join("; ")));
    }
    let v = (env.verify)(Path::new(&integ));
    let n = v.output.chars().count();
    let tail: String = v
        .output
        .chars()
        .skip(n.saturating_sub(VERIFY_OUTPUT_CHARS))
        .collect();
    let r = record::update(&env.runs_dir, id, |r| {
        r.verify = Some(json!({"ok": v.ok, "output": tail}));
    })
    .map_err(err)?;
    let url = (env.deliver)(&r, &super::mr_body::title(&r), &super::mr_body::body(&r))?;
    let phase = if r
        .subtasks
        .values()
        .any(|s| s.status == SubStatus::NeedsHuman)
    {
        Phase::NeedsYou
    } else {
        Phase::Delivered
    };
    let r = record::update(&env.runs_dir, id, |r| {
        r.mr_url = Some(url.clone());
        r.phase = phase;
    })
    .map_err(err)?;
    record::emit(
        "delivered",
        &r,
        json!({"mr_url": url, "merged": merged, "cost_usd": r.cost_usd}),
        env.events_dir.as_deref(),
    );
    Ok(phase)
}

// ---- git ----------------------------------------------------------------------

/// `git -C dir args`; stdout on success. A checkout with no identity configured gets
/// LoopX's, so a merge commit never fails for that alone.
pub(crate) fn git(dir: &str, args: &[&str]) -> Result<String, String> {
    let has_identity = Command::new("git")
        .args(["-C", dir, "config", "--get", "user.email"])
        .output()
        .is_ok_and(|o| o.status.success());
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir);
    if !has_identity {
        cmd.args(["-c", "user.name=LoopX", "-c", "user.email=loopx@localhost"]);
    }
    let out = cmd
        .args(args)
        .output()
        .map_err(|e| format!("failed to run git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// One subtask as the CLI and the chat show it.
pub fn sub_summary(r: &Record, sub: &str) -> Value {
    let st = &r.subtasks[sub];
    json!({
        "id": sub,
        "status": st.status,
        "attempts": st.attempts,
        "branch": st.branch,
        "note": st.note,
    })
}

#[cfg(test)]
mod tests;
