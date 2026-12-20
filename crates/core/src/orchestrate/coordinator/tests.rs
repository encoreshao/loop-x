use super::*;
use crate::orchestrate::config::DEFAULTS;
use crate::orchestrate::record::sample;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const ID: &str = "20261220-141503-a3f9";

/// What the fake worker for one subtask does.
#[derive(Clone)]
enum Act {
    /// Write `file` with `text`, commit, report success.
    Commit(&'static str, &'static str),
    /// Commit but write no report.
    CommitNoReport(&'static str),
    Report(Outcome),
    /// Fail with no commit and no report.
    Crash,
}

#[derive(Default)]
struct Script {
    plans: Vec<String>,
    acts: BTreeMap<String, Act>,
    integrator_resolves: bool,
}

#[derive(Default)]
struct Log {
    calls: Vec<(Role, String)>,
    delivered: Vec<(String, String)>,
}

fn sh(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.email=t@t",
            "-c",
            "user.name=t",
            "-c",
            "commit.gpgsign=false",
        ])
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A clone of a bare origin whose `main` holds `shared.txt`.
fn repo(d: &Path) -> String {
    let origin = d.join("origin.git");
    std::fs::create_dir(&origin).unwrap();
    sh(&origin, &["init", "-q", "--bare", "-b", "main"]);
    sh(d, &["clone", "-q", &origin.display().to_string(), "local"]);
    let local = d.join("local");
    sh(&local, &["checkout", "-q", "-b", "main"]);
    std::fs::write(local.join("shared.txt"), "base\n").unwrap();
    sh(&local, &["add", "."]);
    sh(&local, &["commit", "-qm", "init"]);
    sh(&local, &["push", "-q", "origin", "main"]);
    local.display().to_string()
}

fn sub_of(prompt: &str) -> String {
    prompt
        .lines()
        .find_map(|l| l.strip_prefix("id: "))
        .unwrap()
        .to_string()
}

fn write_report(dir: &Path, outcome: Outcome) {
    std::fs::create_dir_all(dir.join(".loopx")).unwrap();
    let r = report::Report {
        outcome,
        summary: format!("{outcome:?} summary"),
        evidence: vec!["ran tests".into()],
        blockers: vec![],
        question: (outcome == Outcome::NeedsHuman).then(|| "Which API?".into()),
    };
    std::fs::write(report::report_path(dir), serde_json::to_string(&r).unwrap()).unwrap();
}

fn fake_agent(script: Script, log: Arc<Mutex<Log>>) -> Box<AgentFn> {
    let script = Mutex::new(script);
    Box::new(move |c: &Call| {
        let mut s = script.lock().unwrap();
        let sub = if c.role == Role::Planner {
            String::new()
        } else {
            sub_of(c.prompt)
        };
        log.lock().unwrap().calls.push((c.role, sub.clone()));
        let ok = |text: &str| {
            Ok(AgentOutput {
                cost_usd: Some(0.25),
                usage: None,
                text: text.to_string(),
                session: None,
            })
        };
        match c.role {
            Role::Planner => {
                let p = s.plans.remove(0);
                ok(&p)
            }
            Role::Worker => match s.acts.get(&sub).cloned().unwrap() {
                Act::Commit(file, text) => {
                    std::fs::write(c.dir.join(file), text).unwrap();
                    sh(c.dir, &["add", "."]);
                    sh(c.dir, &["commit", "-qm", &format!("work {sub}")]);
                    write_report(c.dir, Outcome::Succeeded);
                    ok("done")
                }
                Act::CommitNoReport(file) => {
                    std::fs::write(c.dir.join(file), "x").unwrap();
                    sh(c.dir, &["add", "."]);
                    sh(c.dir, &["commit", "-qm", "work"]);
                    ok("done")
                }
                Act::Report(o) => {
                    write_report(c.dir, o);
                    ok("done")
                }
                Act::Crash => Err(AgentError {
                    message: "boom".into(),
                    cost_usd: Some(0.1),
                    session: None,
                }),
            },
            Role::Integrator => {
                if s.integrator_resolves {
                    std::fs::write(c.dir.join("shared.txt"), "both\n").unwrap();
                    sh(c.dir, &["add", "."]);
                    sh(c.dir, &["commit", "-q", "--no-edit"]);
                }
                ok("resolved")
            }
        }
    })
}

struct Fixture {
    dir: tempfile::TempDir,
    env: Env,
    repo: String,
    log: Arc<Mutex<Log>>,
}

