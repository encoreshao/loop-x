use super::*;
use crate::inbox_config::default_categories;
use crate::mail_provider::MessageRow;
use chrono::{FixedOffset, TimeZone};
use serde_json::json;
use std::collections::HashMap;
use tempfile::{tempdir, TempDir};

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 9, 27, 9, 0, 0).unwrap()
}

fn inbox() -> Value {
    json!({"name": "w", "label": "Work", "provider": "gmail", "account": "me@example.com", "enabled": true,
           "urgent_brief": "", "vip_senders": [], "exclude_senders": [], "categories": null, "slack_bundle": null})
}

fn config() -> Value {
    json!({"default_categories": default_categories(), "inboxes": [inbox()]})
}

fn m(i: u32, minute: u32) -> MailMessage {
    MailMessage {
        id: format!("m{i}"),
        thread_id: format!("t{i}"),
        from: "Alice <alice@x.com>".into(),
        to: "me@example.com".into(),
        subject: format!("Subject {i}"),
        date: format!("2026-09-27T08:{minute:02}:00+00:00"),
        body_text: format!("PRIVATE BODY {i}"),
        ..Default::default()
    }
}

type FetchArgs = (DateTime<FixedOffset>, HashSet<String>, Vec<String>, usize);

#[derive(Default)]
struct Log {
    labelled: Vec<(String, String)>,
    drafts: Vec<(String, String)>,
    fetch_args: Option<FetchArgs>,
}

struct Fake {
    messages: Vec<MailMessage>,
    address: String,
    fail_label_on: Option<String>,
    label_error: MailError,
    fail_draft_on: Option<String>,
    draft_error: MailError,
    ensure_labels_error: Option<MailError>,
    fetch_error: Option<MailError>,
    log: Arc<Mutex<Log>>,
}

impl Fake {
    fn new(messages: Vec<MailMessage>) -> (Self, Arc<Mutex<Log>>) {
        let log: Arc<Mutex<Log>> = Arc::default();
        let http500 = MailError::Http(crate::mail_http::MailHttpError {
            status: Some(500),
            body: String::new(),
            url: "http://x/y".into(),
        });
        (
            Self {
                messages,
                address: "me@example.com".into(),
                fail_label_on: None,
                label_error: http500.clone(),
                fail_draft_on: None,
                draft_error: http500,
                ensure_labels_error: None,
                fetch_error: None,
                log: log.clone(),
            },
            log,
        )
    }
}

impl MailProvider for Fake {
    fn profile_address(&mut self) -> Result<String, MailError> {
        Ok(self.address.clone())
    }
    fn fetch_new(
        &mut self,
        since: DateTime<FixedOffset>,
        seen: &HashSet<String>,
        exclude: &[String],
        limit: usize,
    ) -> Result<Vec<MailMessage>, MailError> {
        self.log.lock().unwrap().fetch_args = Some((since, seen.clone(), exclude.to_vec(), limit));
        if let Some(e) = &self.fetch_error {
            return Err(e.clone());
        }
        Ok(self
            .messages
            .iter()
            .filter(|m| !seen.contains(&m.id))
            .take(limit)
            .cloned()
            .collect())
    }
    fn ensure_labels(&mut self, labels: &[String]) -> Result<HashMap<String, String>, MailError> {
        if let Some(e) = &self.ensure_labels_error {
            return Err(e.clone());
        }
        Ok(labels
            .iter()
            .map(|n| (n.clone(), format!("id-{n}")))
            .collect())
    }
    fn apply_label(&mut self, id: &str, label_id: &str) -> Result<(), MailError> {
        if self.fail_label_on.as_deref() == Some(id) {
            return Err(self.label_error.clone());
        }
        self.log
            .lock()
            .unwrap()
            .labelled
            .push((id.into(), label_id.into()));
        Ok(())
    }
    fn create_reply_draft(
        &mut self,
        message: &MailMessage,
        body: &str,
    ) -> Result<String, MailError> {
        if self.fail_draft_on.as_deref() == Some(message.id.as_str()) {
            return Err(self.draft_error.clone());
        }
        self.log
            .lock()
            .unwrap()
            .drafts
            .push((message.id.clone(), body.into()));
        Ok(format!("https://mail/{}", message.id))
    }
    fn search_recent(
        &mut self,
        _: &[String],
        _: i64,
        _: usize,
    ) -> Result<Vec<MessageRow>, MailError> {
        unreachable!()
    }
    fn search_messages(&mut self, _: &str, _: usize) -> Result<Vec<MessageRow>, MailError> {
        unreachable!()
    }
    fn read_message(&mut self, _: &str) -> Result<MailMessage, MailError> {
        unreachable!()
    }
}

fn decision(id: &str, cat: &str, draft: Option<&str>) -> Value {
    json!({"id": id, "category": cat, "reason": "because", "draft_body": draft})
}

fn replies(entries: Vec<Value>) -> Invoker {
    let text = Value::Array(entries).to_string();
    Arc::new(move |_, _| {
        Ok(AiOut {
            text: text.clone(),
            cost_usd: Some(0.01),
        })
    })
}

fn deps_for(provider: Fake, invoke: Invoker) -> Deps {
    let provider = Arc::new(Mutex::new(Some(provider)));
    Deps {
        token_fn: Arc::new(|_| Ok("tok".into())),
        provider_factory: Arc::new(move |_, _, _| {
            Ok(Box::new(
                provider
                    .lock()
                    .unwrap()
                    .take()
                    .expect("one provider per test"),
            ) as Box<dyn MailProvider>)
        }),
        invoke,
        cli_fn: Arc::new(|| "claude".into()),
        slack_post: Arc::new(|_, _, _| Ok(())),
        instructions: Some("INSTR".into()),
        max_cost_usd: Some(2.0),
        triage: None,
        outbox: None,
    }
}

fn run(deps: &Deps, state: &Path) -> Outcome {
    let env = TriageEnv {
        deps,
        state_dir: state,
        repo_root: Path::new("/nonexistent"),
        home: Path::new("/nonexistent"),
    };
    triage_inbox(&inbox(), &config(), now(), &env)
}

fn happy_decisions() -> Vec<Value> {
    vec![
        decision("m1", "urgent", Some("On it.")),
        decision("m2", "fyi", None),
    ]
}

// ------------------------------------------------------------- classify

const GOOD: &str = r#"[{"id": "m1", "category": "fyi", "reason": "r", "draft_body": null}]"#;

fn cats() -> Vec<Value> {
    default_categories().as_array().unwrap().clone()
}

#[test]
fn classify_retries_once_on_bad_json_then_succeeds() {
    let calls = Arc::new(Mutex::new(0));
    let c = calls.clone();
    let invoke: Invoker = Arc::new(move |_, _| {
        let mut n = c.lock().unwrap();
        *n += 1;
        Ok(AiOut {
            text: if *n == 1 {
                "not json".into()
            } else {
                GOOD.into()
            },
            cost_usd: Some(0.1),
        })
    });
    let (d, cost) = classify("p", &[m(1, 0)], &cats(), &invoke, Some(2.0)).unwrap();
    assert_eq!((d.len(), *calls.lock().unwrap()), (1, 2));
    assert!((cost.unwrap() - 0.2).abs() < 1e-9);
}

#[test]
fn classify_fails_after_two_bad_replies_with_the_last_error() {
    let invoke: Invoker = Arc::new(|_, _| {
        Ok(AiOut {
            text: "nope".into(),
            cost_usd: None,
        })
    });
    let e = classify("p", &[m(1, 0)], &cats(), &invoke, Some(2.0)).unwrap_err();
    assert_eq!(e, "no JSON array in the AI response");
}

#[test]
fn classify_retries_on_a_failed_call_and_names_the_class() {
    let calls = Arc::new(Mutex::new(0));
    let c = calls.clone();
    let invoke: Invoker = Arc::new(move |_, _| {
        let mut n = c.lock().unwrap();
        *n += 1;
        if *n == 1 {
            Err(AiFail::Timeout("timed out after 5s".into()))
        } else {
            Ok(AiOut {
                text: GOOD.into(),
                cost_usd: None,
            })
        }
    });
    let (_, cost) = classify("p", &[m(1, 0)], &cats(), &invoke, Some(2.0)).unwrap();
    assert_eq!((*calls.lock().unwrap(), cost), (2, None));
    let always: Invoker = Arc::new(|_, _| Err(AiFail::Exited("gemini exited 2".into())));
    assert_eq!(
        classify("p", &[m(1, 0)], &cats(), &always, Some(2.0)).unwrap_err(),
        "AI call failed: CalledProcessError: gemini exited 2"
    );
    let triage: Invoker = Arc::new(|_, _| Err(AiFail::Triage("x".into())));
    assert_eq!(
        classify("p", &[m(1, 0)], &cats(), &triage, Some(2.0)).unwrap_err(),
        "AI call failed: TriageFailed"
    );
}

