use super::*;
use serde_json::json;

struct Fx {
    d: tempfile::TempDir,
    needs: Vec<Value>,
    projects: Value,
    alive: bool,
    n: std::cell::Cell<i64>,
}

const NOW: &str = "2026-12-25T12:00:00Z";

fn now() -> DateTime<Utc> {
    time(NOW).unwrap()
}

/// `minutes` before now.
fn ago(minutes: i64) -> String {
    events::fmt_timestamp(now() - Duration::minutes(minutes))
}

impl Fx {
    fn new() -> Fx {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("events")).unwrap();
        Fx {
            d,
            needs: vec![],
            projects: json!({"projects": {"web": {"project_id": "42"}}}),
            alive: true,
            n: Default::default(),
        }
    }

    fn append(&self, line: &str, minutes: i64) {
        let day = (now() - Duration::minutes(minutes)).format("%Y-%m-%d");
        let p = self.d.path().join(format!("events/{day}.jsonl"));
        events::append_line(&p, &format!("{line}\n")).unwrap();
    }

    fn raw(&self, mut e: Value, minutes: i64) {
        self.n.set(self.n.get() + 1);
        e["timestamp"] = json!(ago(minutes));
        self.append(&e.to_string(), minutes);
    }

    /// An event naming its issue.
    fn issue(&self, run: &str, p: &str, iid: i64, kind: &str, data: Value, minutes: i64) {
        self.raw(
            json!({"event_type": kind, "run_id": run, "issue_run_id": format!("{run}_{p}_{iid}"),
                   "project": p, "issue_iid": iid, "data": data}),
            minutes,
        );
    }

    /// One of the loop's own events: only the issue run's id says whose it is.
    fn step(&self, run: &str, p: &str, iid: i64, kind: &str, data: Value, minutes: i64) {
        self.raw(
            json!({"event_type": kind, "run_id": format!("{run}_{p}_{iid}"), "data": data}),
            minutes,
        );
    }

    fn queued(&self, run: &str, p: &str, iid: i64, minutes: i64) {
        let data = json!({"title": format!("Title {iid}"), "web_url": "https://g/i"});
        self.issue(run, p, iid, "issue.queued", data, minutes);
    }

    fn run_started(&self, run: &str, minutes: i64) {
        self.raw(json!({"event_type": "run.started", "run_id": run}), minutes);
        let doc = json!({"state": "running", "pid": 1});
        std::fs::write(self.d.path().join("status.json"), doc.to_string()).unwrap();
    }

    fn orch(&self, id: &str, phase: &str, subs: &[&str]) {
        let plan: Vec<Value> = (0..subs.len())
            .map(|i| json!({"id": format!("s{i}"), "title": "T", "prompt": "p", "done_when": "d"}))
            .collect();
        let states: serde_json::Map<String, Value> = subs
            .iter()
            .enumerate()
            .map(|(i, s)| (format!("s{i}"), json!({"status": s, "branch": "b"})))
            .collect();
        let r: Record = serde_json::from_value(json!({
            "id": id, "task": "Add a CSV export\nmore", "project": "web", "repo_path": "/r",
            "default_branch": "main", "cli": "claude", "phase": phase, "pid": 7,
            "integration_branch": "b", "plan": plan, "subtasks": states,
            "created_at": ago(60), "updated_at": ago(5),
        }))
        .unwrap();
        record::create(&record::runs_dir(self.d.path()), &r).unwrap();
    }

    fn with<T>(&self, f: impl FnOnce(&Sources) -> T) -> T {
        let alive = |_: i64| self.alive;
        f(&Sources {
            events_dir: &self.d.path().join("events"),
            status_path: &self.d.path().join("status.json"),
            home: self.d.path(),
            needs: &self.needs,
            projects: &self.projects,
            now: now(),
            alive: &alive,
        })
    }

    /// Every fixture also holds the sidebar's shortcut to the full list's answer.
    fn tasks(&self) -> Vec<Task> {
        let all = self.with(tasks);
        let ids = |of: &[Task]| -> std::collections::BTreeSet<String> {
            of.iter()
                .filter(|t| matches!(t.group, Group::NeedsYou | Group::InProgress))
                .map(|t| format!("{} {:?} {}", t.id, t.group, t.updated_at))
                .collect()
        };
        assert_eq!(ids(&self.with(active)), ids(&all));
        all
    }

    fn only(&self) -> Task {
        let mut all = self.tasks();
        assert_eq!(all.len(), 1, "{all:?}");
        all.remove(0)
    }
}

