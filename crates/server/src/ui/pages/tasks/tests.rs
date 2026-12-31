use crate::ui::routes::{UiRequest, UiResponse};
use crate::ui::state::UiState;
use chrono::{DateTime, Utc};
use loopx_core::orchestrate::record::{self, Phase, Record};
use loopx_core::run_queue::{Reason, RunQueue};
use axum::http::Method;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

const NOW: &str = "2026-12-25T12:00:00Z";
const ORCH: &str = "20261225-110000-abcd";
const XSS: &str = "<img src=x onerror=1>";

struct Fx {
    d: tempfile::TempDir,
    st: UiState,
}

fn time(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().to_utc()
}

impl Fx {
    fn new() -> Fx {
        let d = tempfile::tempdir().unwrap();
        let st = UiState::explicit(d.path(), d.path(), d.path(), &d.path().join("update"), "tok", Some(time(NOW)))
            .with_events_dir(&d.path().join("events"));
        std::fs::create_dir_all(d.path().join("events")).unwrap();
        std::fs::create_dir_all(d.path().join("outputs")).unwrap();
        let projects = json!({"projects": {"web": {"project_id": "42"}, "api": {"project_id": "43"}}});
        std::fs::write(d.path().join("projects.json"), projects.to_string()).unwrap();
        Fx { d, st }
    }

    fn event(&self, mut e: Value, minutes: i64) {
        let at = time(NOW) - chrono::Duration::minutes(minutes);
        e["timestamp"] = json!(loopx_core::events::fmt_timestamp(at));
        let p = self.d.path().join(format!("events/{}.jsonl", at.format("%Y-%m-%d")));
        loopx_core::events::append_line(&p, &format!("{e}\n")).unwrap();
    }

    fn running(&self, pid: i64) {
        self.event(json!({"event_type": "run.started", "run_id": "r1"}), 30);
        std::fs::write(self.d.path().join("outputs/status.json"), json!({"state": "running", "pid": pid}).to_string()).unwrap();
    }

    fn issue(&self, p: &str, iid: i64, kind: &str, data: Value, minutes: i64) {
        self.event(
            json!({"event_type": kind, "run_id": "r1", "issue_run_id": format!("r1_{p}_{iid}"),
                   "project": p, "issue_iid": iid, "data": data}),
            minutes,
        );
    }

    fn queued(&self, p: &str, iid: i64, title: &str) {
        self.issue(p, iid, "issue.queued", json!({"title": title, "web_url": "https://git.example/i/1"}), 20);
    }

    fn orch(&self, phase: &str) {
        let r: Record = serde_json::from_value(json!({
            "id": ORCH, "task": "Add a CSV export", "project": "web", "repo_path": "/r",
            "default_branch": "main", "cli": "claude", "phase": phase, "pid": null,
            "integration_branch": "orchestrate/csv",
            "plan": [{"id": "s1", "title": "Write the exporter", "prompt": "p", "done_when": "d"},
                     {"id": "s2", "title": "Add the button", "prompt": "p", "done_when": "d", "depends_on": ["s1"]}],
            "subtasks": {"s1": {"status": "queued", "branch": "b1"}, "s2": {"status": "queued", "branch": "b2"}},
            "created_at": "2026-12-25T11:00:00Z", "updated_at": "2026-12-25T11:30:00Z",
        }))
        .unwrap();
        record::create(&record::runs_dir(self.d.path()), &r).unwrap();
    }

    fn get(&self, path: &str) -> UiResponse {
        self.st.registry.dispatch(&self.st, &UiRequest::get(path)).unwrap()
    }

    fn page(&self, path: &str) -> String {
        let r = self.get(path);
        assert_eq!(r.status, 200, "{path}");
        r.body_text()
    }