fn sub(id: &str, deps: &[&str]) -> String {
    format!(
        r#"{{"id":"{id}","title":"T {id}","prompt":"Do {id}","may_edit":["{id}"],"done_when":"ok","depends_on":{}}}"#,
        serde_json::to_string(deps).unwrap()
    )
}

fn plan(subs: &[String]) -> String {
    format!(
        "Here is the plan:\n```json\n{{\"subtasks\":[{}]}}\n```",
        subs.join(",")
    )
}

fn fixture(script: Script, settings: Settings) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let repo = repo(dir.path());
    let log = Arc::new(Mutex::new(Log::default()));
    let dlog = log.clone();
    let env = Env {
        runs_dir: dir.path().join("runs"),
        loop_dir: dir.path().join("loop"),
        worktree_root: dir.path().join("wt").display().to_string(),
        settings,
        events_dir: Some(dir.path().join("events")),
        agent: fake_agent(script, log.clone()),
        verify: Box::new(|dir: &Path| Verify {
            ok: dir.join("shared.txt").is_file(),
            output: "all checks passed".into(),
        }),
        deliver: Box::new(move |r: &Record, title: &str, body: &str| {
            assert_eq!(r.integration_branch, record::integration_branch(ID));
            dlog.lock()
                .unwrap()
                .delivered
                .push((title.into(), body.into()));
            Ok("https://git.example/mr/1".into())
        }),
    };
    let mut r = sample(ID);
    r.repo_path = repo.clone();
    r.approved = true;
    record::create(&env.runs_dir, &r).unwrap();
    Fixture {
        dir,
        env,
        repo,
        log,
    }
}

fn statuses(env: &Env) -> BTreeMap<String, SubStatus> {
    record::load(&env.runs_dir, ID)
        .unwrap()
        .subtasks
        .into_iter()
        .map(|(k, v)| (k, v.status))
        .collect()
}

fn integ_files(env: &Env) -> Vec<String> {
    let wt = record::load(&env.runs_dir, ID)
        .unwrap()
        .integration_worktree
        .unwrap();
    let mut f: Vec<String> = sh(Path::new(&wt), &["ls-files"])
        .lines()
        .map(str::to_string)
        .collect();
    f.sort();
    f
}

fn acts(list: &[(&str, Act)]) -> BTreeMap<String, Act> {
    list.iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}

#[test]
fn independent_and_dependent_subtasks_land_on_one_integration_branch() {
    let f = fixture(
        Script {
            plans: vec![plan(&[sub("a", &[]), sub("b", &[]), sub("c", &["a"])])],
            acts: acts(&[
                ("a", Act::Commit("a.txt", "a")),
                ("b", Act::Commit("b.txt", "b")),
                ("c", Act::Commit("c.txt", "c")),
            ]),
            ..Default::default()
        },
        Settings {
            worker_budget_usd: 1.0,
            ..DEFAULTS
        },
    );
    assert_eq!(run(ID, &f.env), Phase::Delivered);
    let r = record::load(&f.env.runs_dir, ID).unwrap();
    assert!(
        statuses(&f.env)
            .values()
            .all(|s| *s == SubStatus::Succeeded),
        "{:?}",
        statuses(&f.env)
    );
    assert_eq!(
        integ_files(&f.env),
        ["a.txt", "b.txt", "c.txt", "shared.txt"]
    );
    assert_eq!(r.mr_url.as_deref(), Some("https://git.example/mr/1"));
    assert_eq!(r.verify.as_ref().unwrap()["ok"], true);
    assert!(
        (r.cost_usd - 1.0).abs() < 1e-9,
        "planner + 3 workers at $0.25: {}",
        r.cost_usd
    );
    let merges = sh(
        Path::new(&f.repo),
        &["log", "--format=%s", &r.integration_branch],
    );
    let merges: Vec<&str> = merges
        .lines()
        .filter(|l| l.starts_with("Merge subtask"))
        .collect();
    let pos = |s: &str| merges.iter().position(|m| m.starts_with(s)).unwrap();
    assert!(
        pos("Merge subtask c") < pos("Merge subtask a"),
        "newest first: c merged after a: {merges:?}"
    );
    let branches = sh(Path::new(&f.repo), &["branch", "--format=%(refname:short)"]);
    for s in ["a", "b", "c"] {
        assert!(
            !branches.lines().any(|b| b == record::sub_branch(ID, s)),
            "merged worker branches are deleted: {branches}"
        );
    }
    let log = f.log.lock().unwrap();
    let (title, body) = &log.delivered[0];
    assert_eq!(title, "Draft: Add a CSV export");
    assert!(
        body.contains("### T c (`c`)") && body.contains("Passed."),
        "{body}"
    );
}

