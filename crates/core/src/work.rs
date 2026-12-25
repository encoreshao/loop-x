//! Every task LoopX is working on, worked on in the last days, or is about to
//! start: issues, orchestrations and Fix now jobs, each with its project, how
//! far it got and what it waits for. Read-only: it only puts together what the
//! event log, the orchestration records, the job files and Needs you already say.
//! The Work page and the sidebar's Projects section read this list.

use crate::live_trace::{self, TraceLine};
use crate::office_stage::{stage_of, Stage};
use crate::orchestrate::record::{self, Phase, Record, SubStatus};
use crate::{agent_activity, events, mr_fix, status};
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::rc::Rc;

/// How far back a finished task is still listed, and how many of them.
pub const CLOSED_DAYS: i64 = 7;
pub const CLOSED_MAX: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    NeedsYou,
    InProgress,
    Planned,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Issue,
    Orchestration,
    MrFix,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Done,
    Current,
    /// Where a task that did not finish ended.
    Stopped,
    Todo,
}

/// One step of a task's progress; `name` is English, the server translates it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub name: &'static str,
    pub state: StepState,
}

/// How a closed task ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Answered,
    MrOpened,
    Waiting,
    Escalated,
    Failed,
    Paused,
    Stopped,
    Interrupted,
    Done,
}

#[derive(Clone, Debug)]
pub struct Task {
    /// `issue:<alias>:<iid>`, `orch:<run>` or `fix:<job>`.
    pub id: String,
    pub kind: Kind,
    pub project: Option<String>,
    pub iid: Option<String>,
    pub title: String,
    pub url: String,
    pub mr_url: String,
    pub group: Group,
    /// Set for a closed task only.
    pub outcome: Option<Outcome>,
    pub steps: Vec<Step>,
    /// An orchestration's finished subtasks out of all of them.
    pub count: Option<(usize, usize)>,
    pub attempt: i64,
    /// An issue's run ids, newest first.
    pub run_ids: Vec<String>,
    pub started_at: String,
    pub updated_at: String,
    /// Why it stopped, or what it said when it ended.
    pub reason: String,
    pub checks: Vec<String>,
    /// The AI CLI its last agent ran on.
    pub cli: String,
    /// The run going on now is working on this issue, whatever its group.
    pub live: bool,
    /// The merge request a Fix now job is for (`account:project!iid`).
    pub mr_ref: String,
    pub cost_usd: Option<f64>,
    /// Its open Needs you item.
    pub needs: Option<Value>,
    pub record: Option<Record>,
}

pub struct Sources<'a> {
    pub events_dir: &'a Path,
    /// The issue automation's status file.
    pub status_path: &'a Path,
    pub home: &'a Path,
    /// The open Needs you items (`needs_you::collect`).
    pub needs: &'a [Value],
    /// `projects.json`.
    pub projects: &'a Value,
    pub now: DateTime<Utc>,
    pub alive: &'a dyn Fn(i64) -> bool,
}

const ISSUE_STEPS: [&str; 5] = ["Understand", "Code", "Test", "Review", "Merge request"];
const ORCH_STEPS: [&str; 4] = ["Plan", "Work", "Combine", "Merge request"];
const MERGE_REQUEST: usize = 4;

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// A JSON string or number as text; empty for anything else.
fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn time(at: &str) -> Option<DateTime<Utc>> {
    crate::needs_you::parse_time(at)
}

fn steps(names: &[&'static str], at: usize, here: StepState) -> Vec<Step> {
    names
        .iter()
        .enumerate()
        .map(|(i, name)| Step {
            name,
            state: match i.cmp(&at) {
                std::cmp::Ordering::Less => StepState::Done,
                std::cmp::Ordering::Equal => here,
                std::cmp::Ordering::Greater => StepState::Todo,
            },
        })
        .collect()
}

type Key = (String, String);

/// Each issue's events in the window, oldest first, with the run each belongs to.
struct Ledger {
    files: Vec<std::sync::Arc<Vec<Value>>>,
}

/// An event of an issue: `(its issue run, the event)`.
type RunEvent<'a> = (Rc<str>, &'a Value);