    /// `(list, detail)`.
    fn fragment(&self, query: &str) -> (String, String) {
        let v: Value = serde_json::from_str(&self.page(&format!("/tasks/fragment{query}"))).unwrap();
        (v["list"].as_str().unwrap().into(), v["detail"].as_str().unwrap().into())
    }

    fn post(&self, path: &str, body: &str) -> UiResponse {
        let req = UiRequest::new(Method::POST, path).with_body(body.to_string());
        self.st.registry.dispatch(&self.st, &req).unwrap()
    }
}

fn me() -> i64 {
    i64::from(std::process::id())
}

#[test]
fn issues_are_listed_under_their_project_with_the_step_they_are_on() {
    let f = Fx::new();
    f.running(me());
    f.queued("web", 41, "Fix Pay button");
    f.issue("web", 41, "issue.agent_started", json!({}), 10);
    // The same number in another project is another task.
    f.queued("api", 41, "Slow search");
    let (list, detail) = f.fragment("");
    assert!(list.contains("Fix Pay button") && list.contains("Slow search"), "{list}");
    assert!(list.contains("/tasks?task=issue%3Aweb%3A41") && list.contains("/tasks?task=issue%3Aapi%3A41"), "{list}");
    assert!(list.contains("<h2>In progress</h2><span>2</span>"), "{list}");
    assert!(list.contains("<span class='work-of'>web</span>") && list.contains("<span class='work-of'>api</span>"), "{list}");
    assert!(list.contains(">Understand<"), "{list}");
    assert!(detail.contains("Select a task") && !detail.contains("pane-item"), "{detail}");
    let (only, _) = f.fragment("?project=api");
    assert!(only.contains("Slow search") && !only.contains("Fix Pay button"), "{only}");
    assert!(!only.contains("work-of"), "the page's title says the project: {only}");
}

#[test]
fn what_needs_you_has_its_own_section_first() {
    let f = Fx::new();
    f.orch("awaiting_approval");
    f.running(me());
    f.queued("web", 41, "Fix Pay button");
    let (list, _) = f.fragment("");
    let at = |s: &str| list.find(s).unwrap_or_else(|| panic!("{s}: {list}"));
    assert!(at("<h2>Needs you</h2><span>1</span>") < at("Add a CSV export"), "{list}");
    assert!(at("Add a CSV export") < at("<h2>In progress</h2><span>1</span>"), "{list}");
    assert!(at("<h2>In progress</h2>") < at("Fix Pay button"), "{list}");
}

#[test]
fn only_needs_you_shows_no_empty_card() {
    let f = Fx::new();
    f.orch("awaiting_approval");
    let (list, _) = f.fragment("");
    assert!(list.contains("<h2>Needs you</h2>"), "{list}");
    assert!(!list.contains("Nothing in progress") && !list.contains("<h2>In progress</h2>"), "{list}");
}

/// The queue's own stamp (local time, no zone) for so many minutes before NOW.
fn stamp(minutes: i64) -> String {
    let at = time(NOW) - chrono::Duration::minutes(minutes);
    loopx_core::loop_scheduler::isoformat(at.with_timezone(&chrono::Local).naive_local())
}

impl Fx {
    fn queue(&self) -> RunQueue {
        RunQueue::new(self.d.path().join("run_queue.json"))
    }

    fn starts(&self, name: &str) -> String {
        self.queue().enqueue(name, Reason::Scheduled, &stamp(5)).unwrap();
        self.queue().claim_next(&stamp(5), 1).unwrap().unwrap().id
    }

    fn ends(&self, name: &str, how: &str) {
        let id = self.starts(name);
        self.queue().finish(&id, how, None, None, &stamp(4)).unwrap();
    }
}

/// The part of the list under one fold ("planned", "closed"), empty without it.
fn under<'a>(list: &'a str, fold: &str) -> &'a str {
    list.split_once(&format!("data-work-fold='{fold}'"))
        .map_or("", |(_, rest)| rest.split_once("</details>").unwrap().0)
}