#[test]
fn a_dependent_starts_from_its_dependencys_merged_work() {
    let f = fixture(
        Script {
            plans: vec![plan(&[sub("a", &[]), sub("c", &["a"])])],
            acts: acts(&[
                ("a", Act::Commit("a.txt", "a")),
                ("c", Act::Commit("c.txt", "c")),
            ]),
            ..Default::default()
        },
        DEFAULTS,
    );
    let seen = Arc::new(Mutex::new(false));
    let seen2 = seen.clone();
    let real = f.env.agent;
    let env = Env {
        agent: Box::new(move |c: &Call| {
            if c.role == Role::Worker && sub_of(c.prompt) == "c" {
                *seen2.lock().unwrap() = c.dir.join("a.txt").is_file();
            }
            real(c)
        }),
        ..f.env
    };
    assert_eq!(run(ID, &env), Phase::Delivered);
    assert!(*seen.lock().unwrap(), "c's worktree started with a's file");
}

#[test]
fn a_large_plan_waits_for_approval_and_then_runs() {
    let f = fixture(
        Script {
            plans: vec![plan(&[sub("a", &[]), sub("b", &[]), sub("c", &[])])],
            acts: acts(&[
                ("a", Act::Commit("a.txt", "a")),
                ("b", Act::Commit("b.txt", "b")),
                ("c", Act::Commit("c.txt", "c")),
            ]),
            ..Default::default()
        },
        DEFAULTS,
    );
    record::update(&f.env.runs_dir, ID, |r| r.approved = false).unwrap();
    assert_eq!(
        run(ID, &f.env),
        Phase::AwaitingApproval,
        "3 × $2 is above $5"
    );
    assert_eq!(f.log.lock().unwrap().calls.len(), 1, "only the planner ran");
    assert_eq!(run(ID, &f.env), Phase::AwaitingApproval, "still waiting");
    record::update(&f.env.runs_dir, ID, |r| r.approved = true).unwrap();
    assert_eq!(run(ID, &f.env), Phase::Delivered);
    let calls = f.log.lock().unwrap().calls.clone();
    assert_eq!(calls.iter().filter(|c| c.0 == Role::Planner).count(), 1);
}

#[test]
fn a_conflict_goes_to_the_integrator() {
    let f = fixture(
        Script {
            plans: vec![plan(&[sub("a", &[]), sub("b", &[])])],
            acts: acts(&[
                ("a", Act::Commit("shared.txt", "from a\n")),
                ("b", Act::Commit("shared.txt", "from b\n")),
            ]),
            integrator_resolves: true,
        },
        DEFAULTS,
    );
    assert_eq!(run(ID, &f.env), Phase::Delivered);
    assert!(statuses(&f.env)
        .values()
        .all(|s| *s == SubStatus::Succeeded));
    let wt = record::load(&f.env.runs_dir, ID)
        .unwrap()
        .integration_worktree
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(Path::new(&wt).join("shared.txt")).unwrap(),
        "both\n"
    );
    let calls = f.log.lock().unwrap().calls.clone();
    assert_eq!(calls.iter().filter(|c| c.0 == Role::Integrator).count(), 1);
}

#[test]
fn an_unresolved_conflict_is_aborted_and_skips_dependents() {
    let f = fixture(
        Script {
            plans: vec![plan(&[sub("a", &[]), sub("b", &["a"]), sub("d", &["b"])])],
            acts: acts(&[
                ("a", Act::Commit("shared.txt", "from a\n")),
                ("b", Act::Commit("b.txt", "b")),
                ("d", Act::Commit("d.txt", "d")),
            ]),
            integrator_resolves: false,
        },
        DEFAULTS,
    );
    // b's branch conflicts with a's merged change: it rewrites shared.txt from base.
    let real = f.env.agent;
    let env = Env {
        agent: Box::new(move |c: &Call| {
            if c.role == Role::Worker && sub_of(c.prompt) == "b" {
                sh(c.dir, &["reset", "-q", "--hard", "HEAD~1"]);
                std::fs::write(c.dir.join("shared.txt"), "from b\n").unwrap();
            }
            real(c)
        }),
        ..f.env
    };
    assert_eq!(run(ID, &env), Phase::Delivered);
    let st = statuses(&env);
    assert_eq!(st["a"], SubStatus::Succeeded, "{st:?}");
    assert_eq!(st["b"], SubStatus::Conflict, "{st:?}");
    assert_eq!(st["d"], SubStatus::Skipped, "{st:?}");
    let r = record::load(&env.runs_dir, ID).unwrap();
    let wt = r.integration_worktree.clone().unwrap();
    assert!(
        sh(Path::new(&wt), &["status", "--porcelain"]).is_empty(),
        "no half-merged state"
    );
    assert!(r.subtasks["b"]
        .note
        .as_deref()
        .unwrap()
        .contains("shared.txt"));
    let body = &f.log.lock().unwrap().delivered[0].1;
    assert!(body.contains("merge conflict"), "{body}");
}