#[test]
fn classify_caps_each_attempt_at_the_remaining_budget() {
    let caps = Arc::new(Mutex::new(Vec::new()));
    let c = caps.clone();
    let invoke: Invoker = Arc::new(move |_, cap| {
        c.lock().unwrap().push(cap);
        let n = c.lock().unwrap().len();
        Ok(AiOut {
            text: if n == 1 { "bad".into() } else { GOOD.into() },
            cost_usd: if n == 1 { Some(0.5) } else { None },
        })
    });
    classify("p", &[m(1, 0)], &cats(), &invoke, Some(2.0)).unwrap();
    assert_eq!(*caps.lock().unwrap(), vec![Some(2.0), Some(1.5)]);
    // An attempt with unknown cost is booked at its cap; the floor is 0.05.
    let caps = Arc::new(Mutex::new(Vec::new()));
    let c = caps.clone();
    let unknown: Invoker = Arc::new(move |_, cap| {
        c.lock().unwrap().push(cap);
        Err(AiFail::Timeout("timed out after 5s".into()))
    });
    let _ = classify("p", &[m(1, 0)], &cats(), &unknown, Some(2.0));
    assert_eq!(*caps.lock().unwrap(), vec![Some(2.0), Some(0.05)]);
    let none = Arc::new(Mutex::new(Vec::new()));
    let c = none.clone();
    let invoke: Invoker = Arc::new(move |_, cap| {
        c.lock().unwrap().push(cap);
        Ok(AiOut {
            text: GOOD.into(),
            cost_usd: None,
        })
    });
    classify("p", &[m(1, 0)], &cats(), &invoke, None).unwrap();
    assert_eq!(*none.lock().unwrap(), vec![None]);
}

// ---------------------------------------------------------------- triage

#[test]
fn happy_path_labels_drafts_and_records_seen() {
    let d = tempdir().unwrap();
    let (fake, log) = Fake::new(vec![m(1, 1), m(2, 2)]);
    let o = run(&deps_for(fake, replies(happy_decisions())), d.path());
    assert_eq!(o.status, "ok");
    assert_eq!(
        Value::Object(o.counts.clone()),
        json!({"urgent": 1, "fyi": 1})
    );
    assert_eq!(o.urgent.len(), 1);
    assert_eq!(o.urgent[0].draft_link.as_deref(), Some("https://mail/m1"));
    assert_eq!(o.drafts[0].body, "On it.");
    let log = log.lock().unwrap();
    assert_eq!(
        log.labelled,
        vec![
            ("m1".into(), "id-LoopX/Urgent".into()),
            ("m2".into(), "id-LoopX/FYI".into())
        ]
    );
    assert_eq!(log.drafts, vec![("m1".to_string(), "On it.".to_string())]);
    let state = inbox_seen::load("w", d.path());
    assert_eq!(state.seen.keys().collect::<Vec<_>>(), vec!["m1", "m2"]);
    assert_eq!(
        state.high_water.as_deref(),
        Some("2026-09-27T08:02:00+00:00")
    );
    assert_eq!(o.cost_usd, Some(0.01));
}

#[test]
fn codex_inboxes_are_processed_and_carry_the_safety_warning() {
    let d = tempdir().unwrap();
    let (fake, log) = Fake::new(vec![m(1, 1)]);
    let mut deps = deps_for(fake, replies(vec![decision("m1", "fyi", None)]));
    deps.cli_fn = Arc::new(|| "codex".into());
    let o = run(&deps, d.path());
    assert_eq!(o.status, "ok", "{:?}", o.error);
    assert!(log.lock().unwrap().fetch_args.is_some(), "mail was fetched");
    assert_eq!(
        o.ai_cli_warning.as_deref(),
        ai_cli_safety::warning("codex", CallSite::InboxTriage)
    );
    assert!(o.ai_cli_warning.unwrap().contains("~/.codex/sessions"));
}

#[test]
fn claude_inboxes_carry_no_warning() {
    let d = tempdir().unwrap();
    let (fake, _) = Fake::new(vec![m(1, 1)]);
    let o = run(
        &deps_for(fake, replies(vec![decision("m1", "fyi", None)])),
        d.path(),
    );
    assert_eq!(o.ai_cli_warning, None);
}

#[test]
fn a_quiet_run_makes_no_ai_call() {
    let d = tempdir().unwrap();
    let (fake, _) = Fake::new(vec![]);
    let invoke: Invoker = Arc::new(|_, _| panic!("no AI call expected"));
    let o = run(&deps_for(fake, invoke), d.path());
    assert_eq!(o.status, "quiet");
}

#[test]
fn the_cap_asks_for_one_extra_message_and_flags_overflow() {
    let d = tempdir().unwrap();
    let many: Vec<MailMessage> = (0..60).map(|i| m(i, i % 60)).collect();
    let (fake, log) = Fake::new(many);
    let decisions: Vec<Value> = (0..50)
        .map(|i| decision(&format!("m{i}"), "fyi", None))
        .collect();
    let o = run(&deps_for(fake, replies(decisions)), d.path());
    assert_eq!(o.status, "ok");
    assert!(o.overflow);
    assert_eq!(o.rows.len(), 50);
    assert_eq!(log.lock().unwrap().fetch_args.as_ref().unwrap().3, 51);
}

#[test]
fn an_account_mismatch_fails_before_fetching() {
    let d = tempdir().unwrap();
    let (mut fake, log) = Fake::new(vec![m(1, 1)]);
    fake.address = "other@example.com".into();
    let o = run(&deps_for(fake, replies(vec![])), d.path());
    assert_eq!(o.status, "failed");
    assert_eq!(
        o.error.as_deref(),
        Some("Signed in as other@example.com, expected me@example.com")
    );
    assert!(log.lock().unwrap().fetch_args.is_none());
}

#[test]
fn reauth_required_is_needs_reauth() {
    let d = tempdir().unwrap();
    let (fake, _) = Fake::new(vec![m(1, 1)]);
    let mut deps = deps_for(fake, replies(vec![]));
    deps.token_fn = Arc::new(|_| Err(MailError::Reauth("w is not connected".into())));
    let o = run(&deps, d.path());
    assert_eq!(
        (o.status.as_str(), o.error.as_deref()),
        ("needs_reauth", Some("w is not connected"))
    );
}

#[test]
fn auth_expired_while_fetching_is_needs_reauth() {
    let d = tempdir().unwrap();
    let (mut fake, _) = Fake::new(vec![m(1, 1)]);
    fake.fetch_error = Some(MailError::AuthExpired(crate::mail_http::MailHttpError {
        status: Some(401),
        body: String::new(),
        url: "http://h/p".into(),
    }));
    let o = run(&deps_for(fake, replies(vec![])), d.path());
    assert_eq!(o.status, "needs_reauth");
    assert_eq!(o.error.as_deref(), Some("HTTP 401 from h/p"));
}

#[test]
fn a_keychain_error_while_fetching_is_failed() {
    let d = tempdir().unwrap();
    let (fake, _) = Fake::new(vec![]);
    let mut deps = deps_for(fake, replies(vec![]));
    deps.token_fn = Arc::new(|_| Err(MailError::Keychain("locked".into())));
    let o = run(&deps, d.path());
    assert_eq!(
        (o.status.as_str(), o.error.as_deref()),
        ("failed", Some("locked"))
    );
}

#[test]
fn bad_ai_output_applies_nothing_and_records_nothing() {
    let d = tempdir().unwrap();
    let (fake, log) = Fake::new(vec![m(1, 1)]);
    let invoke: Invoker = Arc::new(|_, _| {
        Ok(AiOut {
            text: "garbage".into(),
            cost_usd: None,
        })
    });
    let o = run(&deps_for(fake, invoke), d.path());
    assert_eq!(o.status, "failed");
    assert!(o.error.unwrap().starts_with("AI triage failed:"));
    assert!(log.lock().unwrap().labelled.is_empty());
    assert!(inbox_seen::load("w", d.path()).seen.is_empty());
}