#[test]
fn automations_are_listed_by_where_they_stand() {
    let f = Fx::new();
    f.ends("rss-watch-loop", "done");
    f.ends("mr-review-loop", "failed");
    f.starts("topic-loop");
    f.queue().enqueue("inbox-triage-loop", Reason::Scheduled, &stamp(1)).unwrap();
    let (list, _) = f.fragment("");
    let (_, now) = list.split_once("<h2>In progress</h2><span>1</span>").expect(&list);
    let now = now.split_once("</section>").unwrap().0;
    assert!(now.contains("class='work-task work-auto' href='/tasks?task=auto%3Atopic-loop'") && now.contains("is-active"), "{now}");
    let planned = under(&list, "planned");
    assert!(planned.contains("auto%3Ainbox-triage-loop") && planned.contains(">Waiting<"), "{list}");
    let closed = under(&list, "closed");
    assert!(closed.contains("auto%3Amr-review-loop") && closed.contains("is-failed"), "{list}");
    assert!(!list.contains("rss-watch-loop"), "a run that went well is not listed: {list}");
}

#[test]
fn the_issues_loop_has_a_row_only_without_issues() {
    let f = Fx::new();
    f.running(me());
    for query in ["", "?show=issues", "?show=automations"] {
        let (list, _) = f.fragment(query);
        assert!(list.contains("auto%3Aissue-loop") && !list.contains("Nothing in progress"), "{query}: {list}");
    }
    f.queued("web", 41, "Fix Pay button");
    for query in ["", "?show=issues"] {
        assert!(!f.fragment(query).0.contains("auto%3Aissue-loop"), "{query}");
    }
    let (list, _) = f.fragment("?show=automations");
    assert!(list.contains("auto%3Aissue-loop"), "its issues are not listed here: {list}");
    let f = Fx::new();
    f.ends("issue-loop", "failed");
    assert!(!f.fragment("").0.contains("auto%3Aissue-loop"));
}

#[test]
fn a_run_with_only_planned_issues_is_in_progress() {
    let f = Fx::new();
    f.running(me());
    let issues = json!([{"project": "web", "iid": 41, "title": "Fix Pay button"}]);
    f.event(json!({"event_type": "run.planned", "run_id": "r1", "data": {"issues": issues}}), 29);
    let (list, _) = f.fragment("");
    assert!(under(&list, "planned").contains("Fix Pay button"), "{list}");
    assert!(list.contains("auto%3Aissue-loop") && !list.contains("Nothing in progress"), "{list}");
}

#[test]
fn a_project_lists_no_automations_and_has_no_filter() {
    let f = Fx::new();
    f.starts("topic-loop");
    let page = f.page("/tasks?project=web&show=automations");
    assert!(!page.contains("class='work-task work-auto'") && !page.contains("class='work-show'"), "{page}");
    let page = f.page("/tasks");
    assert!(page.contains("class='work-show'") && page.contains("<a href='/tasks' aria-current='true'>All</a>"), "{page}");
}

#[test]
fn a_running_automation_opens_beside_the_list() {
    let f = Fx::new();
    let entry = f.starts("topic-loop");
    std::fs::create_dir_all(f.d.path().join("logs")).unwrap();
    let log = "[2026-12-25 11:55:00] ---- topic-loop ---- run started ----\n[2026-12-25 11:55:01] ---- rss-loop ---- <b>other</b> ----\n";
    std::fs::write(f.d.path().join("logs/loop-engineering.log"), log).unwrap();
    let (list, detail) = f.fragment("?task=auto%3Atopic-loop");
    assert!(list.contains("data-work-task='auto:topic-loop' aria-current='true'"), "{list}");
    assert!(detail.contains("class='work-live'") && detail.contains("pane-details"), "{detail}");
    assert!(detail.contains("run started") && !detail.contains("other"), "only its own log: {detail}");
    assert!(detail.contains("href='/loops/topic-loop'"), "{detail}");
    // Stop needs the token, ends the run and comes back to the automation.
    let body = format!("id={entry}&task=auto%3Atopic-loop");
    assert_eq!(f.post("/tasks/stop-automation", &body).status, 403);
    let r = f.post("/tasks/stop-automation", &format!("csrf_token=tok&{body}"));
    let to = r.header("location").unwrap_or_default().to_string();
    assert!(to.starts_with("/tasks?task=auto%3Atopic-loop") && to.contains("ok=1"), "{to}");
    // One that never was says so.
    let (_, gone) = f.fragment("?task=auto%3Anope");
    assert!(gone.contains("no longer listed"), "{gone}");
}