#[test]
fn reports_decide_and_only_crashes_are_retried() {
    let f = fixture(
        Script {
            plans: vec![plan(&[
                sub("ok", &[]),
                sub("x", &[]),
                sub("h", &[]),
                sub("y", &[]),
                sub("z", &[]),
                sub("after", &["x"]),
            ])],
            acts: acts(&[
                ("ok", Act::Commit("ok.txt", "ok")),
                ("x", Act::Report(Outcome::Failed)),
                ("h", Act::Report(Outcome::NeedsHuman)),
                ("y", Act::Crash),
                ("z", Act::CommitNoReport("z.txt")),
                ("after", Act::Commit("after.txt", "x")),
            ]),
            ..Default::default()
        },
        Settings {
            max_parallel_workers: 1,
            ..DEFAULTS
        },
    );
    assert_eq!(run(ID, &f.env), Phase::NeedsYou);
    let st = statuses(&f.env);
    assert_eq!(st["ok"], SubStatus::Succeeded);
    assert_eq!(st["x"], SubStatus::Failed);
    assert_eq!(st["h"], SubStatus::NeedsHuman);
    assert_eq!(st["y"], SubStatus::Failed);
    assert_eq!(st["z"], SubStatus::Succeeded);
    assert_eq!(st["after"], SubStatus::Skipped);
    let calls = f.log.lock().unwrap().calls.clone();
    let count = |s: &str| calls.iter().filter(|c| c.1 == s).count();
    assert_eq!(count("x"), 1, "a reported failure is never retried");
    assert_eq!(count("y"), 3, "a crash is retried up to the breaker");
    let r = record::load(&f.env.runs_dir, ID).unwrap();
    assert!(r.subtasks["y"]
        .note
        .as_deref()
        .unwrap()
        .contains("3 attempts"));
    assert_eq!(
        r.subtasks["h"].report.as_ref().unwrap()["question"],
        "Which API?"
    );
}

#[test]
fn a_plan_refused_twice_fails_the_run() {
    let f = fixture(
        Script {
            plans: vec!["not a plan".into(), plan(&[sub("a", &["a"])])],
            ..Default::default()
        },
        DEFAULTS,
    );
    assert_eq!(run(ID, &f.env), Phase::Failed);
    let r = record::load(&f.env.runs_dir, ID).unwrap();
    assert!(
        r.error.as_deref().unwrap().contains("cycle"),
        "{:?}",
        r.error
    );
    assert_eq!(f.log.lock().unwrap().calls.len(), 2);
    assert!(f.log.lock().unwrap().delivered.is_empty());
}

#[test]
fn nothing_merged_means_no_merge_request() {
    let f = fixture(
        Script {
            plans: vec![plan(&[sub("x", &[])])],
            acts: acts(&[("x", Act::Report(Outcome::Failed))]),
            ..Default::default()
        },
        DEFAULTS,
    );
    assert_eq!(run(ID, &f.env), Phase::Failed);
    let r = record::load(&f.env.runs_dir, ID).unwrap();
    assert!(
        r.error.as_deref().unwrap().contains("no subtask merged"),
        "{:?}",
        r.error
    );
    assert!(f.log.lock().unwrap().delivered.is_empty());
}