#[test]
fn a_partial_label_failure_records_only_the_labelled() {
    let d = tempdir().unwrap();
    let (mut fake, log) = Fake::new(vec![m(1, 1), m(2, 2)]);
    fake.fail_label_on = Some("m2".into());
    let o = run(&deps_for(fake, replies(happy_decisions())), d.path());
    assert_eq!(o.status, "failed");
    assert!(o
        .error
        .as_deref()
        .unwrap()
        .starts_with("Labelling stopped after 1 of 2:"));
    assert_eq!(log.lock().unwrap().labelled.len(), 1);
    assert_eq!(
        inbox_seen::load("w", d.path())
            .seen
            .keys()
            .collect::<Vec<_>>(),
        vec!["m1"]
    );
    assert_eq!(o.cost_usd, Some(0.01));
}

#[test]
fn a_draft_failure_keeps_the_label_and_is_reported() {
    let d = tempdir().unwrap();
    let (mut fake, _) = Fake::new(vec![m(1, 1), m(2, 2)]);
    fake.fail_draft_on = Some("m1".into());
    let o = run(&deps_for(fake, replies(happy_decisions())), d.path());
    assert_eq!(o.status, "ok");
    assert_eq!(o.urgent[0].draft_link, None);
    assert!(o.urgent[0].draft_failed && !o.urgent[0].needs_manual_reply);
    assert!(o.drafts.is_empty(), "a failed draft is not listed");
    assert_eq!(inbox_seen::load("w", d.path()).seen.len(), 2);
}

#[test]
fn a_keychain_error_while_labelling_records_the_labelled_and_fails() {
    let d = tempdir().unwrap();
    let (mut fake, _) = Fake::new(vec![m(1, 1), m(2, 2)]);
    (fake.fail_label_on, fake.label_error) =
        (Some("m2".into()), MailError::Keychain("locked".into()));
    let o = run(&deps_for(fake, replies(happy_decisions())), d.path());
    assert_eq!(o.status, "failed");
    assert_eq!(
        o.error.as_deref(),
        Some("Labelling stopped after 1 of 2: locked")
    );
    assert_eq!(
        inbox_seen::load("w", d.path())
            .seen
            .keys()
            .collect::<Vec<_>>(),
        vec!["m1"]
    );
}

#[test]
fn a_keychain_error_during_a_draft_is_draft_failed() {
    let d = tempdir().unwrap();
    let (mut fake, _) = Fake::new(vec![m(1, 1), m(2, 2)]);
    (fake.fail_draft_on, fake.draft_error) =
        (Some("m1".into()), MailError::Keychain("locked".into()));
    let o = run(&deps_for(fake, replies(happy_decisions())), d.path());
    assert_eq!(o.status, "ok");
    assert!(o.urgent[0].draft_failed);
}

#[test]
fn an_unexpected_draft_error_is_contained_and_remaining_drafts_still_run() {
    let d = tempdir().unwrap();
    let (mut fake, log) = Fake::new(vec![m(1, 1), m(2, 2)]);
    (fake.fail_draft_on, fake.draft_error) =
        (Some("m1".into()), MailError::Other("bad header".into()));
    let decisions = vec![
        decision("m1", "urgent", Some("a")),
        decision("m2", "urgent", Some("b")),
    ];
    let o = run(&deps_for(fake, replies(decisions)), d.path());
    assert_eq!(o.status, "ok");
    assert_eq!(o.urgent.len(), 2);
    assert!(o.urgent[0].draft_failed);
    assert_eq!(o.urgent[1].draft_link.as_deref(), Some("https://mail/m2"));
    assert_eq!(log.lock().unwrap().drafts.len(), 1);
}

#[test]
fn auth_expired_while_labelling_is_needs_reauth_and_records_the_labelled() {
    let d = tempdir().unwrap();
    let (mut fake, _) = Fake::new(vec![m(1, 1), m(2, 2)]);
    fake.fail_label_on = Some("m2".into());
    fake.label_error = MailError::AuthExpired(crate::mail_http::MailHttpError {
        status: Some(401),
        body: String::new(),
        url: "http://h/p".into(),
    });
    let o = run(&deps_for(fake, replies(happy_decisions())), d.path());
    assert_eq!(o.status, "needs_reauth");
    assert_eq!(
        inbox_seen::load("w", d.path())
            .seen
            .keys()
            .collect::<Vec<_>>(),
        vec!["m1"]
    );
}

#[test]
fn an_ensure_labels_failure_applies_and_records_nothing() {
    let d = tempdir().unwrap();
    let (mut fake, log) = Fake::new(vec![m(1, 1), m(2, 2)]);
    fake.ensure_labels_error = Some(MailError::Other("boom".into()));
    let o = run(&deps_for(fake, replies(happy_decisions())), d.path());
    assert_eq!(o.status, "failed");
    assert!(o
        .error
        .unwrap()
        .starts_with("Labelling stopped after 0 of 2"));
    assert!(log.lock().unwrap().labelled.is_empty());
    assert!(inbox_seen::load("w", d.path()).seen.is_empty());
}

#[test]
fn a_vip_sender_is_forced_urgent_and_needs_a_manual_reply() {
    let d = tempdir().unwrap();
    let mut one = m(1, 1);
    one.from = "Boss <boss@vip.com>".into();
    let (fake, _) = Fake::new(vec![one]);
    let mut vip = inbox();
    vip["vip_senders"] = json!(["@vip.com"]);
    let deps = deps_for(fake, replies(vec![decision("m1", "fyi", None)]));
    let env = TriageEnv {
        deps: &deps,
        state_dir: d.path(),
        repo_root: Path::new("/x"),
        home: Path::new("/x"),
    };
    let o = triage_inbox(&vip, &config(), now(), &env);
    assert_eq!(o.rows[0].category, "urgent");
    assert!(o.urgent[0].needs_manual_reply);
    assert!(o.rows[0].reason.starts_with("VIP sender"));
}

#[test]
fn seen_ids_and_since_are_passed_to_the_provider() {
    let d = tempdir().unwrap();
    inbox_seen::record(
        "w",
        &[("old".into(), "2026-09-27T05:00:00+00:00".into())],
        now(),
        d.path(),
    )
    .unwrap();
    let (fake, log) = Fake::new(vec![]);
    let mut ib = inbox();
    ib["exclude_senders"] = json!(["@spam.com"]);
    let deps = deps_for(fake, replies(vec![]));
    let env = TriageEnv {
        deps: &deps,
        state_dir: d.path(),
        repo_root: Path::new("/x"),
        home: Path::new("/x"),
    };
    triage_inbox(&ib, &config(), now(), &env);
    let args = log.lock().unwrap().fetch_args.clone().unwrap();
    assert_eq!(
        args.0,
        Utc.with_ymd_and_hms(2026, 9, 27, 5, 0, 0)
            .unwrap()
            .fixed_offset()
    );
    assert_eq!(args.1, HashSet::from(["old".to_string()]));
    assert_eq!(args.2, vec!["@spam.com"]);
}

#[test]
fn excluded_senders_are_dropped_after_the_provider_too() {
    let d = tempdir().unwrap();
    let mut bot = m(2, 2);
    bot.from = "Bot <bot@spam.com>".into();
    let (fake, _) = Fake::new(vec![m(1, 1), bot]);
    let mut ib = inbox();
    ib["exclude_senders"] = json!(["@spam.com"]);
    let deps = deps_for(fake, replies(vec![decision("m1", "fyi", None)]));
    let env = TriageEnv {
        deps: &deps,
        state_dir: d.path(),
        repo_root: Path::new("/x"),
        home: Path::new("/x"),
    };
    let o = triage_inbox(&ib, &config(), now(), &env);
    assert_eq!(o.rows.len(), 1);
}

#[test]
fn outcome_rows_never_contain_body_text() {
    let d = tempdir().unwrap();
    let (fake, _) = Fake::new(vec![m(1, 1), m(2, 2)]);
    let o = run(&deps_for(fake, replies(happy_decisions())), d.path());
    let dump = format!("{:?}", (&o.rows, &o.urgent, &o.counts));
    assert!(!dump.contains("PRIVATE BODY"));
}