fn current(t: &Task) -> &'static str {
    t.steps
        .iter()
        .find(|s| s.state == StepState::Current)
        .map_or("", |s| s.name)
}

const ORCH: &str = "20261225-110000-abcd";

#[test]
fn an_issue_walks_through_its_steps() {
    let f = Fx::new();
    f.run_started("r", 50);
    f.queued("r", "web", 41, 49);
    let t = f.only();
    assert_eq!((t.group, current(&t)), (Group::InProgress, "Understand"));
    assert_eq!(
        (t.title.as_str(), t.url.as_str()),
        ("Title 41", "https://g/i")
    );
    for (i, (kind, data, step)) in [
        ("iteration.started", json!({"iteration": 1}), "Code"),
        ("verification.started", json!({}), "Test"),
        (
            "verification.check_started",
            json!({"verifier": "project_checks"}),
            "Test",
        ),
        (
            "verification.check_started",
            json!({"verifier": "agent_review"}),
            "Review",
        ),
        (
            "verification.check_started",
            json!({"verifier": "dependency_audit"}),
            "Review",
        ),
        (
            "verification.check_started",
            json!({"verifier": "ui_checks"}),
            "Review",
        ),
        (
            "verification.check_started",
            json!({"verifier": "security_scan"}),
            "Review",
        ),
        ("verification.failed", json!({}), "Code"),
        ("iteration.started", json!({"iteration": 2}), "Code"),
        ("verification.passed", json!({}), "Merge request"),
    ]
    .into_iter()
    .enumerate()
    {
        f.step("r", "web", 41, kind, data, 40 - i as i64);
        assert_eq!(current(&f.only()), step, "after {kind}");
    }
    assert_eq!(f.only().attempt, 2);
}

#[test]
fn a_dead_run_leaves_its_issue_interrupted() {
    let mut f = Fx::new();
    f.run_started("r", 50);
    f.queued("r", "web", 41, 49);
    f.step("r", "web", 41, "verification.started", json!({}), 40);
    f.alive = false;
    let t = f.only();
    assert_eq!(
        (t.group, t.outcome),
        (Group::Closed, Some(Outcome::Interrupted))
    );
    assert_eq!(t.steps[2].state, StepState::Stopped);
}

#[test]
fn an_issue_an_earlier_run_left_open_is_not_in_progress_in_the_next_one() {
    let f = Fx::new();
    f.queued("old", "web", 1, 300);
    f.run_started("r", 50);
    f.queued("r", "web", 2, 49);
    let got: Vec<_> = f.tasks().iter().map(|t| (t.id.clone(), t.group)).collect();
    assert_eq!(
        got,
        [
            ("issue:web:2".to_string(), Group::InProgress),
            ("issue:web:1".to_string(), Group::Closed)
        ]
    );
}