/// `(the issue a run is for, its events with their place in the ledger)`.
type IssueRun<'a> = (Option<Key>, Vec<(usize, &'a Value)>);

impl Ledger {
    fn read(src: &Sources) -> Ledger {
        let since = (src.now - Duration::days(CLOSED_DAYS))
            .format("%Y-%m-%d")
            .to_string();
        Ledger {
            files: events::recent_files(src.events_dir, Some(&since)),
        }
    }

    fn all(&self) -> impl Iterator<Item = &Value> {
        self.files.iter().flat_map(|f| f.iter())
    }

    /// The events of each issue `keep` wants, asked once per issue run with the time
    /// of its last event. The loop's own events carry only the issue run's id, so the
    /// events of that run that name the issue say whose they are.
    fn by_issue(&self, keep: &dyn Fn(&Key, &str) -> bool) -> BTreeMap<Key, Vec<RunEvent<'_>>> {
        let key_of = |e: &Value| -> Option<Key> {
            let (project, iid) = (s(e, "project"), text(&e["issue_iid"]));
            (!project.is_empty() && !iid.is_empty()).then(|| (project.to_string(), iid))
        };
        let mut runs: HashMap<Cow<str>, IssueRun> = HashMap::new();
        for (at, e) in self.all().enumerate() {
            let (run, own) = (s(e, "run_id"), s(e, "issue_run_id"));
            let id = match own {
                "" => match key_of(e) {
                    Some((project, iid)) => Cow::Owned(format!("{run}_{project}_{iid}")),
                    None => Cow::Borrowed(run),
                },
                own => Cow::Borrowed(own),
            };
            let (key, evs) = runs.entry(id).or_default();
            if key.is_none() {
                *key = key_of(e);
            }
            evs.push((at, e));
        }
        let mut out: BTreeMap<Key, Vec<(usize, RunEvent)>> = BTreeMap::new();
        for (id, (key, evs)) in runs {
            let Some(key) = key else { continue };
            if !keep(&key, evs.last().map_or("", |(_, e)| s(e, "timestamp"))) {
                continue;
            }
            let id: Rc<str> = id.into();
            let all = out.entry(key).or_default();
            all.extend(evs.into_iter().map(|(at, e)| (at, (id.clone(), e))));
        }
        // Events of the same second stay in the order they were written.
        out.into_iter()
            .map(|(key, mut evs)| {
                evs.sort_by_cached_key(|(at, (_, e))| (time(s(e, "timestamp")), *at));
                (key, evs.into_iter().map(|(_, e)| e).collect())
            })
            .collect()
    }
}

/// The events that say an issue was worked on (a parked issue has none of them).
fn is_work(kind: &str) -> bool {
    matches!(
        kind,
        "issue.queued"
            | "issue.started"
            | "issue.completed"
            | "issue.escalated"
            | "issue.failed"
            | "issue.agent_failed"
            | "issue.deferred"
    )
}

fn kind_of(e: &Value) -> &str {
    s(e, "event_type")
}

fn last_at<'a>(run: &[&'a Value]) -> &'a str {
    run.iter()
        .map(|e| s(e, "timestamp"))
        .rfind(|t| !t.is_empty())
        .unwrap_or_default()
}

fn ends(kind: &str) -> bool {
    matches!(
        kind,
        "issue.completed"
            | "issue.escalated"
            | "issue.failed"
            | "issue.agent_failed"
            | "issue.deferred"
    )
}

/// The issue run going on now: whether one is alive, when it began and what it listed.
struct LiveRun {
    started: Option<DateTime<Utc>>,
    id: String,
    planned: Vec<Value>,
}