#[test]
fn an_automations_progress_is_escaped() {
    let f = Fx::new();
    f.starts("mr-review-loop");
    let path = f.st.status_path_for_loop("mr-review-loop");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let doc = json!({"state": "running", "current_issue": XSS, "current_step": "Reviewing"});
    std::fs::write(path, doc.to_string()).unwrap();
    let (list, _) = f.fragment("");
    assert!(list.contains("&lt;img src=x") && !list.contains("<img"), "{list}");
}

#[test]
fn the_filter_shows_one_kind() {
    let f = Fx::new();
    f.running(me());
    f.queued("web", 41, "Fix Pay button");
    f.orch("awaiting_approval");
    f.starts("topic-loop");
    let (tasks, _) = f.fragment("?show=issues");
    assert!(tasks.contains("Fix Pay button") && tasks.contains("Add a CSV export"), "{tasks}");
    assert!(!tasks.contains("auto%3Atopic-loop"), "{tasks}");
    let (autos, _) = f.fragment("?show=automations");
    assert!(autos.contains("auto%3Atopic-loop") && !autos.contains("Fix Pay button"), "{autos}");
    assert_eq!(f.fragment(&format!("?show={XSS}")).0, f.fragment("").0);
    assert!(!f.page(&format!("/tasks?show={XSS}")).contains(XSS));
}

#[test]
fn the_filter_is_kept() {
    let f = Fx::new();
    f.running(me());
    f.queued("web", 41, "Fix Pay button");
    f.orch("awaiting_approval");
    let (list, detail) = f.fragment(&format!("?show=issues&task=orch:{ORCH}"));
    assert!(list.contains("href='/tasks?show=issues&amp;task=issue%3Aweb%3A41'"), "{list}");
    assert!(detail.contains("href='/tasks?show=issues' data-work-close"), "{detail}");
    assert!(detail.contains("name='show' value='issues'"), "{detail}");
    let body = format!("csrf_token=tok&id={ORCH}&task=orch:{ORCH}&show=issues");
    let r = f.post("/tasks/orchestration/stop", &body);
    assert!(r.header("location").unwrap().starts_with("/tasks?show=issues&task=orch%3A"), "{:?}", r.header("location"));
}

#[test]
fn the_pill_opens_the_issue_it_describes() {
    let f = Fx::new();
    let href = || serde_json::from_str::<Value>(&f.page("/queue/pill")).unwrap()["href"].clone();
    f.running(me());
    assert_eq!(href(), "/loops#running", "no issue has started yet");
    f.queued("web", 41, "Fix Pay button");
    assert_eq!(href(), "/tasks?task=issue%3Aweb%3A41");
    let page = f.page("/tasks?task=issue%3Aweb%3A41");
    assert!(page.contains("is-active' id='queue-pill' href='/tasks?task=issue%3Aweb%3A41'"), "{page}");
}

#[test]
fn a_run_whose_process_is_gone_is_not_shown_as_working() {
    let f = Fx::new();
    f.running(i64::from(i32::MAX));
    f.queued("web", 41, "Fix Pay button");
    let (list, detail) = f.fragment("?task=issue:web:41");
    assert!(list.contains("Nothing in progress") && list.contains("Interrupted"), "{list}");
    assert!(!detail.contains("/tasks/stop-run"), "{detail}");
}