#[test]
fn listed_issues_are_planned_until_a_worker_starts_them() {
    let f = Fx::new();
    f.run_started("r", 50);
    let issue =
        |i: i64| json!({"project": "web", "iid": i, "title": format!("P {i}"), "web_url": ""});
    f.raw(json!({"event_type": "run.planned", "run_id": "r", "data": {"issues": [issue(1), issue(2)]}}), 49);
    f.queued("r", "web", 1, 48);
    let all = f.tasks();
    let got: Vec<_> = all.iter().map(|t| (t.title.as_str(), t.group)).collect();
    assert_eq!(
        got,
        [("Title 1", Group::InProgress), ("P 2", Group::Planned)]
    );
    // The run ends without reaching #2: it is not planned any more.
    std::fs::write(f.d.path().join("status.json"), r#"{"state": "idle"}"#).unwrap();
    assert!(f.tasks().iter().all(|t| t.id != "issue:web:2"));
}

#[test]
fn how_an_issue_ended() {
    for (kind, data, outcome) in [
        (
            "issue.completed",
            json!({"action": "fix", "mr_url": "https://g/mr/3"}),
            Outcome::MrOpened,
        ),
        (
            "issue.completed",
            json!({"action": "answer"}),
            Outcome::Answered,
        ),
        (
            "issue.completed",
            json!({"action": "wait_for_review"}),
            Outcome::Waiting,
        ),
        (
            "issue.escalated",
            json!({"reason": "no_progress"}),
            Outcome::Escalated,
        ),
        (
            "issue.deferred",
            json!({"message": "limit"}),
            Outcome::Paused,
        ),
        ("issue.failed", json!({"error": "boom"}), Outcome::Failed),
    ] {
        let f = Fx::new();
        f.queued("r", "web", 1, 60);
        f.issue("r", "web", 1, kind, data, 50);
        let t = f.only();
        assert_eq!(
            (t.group, t.outcome),
            (Group::Closed, Some(outcome)),
            "{kind}"
        );
        if outcome == Outcome::Answered {
            let names: Vec<_> = t.steps.iter().map(|s| s.name).collect();
            assert_eq!(names, ["Understand", "Answered"]);
        }
    }
}

#[test]
fn a_failed_call_the_run_went_on_after_is_no_end() {
    let f = Fx::new();
    f.run_started("r", 50);
    f.queued("r", "web", 1, 49);
    f.issue(
        "r",
        "web",
        1,
        "issue.agent_failed",
        json!({"reason": "usage_limit"}),
        40,
    );
    // The run goes on (another account takes over), so the issue is still worked on.
    assert_eq!(f.only().group, Group::InProgress);
    let doc = f.d.path().join("status.json");
    let running = std::fs::read_to_string(&doc).unwrap();
    std::fs::write(&doc, r#"{"state": "idle"}"#).unwrap();
    assert_eq!(f.only().outcome, Some(Outcome::Failed));
    std::fs::write(&doc, running).unwrap();
    f.step(
        "r",
        "web",
        1,
        "iteration.started",
        json!({"iteration": 2}),
        39,
    );
    assert_eq!(f.only().group, Group::InProgress);
}

#[test]
fn a_later_run_with_nothing_new_keeps_the_fixs_facts() {
    let f = Fx::new();
    f.queued("a", "web", 1, 600);
    f.issue(
        "a",
        "web",
        1,
        "verification.commands",
        json!({"lint": "", "test": "cargo test"}),
        550,
    );
    f.step(
        "a",
        "web",
        1,
        "iteration.completed",
        json!({"cost_usd": 0.84}),
        540,
    );
    f.issue(
        "a",
        "web",
        1,
        "issue.completed",
        json!({"action": "fix", "mr_url": "https://g/mr/3"}),
        530,
    );
    f.queued("b", "web", 1, 60);
    f.issue(
        "b",
        "web",
        1,
        "issue.completed",
        json!({"action": "wait_for_review"}),
        50,
    );
    let t = f.only();
    assert_eq!(t.outcome, Some(Outcome::Waiting));
    assert_eq!(
        (t.cost_usd, t.mr_url.as_str()),
        (Some(0.84), "https://g/mr/3")
    );
    assert_eq!(t.checks, ["cargo test"]);
    assert_eq!(t.run_ids, ["b_web_1", "a_web_1"]);
}

#[test]
fn the_same_number_in_two_projects_is_two_tasks() {
    let f = Fx::new();
    f.run_started("r", 50);
    f.queued("r", "web", 7, 49);
    f.queued("r", "api", 7, 49);
    f.step("r", "api", 7, "verification.started", json!({}), 40);
    let all = f.tasks();
    let step = |p: &str| {
        current(
            all.iter()
                .find(|t| t.project.as_deref() == Some(p))
                .unwrap(),
        )
    };
    assert_eq!((step("web"), step("api")), ("Understand", "Test"));
    let api = all.iter().find(|t| t.id == "issue:api:7").unwrap();
    let (lines, _) = f.with(|s| timeline(s, api, 100));
    assert_eq!(lines.len(), 2, "{lines:?}");
}

#[test]
fn an_open_needs_you_item_puts_the_task_first() {
    let mut f = Fx::new();
    f.queued("r", "web", 1, 60);
    f.issue("r", "web", 1, "issue.escalated", json!({"reason": "x"}), 50);
    f.queued("r", "api", 1, 60);
    f.issue(
        "r",
        "api",
        1,
        "issue.completed",
        json!({"action": "answer"}),
        10,
    );
    f.needs = vec![json!({"id": "escalated:web#1", "project": "web", "issue_iid": "1"})];
    let all = f.tasks();
    assert_eq!(
        (all[0].id.as_str(), all[0].group),
        ("issue:web:1", Group::NeedsYou)
    );
    assert_eq!(all[0].outcome, None);
    assert_eq!(all[1].group, Group::Closed);
    // Approvals carry the number as a number.
    f.needs[0]["issue_iid"] = json!(1);
    assert_eq!(f.tasks()[0].group, Group::NeedsYou);
}

#[test]
fn an_orchestration_counts_its_subtasks() {
    let f = Fx::new();
    f.orch(ORCH, "working", &["succeeded", "running", "queued"]);
    let t = f.only();
    assert_eq!(
        (t.group, current(&t), t.count),
        (Group::InProgress, "Work", Some((1, 3)))
    );
    assert_eq!(t.title, "Add a CSV export");
}

#[test]
fn orchestration_phases_map_to_groups() {
    for (phase, alive, group, outcome) in [
        ("awaiting_approval", false, Group::NeedsYou, None),
        ("working", false, Group::Closed, Some(Outcome::Interrupted)),
        ("integrating", true, Group::InProgress, None),
        ("delivered", false, Group::Closed, Some(Outcome::MrOpened)),
        ("needs_you", false, Group::Closed, Some(Outcome::MrOpened)),
        ("failed", false, Group::Closed, Some(Outcome::Failed)),
        ("stopped", false, Group::Closed, Some(Outcome::Stopped)),
    ] {
        let mut f = Fx::new();
        f.alive = alive;
        f.orch(ORCH, phase, &["succeeded"]);
        let t = f.only();
        assert_eq!((t.group, t.outcome), (group, outcome), "{phase}");
    }
    let mut f = Fx::new();
    f.orch(ORCH, "needs_you", &["needs_human"]);
    f.needs = vec![json!({"id": "x", "orchestration": ORCH, "project": "web"})];
    assert_eq!(f.only().group, Group::NeedsYou);
}

#[test]
fn an_approved_or_resumed_orchestration_is_starting() {
    for phase in ["awaiting_approval", "interrupted"] {
        let f = Fx::new();
        f.orch(ORCH, phase, &["queued"]);
        record::update(&record::runs_dir(f.d.path()), ORCH, |r| r.approved = true).unwrap();
        assert_eq!(f.only().group, Group::InProgress, "{phase}");
    }
}

#[test]
fn a_fix_belongs_to_the_project_of_its_merge_request() {
    let f = Fx::new();
    let dir = mr_fix::jobs::jobs_dir(f.d.path());
    std::fs::create_dir_all(&dir).unwrap();
    let job = |id: &str, mr: &str| {
        let v = json!({"id": id, "mr_ref": mr, "title": "Fix it", "state": "done", "step": 5,
                       "started_at": ago(30), "summary": "Fixed 5 of 7"});
        std::fs::write(dir.join(format!("{id}.json")), v.to_string()).unwrap();
    };
    job("a", "main:42!9");
    job("b", "main:77!9");
    let all = f.tasks();
    let project = |id: &str| all.iter().find(|t| t.id == id).unwrap().project.clone();
    assert_eq!(project("fix:a").as_deref(), Some("web"));
    assert_eq!(project("fix:b"), None);
    assert!(all
        .iter()
        .all(|t| t.outcome == Some(Outcome::Done) && t.reason == "Fixed 5 of 7"));
}

#[test]
fn closed_tasks_are_capped_by_age_and_number() {
    let f = Fx::new();
    for i in 0..25 {
        f.queued("r", "web", i, 100 + i);
        f.issue(
            "r",
            "web",
            i,
            "issue.completed",
            json!({"action": "answer"}),
            50 + i,
        );
    }
    let all = f.tasks();
    assert_eq!(all.len(), CLOSED_MAX);
    assert_eq!(all[0].id, "issue:web:0");
    let f = Fx::new();
    f.queued("r", "web", 1, 7 * 24 * 60 + 30);
    assert!(f.tasks().is_empty(), "older than 7 days");
}

#[test]
fn broken_files_leave_out_only_themselves() {
    let f = Fx::new();
    f.queued("r", "web", 1, 60);
    f.append("{\"event_type\": \"issue.que", 59);
    f.orch(ORCH, "working", &["running"]);
    let runs = record::runs_dir(f.d.path());
    std::fs::write(runs.join("20261225-110000-ffff.json"), "{oops").unwrap();
    assert_eq!(f.tasks().len(), 2);
}

#[test]
fn the_timeline_joins_events_and_agent_steps_and_says_when_some_are_gone() {
    let f = Fx::new();
    f.run_started("r", 50);
    f.queued("r", "web", 4, 49);
    f.step(
        "r",
        "web",
        4,
        "iteration.started",
        json!({"iteration": 1}),
        45,
    );
    let rec = |label: &str, minutes: i64| {
        json!({"label": label, "event": "PreToolUse", "tool": "Bash", "detail": "ls", "at": ago(minutes)}).to_string()
    };
    let trace = f.d.path().join("agent-trace.jsonl");
    let lines = [
        rec("web #4", 44),
        rec("web #4 (camp)", 43),
        rec("web #41", 42),
    ]
    .join("\n");
    std::fs::write(&trace, lines).unwrap();
    let t = f.only();
    let (got, complete) = f.with(|s| timeline(s, &t, 100));
    let texts: Vec<_> = got.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Bash: ls",
            "Bash: ls",
            "iteration #1 started",
            "queued: Title 4"
        ]
    );
    assert!(complete);
    // The trace was rotated after this task began: its first steps are gone.
    std::fs::write(f.d.path().join("agent-trace.jsonl.old"), rec("web #9", 46)).unwrap();
    assert!(!f.with(|s| timeline(s, &t, 100)).1);
    assert_eq!(f.with(|s| timeline(s, &t, 2)).0.len(), 2);
}