#[test]
fn the_prompt_carries_instructions_and_the_messages() {
    let d = tempdir().unwrap();
    let (fake, _) = Fake::new(vec![m(1, 1)]);
    let seen = Arc::new(Mutex::new(String::new()));
    let s = seen.clone();
    let invoke: Invoker = Arc::new(move |prompt, _| {
        *s.lock().unwrap() = prompt.to_string();
        Ok(AiOut {
            text: GOOD.into(),
            cost_usd: None,
        })
    });
    run(&deps_for(fake, invoke), d.path());
    let prompt = seen.lock().unwrap().clone();
    assert!(prompt.starts_with("INSTR\n\n## Input") && prompt.contains("PRIVATE BODY 1"));
}

#[test]
fn missing_instructions_fail_the_inbox() {
    let d = tempdir().unwrap();
    let (fake, _) = Fake::new(vec![m(1, 1)]);
    let mut deps = deps_for(fake, replies(vec![]));
    deps.instructions = None;
    let o = run(&deps, d.path());
    assert_eq!(o.status, "failed");
    assert!(o.error.unwrap().contains("inbox-triage.md"));
}

#[test]
fn compose_adds_custom_instructions_on_top() {
    let root = tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("instructions/loopx")).unwrap();
    std::fs::write(
        root.path().join("instructions/loopx/inbox-triage.md"),
        "BUILT-IN\n",
    )
    .unwrap();
    let home = tempdir().unwrap();
    assert_eq!(
        compose_instructions(root.path(), home.path()).unwrap(),
        "BUILT-IN\n"
    );
    std::fs::write(home.path().join("instructions.md"), " global \n").unwrap();
    std::fs::create_dir_all(home.path().join("instructions")).unwrap();
    std::fs::write(home.path().join("instructions/inbox-triage.md"), "per loop").unwrap();
    let text = compose_instructions(root.path(), home.path()).unwrap();
    assert!(text.starts_with("BUILT-IN\n\n## Custom instructions\n\n"));
    assert!(text.ends_with("global\n\nper loop\n"));
}

// ------------------------------------------------- history / digest / drafts

fn outcome_ok() -> Outcome {
    let mut o = Outcome::new(&inbox(), "ok", None);
    o.counts = json!({"urgent": 1, "action": 2, "fyi": 3})
        .as_object()
        .unwrap()
        .clone();
    o.urgent = vec![UrgentItem {
        from: "Alice <a@x.com>".into(),
        subject: "Prod | down".into(),
        summary: "Database outage since 08:00, customers affected".into(),
        draft_link: Some("https://mail/m1".into()),
        needs_manual_reply: false,
        draft_failed: false,
    }];
    o.rows = vec![Row {
        date: "2026-09-27T08:00:00+00:00".into(),
        thread_id: "t1".into(),
        from: "Alice <a@x.com>".into(),
        subject: "Prod | down".into(),
        category: "urgent".into(),
        reason: "outage".into(),
        summary: "Database outage since 08:00, customers affected".into(),
        draft_link: Some("https://mail/m1".into()),
        ..Row::default()
    }];
    o.cost_usd = Some(0.01);
    o
}