#[test]
fn a_resumed_run_settles_lost_workers_and_clears_a_half_merge() {
    let f = fixture(
        Script {
            plans: vec![plan(&[sub("a", &[]), sub("b", &[])])],
            acts: acts(&[
                ("a", Act::Commit("a.txt", "a")),
                ("b", Act::Commit("b.txt", "b")),
            ]),
            ..Default::default()
        },
        DEFAULTS,
    );
    record::update(&f.env.runs_dir, ID, |r| {
        r.approved = false;
        r.ask = true;
    })
    .unwrap();
    assert_eq!(run(ID, &f.env), Phase::AwaitingApproval);
    let r = record::load(&f.env.runs_dir, ID).unwrap();
    let integ = r.integration_worktree.clone().unwrap();
    // Worker "a" committed, then its coordinator died.
    let wt = crate::worktree::new_orch_worktree(
        &f.repo,
        &f.env.worktree_root,
        &format!("{ID}-a"),
        &record::sub_branch(ID, "a"),
        &r.integration_branch,
    )
    .unwrap();
    std::fs::write(Path::new(&wt).join("a.txt"), "a").unwrap();
    sh(Path::new(&wt), &["add", "."]);
    sh(Path::new(&wt), &["commit", "-qm", "a"]);
    // And it left a merge half done in the integration worktree.
    let side = f.dir.path().join("side");
    sh(
        Path::new(&f.repo),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "side",
            &side.display().to_string(),
            &r.integration_branch,
        ],
    );
    std::fs::write(side.join("shared.txt"), "side\n").unwrap();
    sh(&side, &["commit", "-qam", "side"]);
    std::fs::write(Path::new(&integ).join("shared.txt"), "integ\n").unwrap();
    sh(Path::new(&integ), &["commit", "-qam", "integ"]);
    let merged = Command::new("git")
        .args(["-C", &integ, "merge", "side"])
        .output()
        .unwrap();
    assert!(
        !merged.status.success(),
        "the merge conflicts and stays open"
    );
    record::update(&f.env.runs_dir, ID, |r| {
        r.approved = true;
        r.phase = Phase::Interrupted;
        let st = r.subtasks.get_mut("a").unwrap();
        st.status = SubStatus::Running;
        st.attempts = 1;
        st.worktree = Some(wt.clone());
    })
    .unwrap();
    assert_eq!(run(ID, &f.env), Phase::Delivered);
    let st = statuses(&f.env);
    assert_eq!(st["a"], SubStatus::Succeeded);
    assert_eq!(st["b"], SubStatus::Succeeded);
    let calls = f.log.lock().unwrap().calls.clone();
    assert!(
        !calls.iter().any(|c| c.1 == "a"),
        "the lost worker's commits were settled, not redone"
    );
}

#[test]
fn the_record_holds_the_coordinators_process_group() {
    let f = fixture(
        Script {
            plans: vec![plan(&[sub("a", &[])])],
            acts: acts(&[("a", Act::Commit("a.txt", "a"))]),
            ..Default::default()
        },
        DEFAULTS,
    );
    assert_eq!(run(ID, &f.env), Phase::Delivered);
    let pgid = i64::from(unsafe { libc::getpgrp() });
    assert_eq!(record::load(&f.env.runs_dir, ID).unwrap().pid, Some(pgid));
}

#[test]
fn a_merge_the_integrator_leaves_unclean_is_rolled_back() {
    let f = fixture(
        Script {
            plans: vec![plan(&[sub("a", &[]), sub("b", &[])])],
            acts: acts(&[
                ("a", Act::Commit("shared.txt", "from a\n")),
                ("b", Act::Commit("shared.txt", "from b\n")),
            ]),
            integrator_resolves: true,
        },
        DEFAULTS,
    );
    let real = f.env.agent;
    let env = Env {
        agent: Box::new(move |c: &Call| {
            let out = real(c);
            if c.role == Role::Integrator {
                std::fs::write(c.dir.join("junk.txt"), "left behind").unwrap();
            }
            out
        }),
        ..f.env
    };
    assert_eq!(run(ID, &env), Phase::Delivered);
    let st = statuses(&env);
    let (won, lost) = if st["a"] == SubStatus::Succeeded {
        ("a", "b")
    } else {
        ("b", "a")
    };
    assert_eq!(
        (st[won], st[lost]),
        (SubStatus::Succeeded, SubStatus::Conflict),
        "{st:?}"
    );
    let wt = record::load(&env.runs_dir, ID)
        .unwrap()
        .integration_worktree
        .unwrap();
    let wt = Path::new(&wt);
    assert_eq!(
        std::fs::read_to_string(wt.join("shared.txt")).unwrap(),
        format!("from {won}\n")
    );
    assert!(!sh(wt, &["log", "--oneline"]).contains(&format!("subtask {lost}")));
    assert!(sh(wt, &["status", "--porcelain"]).is_empty());
}