#[test]
fn what_an_agent_is_doing_belongs_to_its_own_task() {
    let f = Fx::new();
    f.run_started("r", 50);
    f.queued("r", "web", 4, 49);
    let base = agent_activity::beside(&f.d.path().join("status.json"));
    for (iid, label) in [("4", "web #4"), ("41", "web #41")] {
        let p = agent_activity::for_task(&base, "web", iid);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let v = json!({"label": label, "event": "PreToolUse", "tool": "Bash", "at": ago(1)});
        std::fs::write(p, v.to_string()).unwrap();
    }
    let t = f.only();
    let doing = f.with(|s| now_doing(s, &t));
    assert_eq!(doing.len(), 1);
    assert_eq!(doing[0]["label"], "web #4");
}

#[test]
fn a_pass_that_found_nothing_to_do_does_not_hide_where_the_issue_stands() {
    let mut f = Fx::new();
    f.queued("a", "web", 1, 600);
    f.issue(
        "a",
        "web",
        1,
        "issue.escalated",
        json!({"reason": "ambiguous"}),
        590,
    );
    f.queued("b", "web", 1, 60);
    let t = f.only();
    assert_eq!(t.outcome, Some(Outcome::Escalated), "not interrupted");
    // Waiting for an approval, queued again by the run going on now.
    f.queued("c", "web", 2, 500);
    f.step("c", "web", 2, "verification.passed", json!({}), 490);
    f.step("c", "web", 2, "approval.requested", json!({}), 489);
    f.needs =
        vec![json!({"id": "approval:x", "kind": "approval", "project": "web", "issue_iid": 2})];
    f.run_started("d", 5);
    f.queued("d", "web", 2, 4);
    let all = f.tasks();
    let t = all.iter().find(|t| t.id == "issue:web:2").unwrap();
    assert_eq!((t.group, current(t)), (Group::NeedsYou, "Merge request"));
}

#[test]
fn an_old_issue_that_needs_you_is_listed_without_any_recent_event() {
    let mut f = Fx::new();
    let item = json!({"id": "mr_watch:web#7", "kind": "mr_watch", "project": "web", "issue_iid": "7", "since": ago(9)});
    f.needs = vec![
        item.clone(),
        item,
        json!({"id": "x", "kind": "loop_failed", "project": "web"}),
    ];
    let t = f.only();
    assert_eq!((t.id.as_str(), t.group), ("issue:web:7", Group::NeedsYou));
    assert!(!t.live);
}