fn live_run(src: &Sources, ledger: &Ledger) -> Option<LiveRun> {
    let doc = status::read_status(src.status_path);
    let running = s(&doc, "state") == "running"
        && doc
            .get("pid")
            .and_then(Value::as_i64)
            .is_none_or(|p| (src.alive)(p));
    if !running {
        return None;
    }
    let start = ledger
        .all()
        .filter(|e| s(e, "event_type") == "run.started")
        .max_by_key(|e| time(s(e, "timestamp")));
    let id = start
        .map(|e| s(e, "run_id").to_string())
        .unwrap_or_default();
    let planned = ledger
        .all()
        .filter(|e| s(e, "event_type") == "run.planned" && s(e, "run_id") == id)
        .filter_map(|e| e["data"]["issues"].as_array())
        .flatten()
        .cloned()
        .collect();
    Some(LiveRun {
        started: start.and_then(|e| time(s(e, "timestamp"))),
        id,
        planned,
    })
}

/// How far the newest run of an issue got: the step it is on. A failed check goes
/// back to Code; within an attempt a step never moves backwards.
fn issue_step(evs: &[&Value]) -> usize {
    let mut at = 0;
    for e in evs {
        if s(e, "event_type") == "verification.passed" {
            at = MERGE_REQUEST;
            continue;
        }
        at = match stage_of(e) {
            Some(Stage::Classifying) => 0,
            Some(Stage::Coding) => 1,
            Some(Stage::Verifying) => at.max(2),
            Some(Stage::Reviewing | Stage::SecurityScan) => at.max(3),
            Some(Stage::AwaitingYou) => MERGE_REQUEST,
            Some(Stage::AwaitingSpec | Stage::Blocked) | None => at,
        };
    }
    at
}

fn needs_for(src: &Sources, project: &str, iid: &str) -> Option<Value> {
    src.needs
        .iter()
        .find(|i| s(i, "project") == project && text(&i["issue_iid"]) == iid)
        .cloned()
}

