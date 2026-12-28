use super::super::testutil::account;
use super::super::*;
use super::*;

const SESSION: &str = "s1";

fn env(d: &tempfile::TempDir) -> Env {
    let accounts = vec![
        account("gl", "gitlab"),
        account("work", "mailbox"),
        account("cal", "google_calendar"),
        account("my-dm", "slack"),
    ];
    std::fs::create_dir_all(d.path().join("home")).unwrap();
    std::fs::write(d.path().join("home/loops.json"), "[]").unwrap();
    Env::new(d.path().join("repo"), d.path().join("home"))
        .with_provider(StaticProvider::new(accounts, |_| {
            Err(ConnectorError::Message("no".into()))
        }))
}

fn args() -> Value {
    json!({
        "label": "Stale issues",
        "instructions": "List my issues with no update for 5 days.",
        "schedule": {"frequency": "weekly", "weekdays": [1, 2, 3, 4, 5], "hour": 9, "minute": 0},
        "tools": ["gitlab.list_issues", "mail.search"],
        "notify": ["my-dm"],
        "budget_usd": 1,
    })
}

fn with(extra: Value) -> Value {
    let mut a = args();
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    a
}

fn call(e: &Env, tool: &str, args: &Value) -> Value {
    run(e, tool, &args.to_string(), SESSION)
}

fn approve(e: &Env, out: &Value) -> Value {
    let p = pending::claim(e, out["id"].as_str().unwrap(), SESSION, None).unwrap();
    execute_tool(e, &p.tool, &p.args)
}

fn made(e: &Env) -> Value {
    let out = call(e, "automation.create", &args());
    let done = approve(e, &out);
    store(e)
        .get(done["result"]["name"].as_str().unwrap())
        .unwrap()
}

#[test]
fn create_waits_for_approval_and_writes_nothing() {
    let d = tempfile::tempdir().unwrap();
    let e = env(&d);
    let out = call(&e, "automation.create", &args());
    assert_eq!(out["status"], "pending_approval", "{out}");
    assert!(store(&e).all().is_empty());
    let done = approve(&e, &out);
    assert_eq!(
        done["result"]["web_url"], "/loops/custom-stale-issues",
        "{done}"
    );
    let entry = store(&e).get("custom-stale-issues").unwrap();
    assert_eq!(entry["enabled"], true);
    assert_eq!(
        entry["custom"]["tools"],
        json!(["gitlab.list_issues", "mail.search"])
    );
}

#[test]
fn create_is_never_auto_approved() {
    let d = tempfile::tempdir().unwrap();
    let e = env(&d);
    for tool in ALWAYS_REVIEW {
        assert!(settings::set_auto_approve(&e, tool, true).is_err());
    }
    std::fs::write(
        settings::settings_path(&e),
        json!({"auto_approve": ALWAYS_REVIEW}).to_string(),
    )
    .unwrap();
    assert_eq!(
        call(&e, "automation.create", &args())["status"],
        "pending_approval"
    );
}

#[test]
fn the_summary_holds_every_fact_in_full() {
    let d = tempfile::tempdir().unwrap();
    let e = env(&d);
    let long = format!("{}END", "x".repeat(3990));
    let out = call(
        &e,
        "automation.create",
        &with(json!({"instructions": long})),
    );
    let s = out["summary"].as_str().unwrap();
    for fact in [
        "Stale issues",
        "Weekdays at 09:00",
        "xEND",
        "GitLab, Mail (read only)",
        "my-dm",
        "$1.00 per run, up to $5.00 a week",
        "Results may include your mail or calendar",
    ] {
        assert!(s.contains(fact), "{fact}: {s}");
    }
    let quiet = with(json!({"tools": ["gitlab.list_issues"], "schedule": null, "notify": []}));
    let out = call(&e, "automation.create", &quiet);
    let s = out["summary"].as_str().unwrap();
    assert!(!s.contains("mail or calendar"), "{s}");
    assert!(
        s.contains("Only when you run it") && s.contains("Slack (default)"),
        "{s}"
    );
    assert!(s.contains("$1.00 per run") && !s.contains("a week"), "{s}");
}

