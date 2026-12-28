use super::*;
use crate::loop_scheduler::{is_due, read_state};
use crate::run_queue::Reason;
use serde_json::json;

struct Fx {
    dir: tempfile::TempDir,
    store: Store,
}

fn fx() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("loops.json");
    std::fs::write(
        &config,
        json!([{"name": "rss-watch-loop", "entry_point": "x", "enabled": true}]).to_string(),
    )
    .unwrap();
    let store = Store {
        state: dir.path().join("loop_scheduler_state.json"),
        template: Some(dir.path().join("no-template.json")),
        config,
    };
    Fx { dir, store }
}

fn at(day: u32, hour: u32, minute: u32) -> NaiveDateTime {
    // December 2026: the 1st is a Tuesday, the 25th a Friday, the 28th a Monday.
    chrono::NaiveDate::from_ymd_opt(2026, 12, day)
        .unwrap()
        .and_hms_opt(hour, minute, 0)
        .unwrap()
}

fn draft() -> Draft {
    Draft {
        label: "Stale issues".into(),
        description: "Lists my GitLab issues with no update for 5 days.".into(),
        instructions: "List my issues with no update for 5 days.".into(),
        schedule: Some(
            json!({"frequency": "weekly", "weekdays": [1, 2, 3, 4, 5], "hour": 9, "minute": 0}),
        ),
        tools: vec!["gitlab.list_issues".into(), "gitlab.read_issue".into()],
        notify: vec!["my-dm".into()],
        budget_usd: 1.0,
        bot: None,
    }
}

fn entry(f: &Fx, name: &str) -> Value {
    f.store.get(name).unwrap()
}

fn due(f: &Fx, name: &str, now: NaiveDateTime) -> bool {
    is_due(&entry(f, name), &read_state(&f.store.state), now)
}

#[test]
fn create_writes_the_entry_the_spec_shows() {
    let f = fx();
    let name = create(&f.store, &draft(), false, at(25, 8, 0)).unwrap();
    assert_eq!(
        entry(&f, &name),
        json!({
            "name": "custom-stale-issues",
            "label": "Stale issues",
            "description": "Lists my GitLab issues with no update for 5 days.",
            "entry_point": "custom:custom-stale-issues",
            "schedule": {"frequency": "weekly", "weekdays": [1, 2, 3, 4, 5], "hour": 9, "minute": 0},
            "enabled": false,
            "timeout_seconds": 900,
            "log_suffix": "-custom-stale-issues",
            "emit_run_events": false,
            "routes_notifications": true,
            "notify": ["my-dm"],
            "custom": {
                "instructions": "List my issues with no update for 5 days.",
                "tools": ["gitlab.list_issues", "gitlab.read_issue"],
                "budget_usd": 1.0
            }
        })
    );
    assert_eq!(Draft::from_entry(&entry(&f, &name)), Some(draft()));
}

#[test]
fn a_label_without_ascii_gets_a_plain_name_then_a_number() {
    let f = fx();
    let d = Draft {
        label: "问题 🎉".into(),
        ..draft()
    };
    let names: Vec<String> = (0..3)
        .map(|_| create(&f.store, &d, false, at(25, 8, 0)).unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "custom-automation",
            "custom-automation-2",
            "custom-automation-3"
        ]
    );
    assert_eq!(entry(&f, "custom-automation")["label"], "问题 🎉");
}

#[test]
fn limits_are_enforced() {
    let bad = |change: fn(&mut Draft)| {
        let mut d = draft();
        change(&mut d);
        d.validate().unwrap_err()
    };
    assert!(bad(|d| d.label = " ".into()).contains("name"));
    assert!(bad(|d| d.label = "é".repeat(61)).contains("60"));
    assert!(bad(|d| d.label = "a\nb".into()).contains("one line"));
    assert!(bad(|d| d.instructions = "".into()).contains("instructions"));
    assert!(bad(|d| d.instructions = "x".repeat(4001)).contains("4000"));
    assert!(bad(|d| d.tools.clear()).contains("at least one"));
    assert!(bad(|d| d.tools = vec!["mail.send".into()]).contains("mail.send"));
    assert!(bad(|d| d.budget_usd = 0.05).contains("0.10"));
    assert!(bad(|d| d.budget_usd = 11.0).contains("10"));
    assert!(bad(|d| d.budget_usd = f64::NAN).contains("10"));
    assert!(bad(|d| d.notify = vec!["Bad Id".into()]).contains("Bad Id"));
    assert!(bad(|d| d.schedule = Some(json!({"frequency": "yearly"}))).contains("yearly"));
    // A precheck is a shell command: never from chat or this form.
    assert!(bad(|d| d.schedule.as_mut().unwrap()["precheck"] = json!("ls")).contains("precheck"));
    let mut edge = draft();
    edge.label = "é".repeat(60);
    edge.instructions = "x".repeat(4000);
    edge.budget_usd = 10.0;
    assert_eq!(edge.validate(), Ok(()));
}