fn issue_task(src: &Sources, key: &Key, evs: &[RunEvent], live: Option<&LiveRun>) -> Option<Task> {
    let (project, iid) = key;
    let needs = needs_for(src, project, iid);
    let of = |id: &str| -> Vec<&Value> {
        let own = evs.iter().filter(|(r, _)| **r == *id);
        own.map(|(_, e)| *e).collect()
    };
    let is_ours = |run: &[&Value]| {
        live.is_some_and(|l| match (l.started, time(last_at(run))) {
            (Some(start), Some(at)) => at >= start,
            _ => true,
        })
    };
    // A pass that queued the issue and found nothing to do (it waits for you, or for
    // a linked issue) says nothing: the run before it still tells where it stands.
    let mut run: Vec<&Value> = Vec::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for (id, _) in evs.iter().rev().filter(|(_, e)| is_work(kind_of(e))) {
        if !seen.insert(id) {
            continue;
        }
        let this = of(id);
        let idle = this.iter().all(|e| kind_of(e) == "issue.queued")
            && (needs.is_some() || !is_ours(&this));
        if run.is_empty() || !idle {
            run = this;
        }
        if !idle {
            break;
        }
    }
    if run.is_empty() {
        return None;
    }
    let ours = is_ours(&run);
    let last = |want: &dyn Fn(&str) -> bool| run.iter().rposition(|e| want(kind_of(e)));
    // A failed call is no end while the run goes on (another account, another
    // attempt), nor when it went on after it: a real end is recorded as its own event.
    let end = last(&ends).filter(|i| {
        kind_of(run[*i]) != "issue.agent_failed"
            || !(ours || run[i + 1..].iter().any(|e| stage_of(e).is_some()))
    });
    let end = end.map(|i| run[i]);
    let updated_at = last_at(&run);
    let at = issue_step(&run);
    let data = end.map(|e| &e["data"]);
    let outcome = match end {
        None if at == MERGE_REQUEST && run.iter().any(|e| kind_of(e) == "approval.requested") => {
            Outcome::Waiting
        }
        None => Outcome::Interrupted,
        Some(e) => match (kind_of(e), s(&e["data"], "action")) {
            ("issue.completed", "fix") => Outcome::MrOpened,
            ("issue.completed", "answer") => Outcome::Answered,
            ("issue.completed", _) => Outcome::Waiting,
            ("issue.escalated", _) => Outcome::Escalated,
            ("issue.deferred", _) => Outcome::Paused,
            _ => Outcome::Failed,
        },
    };
    let group = if needs.is_some() {
        Group::NeedsYou
    } else if end.is_none() && ours {
        Group::InProgress
    } else {
        Group::Closed
    };
    let steps = match (end.is_some(), outcome) {
        (true, Outcome::MrOpened) => steps(&ISSUE_STEPS, ISSUE_STEPS.len(), StepState::Done),
        (true, Outcome::Answered) => steps(&["Understand", "Answered"], 2, StepState::Done),
        // Nothing new to do, or a spec that waits: no fix was attempted.
        (true, Outcome::Waiting) => steps(&["Understand"], 1, StepState::Done),
        (false, _) if group != Group::Closed => steps(&ISSUE_STEPS, at, StepState::Current),
        _ => steps(&ISSUE_STEPS, at, StepState::Stopped),
    };
    let find = |kind: &str, key: &str| {
        evs.iter()
            .rev()
            .filter(|(_, e)| s(e, "event_type") == kind)
            .map(|(_, e)| s(&e["data"], key))
            .find(|v| !v.is_empty())
            .unwrap_or_default()
            .to_string()
    };
    let mut run_ids: Vec<String> = Vec::new();
    for (r, _) in evs.iter().rev() {
        if !run_ids.iter().any(|have| **have == **r) {
            run_ids.push(r.to_string());
        }
    }
    let title = find("issue.queued", "title");
    Some(Task {
        id: format!("issue:{project}:{iid}"),
        kind: Kind::Issue,
        project: Some(project.clone()),
        iid: Some(iid.clone()),
        title,
        url: find("issue.queued", "web_url"),
        mr_url: find("issue.completed", "mr_url"),
        group,
        outcome: (group == Group::Closed).then_some(outcome),
        steps,
        count: None,
        attempt: run
            .iter()
            .filter(|e| kind_of(e) == "iteration.started")
            .filter_map(|e| e["data"]["iteration"].as_i64())
            .max()
            .unwrap_or(1),
        run_ids,
        started_at: s(run[0], "timestamp").to_string(),
        updated_at: updated_at.to_string(),
        reason: data
            .map(|d| {
                ["message", "detail", "reason", "error"]
                    .iter()
                    .map(|k| s(d, k))
                    .find(|v| !v.is_empty())
                    .unwrap_or_default()
                    .to_string()
            })
            .unwrap_or_default(),
        checks: ["lint", "test"]
            .iter()
            .map(|k| find("verification.commands", k))
            .filter(|c| !c.trim().is_empty())
            .collect(),
        cli: find(crate::agent_session::EVENT_TYPE, "cli"),
        live: end.is_none() && ours,
        mr_ref: String::new(),
        cost_usd: evs
            .iter()
            .rev()
            .find_map(|(_, e)| e["data"]["cost_usd"].as_f64()),
        needs,
        record: None,
    })
}

/// The issues that need you but had no event in the window (a review thread on an
/// old merge request, an approval nobody gave for a week).
fn only_waiting(src: &Sources, have: &[Task]) -> Vec<Task> {
    let mut out: Vec<Task> = Vec::new();
    for item in src.needs {
        let (project, iid) = (s(item, "project"), text(&item["issue_iid"]));
        let id = format!("issue:{project}:{iid}");
        if project.is_empty() || iid.is_empty() || have.iter().chain(&out).any(|t| t.id == id) {
            continue;
        }
        out.push(Task {
            id,
            kind: Kind::Issue,
            project: Some(project.to_string()),
            iid: Some(iid),
            title: s(item, "issue_title").to_string(),
            url: String::new(),
            mr_url: s(item, "mr_web_url").to_string(),
            group: Group::NeedsYou,
            outcome: None,
            steps: Vec::new(),
            count: None,
            attempt: 1,
            run_ids: Vec::new(),
            started_at: String::new(),
            updated_at: s(item, "since").to_string(),
            reason: String::new(),
            checks: Vec::new(),
            cli: String::new(),
            live: false,
            mr_ref: String::new(),
            cost_usd: None,
            needs: Some(item.clone()),
            record: None,
        });
    }
    out
}