#[test]
fn a_second_coordinator_for_the_same_run_does_nothing() {
    let f = fixture(
        Script {
            plans: vec![plan(&[sub("a", &[])])],
            acts: acts(&[("a", Act::Commit("a.txt", "a"))]),
            ..Default::default()
        },
        DEFAULTS,
    );
    let held =
        crate::loop_scheduler::try_lock_poll(&coordinator_lock_path(&f.env.runs_dir, ID)).unwrap();
    assert_eq!(run(ID, &f.env), Phase::Planning);
    assert!(f.log.lock().unwrap().calls.is_empty());
    drop(held);
    assert_eq!(run(ID, &f.env), Phase::Delivered);
}

#[test]
fn a_worker_that_cannot_start_fails_only_its_subtask() {
    let f = fixture(
        Script {
            plans: vec![plan(&[sub("a", &[]), sub("b", &[]), sub("c", &["b"])])],
            acts: acts(&[
                ("a", Act::Commit("a.txt", "a")),
                ("b", Act::Commit("b.txt", "b")),
                ("c", Act::Commit("c.txt", "c")),
            ]),
            ..Default::default()
        },
        DEFAULTS,
    );
    let blocked =
        crate::worktree::orch_worktree_path(&f.repo, &f.env.worktree_root, &format!("{ID}-b"));
    std::fs::create_dir_all(&blocked).unwrap();
    std::fs::write(Path::new(&blocked).join("stray"), "x").unwrap();
    assert_eq!(run(ID, &f.env), Phase::Delivered);
    let st = statuses(&f.env);
    assert_eq!(st["a"], SubStatus::Succeeded, "{st:?}");
    assert_eq!(st["b"], SubStatus::Failed, "{st:?}");
    assert_eq!(st["c"], SubStatus::Skipped, "{st:?}");
    let r = record::load(&f.env.runs_dir, ID).unwrap();
    assert!(
        r.subtasks["b"]
            .note
            .as_deref()
            .unwrap_or_default()
            .contains("could not start"),
        "{:?}",
        r.subtasks["b"]
    );
}

#[test]
fn a_crash_after_planning_still_waits_for_approval() {
    let f = fixture(
        Script {
            plans: vec![plan(&[sub("a", &[]), sub("b", &[]), sub("c", &[])])],
            acts: acts(&[
                ("a", Act::Commit("a.txt", "a")),
                ("b", Act::Commit("b.txt", "b")),
                ("c", Act::Commit("c.txt", "c")),
            ]),
            ..Default::default()
        },
        DEFAULTS,
    );
    record::update(&f.env.runs_dir, ID, |r| r.approved = false).unwrap();
    assert_eq!(run(ID, &f.env), Phase::AwaitingApproval);
    // The coordinator died after saving the plan but before recording the gate.
    record::update(&f.env.runs_dir, ID, |r| r.phase = Phase::Interrupted).unwrap();
    assert_eq!(run(ID, &f.env), Phase::AwaitingApproval);
    let calls = f.log.lock().unwrap().calls.clone();
    assert!(calls.iter().all(|c| c.0 == Role::Planner), "{calls:?}");
}

#[test]
fn retries_share_one_budget_per_subtask() {
    let f = fixture(
        Script {
            plans: vec![plan(&[sub("a", &[])])],
            acts: acts(&[("a", Act::Crash)]),
            ..Default::default()
        },
        Settings {
            worker_budget_usd: 0.25,
            ..DEFAULTS
        },
    );
    let budgets = Arc::new(Mutex::new(Vec::<f64>::new()));
    let seen = budgets.clone();
    let real = f.env.agent;
    let env = Env {
        agent: Box::new(move |c: &Call| {
            if c.role == Role::Worker {
                seen.lock().unwrap().push(c.max_budget_usd);
            }
            real(c)
        }),
        ..f.env
    };
    assert_eq!(run(ID, &env), Phase::Failed, "nothing merged");
    let budgets = budgets.lock().unwrap().clone();
    assert_eq!(budgets.len(), 2, "{budgets:?}");
    assert!((budgets[1] - 0.15).abs() < 1e-9, "{budgets:?}");
    let r = record::load(&env.runs_dir, ID).unwrap();
    assert!(
        r.subtasks["a"]
            .note
            .as_deref()
            .unwrap_or_default()
            .contains("budget"),
        "{:?}",
        r.subtasks["a"]
    );
}