#[test]
fn the_fifty_first_is_refused() {
    let f = fx();
    for _ in 0..50 {
        create(&f.store, &draft(), false, at(25, 8, 0)).unwrap();
    }
    assert!(create(&f.store, &draft(), false, at(25, 8, 0))
        .unwrap_err()
        .contains("50"));
}

#[test]
fn turning_on_waits_for_the_next_slot() {
    let f = fx();
    let late = create(&f.store, &draft(), true, at(25, 15, 0)).unwrap();
    assert!(!due(&f, &late, at(25, 15, 1)), "9:00 has passed today");
    assert!(due(&f, &late, at(28, 9, 0)), "Monday 9:00");
    let early = create(&f.store, &draft(), true, at(25, 8, 0)).unwrap();
    assert!(due(&f, &early, at(25, 9, 0)), "9:00 is still ahead today");
    let hourly = Draft {
        schedule: Some(json!({"frequency": "hourly", "interval_hours": 2})),
        ..draft()
    };
    let hourly = create(&f.store, &hourly, true, at(25, 8, 0)).unwrap();
    assert!(!due(&f, &hourly, at(25, 8, 1)));
    assert!(due(&f, &hourly, at(25, 10, 0)));
}

#[test]
fn a_new_time_later_today_still_runs_today() {
    let f = fx();
    let name = create(&f.store, &draft(), true, at(25, 15, 0)).unwrap();
    let mut d = draft();
    d.schedule.as_mut().unwrap()["hour"] = json!(17);
    update(&f.store, &name, &d, at(25, 15, 5)).unwrap();
    assert!(!due(&f, &name, at(25, 16, 59)));
    assert!(due(&f, &name, at(25, 17, 0)));
}

#[test]
fn update_keeps_name_on_off_and_unknown_keys() {
    let f = fx();
    let name = create(&f.store, &draft(), true, at(25, 8, 0)).unwrap();
    crate::loops_config::set_ai_config_dir(
        &name,
        "~/.claude-work",
        &f.store.config,
        f.store.template.as_deref(),
    )
    .unwrap();
    let d = Draft {
        label: "Old issues".into(),
        schedule: None,
        notify: vec![],
        ..draft()
    };
    update(&f.store, &name, &d, at(25, 8, 0)).unwrap();
    let e = entry(&f, &name);
    assert_eq!(e["label"], "Old issues");
    assert_eq!(e["enabled"], true);
    assert_eq!(e["ai_config_dir"], "~/.claude-work");
    assert!(
        e.get("schedule").is_none() && e.get("notify").is_none(),
        "{e}"
    );
    assert!(
        !due(&f, &name, at(28, 9, 0)),
        "no schedule: only when started by hand"
    );
}

#[test]
fn update_and_delete_refuse_a_missing_one_and_a_built_in() {
    let f = fx();
    let before = std::fs::read_to_string(&f.store.config).unwrap();
    let queue = RunQueue::new(f.dir.path().join("q.json"));
    for name in ["custom-gone", "rss-watch-loop"] {
        assert!(update(&f.store, name, &draft(), at(25, 8, 0)).is_err());
        assert!(delete(&f.store, name, &queue, f.dir.path(), "now").is_err());
    }
    assert_eq!(std::fs::read_to_string(&f.store.config).unwrap(), before);
}

#[test]
fn delete_removes_everything_it_left_behind() {
    let f = fx();
    let root = f.dir.path();
    let name = create(&f.store, &draft(), true, at(25, 15, 0)).unwrap();
    let pins = crate::sidebar_pins::pins_path(&f.store.config);
    crate::sidebar_pins::set_pinned(&pins, &name, true, &[]).unwrap();
    let queue = RunQueue::new(root.join("q.json"));
    queue.enqueue(&name, Reason::Manual, "now").unwrap();
    let out = root.join("outputs/loops").join(&name);
    std::fs::create_dir_all(&out).unwrap();
    let status = crate::loop_scheduler::status_path_for_loop(&name, Some(root));
    std::fs::create_dir_all(status.parent().unwrap()).unwrap();
    std::fs::write(&status, "{}").unwrap();

    delete(&f.store, &name, &queue, root, "now").unwrap();

    assert!(f.store.get(&name).is_none());
    assert!(!read_state(&f.store.state).contains_key(&name));
    assert!(queue.snapshot(0).queued.is_empty());
    assert!(!out.exists() && !status.exists());
    assert!(!std::fs::read_to_string(&pins).unwrap().contains(&name));
}

#[test]
fn delete_is_refused_while_running() {
    let f = fx();
    let root = f.dir.path();
    let name = create(&f.store, &draft(), true, at(25, 15, 0)).unwrap();
    let queue = RunQueue::new(root.join("q.json"));
    queue.enqueue(&name, Reason::Manual, "now").unwrap();
    queue.claim_next("now", 1).unwrap().unwrap();
    assert!(delete(&f.store, &name, &queue, root, "now")
        .unwrap_err()
        .contains("running"));
    assert!(f.store.get(&name).is_some());
}