fn issues(src: &Sources, ledger: &Ledger) -> Vec<Task> {
    let live = live_run(src, ledger);
    let by_issue = ledger.by_issue(&|_, _| true);
    let mut out: Vec<Task> = by_issue
        .iter()
        .filter_map(|(key, evs)| issue_task(src, key, evs, live.as_ref()))
        .collect();
    out.extend(only_waiting(src, &out));
    let Some(live) = live else { return out };
    for p in &live.planned {
        let (project, iid) = (s(p, "project").to_string(), text(&p["iid"]));
        if project.is_empty() || iid.is_empty() {
            continue;
        }
        let id = format!("issue:{project}:{iid}");
        let run = format!("{}_{project}_{iid}", live.id);
        let known = out.iter().position(|t| t.id == id);
        if known.is_some_and(|i| out[i].run_ids.contains(&run)) {
            continue;
        }
        // One it waits on you for stays there until the run reaches it.
        if known.is_some_and(|i| out[i].group == Group::NeedsYou) {
            continue;
        }
        let earlier = known.map(|i| out.remove(i));
        let at = live.started.map(events::fmt_timestamp).unwrap_or_default();
        out.push(Task {
            id,
            kind: Kind::Issue,
            project: Some(project),
            iid: Some(iid),
            title: s(p, "title").to_string(),
            url: s(p, "web_url").to_string(),
            mr_url: earlier
                .as_ref()
                .map(|t| t.mr_url.clone())
                .unwrap_or_default(),
            group: Group::Planned,
            outcome: None,
            steps: steps(&ISSUE_STEPS, 0, StepState::Todo),
            count: None,
            attempt: 1,
            run_ids: earlier.map(|t| t.run_ids).unwrap_or_default(),
            started_at: String::new(),
            updated_at: at,
            reason: String::new(),
            checks: Vec::new(),
            cli: String::new(),
            live: false,
            mr_ref: String::new(),
            cost_usd: None,
            needs: None,
            record: None,
        });
    }
    out
}

fn orchestrations(src: &Sources) -> Vec<Task> {
    record::list(&record::runs_dir(src.home))
        .into_iter()
        .map(|r| {
            let needs = src
                .needs
                .iter()
                .find(|i| s(i, "orchestration") == r.id)
                .cloned();
            let live = r.pid.is_some_and(|p| (src.alive)(p));
            let dead = r.phase.is_active() && !live;
            let settled = !r.plan.is_empty() && r.subtasks.values().all(|s| s.status.is_settled());
            // Where a run that ended early got to.
            let reached = match (r.plan.is_empty(), settled) {
                (true, _) => 0,
                (_, true) => 2,
                _ => 1,
            };
            let last = ORCH_STEPS.len();
            let (group, outcome, at, here) = match r.phase {
                _ if dead => (
                    Group::Closed,
                    Some(Outcome::Interrupted),
                    reached,
                    StepState::Stopped,
                ),
                // Just approved or resumed: its coordinator is starting.
                Phase::AwaitingApproval if r.approved && live => {
                    (Group::InProgress, None, 1, StepState::Current)
                }
                Phase::Interrupted if live => {
                    (Group::InProgress, None, reached, StepState::Current)
                }
                Phase::Planning => (Group::InProgress, None, 0, StepState::Current),
                Phase::Working => (Group::InProgress, None, 1, StepState::Current),
                Phase::Integrating => (Group::InProgress, None, 2, StepState::Current),
                Phase::AwaitingApproval => (Group::NeedsYou, None, 0, StepState::Current),
                Phase::Delivered | Phase::NeedsYou if needs.is_some() => {
                    (Group::NeedsYou, None, last, StepState::Done)
                }
                Phase::Delivered | Phase::NeedsYou => (
                    Group::Closed,
                    Some(Outcome::MrOpened),
                    last,
                    StepState::Done,
                ),
                Phase::Failed => (
                    Group::Closed,
                    Some(Outcome::Failed),
                    reached,
                    StepState::Stopped,
                ),
                Phase::Stopped => (
                    Group::Closed,
                    Some(Outcome::Stopped),
                    reached,
                    StepState::Stopped,
                ),
                Phase::Interrupted => (
                    Group::Closed,
                    Some(Outcome::Interrupted),
                    reached,
                    StepState::Stopped,
                ),
            };
            let done = r
                .subtasks
                .values()
                .filter(|s| s.status == SubStatus::Succeeded)
                .count();
            Task {
                id: format!("orch:{}", r.id),
                kind: Kind::Orchestration,
                project: Some(r.project.clone()),
                iid: None,
                title: r.task.lines().next().unwrap_or_default().to_string(),
                url: String::new(),
                mr_url: r.mr_url.clone().unwrap_or_default(),
                group,
                outcome,
                steps: steps(&ORCH_STEPS, at, here),
                count: (!r.plan.is_empty()).then_some((done, r.plan.len())),
                attempt: 1,
                run_ids: Vec::new(),
                started_at: r.created_at.clone(),
                updated_at: r.updated_at.clone(),
                reason: r.error.clone().unwrap_or_default(),
                checks: Vec::new(),
                cli: r.cli.clone(),
                live: false,
                mr_ref: String::new(),
                cost_usd: (r.cost_usd > 0.0).then_some(r.cost_usd),
                needs,
                record: Some(r),
            }
        })
        .collect()
}

