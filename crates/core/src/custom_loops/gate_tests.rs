use super::*;
use crate::chat_tools::testutil::{account, env_with, Fake};
use crate::custom_loops::{create, Draft, Store};
use std::cell::RefCell;
use std::sync::Arc;

const RUN: &str = "run_20261228_090000";

fn entry(tools: &[&str]) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("loops.json");
    std::fs::write(&config, "[]").unwrap();
    let store = Store::at(config, Some(dir.path().join("none.json")));
    let draft = Draft {
        label: "Brief".into(),
        description: String::new(),
        instructions: "x".into(),
        schedule: None,
        tools: vec!["web.search".into()],
        notify: vec![],
        budget_usd: 2.0,
        bot: None,
    };
    let name = create(&store, &draft, false, chrono::NaiveDateTime::default()).unwrap();
    let mut e = store.get(&name).unwrap();
    // Straight into the entry, like a hand-edited file.
    e["custom"]["tools"] = json!(tools);
    e
}

struct Fx {
    dir: tempfile::TempDir,
    env: Env,
    entry: Value,
    searches: RefCell<Vec<f64>>,
}

fn fx(tools: &[&str]) -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let mut fake = Fake::new(account("x", "gitlab"));
    fake.search = Some(Arc::new(|_, _| Ok(vec![])));
    fake.list_events = Some(Arc::new(|_, _, _| Ok(vec![])));
    fake.api = Some(Arc::new(|_, _, _| Ok(json!([]))));
    let accounts = vec![
        account("m", "mailbox"),
        account("c", "google_calendar"),
        account("g", "gitlab"),
    ];
    let (env, _) = env_with(dir.path(), accounts, &fake);
    Fx {
        dir,
        env,
        entry: entry(tools),
        searches: RefCell::default(),
    }
}

impl Fx {
    fn call(&self, tool: &str, args: Value) -> Value {
        call(
            &self.env,
            &self.entry,
            RUN,
            tool,
            &args.to_string(),
            &|_, cap| {
                self.searches.borrow_mut().push(cap);
                Ok((json!({"answer": "found"}), Some(0.02)))
            },
            None,
        )
    }
    fn mail(&self) -> Value {
        self.call("mail.search", json!({"query": "invoice"}))
    }
    fn web(&self) -> Value {
        self.call("web.search", json!({"query": "rust"}))
    }
}

fn error(v: &Value) -> &str {
    v["error"]
        .as_str()
        .unwrap_or_else(|| panic!("no error in {v}"))
}

#[test]
fn a_write_tool_is_refused_even_when_listed_and_auto_approved() {
    let f = fx(&["mail.send", "gitlab.comment"]);
    crate::chat_tools::settings::save(&f.env, ["mail.send", "gitlab.comment"]).unwrap();
    for tool in ["mail.send", "gitlab.comment"] {
        assert!(error(&f.call(tool, json!({}))).contains("not available"));
    }
}

#[test]
fn a_tool_outside_the_entry_is_refused() {
    let f = fx(&["web.search"]);
    assert!(error(&f.mail()).contains("not available"));
    assert!(error(&f.call("daemon-enable", json!({}))).contains("not available"));
}

#[test]
fn every_listed_tool_only_reads() {
    for name in crate::custom_loops::READ_TOOLS {
        assert_eq!(
            crate::chat_tools::tool_mode(name),
            Some(Mode::Read),
            "{name}"
        );
    }
}

#[test]
fn search_is_refused_after_any_private_read() {
    let all = [
        "web.search",
        "mail.search",
        "calendar.list_events",
        "gitlab.list_issues",
    ];
    for (tool, args) in [
        ("mail.search", json!({"query": "x"})),
        ("calendar.list_events", json!({})),
        ("gitlab.list_issues", json!({"project": "g/p"})),
    ] {
        let f = fx(&all);
        assert!(f.web().get("error").is_none());
        f.call(tool, args);
        assert!(error(&f.web()).contains("before"), "{tool}");
        assert_eq!(f.searches.borrow().len(), 1);
        assert!(read_usage(&f.env.repo_root, f.entry["name"].as_str().unwrap(), RUN).private);
    }
}

#[test]
fn search_then_mail_works() {
    let f = fx(&["web.search", "mail.search"]);
    assert_eq!(f.web()["result"]["answer"], "found");
    assert!(f.mail().get("error").is_none(), "{}", f.mail());
}

#[test]
fn the_private_mark_is_written_before_the_read_runs() {
    let f = fx(&["web.search", "mail.search"]);
    let (root, name) = (
        f.env.repo_root.clone(),
        f.entry["name"].as_str().unwrap().to_string(),
    );
    let seen = Arc::new(std::sync::Mutex::new(None));
    let mut fake = Fake::new(account("m", "mailbox"));
    let out = seen.clone();
    fake.search = Some(Arc::new(move |_, _| {
        *out.lock().unwrap() = Some(read_usage(&root, &name, RUN).private);
        Ok(vec![])
    }));
    let (env, _) = env_with(f.dir.path(), vec![account("m", "mailbox")], &fake);
    let r = call(
        &env,
        &f.entry,
        RUN,
        "mail.search",
        r#"{"query":"x"}"#,
        &|_, _| unreachable!(),
        None,
    );
    assert!(r.get("error").is_none(), "{r}");
    assert_eq!(*seen.lock().unwrap(), Some(true));
}

#[test]
fn five_searches_each_get_a_tenth_and_the_sixth_is_refused() {
    let f = fx(&["web.search"]);
    for _ in 0..5 {
        assert!(f.web().get("error").is_none());
    }
    assert!(error(&f.web()).contains('5'));
    assert_eq!(*f.searches.borrow(), vec![0.2; 5]);
    let used = read_usage(&f.env.repo_root, f.entry["name"].as_str().unwrap(), RUN);
    assert_eq!(used.searches, 5);
    assert!((used.search_cost_usd - 0.1).abs() < 1e-9);
}

#[test]
fn an_unknown_or_failed_search_cost_counts_as_the_full_cap() {
    let f = fx(&["web.search"]);
    call(
        &f.env,
        &f.entry,
        RUN,
        "web.search",
        r#"{"query":"x"}"#,
        &|_, _| Ok((json!({}), None)),
        None,
    );
    call(
        &f.env,
        &f.entry,
        RUN,
        "web.search",
        r#"{"query":"x"}"#,
        &|_, _| Err(ToolError::input("no")),
        None,
    );
    let used = read_usage(&f.env.repo_root, f.entry["name"].as_str().unwrap(), RUN);
    assert!((used.search_cost_usd - 0.4).abs() < 1e-9, "{used:?}");
}

#[test]
fn a_missing_or_strange_run_id_is_refused() {
    let f = fx(&["mail.search"]);
    for id in ["", "../../x", "run 1"] {
        let r = call(
            &f.env,
            &f.entry,
            id,
            "mail.search",
            "{}",
            &|_, _| unreachable!(),
            None,
        );
        assert!(error(&r).contains("run"), "{r}");
    }
}

#[test]
fn usage_is_per_run() {
    let f = fx(&["web.search", "mail.search"]);
    f.mail();
    let r = call(
        &f.env,
        &f.entry,
        "run_2",
        "web.search",
        r#"{"query":"x"}"#,
        &|_, _| Ok((json!({}), None)),
        None,
    );
    assert!(r.get("error").is_none());
}