#[test]
fn concurrent_creates_both_survive() {
    let f = fx();
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| create(&f.store, &draft(), false, at(25, 8, 0)).unwrap());
        }
    });
    let all =
        crate::loops_config::list_loops(&f.store.config, f.store.template.as_deref()).unwrap();
    assert_eq!(all.iter().filter(|l| is_custom_entry(l)).count(), 8);
}

#[test]
fn the_page_switch_and_schedule_form_also_wait() {
    let f = fx();
    let template = f.store.template.as_deref();
    let daily = |hour: u32| json!({"frequency": "daily", "hour": hour, "minute": 0});
    let name = create(
        &f.store,
        &Draft {
            schedule: Some(daily(0)),
            ..draft()
        },
        false,
        at(25, 8, 0),
    )
    .unwrap();
    let now = chrono::Local::now().naive_local();
    crate::loops_config::set_enabled(&name, true, &f.store.config, template).unwrap();
    assert!(!due(&f, &name, now));
    crate::loops_config::set_schedule(
        &name,
        &json!({"frequency": "hourly", "interval_hours": 1}),
        &f.store.config,
        template,
    )
    .unwrap();
    assert!(!due(&f, &name, now));
}

#[test]
fn losing_the_last_target_turns_it_off_and_says_why() {
    let f = fx();
    let name = create(&f.store, &draft(), true, at(25, 8, 0)).unwrap();
    crate::loops_config::replace_notify_id("my-dm", None, &f.store.config).unwrap();
    let e = entry(&f, &name);
    assert_eq!(e["enabled"], false);
    assert_eq!(e["custom"]["off_reason"], "no_target");
    crate::loops_config::set_enabled(&name, true, &f.store.config, f.store.template.as_deref())
        .unwrap();
    assert!(entry(&f, &name)["custom"].get("off_reason").is_none());
}

#[test]
fn weekly_run_counts_feed_the_cost_line() {
    let n = |s: Value| runs_per_week(Some(&s));
    assert_eq!(
        n(json!({"frequency": "weekly", "weekdays": [1, 2], "hour": 9, "minute": 0})),
        Some(2)
    );
    assert_eq!(
        n(json!({"frequency": "weekly", "weekdays": "all", "hour": 9, "minute": 0})),
        Some(7)
    );
    assert_eq!(
        n(json!({"frequency": "daily", "hour": 9, "minute": 0})),
        Some(7)
    );
    assert_eq!(
        n(json!({"frequency": "monthly", "day": 1, "hour": 9, "minute": 0})),
        Some(1)
    );
    assert_eq!(
        n(json!({"frequency": "hourly", "interval_hours": 5})),
        Some(34)
    );
    assert_eq!(
        n(json!({"frequency": "hourly", "interval_minutes": 30})),
        Some(336)
    );
    assert_eq!(runs_per_week(None), None);
}

#[test]
fn a_draft_from_chat_arguments_is_checked() {
    let args = |v: Value| Draft::from_args(v.as_object().unwrap());
    let ok =
        args(json!({"label": " Stale issues ", "instructions": "x", "tools": "[\"mail.search\"]"}))
            .unwrap();
    assert_eq!((ok.label.as_str(), ok.budget_usd), ("Stale issues", 1.0));
    assert_eq!(ok.tools, ["mail.search"]);
    assert!(args(json!({"label": "a", "instructions": "x", "tools": "nope"})).is_err());
    assert!(args(json!({"label": "a", "instructions": "x", "tools": [1]})).is_err());
    assert!(args(
        json!({"label": "a", "instructions": "x", "tools": ["mail.search"], "budget_usd": "lots"})
    )
    .is_err());
}

#[test]
fn without_its_target_nothing_is_sent_until_the_user_decides() {
    let f = fx();
    let name = create(&f.store, &draft(), true, at(25, 8, 0)).unwrap();
    let targets = || {
        let e = entry(&f, &name);
        crate::loop_notify::targets(&name, &move |_: &str| Ok(e.clone()))
    };
    assert_eq!(targets(), ["my-dm"]);
    crate::loops_config::replace_notify_id("my-dm", None, &f.store.config).unwrap();
    assert!(targets().is_empty(), "never the default webhook");
    // A rename is not a decision about where results go.
    let mut renamed = draft();
    renamed.label = "Renamed".into();
    renamed.notify.clear();
    update(&f.store, &name, &renamed, at(25, 8, 0)).unwrap();
    assert!(targets().is_empty());
    assert_eq!(entry(&f, &name)["custom"]["off_reason"], "no_target");
    renamed.notify = vec!["other".into()];
    update(&f.store, &name, &renamed, at(25, 8, 0)).unwrap();
    assert_eq!(targets(), ["other"]);
}