#[test]
fn codex_and_other_clis_are_described_honestly() {
    let d = tempfile::tempdir().unwrap();
    let e = env(&d);
    let summary = |cli: &str| {
        std::fs::write(
            d.path().join("home/ai_cli.json"),
            json!({"cli": cli}).to_string(),
        )
        .unwrap();
        call(&e, "automation.create", &args())["summary"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let s = summary("codex");
    assert!(
        s.contains("10 minutes per run") && s.contains("$1.00 per run on Claude"),
        "{s}"
    );
    assert!(summary("kimi").contains("Runs on Claude"));
    assert!(!summary("claude").contains("Runs on"));
}

#[test]
fn a_bad_draft_is_refused_before_a_card() {
    let d = tempfile::tempdir().unwrap();
    let e = env(&d);
    for (bad, why) in [
        (json!({"tools": ["gitlab.comment"]}), "gitlab.comment"),
        (json!({"tools": ["github.read_pr"]}), "github"),
        (json!({"notify": ["gl"]}), "gl"),
        (json!({"notify": ["nobody"]}), "nobody"),
        (
            json!({"schedule": {"frequency": "daily", "hour": 9, "minute": 0, "precheck": "rm x"}}),
            "precheck",
        ),
        (json!({"schedule": {"frequency": "yearly"}}), "yearly"),
        (json!({"budget_usd": 50}), "limit"),
        (json!({"instructions": " "}), "instructions"),
    ] {
        let out = call(&e, "automation.create", &with(bad));
        assert!(
            out["error"].as_str().is_some_and(|m| m.contains(why)),
            "{why}: {out}"
        );
    }
    assert!(pending::created_since(&e.repo_root, SESSION, 0.0).is_empty());
}

#[test]
fn update_shows_old_and_new_and_keeps_on_off() {
    let d = tempfile::tempdir().unwrap();
    let e = env(&d);
    let name = made(&e)["name"].clone();
    crate::loops_config::set_enabled(name.as_str().unwrap(), false, &store(&e).config, None)
        .unwrap();
    let change = json!({"name": name, "budget_usd": 2, "schedule": {"frequency": "daily", "hour": 8, "minute": 30}});
    let out = call(&e, "automation.update", &change);
    let s = out["summary"].as_str().unwrap();
    assert!(
        s.contains("Weekdays at 09:00 \u{2192} Daily at 08:30"),
        "{s}"
    );
    assert!(
        s.contains("$1.00 per run, up to $5.00 a week \u{2192} $2.00 per run"),
        "{s}"
    );
    assert!(!s.contains("GitLab"), "unchanged facts are left out: {s}");
    approve(&e, &out);
    let entry = store(&e).get(name.as_str().unwrap()).unwrap();
    assert_eq!(entry["enabled"], false);
    assert_eq!(entry["custom"]["budget_usd"], 2.0);
    assert_eq!(
        entry["custom"]["instructions"],
        args()["instructions"],
        "what was not named stays"
    );
    // Clearing the schedule is said with "none"; saying nothing keeps it.
    let out = call(
        &e,
        "automation.update",
        &json!({"name": name, "schedule": "none"}),
    );
    approve(&e, &out);
    assert!(store(&e)
        .get(name.as_str().unwrap())
        .unwrap()
        .get("schedule")
        .is_none());
}

#[test]
fn update_after_delete_says_it_is_gone() {
    let d = tempfile::tempdir().unwrap();
    let e = env(&d);
    let name = made(&e)["name"].clone();
    let out = call(
        &e,
        "automation.update",
        &json!({"name": name, "budget_usd": 2}),
    );
    std::fs::write(store(&e).config, "[]").unwrap();
    assert!(approve(&e, &out)["error"]
        .as_str()
        .unwrap()
        .contains("deleted"));
    let again = call(
        &e,
        "automation.update",
        &json!({"name": name, "budget_usd": 2}),
    );
    assert!(again["error"].as_str().unwrap().contains("deleted"));
    let builtin = call(
        &e,
        "automation.update",
        &json!({"name": "issue-loop", "budget_usd": 2}),
    );
    assert!(builtin.get("error").is_some(), "{builtin}");
}

#[test]
fn slack_chat_is_sent_to_the_form() {
    let d = tempfile::tempdir().unwrap();
    let mut e = env(&d);
    e.from_slack = true;
    for (tool, args) in [
        (CREATE, args()),
        (UPDATE, json!({"name": "custom-x", "budget_usd": 2})),
    ] {
        let out = call(&e, tool, &args);
        let m = out["error"].as_str().unwrap_or_default();
        assert!(
            m.contains("Automations") && m.contains("New automation"),
            "{tool}: {out}"
        );
    }
}

#[test]
fn list_gives_the_settings_and_where_results_can_go() {
    let d = tempfile::tempdir().unwrap();
    let e = env(&d);
    made(&e);
    let out = call(&e, "automation.list", &json!({}));
    let r = &out["result"];
    assert_eq!(r["automations"][0]["name"], "custom-stale-issues", "{out}");
    assert_eq!(r["automations"][0]["enabled"], true);
    assert_eq!(r["automations"][0]["budget_usd"], 1.0);
    assert_eq!(r["notify_targets"][0]["id"], "my-dm");
    assert_eq!(r["notify_targets"].as_array().unwrap().len(), 1);
}

#[test]
fn a_changed_limit_shows_with_codex_too() {
    let old = Draft {
        label: "A".into(),
        description: String::new(),
        instructions: "x".into(),
        schedule: None,
        tools: vec!["web.search".into()],
        notify: Vec::new(),
        budget_usd: 1.0,
        bot: None,
    };
    let mut new = old.clone();
    new.budget_usd = 10.0;
    let text = describe::facts(&new, Some(&old), &[], "codex", &describe::english).text();
    assert!(text.contains("$1.00") && text.contains("$10.00"), "{text}");
}

#[test]
fn a_late_start_limit_the_card_cannot_show_is_refused() {
    let args = json!({"label": "A", "instructions": "x", "tools": ["web.search"],
        "schedule": {"frequency": "daily", "hour": 9, "minute": 0, "max_late_minutes": 120}});
    let d = tempfile::tempdir().unwrap();
    let e = env(&d);
    assert!(drafts(&e, CREATE, args.as_object().unwrap())
        .unwrap_err()
        .contains("max_late_minutes"));
}