#[test]
fn history_appends_sections_and_escapes_pipes() {
    let d = tempdir().unwrap();
    let path = write_history(&outcome_ok(), now(), d.path()).unwrap();
    write_history(&outcome_ok(), now() + chrono::Duration::hours(4), d.path()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(path.file_name().unwrap(), "2026-09-27-w.md");
    assert_eq!(text.matches("## Run ").count(), 2);
    assert!(text.starts_with("# Work - 2026-09-27\n"));
    assert_eq!(text.matches("# Work - ").count(), 1);
    assert!(text.contains("Prod \\| down") && text.contains("[draft](https://mail/m1)"));
    assert!(text.contains("| 08:00 | Alice \\<a@x.com\\> |"));
}

#[test]
fn history_notes_quiet_runs_and_errors() {
    let d = tempdir().unwrap();
    let quiet = Outcome::new(&inbox(), "quiet", None);
    let p = write_history(&quiet, now(), d.path()).unwrap();
    assert!(std::fs::read_to_string(&p)
        .unwrap()
        .contains("\nNo new mail.\n"));
    let failed = Outcome::failed(&inbox(), "boom [x](http://evil)");
    let p = write_history(&failed, now(), d.path()).unwrap();
    assert!(
        std::fs::read_to_string(&p)
            .unwrap()
            .contains("boom \\[x\\]\\(http\\://evil)")
            || std::fs::read_to_string(&p)
                .unwrap()
                .contains("boom \\[x\\](http\\://evil)")
    );
}

#[test]
fn digest_covers_every_status() {
    let quiet = Outcome {
        label: "Quiet".into(),
        status: "quiet".into(),
        counts: Map::new(),
        urgent: vec![],
        rows: vec![],
        ..outcome_ok()
    };
    let reauth = Outcome {
        label: "Home".into(),
        status: "needs_reauth".into(),
        error: Some("expired".into()),
        urgent: vec![],
        rows: vec![],
        ..outcome_ok()
    };
    let failed = Outcome {
        label: "Side".into(),
        status: "failed".into(),
        error: Some("AI triage failed: x".into()),
        urgent: vec![],
        rows: vec![],
        overflow: true,
        ..outcome_ok()
    };
    let ok = outcome_ok();
    let report = digest_report(&[&ok, &quiet, &reauth, &failed], now());
    let status = report.status.as_ref().unwrap();
    assert_eq!(status.state, slack_report::State::Failed);
    assert!(
        status.text.starts_with("Checked 4 inboxes at "),
        "{}",
        status.text
    );
    let text = slack_report::plain_text(&report);
    assert!(text.starts_with("*Inbox Triage* :x: "), "{text}");
    assert!(!text.contains("new emails:"), "no counts line: {text}");
    assert!(!text.contains("By inbox"), "no counts table: {text}");
    assert!(text.contains("Suggested to-dos (1)"), "{text}");
    assert!(
        text.contains(
            "\u{2022} *Reply to Alice (Work)* \u{2014} Alice: Prod | down: Database outage since 08:00, customers affected <https://mail/m1|Open draft>"
        ),
        "{text}"
    );
    assert!(
        text.contains(":zap: *3 things need your attention*"),
        "{text}"
    );
    assert!(
        text.contains(
            "*Home* \u{2014} the sign-in expired - reconnect it on the Inbox Triage page in LoopX"
        ),
        "{text}"
    );
    assert!(
        text.contains("*Side* \u{2014} couldn't check this inbox - AI triage failed: x"),
        "{text}"
    );
    assert!(
        text.contains(
            "*Side* \u{2014} more than 50 new emails - the rest will be handled on the next run"
        ),
        "{text}"
    );
}

#[test]
fn digest_manual_reply_and_overflow() {
    let mut o = outcome_ok();
    o.urgent[0].draft_link = None;
    o.rows[0].draft_link = None;
    o.urgent[0].needs_manual_reply = true;
    o.overflow = true;
    let text = slack_report::plain_text(&digest_report(&[&o], now()));
    assert!(
        text.contains("customers affected (reply needed)")
            && text.contains("more than 50 new emails"),
        "{text}"
    );
    o.urgent[0].draft_failed = true;
    assert!(slack_report::plain_text(&digest_report(&[&o], now()))
        .contains("couldn't write a draft - please reply yourself"));
}

fn brief_row(from: &str, cat: &str, summary: &str, reason: &str) -> Row {
    Row {
        date: "2026-09-27T08:00:00+00:00".into(),
        thread_id: String::new(),
        from: from.into(),
        subject: "Quote".into(),
        category: cat.into(),
        reason: reason.into(),
        summary: summary.into(),
        ..Row::default()
    }
}

fn thread_row(
    from: &str,
    thread: &str,
    date: &str,
    cat: &str,
    subject: &str,
    summary: &str,
) -> Row {
    Row {
        date: date.into(),
        thread_id: thread.into(),
        subject: subject.into(),
        ..brief_row(from, cat, summary, "r")
    }
}

#[test]
fn the_brief_lists_to_dos_first_then_topics_human_before_automated() {
    let mut o = outcome_ok();
    o.urgent.clear();
    o.rows = vec![
        brief_row("Bob <b@x.com>", "newsletters", "Pricing newsletter", "bulk"),
        brief_row("Carol <c@x.com>", "action", "", "asks a question"),
        brief_row("Eve <e@x.com>", "fyi", "Team offsite moved", "r"),
        brief_row(
            "CI <ci@x.com>",
            "notifications",
            "Build failed on main",
            "r",
        ),
        brief_row(
            "Dan <d@x.com>",
            "action",
            "Wants the contract signed by Friday",
            "r",
        ),
        brief_row("Fay <f@x.com>", "fyi", "Office closed Monday", "r"),
        brief_row("Gus <g@x.com>", "fyi", "Shares the Q3 numbers", "r"),
    ];
    o.rows[2].draft_link = Some("https://mail/d1".into());
    o.rows[4].todo = "Sign the contract by Friday".into();
    o.rows[6].todo = "Review the Q3 numbers".into();
    let text = slack_report::plain_text(&digest_report(&[&o], now()));
    assert!(
        text.contains("You have 4 to-dos and 3 topics to catch up on."),
        "{text}"
    );
    let (todos, topics) = (
        text.find("*Suggested to-dos (4)*").unwrap(),
        text.find("*Topics to catch up on (3)*").unwrap(),
    );
    assert!(todos < topics, "{text}");
    let (todo_part, topic_part) = (&text[todos..topics], &text[topics..]);
    assert!(
        todo_part.contains(
            "*Reply to Eve* \u{2014} Eve: Quote: Team offsite moved <https://mail/d1|Open draft>"
        ),
        "a drafted reply is a to-do: {text}"
    );
    assert!(
        todo_part.contains("*Sign the contract by Friday* \u{2014} Dan: Quote: Wants the contract signed by Friday"),
        "{text}"
    );
    assert!(
        todo_part.contains("*Reply to Carol* \u{2014} Carol: Quote: asks a question"),
        "a missing summary falls back to the reason: {text}"
    );
    assert!(
        todo_part.contains("*Review the Q3 numbers*"),
        "an FYI the AI gave a to-do is one: {text}"
    );
    let (fay, bob, ci) = (
        topic_part.find("*Fay*").unwrap(),
        topic_part.find("*Bob*").unwrap(),
        topic_part.find("*CI*").unwrap(),
    );
    assert!(
        fay < bob && fay < ci,
        "people before automated mail: {text}"
    );
    assert!(
        !text.contains("b@x.com"),
        "addresses stay out of the brief: {text}"
    );
}

#[test]
fn urgent_mail_leads_the_to_dos() {
    let mut o = outcome_ok();
    o.rows.insert(
        0,
        brief_row("Dan <d@x.com>", "action", "Wants a quote", "r"),
    );
    let text = slack_report::plain_text(&digest_report(&[&o], now()));
    let (alice, dan) = (text.find("Alice").unwrap(), text.find("Dan").unwrap());
    assert!(alice < dan, "{text}");
    assert!(text.contains("Suggested to-dos (2)"), "{text}");
}

#[test]
fn a_thread_is_one_line_with_the_newest_summary() {
    let mut o = outcome_ok();
    o.urgent.clear();
    let subject = "Re: acme.web | Server reboot (#568)";
    let sam = "'Sam (@sam)' via Ops <g@x.com>";
    o.rows = vec![
        thread_row(
            sam,
            "t9",
            "2026-09-27T08:01:00+00:00",
            "notifications",
            subject,
            "Rebooted the gateway.",
        ),
        thread_row(
            sam,
            "t9",
            "2026-09-27T08:09:00+00:00",
            "notifications",
            subject,
            "Rebooted gateway, staging and production; done.",
        ),
        thread_row(
            sam,
            "t9",
            "2026-09-27T08:05:00+00:00",
            "notifications",
            subject,
            "Rebooted staging.",
        ),
        thread_row(
            "Lee Park <z@x.com>",
            "t7",
            "2026-09-27T07:00:00+00:00",
            "fyi",
            "Re: Remote work plan",
            "Shares the schedule.",
        ),
        thread_row(
            "Kim Ito <a@x.com>",
            "t7",
            "2026-09-27T07:10:00+00:00",
            "fyi",
            "Re: Remote work plan",
            "Approves the plan.",
        ),
        thread_row(
            "Ray Lin <b@x.com>",
            "t7",
            "2026-09-27T07:20:00+00:00",
            "fyi",
            "Re: Remote work plan",
            "Ray says thanks.",
        ),
    ];
    let text = slack_report::plain_text(&digest_report(&[&o], now()));
    assert!(
        text.contains("Nothing needs you - 2 topics to catch up on."),
        "{text}"
    );
    assert!(
        text.contains("*Sam* \u{2014} acme.web | Server reboot (#568) (3 emails): Rebooted gateway, staging and production; done."),
        "{text}"
    );
    assert!(
        text.contains(
            "*Lee Park, Kim Ito, Ray Lin* \u{2014} Remote work plan (3 emails): Ray says thanks."
        ),
        "{text}"
    );
    assert!(!text.contains("Ops <"), "{text}");
}

#[test]
fn threads_on_one_topic_become_one_summarized_line_with_gitlab_links() {
    let mut o = outcome_ok();
    o.urgent.clear();
    let issue = (
        "#1427".to_string(),
        "https://git.example.com/acme/web/-/issues/1427".to_string(),
    );
    let mr = (
        "!34".to_string(),
        "https://git.example.com/acme/scraper/-/merge_requests/34".to_string(),
    );
    let mut rows = vec![
        thread_row(
            "tiaki <t@x.com>",
            "a",
            "2026-09-27T07:00:00+00:00",
            "notifications",
            "web | #1427 Ingest (!1714)",
            "Marked draft.",
        ),
        thread_row(
            "tiaki <t@x.com>",
            "b",
            "2026-09-27T07:30:00+00:00",
            "notifications",
            "scraper | #1427 Scraper (!34)",
            "Marked ready.",
        ),
        thread_row(
            "LoopX <l@x.com>",
            "b",
            "2026-09-27T07:40:00+00:00",
            "notifications",
            "Re: scraper | #1427 Scraper (!34)",
            "Pre-review passed.",
        ),
        thread_row(
            "Kathy <k@x.com>",
            "c",
            "2026-09-27T06:00:00+00:00",
            "fyi",
            "Site rebuild",
            "Shares the sitemap.",
        ),
    ];
    for r in &mut rows[..3] {
        r.topic = "PitchHub ingestion #1427".into();
        r.refs = vec![issue.clone(), mr.clone()];
    }
    rows[0].topic = "pitchhub ingestion #1427 ".into();
    rows[2].topic_summary = "Paging fixed; MR !34 passed pre-review and is ready.".into();
    o.rows = rows;
    let text = slack_report::plain_text(&digest_report(&[&o], now()));
    assert!(text.contains("Topics to catch up on (2)"), "{text}");
    assert!(
        text.contains(
            "\u{2022} *PitchHub ingestion <https://git.example.com/acme/web/-/issues/1427|#1427>* \u{2014} \
             Paging fixed; MR <https://git.example.com/acme/scraper/-/merge_requests/34|!34> passed pre-review \
             and is ready. (3 emails from tiaki, LoopX)"
        ),
        "{text}"
    );
    assert!(
        text.contains("*Kathy* \u{2014} Site rebuild: Shares the sitemap."),
        "{text}"
    );
}

#[test]
fn a_thread_takes_its_most_pressing_category() {
    let mut o = outcome_ok();
    o.urgent.clear();
    o.rows = vec![
        thread_row(
            "Ann <a@x.com>",
            "t1",
            "2026-09-27T07:00:00+00:00",
            "fyi",
            "Plan",
            "Shares the plan.",
        ),
        thread_row(
            "Bo <b@x.com>",
            "t1",
            "2026-09-27T07:30:00+00:00",
            "action",
            "Re: Plan",
            "Asks you to sign off by Friday.",
        ),
    ];
    let text = slack_report::plain_text(&digest_report(&[&o], now()));
    assert!(
        text.contains("*Reply to Bo* \u{2014} Ann, Bo: Plan (2 emails)")
            && !text.contains("Topics"),
        "{text}"
    );
}

#[test]
fn gitlab_refs_link_exact_urls_on_trusted_hosts_and_only_confirmed_guesses() {
    let hosts = vec!["git.example.com".to_string()];
    let body = "See https://git.example.com/acme/scraper/-/merge_requests/34?tab=diffs and \
                https://git.example.com/acme/scraper/-/issues/9#note_1. Fake: https://evil.com/acme/web/-/issues/1427";
    let run = RunGitlab::scan(
        [
            "https://git.example.com/acme/web/-/merge_requests/1714",
            "https://git.example.com/acme/scraper/-/merge_requests/34",
            "https://git.example.com/acme/web/-/merge_requests/5 https://git.example.com/acme/scraper/-/merge_requests/5",
        ],
        &hosts,
    );
    let mut asked = Vec::new();
    let mut exists = |u: &str| {
        asked.push(u.to_string());
        u == "https://git.example.com/acme/web/-/issues/1427"
    };
    let refs = gitlab_refs(
        &["MR !34 for #9 and #1427 with !1714, not a#5, #12x, #77 or the ambiguous !5"],
        body,
        &hosts,
        &run,
        &mut exists,
    );
    let url = |p: &str| format!("https://git.example.com/acme/{p}");
    assert_eq!(
        refs,
        vec![
            ("!34".to_string(), url("scraper/-/merge_requests/34")),
            ("#9".to_string(), url("scraper/-/issues/9")),
            ("#1427".to_string(), url("web/-/issues/1427")),
            ("!1714".to_string(), url("web/-/merge_requests/1714")),
        ],
        "!1714 is linked by another email; #1427 is confirmed in another project; \
         #77 and !5 are confirmed nowhere"
    );
    assert_eq!(
        asked[0],
        url("scraper/-/issues/1427"),
        "the email's own project is tried first"
    );
    assert!(
        !asked.iter().any(|u| u.contains("1714")),
        "a URL from the run's mail beats asking GitLab: {asked:?}"
    );
    let mut never = |_: &str| -> bool { panic!("no project to try") };
    let evil = "https://evil.com/a/b/-/issues/1427";
    assert!(gitlab_refs(&["#1427"], evil, &hosts, &RunGitlab::default(), &mut never).is_empty());
}

#[test]
fn sender_names_drop_quotes_group_relays_and_handles() {
    assert_eq!(sender_name("'Sam (@sam)' via Ops <g@x.com>"), "Sam");
    assert_eq!(sender_name("\"Lee Park\" <z@x.com>"), "Lee Park");
    assert_eq!(
        sender_name("Jo K. on LinkedIn <n@x.com>"),
        "Jo K. on LinkedIn"
    );
    assert_eq!(sender_name("<a@x.com>"), "a@x.com");
}

#[test]
fn a_quiet_run_says_so_in_one_of_several_ways() {
    let q = Outcome::new(&inbox(), "quiet", None);
    let said = |at| digest_report(&[&q], at).summary.unwrap();
    let lines: Vec<String> = (0..5)
        .map(|m| said(now() + chrono::Duration::minutes(m)))
        .collect();
    assert!(
        lines.iter().all(|l| QUIET.contains(&l.as_str())),
        "{lines:?}"
    );
    assert_eq!(
        lines.iter().collect::<std::collections::HashSet<_>>().len(),
        5
    );
    assert_eq!(said(now()), said(now()), "a run's line is reproducible");
    let both = digest_report(&[&q, &q], now()).summary.unwrap();
    assert!(both.ends_with(" (all 2 inboxes)"), "{both}");
    let failed = Outcome::failed(&inbox(), "boom");
    assert_eq!(
        digest_report(&[&failed], now()).summary.as_deref(),
        Some("No new mail."),
        "a failed run doesn't claim all is well"
    );
}

#[test]
fn the_brief_is_saved_for_the_history_page() {
    let d = tempdir().unwrap();
    let path = d.path().join("briefs.json");
    let mut o = outcome_ok();
    o.rows.push(brief_row("Bob <b@x.com>", "fyi", "", "bulk"));
    save_brief(&o, &inbox(), now(), &path);
    save_brief(
        &Outcome::new(&inbox(), "quiet", None),
        &inbox(),
        now(),
        &path,
    );
    let saved: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved.len(), 1, "a quiet run saves nothing");
    assert_eq!(saved[0]["saved_at"], "2026-09-27T09:00:00+00:00");
    assert_eq!(saved[0]["inbox_label"], "Work");
    assert_eq!(saved[0]["entries"][0]["from"], "Alice");
    assert_eq!(
        saved[0]["entries"][0]["brief"],
        "Database outage since 08:00, customers affected"
    );
    assert_eq!(saved[0]["entries"][1]["brief"], "bulk");
}