/// The configured project a merge request reference (`account:project!iid`) is in.
fn project_of_mr(projects: &Value, mr_ref: &str) -> Option<String> {
    let (_, rest) = mr_ref.split_once(':')?;
    let (id, _) = rest.rsplit_once('!')?;
    projects["projects"]
        .as_object()?
        .iter()
        .find(|(_, p)| text(&p["project_id"]) == id || text(&p["code_host"]["repo"]) == id)
        .map(|(alias, _)| alias.clone())
}

fn fixes(src: &Sources) -> Vec<Task> {
    mr_fix::jobs::list(&mr_fix::jobs::jobs_dir(src.home))
        .into_iter()
        .map(|j| {
            let (group, outcome, at, here) = match j.state.as_str() {
                "running" => (Group::InProgress, None, j.step, StepState::Current),
                "failed" => (
                    Group::Closed,
                    Some(Outcome::Failed),
                    j.step,
                    StepState::Stopped,
                ),
                "stopped" => (
                    Group::Closed,
                    Some(Outcome::Stopped),
                    j.step,
                    StepState::Stopped,
                ),
                _ => (
                    Group::Closed,
                    Some(Outcome::Done),
                    mr_fix::jobs::STEPS.len(),
                    StepState::Done,
                ),
            };
            Task {
                id: format!("fix:{}", j.id),
                kind: Kind::MrFix,
                project: project_of_mr(src.projects, &j.mr_ref),
                iid: None,
                title: j.title,
                url: String::new(),
                mr_url: String::new(),
                group,
                outcome,
                steps: steps(&mr_fix::jobs::STEPS, at, here),
                count: None,
                attempt: 1,
                run_ids: Vec::new(),
                started_at: j.started_at.clone(),
                updated_at: j.started_at,
                reason: j.summary,
                checks: Vec::new(),
                cli: String::new(),
                live: false,
                mr_ref: j.mr_ref,
                cost_usd: None,
                needs: None,
                record: None,
            }
        })
        .collect()
}

/// Every task: what needs you, then in progress, planned and closed, each newest first.
pub fn tasks(src: &Sources) -> Vec<Task> {
    let ledger = Ledger::read(src);
    let mut all = issues(src, &ledger);
    all.extend(orchestrations(src));
    all.extend(fixes(src));
    all.sort_by_key(|t| (t.group, std::cmp::Reverse(time(&t.updated_at))));
    let oldest = src.now - Duration::days(CLOSED_DAYS);
    let mut closed = 0;
    all.retain(|t| {
        if t.group != Group::Closed {
            return true;
        }
        let kept = time(&t.updated_at).is_some_and(|at| at >= oldest) && closed < CLOSED_MAX;
        closed += usize::from(kept);
        kept
    });
    all
}