#[test]
fn an_issue_opens_with_its_steps_facts_and_the_stop_that_covers_the_whole_run() {
    let f = Fx::new();
    f.running(me());
    f.queued("web", 41, "Fix Pay button");
    f.queued("api", 7, "Slow search");
    let page = f.page("/tasks?project=web&task=issue%3Aweb%3A41");
    assert!(page.contains("panes has-open") && page.contains("aria-current='true'"), "{page}");
    let (_, d) = f.fragment("?project=web&task=issue%3Aweb%3A41");
    for want in ["Understand", "Merge request", "Open issue", "Started", "Stop run"] {
        assert!(d.contains(want), "{want}: {d}");
    }
    assert!(d.contains("all 2 issues"), "{d}");
    assert!(d.contains("href='/tasks?project=web' data-work-close"), "{d}");
    for unknown in ["Cost", "Branch", "Worktree", "Attempt"] {
        assert!(!d.contains(&format!("<dt>{unknown}</dt>")), "{unknown} is not known: {d}");
    }
}

#[test]
fn progress_holds_the_stages_and_the_log_with_the_facts_beside_it() {
    let f = Fx::new();
    f.running(me());
    f.queued("web", 41, "Fix Pay button");
    let (_, d) = f.fragment("?task=issue%3Aweb%3A41");
    let (_, rest) = d.split_once("<h3>Progress</h3>").expect(&d);
    let (progress, after) = rest.split_once("</section>").unwrap();
    assert!(progress.contains("class='work-steps'") && progress.contains("class='work-log'"), "{progress}");
    let (_, side) = after.split_once("class='pane-details'").expect(after);
    assert!(side.contains("<h3>Details</h3>"), "{side}");
}

#[test]
fn text_from_an_issue_is_escaped_and_only_web_links_are_links() {
    let f = Fx::new();
    f.running(me());
    f.issue("web", 41, "issue.queued", json!({"title": XSS, "web_url": "javascript:alert(1)"}), 20);
    let (list, detail) = f.fragment("?task=issue:web:41");
    for html in [&list, &detail] {
        assert!(!html.contains("<img") && html.contains("&lt;img src=x"), "{html}");
    }
    assert!(!detail.contains("javascript:"), "{detail}");
    let odd = f.page(&format!("/tasks?project={XSS}&task={XSS}"));
    assert!(!odd.contains(XSS), "{odd}");
}

#[test]
fn a_task_that_is_gone_says_so() {
    let f = Fx::new();
    let (_, detail) = f.fragment("?task=issue:web:999");
    assert!(detail.contains("This task is no longer listed.") && detail.contains("data-work-close"), "{detail}");
}

#[test]
fn with_nothing_going_on_the_page_says_so_and_opens_the_closed_tasks() {
    let f = Fx::new();
    let (list, _) = f.fragment("");
    assert!(list.contains("Nothing in progress") && !list.contains("<details"), "{list}");
    f.orch("delivered");
    let (list, _) = f.fragment("");
    assert!(list.contains("data-work-fold='closed' open"), "{list}");
}

#[test]
fn a_damaged_orchestration_does_not_hide_the_others() {
    let f = Fx::new();
    f.orch("awaiting_approval");
    let bad = record::runs_dir(f.d.path()).join("20261225-100000-dcba");
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(bad.with_extension("json"), "{").unwrap();
    std::fs::write(bad.join("run.json"), "{").unwrap();
    assert!(f.fragment("").0.contains("Add a CSV export"));
}

fn launcher(f: &mut Fx) -> Arc<Mutex<Vec<String>>> {
    let started = Arc::new(Mutex::new(Vec::new()));
    let log = started.clone();
    f.st.orchestrate_launch = Some(Arc::new(move |_: &std::path::Path, id: &str| {
        log.lock().unwrap().push(id.to_string());
        Ok(me())
    }));
    started
}