#[test]
fn digest_escapes_untrusted_text_for_slack() {
    let mut o = outcome_ok();
    o.label = "<!channel> & co".into();
    o.rows[0].from = "<https://evil|Open>".into();
    o.rows[0].subject = "a>b".into();
    o.rows[0].summary = String::new();
    o.rows[0].reason = String::new();
    let text = slack_report::plain_text(&digest_report(&[&o], now()));
    assert!(text.contains("&lt;!channel&gt; &amp; co"), "{text}");
    assert!(text.contains(": a&gt;b"), "{text}");
    assert!(!text.contains("<!channel>") && !text.contains("<https://evil"));
    assert_eq!(slack_escape("<&>"), "&lt;&amp;&gt;");
}

#[test]
fn markdown_escape_neutralises_markup() {
    assert_eq!(md("a|b"), "a\\|b");
    assert_eq!(md("![p](http://x/y.png)"), "\\!\\[p\\](http\\://x/y.png)");
    assert_eq!(md("[t](https://e.com)"), "\\[t\\](https\\://e.com)");
    assert_eq!(md("- item"), "\\- item");
    assert_eq!(md("  + item"), "  \\+ item");
    assert_eq!(md("12. item"), "12\\. item");
    assert_eq!(md("a\nb\x00c\u{7f}d"), "a b c d");
    assert_eq!(
        md("`code` *b* _i_ # <x>"),
        "\\`code\\` \\*b\\* \\_i\\_ \\# \\<x\\>"
    );
    assert_eq!(md("-nospace"), "-nospace");
    assert_eq!(md(""), "");
}

type Posts = Arc<Mutex<Vec<(String, Option<Value>)>>>;

fn slack_config(dir: &Path, bundles: bool) -> PathBuf {
    let p = dir.join("slack.json");
    let mut cfg = json!({"webhook_url": "http://default"});
    if bundles {
        cfg["bundle_webhooks"] = json!({"team": "http://team"});
    }
    std::fs::write(&p, cfg.to_string()).unwrap();
    p
}

fn recording_post(posts: &Posts) -> SlackPost {
    let p = posts.clone();
    Arc::new(move |url, text, blocks| {
        p.lock()
            .unwrap()
            .push((format!("{url}|{text}"), blocks.cloned()));
        Ok(())
    })
}

#[test]
fn digests_are_grouped_by_bundle() {
    let d = tempdir().unwrap();
    let cfg = slack_config(d.path(), true);
    let posts: Posts = Arc::default();
    let a = outcome_ok();
    let b = Outcome {
        name: "b".into(),
        label: "B".into(),
        slack_bundle: Some("team".into()),
        ..outcome_ok()
    };
    send_digests(&[a, b], now(), &cfg, &recording_post(&posts), None);
    let posts = posts.lock().unwrap();
    assert_eq!(posts.len(), 2);
    assert!(posts[0]
        .0
        .starts_with("http://default|Inbox Triage - Checked "));
    assert!(posts[1]
        .0
        .starts_with("http://team|Inbox Triage - Checked "));
    let blocks = |i: usize| posts[i].1.as_ref().unwrap().to_string();
    assert!(blocks(0).contains("Alice") && !blocks(0).contains("\"B\""));
    assert!(blocks(1).contains("Alice"));
}

#[test]
fn a_slack_failure_never_raises_and_a_bound_block_template_still_overrides_the_report() {
    let d = tempdir().unwrap();
    let cfg = d.path().join("slack.json");
    std::fs::write(
        &cfg,
        json!({"webhook_url": "http://h", "block_templates": {"t": {"notification_key": "inbox_triage_digest",
               "blocks": [{"text": "{{message}}"}]}}})
        .to_string(),
    )
    .unwrap();
    let calls: Posts = Arc::default();
    let c = calls.clone();
    let reject_blocks: SlackPost = Arc::new(move |_, text, blocks| {
        c.lock().unwrap().push((text.to_string(), blocks.cloned()));
        if blocks.is_some() {
            Err("HTTP Error 400".into())
        } else {
            Ok(())
        }
    });
    send_digests(&[outcome_ok()], now(), &cfg, &reject_blocks, None);
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.is_some() && calls[1].1.is_none());
    let always_fail: SlackPost = Arc::new(|_, _, _| Err("down".into()));
    send_digests(&[outcome_ok()], now(), &cfg, &always_fail, None);
    send_digests(
        &[outcome_ok()],
        now(),
        &d.path().join("missing.json"),
        &always_fail,
        None,
    );
}