/// Only the tasks that need you or are in progress, in no order: what every page's
/// sidebar counts, without going through the issues that ended long ago.
pub fn active(src: &Sources) -> Vec<Task> {
    let ledger = Ledger::read(src);
    let live = live_run(src, &ledger);
    let keep = |key: &Key, last: &str| {
        needs_for(src, &key.0, &key.1).is_some()
            || live.as_ref().is_some_and(|l| time(last) >= l.started)
    };
    let by_issue = if live.is_none() && src.needs.is_empty() {
        BTreeMap::new()
    } else {
        ledger.by_issue(&keep)
    };
    let mut all: Vec<Task> = by_issue
        .iter()
        .filter_map(|(key, evs)| issue_task(src, key, evs, live.as_ref()))
        .collect();
    all.extend(only_waiting(src, &all));
    all.extend(orchestrations(src));
    all.extend(fixes(src));
    all.retain(|t| matches!(t.group, Group::NeedsYou | Group::InProgress));
    all
}

/// A task's steps, newest first and at most `limit`, and whether the agents' own
/// steps are all still there (their trace is rotated, so an older task loses them).
pub fn timeline(src: &Sources, task: &Task, limit: usize) -> (Vec<TraceLine>, bool) {
    let ledger = Ledger::read(src);
    let mut lines: Vec<TraceLine> = match (&task.project, &task.iid, &task.record) {
        (Some(p), Some(iid), _) => ledger
            .by_issue(&|key, _| key.0 == *p && key.1 == *iid)
            .remove(&(p.clone(), iid.clone()))
            .into_iter()
            .flatten()
            .filter_map(|(_, e)| live_trace::describe(e))
            .collect(),
        (_, _, Some(r)) => ledger
            .all()
            .filter(|e| s(&e["data"], "orchestration") == r.id)
            .filter_map(live_trace::describe)
            .collect(),
        _ => Vec::new(),
    };
    // An issue's calls are labelled `web #7` or, for a linked repository,
    // `web #7 (camp)`; an orchestration's `<run> <subtask>`.
    let label = match (&task.project, &task.iid, &task.record) {
        (Some(p), Some(iid), _) => format!("{p} #{iid}"),
        (_, _, Some(r)) => r.id.clone(),
        _ => return (lines, true),
    };
    let path = agent_activity::trace_path(&agent_activity::beside(src.status_path));
    let old = std::fs::read_to_string(path.with_extension("jsonl.old")).unwrap_or_default();
    let new = std::fs::read_to_string(path).unwrap_or_default();
    let first = old
        .lines()
        .find_map(|l| serde_json::from_str::<Value>(l).ok())
        .and_then(|v| time(s(&v, "at")));
    let complete = first.is_none_or(|at| time(&task.started_at).is_none_or(|start| at <= start));
    lines.extend(
        old.lines()
            .chain(new.lines())
            .filter(|l| l.contains(&label))
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|v| is_label(s(v, "label"), &label))
            .filter_map(|v| live_trace::describe_agent(&v)),
    );
    lines.sort_by(|a, b| b.at.cmp(&a.at));
    lines.truncate(limit);
    (lines, complete)
}

fn is_label(have: &str, want: &str) -> bool {
    have.strip_prefix(want)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// What the task's agents are doing now: `(which agent, tool, detail, at)`, newest first.
pub fn now_doing(src: &Sources, task: &Task) -> Vec<Value> {
    let label = match (&task.project, &task.iid, &task.record) {
        (Some(p), Some(iid), _) => format!("{p} #{iid}"),
        (_, _, Some(r)) => r.id.clone(),
        _ => return Vec::new(),
    };
    if !matches!(task.group, Group::InProgress | Group::NeedsYou) {
        return Vec::new();
    }
    agent_activity::read_all(&agent_activity::beside(src.status_path))
        .into_iter()
        .filter(|a| is_label(s(a, "label"), &label) && s(a, "event") != "Stop")
        .collect()
}

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;