#[test]
fn a_plan_is_approved_with_its_subtasks_and_limit_in_view() {
    let mut f = Fx::new();
    let started = launcher(&mut f);
    f.orch("awaiting_approval");
    let task = format!("orch:{ORCH}");
    let (list, d) = f.fragment(&format!("?task={task}"));
    assert!(list.contains("Needs you"), "{list}");
    assert!(d.contains("Write the exporter") && d.contains("Add the button") && d.contains("After s1"), "{d}");
    assert!(d.contains("up to $4.00"), "two subtasks at $2 each: {d}");
    assert!(d.contains("action='/tasks/orchestration/approve'"), "{d}");
    let body = format!("csrf_token=tok&id={ORCH}&task={task}&project=web");
    let r = f.post("/tasks/orchestration/approve", &body);
    let to = r.header("location").unwrap();
    assert!(to.starts_with("/tasks?project=web&task=orch%3A") && to.contains("ok=1"), "{to}");
    assert_eq!(*started.lock().unwrap(), [ORCH]);
    let r = record::load(&record::runs_dir(f.d.path()), ORCH).unwrap();
    assert!(r.approved && r.pid == Some(me()));
    // A second press finds nothing to approve twice while it is starting.
    let (_, d) = f.fragment(&format!("?task={task}"));
    assert!(!d.contains("/tasks/orchestration/approve"), "{d}");
}

#[test]
fn an_orchestration_is_stopped_and_resumed() {
    let mut f = Fx::new();
    let started = launcher(&mut f);
    f.orch("working");
    let body = format!("csrf_token=tok&id={ORCH}&task=orch:{ORCH}");
    assert!(f.post("/tasks/orchestration/stop", &body).header("location").unwrap().contains("ok=1"));
    assert_eq!(record::load(&record::runs_dir(f.d.path()), ORCH).unwrap().phase, Phase::Stopped);
    assert!(f.fragment(&format!("?task=orch:{ORCH}")).1.contains("/tasks/orchestration/resume"));
    assert!(f.post("/tasks/orchestration/resume", &body).header("location").unwrap().contains("ok=1"));
    assert_eq!(started.lock().unwrap().len(), 1);
}

#[test]
fn an_action_needs_the_token_a_known_name_and_a_real_id() {
    let mut f = Fx::new();
    let started = launcher(&mut f);
    f.orch("awaiting_approval");
    assert_eq!(f.post("/tasks/orchestration/approve", &format!("id={ORCH}")).status, 403);
    assert_eq!(f.post("/tasks/stop-run", "").status, 403);
    assert_eq!(f.post("/tasks/orchestration/delete", &format!("csrf_token=tok&id={ORCH}")).status, 404);
    let r = f.post("/tasks/orchestration/approve", "csrf_token=tok&id=../../etc");
    assert!(r.header("location").unwrap().contains("ok=0"));
    assert!(started.lock().unwrap().is_empty());
}

#[test]
fn the_old_address_leads_here() {
    let r = Fx::new().get("/queue");
    assert_eq!((r.status, r.header("location")), (301, Some("/tasks")));
}

#[test]
fn a_second_press_does_not_start_a_plan_twice() {
    let mut f = Fx::new();
    let started = launcher(&mut f);
    f.orch("awaiting_approval");
    let body = format!("csrf_token=tok&id={ORCH}");
    assert!(f.post("/tasks/orchestration/approve", &body).header("location").unwrap().contains("ok=1"));
    assert!(f.post("/tasks/orchestration/approve", &body).header("location").unwrap().contains("ok=0"));
    assert_eq!(started.lock().unwrap().len(), 1);
}