#[test]
fn drafts_are_archived_newest_first_with_inbox_metadata() {
    let d = tempdir().unwrap();
    let path = d.path().join("drafts.json");
    let mut o = outcome_ok();
    o.drafts = vec![DraftRecord {
        from: "Alice".into(),
        subject: "S".into(),
        date: "2026-09-27T08:00:00+00:00".into(),
        category: "urgent".into(),
        body: "On it".into(),
        draft_link: "https://mail/m1".into(),
    }];
    save_drafts(&o, &inbox(), now(), &path);
    save_drafts(
        &Outcome::new(&inbox(), "quiet", None),
        &inbox(),
        now(),
        &path,
    );
    let saved: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["body"], "On it");
    assert_eq!(saved[0]["inbox"], "w");
    assert_eq!(saved[0]["inbox_label"], "Work");
    assert_eq!(saved[0]["account"], "me@example.com");
    assert_eq!(saved[0]["saved_at"], "2026-09-27T09:00:00+00:00");
}

// ------------------------------------------------------------- run_all

struct World {
    _dir: TempDir,
    ctx: InboxCtx,
}

fn world(inboxes: Value) -> World {
    let dir = tempdir().unwrap();
    let root = dir.path().join("root");
    std::fs::create_dir_all(root.join("loops/inbox-triage")).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../loops/inbox-triage/loop.yaml"),
        root.join("loops/inbox-triage/loop.yaml"),
    )
    .unwrap();
    let mut ctx = InboxCtx::new(root);
    ctx.home = dir.path().join("home");
    ctx.config_path = dir.path().join("inboxes.json");
    ctx.events_dir = Some(dir.path().join("events"));
    ctx.results_dir = Some(dir.path().join("results"));
    ctx.slack_config = dir.path().join("slack.json");
    std::fs::write(
        &ctx.config_path,
        json!({"default_categories": default_categories(), "inboxes": inboxes}).to_string(),
    )
    .unwrap();
    World { _dir: dir, ctx }
}

fn stub_triage(f: impl Fn(&Value) -> Outcome + Send + Sync + 'static) -> Deps {
    let (fake, _) = Fake::new(vec![]);
    let mut deps = deps_for(fake, replies(vec![]));
    deps.triage = Some(Arc::new(move |inbox, _, _| f(inbox)));
    deps
}

fn named(inbox: &Value, status: &str) -> Outcome {
    let mut o = outcome_ok();
    (o.name, o.label, o.status) = (
        inbox["name"].as_str().unwrap().into(),
        inbox["label"].as_str().unwrap().into(),
        status.into(),
    );
    if status != "ok" {
        o.error = Some("x".into());
    }
    o
}

fn inbox_named(name: &str, label: &str) -> Value {
    let mut i = inbox();
    (i["name"], i["label"]) = (json!(name), json!(label));
    i
}

fn disabled(name: &str) -> Value {
    let mut i = inbox_named(name, name);
    i["enabled"] = json!(false);
    i
}

fn states(ctx: &InboxCtx) -> HashMap<String, String> {
    inbox_status::read(&ctx.status_path)["inboxes"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v["state"].as_str().unwrap().to_string()))
        .collect()
}

#[test]
fn the_safety_warning_is_written_to_the_inbox_status() {
    let w = world(json!([inbox()]));
    let deps = stub_triage(|inbox| {
        let mut o = named(inbox, "ok");
        o.ai_cli_warning = Some("careful".into());
        o
    });
    run_all_inboxes(&w.ctx, "run_1", now(), &deps).unwrap();
    let status = inbox_status::read(&w.ctx.status_path);
    assert_eq!(status["inboxes"]["w"]["ai_cli_warning"], "careful");
}

#[test]
fn run_all_isolates_failures_and_writes_status() {
    let w = world(json!([inbox(), inbox_named("h", "Home"), disabled("off")]));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s = seen.clone();
    let deps = stub_triage(move |inbox| {
        s.lock()
            .unwrap()
            .push(inbox["name"].as_str().unwrap().to_string());
        if inbox["name"] == "w" {
            panic!("unexpected crash");
        }
        named(inbox, "ok")
    });
    let outcomes = run_all_inboxes(&w.ctx, "run_1", now(), &deps).unwrap();
    assert_eq!(*seen.lock().unwrap(), vec!["w", "h"]);
    assert_eq!(
        outcomes
            .iter()
            .map(|o| o.status.as_str())
            .collect::<Vec<_>>(),
        vec!["failed", "ok"]
    );
    assert!(outcomes[0]
        .error
        .as_deref()
        .unwrap()
        .contains("unexpected crash"));
    let status = inbox_status::read(&w.ctx.status_path);
    assert_eq!(status["inboxes"]["w"]["state"], "failed");
    assert_eq!(status["inboxes"]["h"]["state"], "idle");
    assert_eq!(
        status["inboxes"]["h"]["counts"],
        json!({"urgent": 1, "action": 2, "fyi": 3})
    );
    assert_eq!(
        status["inboxes"]["h"]["last_run_at"],
        "2026-09-27T09:00:00+00:00"
    );
    assert_eq!(
        status["inboxes"]["h"]["urgent"][0]["draft_link"],
        "https://mail/m1"
    );
    assert!(status["inboxes"].get("off").is_none());
    assert!(w.ctx.history_dir.join("2026-09-27-h.md").exists());
    // One loop result per inbox, with events.
    assert!(w
        .ctx
        .results_dir
        .as_ref()
        .unwrap()
        .join("run_1_h/result.json")
        .exists());
    assert!(
        w.ctx
            .events_dir
            .as_ref()
            .unwrap()
            .read_dir()
            .unwrap()
            .count()
            > 0
    );
}

#[test]
fn run_all_marks_needs_reauth() {
    let w = world(json!([inbox()]));
    let deps = stub_triage(|i| named(i, "needs_reauth"));
    run_all_inboxes(&w.ctx, "run_1", now(), &deps).unwrap();
    assert_eq!(states(&w.ctx)["w"], "needs_reauth");
}

#[test]
fn run_all_sends_one_digest_for_the_run() {
    let w = world(json!([inbox(), inbox_named("h", "Home")]));
    std::fs::write(
        &w.ctx.slack_config,
        json!({"webhook_url": "http://h"}).to_string(),
    )
    .unwrap();
    let posts: Posts = Arc::default();
    let mut deps = stub_triage(|i| named(i, "ok"));
    deps.slack_post = recording_post(&posts);
    run_all_inboxes(&w.ctx, "run_1", now(), &deps).unwrap();
    let posts = posts.lock().unwrap();
    assert_eq!(posts.len(), 1);
    assert!(posts[0].0.contains("Checked 2 inboxes"), "{}", posts[0].0);
    let blocks = posts[0].1.as_ref().unwrap().to_string();
    assert!(
        blocks.contains("(Work)") && blocks.contains("(Home)"),
        "{blocks}"
    );
}

#[test]
fn a_history_failure_still_writes_the_terminal_status_and_continues() {
    let w = world(json!([inbox(), inbox_named("h", "Home")]));
    std::fs::create_dir_all(w.ctx.history_dir.parent().unwrap()).unwrap();
    std::fs::write(&w.ctx.history_dir, "a file, not a directory").unwrap();
    let deps = stub_triage(|i| named(i, "ok"));
    let outcomes = run_all_inboxes(&w.ctx, "run_1", now(), &deps).unwrap();
    assert_eq!(outcomes.len(), 2);
    let s = states(&w.ctx);
    assert_eq!((s["w"].as_str(), s["h"].as_str()), ("idle", "idle"));
}

#[test]
fn a_status_write_failure_is_contained_per_inbox() {
    let w = world(json!([inbox()]));
    // A directory where status.json must go: every write fails.
    std::fs::create_dir_all(&w.ctx.status_path).unwrap();
    let deps = stub_triage(|i| named(i, "ok"));
    let outcomes = run_all_inboxes(&w.ctx, "run_1", now(), &deps).unwrap();
    assert_eq!(outcomes.len(), 1);
}

#[test]
fn a_second_run_while_the_lock_is_held_does_no_triage() {
    let w = world(json!([inbox()]));
    let _held = RunLock::acquire(&w.ctx.lock_path).unwrap().unwrap();
    let deps = stub_triage(|_| panic!("no triage expected"));
    assert!(run_all_inboxes(&w.ctx, "run_1", now(), &deps)
        .unwrap()
        .is_empty());
    assert!(!w.ctx.status_path.exists());
}