#[test]
fn an_orchestration_whose_process_died_can_be_resumed() {
    let mut f = Fx::new();
    let started = launcher(&mut f);
    f.orch("working");
    let (_, d) = f.fragment(&format!("?task=orch:{ORCH}"));
    assert!(d.contains("Interrupted") && d.contains("/tasks/orchestration/resume"), "{d}");
    assert!(!d.contains("/tasks/orchestration/stop"), "{d}");
    let to = f.post("/tasks/orchestration/resume", &format!("csrf_token=tok&id={ORCH}"));
    assert!(to.header("location").unwrap().contains("ok=1"));
    assert_eq!(started.lock().unwrap().len(), 1);
}

#[test]
fn a_fix_names_its_merge_request() {
    let f = Fx::new();
    let jobs = loopx_core::mr_fix::jobs::jobs_dir(f.d.path());
    loopx_core::mr_fix::jobs::start(&jobs, "work:42!7", "Fix", &|_| Ok(me())).unwrap();
    let id = loopx_core::mr_fix::jobs::list(&jobs)[0].id.clone();
    let (list, d) = f.fragment(&format!("?task=fix:{id}"));
    assert!(list.contains("Fix now · web"), "{list}");
    assert!(d.contains("work:42!7") && d.contains("href='/loops/mr-review-loop'"), "{d}");
}

#[test]
fn the_page_is_a_list_beside_the_open_task() {
    let f = Fx::new();
    f.running(me());
    f.queued("web", 41, "Fix Pay button");
    let page = f.page("/tasks");
    assert!(page.contains("<div class='panes'") && page.contains("id='work-list'"), "{page}");
    let main = page.split_once("id='work-detail'").unwrap().1;
    assert!(main.contains("Select a task") && !main.contains("id='pane-details'"), "{main}");
    let page = f.page("/tasks?task=issue%3Aweb%3A41");
    assert!(page.contains("<div class='panes has-open'"), "{page}");
    let main = page.split_once("id='work-detail'").unwrap().1;
    let (item, side) = main.split_once("<aside class='pane-details' id='pane-details'").expect("details");
    assert!(item.contains("class='pane-item'") && item.contains("data-pane-details aria-controls='pane-details'"), "{item}");
    assert!(side.contains("class='work-facts'"), "{side}");
}

#[test]
fn the_project_menu_lists_every_project_and_marks_the_open_one() {
    let f = Fx::new();
    f.running(me());
    // It has a task, but is no longer configured.
    f.queued("old", 7, "Left over");
    let menu = |page: &str| {
        let at = page.split_once("<select class='work-project'").expect("a menu").1;
        at.split_once("</select>").unwrap().0.to_string()
    };
    let all = menu(&f.page("/tasks"));
    for p in ["api", "old", "web"] {
        assert!(all.contains(&format!("<option value='{p}'>{p}</option>")), "{all}");
    }
    assert!(all.contains("<option value='' selected>All projects</option>"), "{all}");
    let one = menu(&f.page("/tasks?project=web"));
    assert!(one.contains("<option value='web' selected>web</option>") && !one.contains("value='' selected"), "{one}");
    let odd = menu(&f.page(&format!("/tasks?project={XSS}")));
    assert!(odd.contains(" selected>&lt;img") && !odd.contains(XSS), "{odd}");
}

#[test]
fn the_sidebar_does_not_repeat_the_list() {
    let f = Fx::new();
    f.running(me());
    f.queued("web", 41, "Fix Pay button");
    f.issue("web", 41, "issue.agent_started", json!({}), 10);
    let page = f.page("/tasks");
    let side = page.split_once("<aside class=\"sidebar\">").unwrap().1.split_once("</aside>").unwrap().0;
    assert!(!side.contains("Fix Pay button") && !side.contains("id='nav-list'"), "{side}");
    assert!(side.contains("id='nav-tasks-marks'"), "{side}");
    assert!(f.page("/nav/list?of=%2Ftasks").contains("Fix Pay button"), "the collapsed sidebar still has it");
}