#[test]
fn the_lock_is_released_after_a_run() {
    let w = world(json!([inbox()]));
    let deps = stub_triage(|i| named(i, "ok"));
    run_all_inboxes(&w.ctx, "run_1", now(), &deps).unwrap();
    assert_eq!(
        run_all_inboxes(&w.ctx, "run_2", now(), &deps)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn the_run_saves_drafts_to_the_archive() {
    let w = world(json!([inbox()]));
    let deps = stub_triage(|i| {
        let mut o = named(i, "ok");
        o.drafts = vec![DraftRecord {
            from: "A".into(),
            subject: "S".into(),
            date: "d".into(),
            category: "urgent".into(),
            body: "b".into(),
            draft_link: "https://mail/m1".into(),
        }];
        o
    });
    run_all_inboxes(&w.ctx, "run_1", now(), &deps).unwrap();
    let saved: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(&w.ctx.drafts_path).unwrap()).unwrap();
    assert_eq!(saved[0]["inbox"], "w");
}

#[test]
fn a_missing_config_or_definition_is_a_config_error() {
    let w = world(json!([inbox()]));
    let deps = stub_triage(|i| named(i, "ok"));
    let mut ctx = w.ctx.clone();
    ctx.config_path = w._dir.path().join("nope.json");
    assert!(matches!(
        run_all_inboxes(&ctx, "r", now(), &deps),
        Err(RunError::Config(_))
    ));
    let mut ctx = w.ctx.clone();
    ctx.repo_root = w._dir.path().join("elsewhere");
    assert!(matches!(
        run_all_inboxes(&ctx, "r", now(), &deps),
        Err(RunError::Config(_))
    ));
}

#[test]
fn a_failing_loop_result_still_records_the_outcome() {
    // A failed outcome makes the iteration fail; its error text is kept.
    let w = world(json!([inbox()]));
    let deps = stub_triage(|i| named(i, "failed"));
    let o = &run_all_inboxes(&w.ctx, "run_1", now(), &deps).unwrap()[0];
    assert_eq!(
        (o.status.as_str(), o.error.as_deref()),
        ("failed", Some("x"))
    );
    let result: Value = serde_json::from_str(
        &std::fs::read_to_string(
            w.ctx
                .results_dir
                .as_ref()
                .unwrap()
                .join("run_1_w/result.json"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_ne!(result["final_state"], "completed");
}

#[test]
fn main_checks_usage_and_exits_zero_even_when_inboxes_fail() {
    let w = world(json!([inbox()]));
    let deps = stub_triage(|i| named(i, "failed"));
    assert_eq!(main(&w.ctx, &[], Some(deps.clone())), 2);
    assert_eq!(
        main(&w.ctx, &["a".into(), "b".into()], Some(deps.clone())),
        2
    );
    assert_eq!(main(&w.ctx, &["run_1".into()], Some(deps)), 0);
    let mut missing = w.ctx.clone();
    missing.config_path = w._dir.path().join("nope.json");
    assert_eq!(
        main(
            &missing,
            &["run_1".into()],
            Some(stub_triage(|i| named(i, "ok")))
        ),
        1
    );
}

#[test]
fn the_registered_loop_definition_has_the_per_inbox_bounds() {
    let def = LoopDefinition::from_yaml(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../loops/inbox-triage/loop.yaml"),
    )
    .unwrap();
    assert_eq!(def.stop_conditions.max_runtime_minutes * 60.0, 900.0);
    assert_eq!(def.stop_conditions.max_cost_usd, 2.0);
    assert_eq!(def.name, "inbox-triage-loop");
}

// ------------------------------------------------- a failed CLI, privately

type FakeRun = std::io::Result<crate::proc::ProcOutput>;

fn sealed_fail(cli: &'static str, out: impl Fn() -> FakeRun) -> AiFail {
    let runner = |_: &[String], _: &str, _: f64, _: &Path| out();
    let cli_fn = move || cli.to_string();
    invoke_sealed(
        "PRIVATE BODY",
        5.0,
        None,
        &mut |_| {},
        &SealedHooks {
            runner: Some(&runner),
            cli_fn: Some(&cli_fn),
            command_fn: None,
            model: None,
        },
    )
    .unwrap_err()
}

fn exited(code: i32, stdout: &str, stderr: &str) -> FakeRun {
    Ok(crate::proc::ProcOutput {
        code: Some(code),
        stdout: stdout.into(),
        stderr: stderr.into(),
        timed_out: false,
    })
}

#[test]
fn a_failed_call_names_what_loopx_saw_and_nothing_the_cli_printed() {
    assert_eq!(
        sealed_fail("gemini", || exited(2, "SECRET", "SECRET")),
        AiFail::Exited("gemini exited 2".into())
    );
    let slow = || {
        Ok(crate::proc::ProcOutput {
            code: None,
            stdout: "SECRET".into(),
            stderr: "SECRET".into(),
            timed_out: true,
        })
    };
    assert_eq!(
        sealed_fail("claude", slow),
        AiFail::Timeout("timed out after 5s".into())
    );
    let missing = sealed_fail("kimi", || {
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "No such file",
        ))
    });
    let AiFail::NotStarted(detail) = &missing else {
        panic!("{missing:?}")
    };
    assert!(detail.starts_with("could not start "), "{detail}");
    assert!(detail.contains("(kimi CLI)"), "{detail}");
    assert!(
        detail.ends_with("Switch CLI in Settings -> AI CLI."),
        "{detail}"
    );
    // A reply that merely looks like loopx's own text stays private.
    let spoof = sealed_fail("gemini", || {
        exited(0, r#"{"error":{"message":"gemini exited 2 SECRET"}}"#, "")
    });
    assert_eq!(spoof.detail(), None, "{spoof:?}");
}

#[test]
fn a_failed_cli_call_persists_its_exit_code_but_never_its_output() {
    let w = world(json!([inbox()]));
    std::fs::write(
        &w.ctx.slack_config,
        json!({"webhook_url": "http://h"}).to_string(),
    )
    .unwrap();
    let posts: Posts = Arc::default();
    let (fake, _) = Fake::new(vec![m(1, 0)]);
    let invoke: Invoker = Arc::new(|_, _| {
        Err(sealed_fail("gemini", || {
            exited(2, "SECRET-OUT", "SECRET-ERR")
        }))
    });
    let mut deps = deps_for(fake, invoke);
    deps.slack_post = recording_post(&posts);
    run_all_inboxes(&w.ctx, "run_1", now(), &deps).unwrap();

    let status = std::fs::read_to_string(&w.ctx.status_path).unwrap();
    let mut history = String::new();
    for f in std::fs::read_dir(&w.ctx.history_dir).unwrap() {
        history.push_str(&std::fs::read_to_string(f.unwrap().path()).unwrap());
    }
    let slack: String = posts
        .lock()
        .unwrap()
        .iter()
        .map(|(t, b)| format!("{t}{b:?}"))
        .collect();
    let want = format!("{AI_CALL_FAILED}: CalledProcessError: gemini exited 2");
    for (name, text) in [
        ("status", &status),
        ("history", &history),
        ("slack", &slack),
    ] {
        assert!(!text.contains("SECRET"), "{name}: {text}");
        assert!(!text.contains("PRIVATE BODY"), "{name}: {text}");
    }
    assert!(status.contains(&want), "{status}");
    assert!(history.contains("gemini exited 2"), "{history}");
}

#[test]
fn a_run_tells_the_sign_in_check_whether_the_mailbox_works() {
    let w = world(json!([inbox(), inbox_named("h", "Home")]));
    let auth = w.ctx.home.join("auth_health.json");
    std::fs::create_dir_all(&w.ctx.home).unwrap();
    std::fs::write(
        &auth,
        json!({"checks": {"mailbox:w": {"ok": false, "confirmed": true, "message": "invalid_grant",
            "label": "w (gmail)", "failing_since": "2026-09-27T01:00:00"}}})
        .to_string(),
    )
    .unwrap();
    let deps = stub_triage(|inbox| {
        if inbox["name"] == "h" {
            named(inbox, "needs_reauth")
        } else {
            named(inbox, "ok")
        }
    });
    run_all_inboxes(&w.ctx, "run_1", now(), &deps).unwrap();
    let checks = crate::auth_health::read_state(Some(&auth))["checks"].clone();
    assert_eq!(checks["mailbox:w"]["ok"], true, "{checks}");
    assert_eq!(checks["mailbox:h"]["ok"], false, "{checks}");
    assert_eq!(checks["mailbox:h"]["confirmed"], true, "{checks}");
}
