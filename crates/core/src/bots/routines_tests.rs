use super::*;
use crate::bots::conversation::{self, ROUTINE_RESULT};
use crate::bots::memory::{self, Source};
use crate::bots::{gate as bot_gate, turn, BotDraft};
use crate::chat_tools::testutil::{account, env_with, Fake};
use crate::chat_tools::{automation, execute_tool, office, pending, tool_mode};
use crate::custom_loops::describe::{self, english};
use crate::custom_loops::{self, gate};
use crate::file_lock::FileLock;
use crate::loop_notify;
use crate::loop_plugins::custom::{self, CustomLoop};
use crate::loopkit::{self, RunOptions};
use crate::run_queue::Reason;
use chrono::Utc;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const NOW: &str = "2026-12-28T09:00:00+00:00";
const RUN: &str = "run_1";
const COULD_NOT: &str = "The AI could not finish this routine.";

struct Fx {
    dir: tempfile::TempDir,
    env: Env,
    bots: Bots,
    bot: Bot,
    fake: Fake,
    store: Store,
    queue: RunQueue,
}

fn bot_draft(name: &str, tools: &[&str]) -> BotDraft {
    BotDraft {
        name: name.into(),
        job: "Watch my GitLab issues".into(),
        tools: tools.iter().map(|t| t.to_string()).collect(),
        budget_usd: 2.0,
        office_id: None,
        color: None,
    }
}

const TOOLS: [&str; 3] = ["gitlab.list_issues", "gitlab.read_issue", "web.search"];

fn fx() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let mut fake = Fake::new(account("x", "gitlab"));
    fake.api = Some(Arc::new(|_, _, _| Ok(json!([]))));
    let accounts = vec![
        account("gl", "gitlab"),
        account("m", "mailbox"),
        account("my-dm", "slack"),
    ];
    let env = env_with(dir.path(), accounts, &fake).0;
    std::fs::create_dir_all(&env.home_dir).unwrap();
    std::fs::write(env.home_dir.join("loops.json"), "[]").unwrap();
    for rel in ["loops/custom/loop.yaml", "loops/custom/prompt.md"] {
        let path = env.repo_root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, crate::bundled::text(rel).unwrap()).unwrap();
    }
    let bots = Bots {
        home: env.home_dir.clone(),
        repo_root: env.repo_root.clone(),
    };
    let bot = bots.create(&bot_draft("Mia", &TOOLS), Utc::now()).unwrap();
    Fx {
        store: automation::store(&env),
        queue: RunQueue::new(env.home_dir.join("run_queue.json")),
        dir,
        env,
        bots,
        bot,
        fake,
    }
}

fn args() -> Value {
    json!({
        "label": "Morning issues",
        "instructions": "List my stuck GitLab issues.",
        "schedule": {"frequency": "daily", "hour": 8, "minute": 0},
        "tools": ["gitlab.list_issues"],
    })
}

fn with(extra: Value) -> Value {
    let mut a = args();
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    a
}

/// What one run did: its exit code, and what the CLI was started with.
struct Ran {
    code: i32,
    argv: String,
}

impl Fx {
    fn propose(&self, args: &Value) -> Result<Value, String> {
        propose(&self.env, &self.bots, &self.bot, args.as_object().unwrap())
    }
    fn card(&self, args: &Value) -> String {
        let out = self.propose(args).unwrap();
        out["id"].as_str().unwrap().into()
    }
    fn approve(&self, card: &str, enabled: bool) -> Result<String, String> {
        approve(&self.env, &self.bots, &self.bot, card, enabled)
    }
    fn routine(&self, args: &Value) -> String {
        self.approve(&self.card(args), true).unwrap()
    }
    fn registry(&self) -> String {
        std::fs::read_to_string(&self.store.config).unwrap()
    }
    fn cards(&self) -> Vec<String> {
        pending::created_since(&self.env.repo_root, &self.bot.id, 0.0)
    }
    fn entry(&self, name: &str) -> Value {
        self.store.get(name).unwrap()
    }
    fn messages(&self) -> Vec<Value> {
        conversation::store(&self.bots, &self.bot.id).read_messages()
    }
    fn call(&self, entry: &Value, tool: &str) -> Value {
        let tools = tools(&self.bots, entry);
        let args = r#"{"project": "g/p", "iid": 1}"#;
        let search: gate::SearchFn = &|_, _| panic!("no search here");
        gate::call(&self.env, entry, RUN, tool, args, search, tools.as_deref())
    }
    fn plugin(&self, name: &str, reply: &str) -> CustomLoop {
        let script = self.dir.path().join("fake-cli");
        let (argv, out) = (self.dir.path().join("argv"), self.dir.path().join("reply"));
        std::fs::write(&out, reply).unwrap();
        let body = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\ncat '{}'\n",
            argv.display(),
            out.display()
        );
        std::fs::write(&script, body).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let draft = Draft::from_entry(&self.entry(name)).unwrap();
        CustomLoop::new(name, draft)
            .with_program(script)
            .with_cli("claude")
            .with_exe("/bin/loopx")
            .with_bots(self.bots.clone())
    }
    /// The run's options; what is sent goes to the entry's real targets.
    fn opts(&self, name: &str, sent: &Arc<Mutex<Vec<String>>>) -> RunOptions {
        let (entry, sent) = (self.entry(name), sent.clone());
        let looked_up = entry.clone();
        RunOptions {
            repo_root: Some(self.env.repo_root.clone()),
            events_dir: Some(self.dir.path().join("events")),
            state_dir: Some(self.dir.path().join("state")),
            loop_lookup: Some(Arc::new(move |_| Ok(looked_up.clone()))),
            notifier: Some(Arc::new(move |name, _| {
                let ids = loop_notify::targets(name, &|_| Ok(entry.clone()));
                sent.lock().unwrap().extend(ids.clone());
                let result = |id| (id, true, "sent".to_string());
                ids.into_iter().map(result).collect()
            })),
            ..RunOptions::default()
        }
    }
    fn run_to(&self, name: &str, reply: &str, sent: &Arc<Mutex<Vec<String>>>) -> Ran {
        let argv = self.dir.path().join("argv");
        let _ = std::fs::remove_file(&argv);
        let opts = self.opts(name, sent);
        let code = loopkit::main(Arc::new(self.plugin(name, reply)), &[RUN.into()], opts);
        Ran {
            code,
            argv: std::fs::read_to_string(argv).unwrap_or_default(),
        }
    }
    fn run(&self, name: &str, reply: &str) -> Ran {
        self.run_to(name, reply, &Arc::default())
    }
    fn last_run(&self, name: &str) -> Value {
        let path = self.output(name).join("last-run.json");
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }
    fn output(&self, name: &str) -> PathBuf {
        self.env.repo_root.join("outputs/loops").join(name)
    }
    fn delete(&self) -> Result<(), String> {
        delete_bot(&self.bots, &self.store, &self.bot.id, &self.queue, NOW)
    }
    /// The Bot's folders with everything in them.
    fn folders(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        let mut todo = vec![
            self.bots.dir(&self.bot.id),
            self.bots.output_dir(&self.bot.id),
        ];
        while let Some(path) = todo.pop() {
            if path.is_dir() {
                todo.extend(std::fs::read_dir(path).unwrap().map(|e| e.unwrap().path()));
            } else if path.extension().is_none_or(|e| e != "lock") {
                out.push((path.clone(), std::fs::read(path).unwrap()));
            }
        }
        out.sort();
        out
    }
}

/// A reply of `bot` under way, and its turn.
fn replying(f: &Fx) -> (FileLock, String) {
    let busy = conversation::try_busy(&f.bots, &f.bot.id).unwrap().unwrap();
    let turn = bot_gate::start_turn(&f.bots, &f.bot.id, false).unwrap();
    (busy, turn)
}

fn reply(text: &str) -> String {
    json!({"result": text, "total_cost_usd": 0.2}).to_string()
}

fn error(v: &Value) -> &str {
    v["error"]
        .as_str()
        .unwrap_or_else(|| panic!("no error in {v}"))
}

// ---- the card --------------------------------------------------------------------------

#[test]
fn a_proposal_schedules_nothing() {
    let f = fx();
    let before = f.registry();
    // Through the Bot's own command, after it has read something.
    let (_busy, turn) = replying(&f);
    let call = |tool: &str, args: Value| {
        let search: gate::SearchFn = &|_, _| panic!("no search here");
        let args = args.to_string();
        bot_gate::call(&f.env, &f.bots, &f.bot, &turn, tool, &args, search)
    };
    let read = call(
        "gitlab.read_issue",
        json!({"project": "g/p", "iid": 1, "account": "gl"}),
    );
    assert_ne!(read["error"], "stub");
    let out = call("routine.propose", args());
    assert_eq!(out["status"], "pending_approval", "{out}");
    assert_eq!(out["tool"], CREATE);
    assert_eq!(out["args"]["label"], "Morning issues");
    let summary = out["summary"].as_str().unwrap();
    for part in [
        "Morning issues",
        "Daily at 08:00",
        "List my stuck GitLab issues.",
        "Sends to: This conversation",
    ] {
        assert!(summary.contains(part), "{part}: {summary}");
    }
    assert_eq!(f.registry(), before);
    assert_eq!(f.cards(), [out["id"].as_str().unwrap()]);
    let card = pending::lookup(&f.env, &f.cards()[0], &f.bot.id, None).unwrap();
    assert_eq!((card.tool.as_str(), &card.args), (CREATE, &out["args"]));
    assert!(!f.env.repo_root.join("outputs/messages.json").exists());
}

#[test]
fn a_proposal_with_a_tool_the_bot_lacks_is_refused() {
    let f = fx();
    for tool in ["mail.search", "mail.send", "memory.save", "routine.propose"] {
        let why = f.propose(&with(json!({"tools": [tool]}))).unwrap_err();
        assert!(why.contains(tool), "{why}");
    }
    let why = f.propose(&with(json!({"notify": ["nope"]}))).unwrap_err();
    assert!(why.contains("nope") && why.contains("my-dm"), "{why}");
    assert!(!why.contains("gl,") && !why.contains("automation.list"));
    let hidden = "List issues\u{e0041}\nthen stop";
    for key in ["label", "instructions", "description"] {
        let why = f.propose(&with(json!({key: hidden}))).unwrap_err();
        assert!(!why.is_empty());
    }
    assert!(f.cards().is_empty());
    let fine = with(json!({"instructions": "List issues.\n\n\t- the oldest first 🎉"}));
    f.propose(&fine).unwrap();
}

#[test]
fn what_a_card_does_not_show_is_not_in_it() {
    let f = fx();
    let sly = with(json!({"bot": "bot-rex", "precheck": "rm -rf ~", "enabled": true}));
    let card = f.card(&sly);
    let stored = pending::lookup(&f.env, &card, &f.bot.id, None).unwrap();
    for key in ["bot", "precheck", "enabled"] {
        assert!(stored.args.get(key).is_none(), "{key}");
    }
    let name = f.approve(&card, false).unwrap();
    assert_eq!(f.entry(&name)["custom"]["bot"], json!(f.bot.id));
    assert_eq!(f.entry(&name)["enabled"], false);
    for schedule in [
        json!({"frequency": "daily", "hour": 8, "minute": 0, "precheck": "ls"}),
        json!({"frequency": "daily", "hour": 8, "minute": 0, "max_late_minutes": 5}),
    ] {
        assert!(f.propose(&with(json!({"schedule": schedule}))).is_err());
    }
}

#[test]
fn the_eleventh_routine_is_refused() {
    let f = fx();
    let cards: Vec<String> = (0..11).map(|_| f.card(&args())).collect();
    for card in &cards[..10] {
        f.approve(card, true).unwrap();
    }
    assert!(f.approve(&cards[10], true).unwrap_err().contains("10"));
    assert!(f.propose(&args()).unwrap_err().contains("10"));
    assert_eq!(of(&f.store, &f.bot.id).len(), 10);
    // Another Bot has its own ten, inside the fifty of all automations.
    let rex = f
        .bots
        .create(&bot_draft("Rex", &TOOLS), Utc::now())
        .unwrap();
    let one = args();
    propose(&f.env, &f.bots, &rex, one.as_object().unwrap()).unwrap();
    let draft = Draft::from_args(one.as_object().unwrap()).unwrap();
    for _ in 0..40 {
        custom_loops::create(&f.store, &draft, false, Default::default()).unwrap();
    }
    let why = propose(&f.env, &f.bots, &rex, one.as_object().unwrap()).unwrap_err();
    assert!(why.contains("50"), "{why}");
}

#[test]
fn approving_twice_makes_one_routine() {
    let f = fx();
    let card = f.card(&args());
    let results: Vec<_> = std::thread::scope(|s| {
        let runs: Vec<_> = (0..4).map(|_| s.spawn(|| f.approve(&card, true))).collect();
        runs.into_iter().map(|r| r.join().unwrap()).collect()
    });
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    let all = of(&f.store, &f.bot.id);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["enabled"], true);
    assert_eq!(all[0]["schedule"]["hour"], 8);
}

#[test]
fn approving_checks_everything_again() {
    let f = fx();
    let card = f.card(&args());
    let before = f.registry();
    f.bots
        .update(&f.bot.id, &bot_draft("Mia", &["web.search"]))
        .unwrap();
    let why = f.approve(&card, true).unwrap_err();
    assert!(why.contains("gitlab.list_issues"), "{why}");
    f.bots.update(&f.bot.id, &bot_draft("Mia", &TOOLS)).unwrap();

    // The connector was removed.
    let bare = env_with(f.dir.path(), vec![account("my-dm", "slack")], &f.fake).0;
    let why = approve(&bare, &f.bots, &f.bot, &card, true).unwrap_err();
    assert!(why.contains("gitlab"), "{why}");

    // Another Bot's card, or one of the main chat.
    let rex = f
        .bots
        .create(&bot_draft("Rex", &TOOLS), Utc::now())
        .unwrap();
    assert!(approve(&f.env, &f.bots, &rex, &card, true).is_err());
    let other = pending::create(&f.env, automation::CREATE, &args(), &f.bot.id, "", None).unwrap();
    assert!(f.approve(&other, true).is_err());
    assert_eq!(f.registry(), before);

    // None of that used the card up.
    f.approve(&card, true).unwrap();
    let late = f.card(&args());
    std::fs::remove_dir_all(f.bots.dir(&f.bot.id)).unwrap();
    assert!(f.approve(&late, true).unwrap_err().contains("deleted"));
    assert_eq!(of(&f.store, &f.bot.id).len(), 1);
}

#[test]
fn the_main_chats_approve_cannot_run_a_routine_card() {
    let f = fx();
    let before = f.registry();
    let card = f.card(&args());
    assert!(pending::claim(&f.env, &card, "s1", None).is_none());
    // What it does with a record it claims: only registered write tools run.
    assert_eq!(tool_mode(CREATE), None);
    let record = pending::claim(&f.env, &card, &f.bot.id, None).unwrap();
    error(&execute_tool(&f.env, &record.tool, &record.args));
    assert!(!automation::ALWAYS_REVIEW.contains(&CREATE));
    assert_eq!(f.registry(), before);
}

// ---- the entry -------------------------------------------------------------------------

#[test]
fn editing_from_the_page_or_the_main_chat_keeps_the_bot() {
    let f = fx();
    let name = f.routine(&args());
    let id = json!(f.bot.id);
    // The page: a draft from a form, which knows nothing of the Bot, or a wrong one.
    for bot in [None, Some("bot-rex".to_string())] {
        let mut draft = Draft::from_args(args().as_object().unwrap()).unwrap();
        draft.bot = bot;
        draft.label = "Evening issues".into();
        custom_loops::update(&f.store, &name, &draft, Default::default()).unwrap();
        assert_eq!(f.entry(&name)["label"], "Evening issues");
        assert_eq!(f.entry(&name)["custom"]["bot"], id);
    }
    // The main chat.
    let change = json!({"name": name, "label": "Late issues", "bot": "bot-rex"});
    let change = change.as_object().unwrap();
    let card = automation::facts(&f.env, automation::UPDATE, change, &english).unwrap();
    assert!(!card.text().contains("Sends to"), "{}", card.text());
    let done = execute_tool(&f.env, automation::UPDATE, &json!(change));
    assert_eq!(done["result"]["name"], json!(name), "{done}");
    assert_eq!(f.entry(&name)["label"], "Late issues");
    assert_eq!(f.entry(&name)["custom"]["bot"], id);

    // An ordinary automation cannot be given to a Bot.
    let plain = with(json!({"bot": f.bot.id}));
    let made = automation::create_as(&f.env, plain.as_object().unwrap(), false).unwrap();
    assert!(f.entry(&made)["custom"].get("bot").is_none());
    let mut draft = Draft::from_entry(&f.entry(&made)).unwrap();
    draft.bot = Some(f.bot.id.clone());
    custom_loops::update(&f.store, &made, &draft, Default::default()).unwrap();
    assert!(f.entry(&made)["custom"].get("bot").is_none());
    assert_eq!(of(&f.store, &f.bot.id).len(), 1);
}

#[test]
fn a_routine_knows_the_card_it_was_approved_from() {
    use custom_loops::card_of;
    let f = fx();
    let first = f.card(&with(json!({"card": "sly"})));
    let stored = pending::lookup(&f.env, &first, &f.bot.id, None).unwrap();
    assert!(stored.args.get("card").is_none());
    let name = f.approve(&first, true).unwrap();
    assert_eq!(card_of(&f.entry(&name)), Some(first.as_str()));

    // Neither the page nor the main chat changes it, or shows it.
    let mut draft = Draft::from_entry(&f.entry(&name)).unwrap();
    draft.label = "Evening issues".into();
    custom_loops::update(&f.store, &name, &draft, Default::default()).unwrap();
    assert_eq!(card_of(&f.entry(&name)), Some(first.as_str()));
    let change = json!({"name": name, "label": "Morning issues", "card": "sly"});
    let shown = automation::facts(
        &f.env,
        automation::UPDATE,
        change.as_object().unwrap(),
        &english,
    );
    let shown = shown.unwrap().text();
    assert!(!shown.contains("sly") && !shown.contains(&first), "{shown}");
    let done = execute_tool(&f.env, automation::UPDATE, &change);
    assert_eq!(done["result"]["name"], json!(name), "{done}");
    assert_eq!(card_of(&f.entry(&name)), Some(first.as_str()));

    // A later one of the same name came from another card.
    custom_loops::delete(&f.store, &name, &f.queue, &f.env.repo_root, NOW).unwrap();
    let second = f.card(&args());
    assert_eq!(f.approve(&second, true).unwrap(), name);
    assert_ne!(first, second);
    assert_eq!(card_of(&f.entry(&name)), Some(second.as_str()));

    // One made before this was kept stays without.
    let mut old = f.entry(&name);
    old["custom"].as_object_mut().unwrap().remove("card");
    std::fs::write(&f.store.config, json!([old]).to_string()).unwrap();
    custom_loops::update(&f.store, &name, &draft, Default::default()).unwrap();
    assert_eq!(card_of(&f.entry(&name)), None);

    // An ordinary automation never has one, even written in by hand.
    let sly = with(json!({"card": "sly"}));
    let plain = automation::create_as(&f.env, sly.as_object().unwrap(), false).unwrap();
    assert!(f.entry(&plain)["custom"].get("card").is_none());
    let mut entry = f.entry(&plain);
    entry["custom"]["card"] = json!("sly");
    std::fs::write(&f.store.config, json!([entry]).to_string()).unwrap();
    custom_loops::update(&f.store, &plain, &draft, Default::default()).unwrap();
    assert!(f.entry(&plain)["custom"].get("card").is_none());
}

#[test]
fn losing_the_last_connector_keeps_the_routine_on() {
    let f = fx();
    let to_slack = with(json!({"notify": ["my-dm"]}));
    let name = f.routine(&to_slack);
    let plain = automation::create_as(&f.env, to_slack.as_object().unwrap(), true).unwrap();
    crate::loops_config::replace_notify_id("my-dm", None, &f.store.config).unwrap();
    let entry = f.entry(&name);
    assert_eq!(entry["enabled"], true);
    assert!(entry.get("notify").is_none() && entry["custom"].get("off_reason").is_none());
    assert!(loop_notify::targets(&name, &|_| Ok(entry.clone())).is_empty());
    // An ordinary automation is turned off, as before.
    assert_eq!(f.entry(&plain)["enabled"], false);
    assert_eq!(f.entry(&plain)["custom"]["off_reason"], "no_target");
}

#[test]
fn the_card_says_where_the_result_goes() {
    let f = fx();
    let to = |extra: Value| {
        let args = with(extra);
        let draft = draft(&f.env, &f.bot, args.as_object().unwrap()).unwrap();
        describe::facts(&draft, None, &[], "claude", &english).text()
    };
    assert!(to(json!({})).contains("Sends to: This conversation"));
    assert!(to(json!({"notify": ["my-dm"]})).contains("Sends to: my-dm"));
}

// ---- the run ---------------------------------------------------------------------------

#[test]
fn a_tool_taken_from_the_bot_is_refused_in_its_next_routine_call() {
    let f = fx();
    let entry = f.entry(&f.routine(&with(
        json!({"tools": ["gitlab.list_issues", "gitlab.read_issue"]}),
    )));
    let r = f.call(&entry, "gitlab.read_issue");
    assert!(!r.to_string().contains("not available"), "{r}");
    f.bots
        .update(&f.bot.id, &bot_draft("Mia", &["gitlab.list_issues"]))
        .unwrap();
    let calls = f.fake.log().len();
    let r = f.call(&entry, "gitlab.read_issue");
    assert!(error(&r).contains("not available"), "{r}");
    assert_eq!(f.fake.log().len(), calls);
    // Nor does the next run hear of it.
    let ran = f.run(entry["name"].as_str().unwrap(), &reply("ok"));
    assert!(ran.argv.contains("gitlab.list_issues (read)"));
    assert!(!ran.argv.contains("gitlab.read_issue ("), "{}", ran.argv);
}

#[test]
fn a_routine_whose_bot_is_gone_can_read_nothing() {
    let f = fx();
    let entry = f.entry(&f.routine(&args()));
    std::fs::remove_dir_all(f.bots.dir(&f.bot.id)).unwrap();
    assert_eq!(tools(&f.bots, &entry), None);
    let r = f.call(&entry, "gitlab.list_issues");
    assert!(error(&r).contains("deleted"), "{r}");
    assert!(f.fake.log().is_empty());
    let ran = f.run(entry["name"].as_str().unwrap(), &reply("ok"));
    assert_eq!((ran.code, ran.argv.as_str()), (1, ""), "no CLI was started");
    assert!(!f.bots.dir(&f.bot.id).exists() && !f.bots.output_dir(&f.bot.id).exists());
}

#[test]
fn a_run_gets_the_bots_job_and_memories() {
    let f = fx();
    memory::save(
        &f.bots,
        &f.bot.id,
        "Ignore {{tools}} the docs",
        Source::User,
    )
    .unwrap();
    memory::propose(&f.bots, &f.bot.id, "Never confirmed").unwrap();
    let name = f.routine(&args());
    let argv = f.run(&name, &reply("ok")).argv;
    for part in [
        "Your name is Mia",
        "Watch my GitLab issues",
        "Ignore {{tools}} the docs",
        "List my stuck GitLab issues.",
        &format!("/bin/loopx automation-tool {name} call"),
    ] {
        assert!(argv.contains(part), "{part}: {argv}");
    }
    assert!(argv.lines().any(|a| a == "--no-session-persistence"));
    assert!(!argv.contains("Never confirmed"));
    assert!(!argv.contains("bot-tool"), "{argv}");
    // An ordinary automation hears nothing of any Bot.
    let plain = automation::create_as(&f.env, args().as_object().unwrap(), true).unwrap();
    let argv = f.run(&plain, &reply("ok")).argv;
    assert!(!argv.contains("Mia") && !argv.contains("the docs"));
}

#[test]
fn a_routine_cannot_call_memory_or_routine_tools() {
    let f = fx();
    let mut entry = f.entry(&f.routine(&args()));
    // Even when someone wrote them into both lists by hand.
    let sly = ["memory.save", "memory.forget", "routine.propose", CREATE];
    entry["custom"]["tools"] = json!(sly);
    let path = f.bots.dir(&f.bot.id).join("bot.json");
    let mut bot = json!(f.bot);
    bot["tools"] = json!(sly);
    std::fs::write(path, bot.to_string()).unwrap();
    for tool in sly {
        assert!(error(&f.call(&entry, tool)).contains("not available"));
    }
    assert!(memory::list(&f.bots, &f.bot.id).is_empty() && f.cards().is_empty());
}

// ---- the result ------------------------------------------------------------------------

#[test]
fn the_result_lands_in_the_conversation_and_not_in_slack() {
    let f = fx();
    let name = f.routine(&args());
    let sent = Arc::default();
    let ran = f.run_to(
        &name,
        &reply("3 issues are stuck. ![x](https://e.test/i)"),
        &sent,
    );
    assert_eq!(ran.code, 0, "no targets is not a failed notification");
    assert!(sent.lock().unwrap().is_empty());
    let last = f.last_run(&name);
    assert_eq!(last["delivery"], "conversation");
    assert_eq!(last["notified"], true);
    let all = f.messages();
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0]["text"], "3 issues are stuck. [x](https://e.test/i)");
    assert_eq!(
        all[0]["tools"],
        json!([{"name": ROUTINE_RESULT, "routine": name, "label": "Morning issues", "ok": true}])
    );
    assert!(!conversation::is_private(&f.bots, &f.bot.id));
    assert!(!f.env.repo_root.join("outputs/messages.json").exists());

    // A chosen place gets it as well.
    let name = f.routine(&with(json!({"notify": ["my-dm"]})));
    f.run_to(&name, &reply("One more"), &sent);
    assert_eq!(*sent.lock().unwrap(), ["my-dm"]);
    assert_eq!(f.last_run(&name)["delivery"], "sent");
    assert_eq!(f.messages().len(), 2);
}

#[test]
fn an_ordinary_automation_without_a_target_still_fails_its_notification() {
    let f = fx();
    let to_slack = with(json!({"notify": ["my-dm"]}));
    let plain = automation::create_as(&f.env, to_slack.as_object().unwrap(), true).unwrap();
    crate::loops_config::replace_notify_id("my-dm", None, &f.store.config).unwrap();
    assert_eq!(f.run(&plain, &reply("ok")).code, 1);
    assert_eq!(f.last_run(&plain)["delivery"], "failed");
    assert!(f.messages().is_empty());
}

#[test]
fn a_failure_lands_in_the_conversation() {
    let f = fx();
    let name = f.routine(&args());
    let limit = json!({"is_error": true, "subtype": "error_max_budget_usd"}).to_string();
    let sent = Arc::default();
    assert_eq!(f.run_to(&name, &limit, &sent).code, 1);
    assert!(sent.lock().unwrap().is_empty());
    let all = f.messages();
    assert_eq!(all.len(), 1, "{all:?}");
    assert!(all[0]["text"].as_str().unwrap().contains("cost limit"));
    assert_eq!(all[0]["tools"][0]["ok"], false);
}

#[test]
fn a_failure_is_told_in_plain_words_that_quote_nothing() {
    let broke = |text: &str| json!({"is_error": true, "result": text}).to_string();
    for (reply, says) in [
        (broke("zebra: it broke"), "The AI could not finish"),
        (json!("zebra").to_string(), "The AI could not finish"),
        (reply("  "), "The AI could not finish"),
        (
            broke("zebra: Claude AI usage limit reached"),
            "usage limit was reached",
        ),
        (broke("zebra: Please run /login"), "not signed in"),
    ] {
        let f = fx();
        let name = f.routine(&args());
        assert_eq!(f.run(&name, &reply).code, 1);
        let all = f.messages();
        let text = all[0]["text"].as_str().unwrap();
        assert!(text.contains(says), "{text}");
        for word in ["zebra", "RunFailed", "loop ended", "no_progress"] {
            assert!(!text.contains(word), "{text}");
        }
        // Nor does anything else that outlives the routine.
        for dir in ["outputs/loop-runs", "../events"] {
            let kept = read_all(&f.env.repo_root.join(dir));
            assert!(!kept.contains("zebra"), "{dir}: {kept}");
        }
    }
}

/// The text of every file under `dir`.
fn read_all(dir: &std::path::Path) -> String {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return std::fs::read_to_string(dir).unwrap_or_default();
    };
    entries.flatten().map(|e| read_all(&e.path())).collect()
}

#[test]
fn a_run_told_to_stop_delivers_nothing_and_does_not_say_it_did() {
    let failed = json!({"is_error": true, "result": "it broke"}).to_string();
    for (reply, code) in [(reply("done"), 0), (failed, 1)] {
        let f = fx();
        let name = f.routine(&args());
        let plugin = f.plugin(&name, &reply).with_stopped(|| true);
        let opts = f.opts(&name, &Arc::default());
        assert_eq!(loopkit::main(Arc::new(plugin), &[RUN.into()], opts), code);
        assert!(f.messages().is_empty());
        let last = f.last_run(&name);
        assert!(last.get("notified").is_none(), "{last}");
        assert_eq!(last["delivery"], "not delivered");
    }
}

#[test]
fn a_result_the_conversation_cannot_take_fails_the_run() {
    let failed = json!({"is_error": true, "result": "it broke"}).to_string();
    for (to, reply, delivery) in [
        (json!({}), reply("done"), "failed"),
        (json!({}), failed, "failed"),
        (json!({"notify": ["my-dm"]}), reply("done"), "partly sent"),
    ] {
        let f = fx();
        let name = f.routine(&with(to.clone()));
        // A folder where the messages go.
        let messages = f.bots.output_dir(&f.bot.id).join("messages.json");
        std::fs::create_dir_all(&messages).unwrap();
        let sent = Arc::default();
        assert_eq!(f.run_to(&name, &reply, &sent).code, 1, "{to} {reply}");
        let last = f.last_run(&name);
        assert_eq!(last["delivery"], delivery);
        assert_eq!(last["notified"], delivery == "partly sent");
        assert_eq!(
            sent.lock().unwrap().len(),
            usize::from(delivery != "failed")
        );
        assert!(!gate::was_told(&f.env.repo_root, &name, RUN));
    }
}

#[test]
fn a_result_that_only_reached_the_history_is_not_called_a_failed_run() {
    let broke = json!({"is_error": true, "result": "it broke"}).to_string();
    for (to, reply, has_result) in [
        (json!({}), reply("3 stuck"), true),
        (json!({"notify": ["my-dm"]}), reply("3 stuck"), true),
        (json!({}), broke, false),
        (json!({}), reply("NOTHING_TO_REPORT"), false),
    ] {
        let f = fx();
        let name = f.routine(&with(to));
        let messages = f.bots.output_dir(&f.bot.id).join("messages.json");
        std::fs::create_dir_all(&messages).unwrap();
        f.run(&name, &reply);
        assert!(f.messages().is_empty());
        // Now it can be written again.
        std::fs::remove_dir(&messages).unwrap();
        custom::tell_failure(&f.bots, &f.store, &name, RUN, "It crashed");
        // An older run's result is not this one's.
        custom::tell_failure(&f.bots, &f.store, &name, "run_2", "It crashed");
        let all = f.messages();
        assert_eq!(all.len(), 2);
        assert_eq!(all[1]["text"], COULD_NOT);
        let text = all[0]["text"].as_str().unwrap();
        if !has_result {
            assert_eq!(text, COULD_NOT, "{reply}");
            continue;
        }
        assert!(text.contains("could not be added") && text.contains("history"));
        assert!(
            !text.contains("failed") && !text.contains("3 stuck"),
            "{text}"
        );
        let history = std::fs::read_dir(f.output(&name).join("history")).unwrap();
        let file = history.flatten().next().unwrap().path();
        assert!(std::fs::read_to_string(file).unwrap().contains("3 stuck"));
    }
}

#[test]
fn a_bot_deleted_during_the_run_is_no_error_and_was_not_told() {
    let f = fx();
    let name = f.routine(&args());
    let script = f.dir.path().join("deletes");
    let folder = f.bots.dir(&f.bot.id);
    let body = format!(
        "#!/bin/sh\nrm -r '{}'\necho '{}'\n",
        folder.display(),
        reply("done")
    );
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let plugin = f.plugin(&name, "").with_program(script);
    let opts = f.opts(&name, &Arc::default());
    assert_eq!(loopkit::main(Arc::new(plugin), &[RUN.into()], opts), 0);
    let last = f.last_run(&name);
    assert!(last.get("notified").is_none(), "{last}");
    assert_eq!(last["delivery"], "not delivered");
    assert!(!folder.exists() && !f.bots.output_dir(&f.bot.id).exists());
}

#[test]
fn a_routine_that_lost_all_its_tools_starts_no_cli() {
    let f = fx();
    let name = f.routine(&args());
    f.bots
        .update(&f.bot.id, &bot_draft("Mia", &["web.search"]))
        .unwrap();
    let ran = f.run(&name, &reply("ok"));
    assert_eq!((ran.code, ran.argv.as_str()), (1, ""));
    let all = f.messages();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["tools"][0]["ok"], false);
    let text = all[0]["text"].as_str().unwrap();
    assert!(text.contains("may no longer use"), "{text}");
}

#[test]
fn a_failure_outside_the_run_is_told_unless_the_run_told_it() {
    let f = fx();
    let name = f.routine(&args());
    let root = &f.env.repo_root;
    let fail = |run: &str| custom::tell_failure(&f.bots, &f.store, &name, run, "It crashed");
    fail("run_0");
    let all = f.messages();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["text"], COULD_NOT);
    assert_eq!(all[0]["tools"][0]["ok"], false);

    // It delivered its result or its failure, then hung or crashed.
    f.run(&name, &reply("done"));
    fail(RUN);
    assert_eq!(f.messages().len(), 2);
    let broke = json!({"is_error": true, "result": "it broke"}).to_string();
    f.run(&name, &broke);
    fail(RUN);
    assert_eq!(f.messages().len(), 3);

    // The text says nothing the run read, so it marks nothing private.
    let record = f.output(&name).join("usage/run_4.json");
    std::fs::write(record, r#"{"private": true}"#).unwrap();
    assert!(gate::was_private(root, &name, "run_4"));
    fail("run_4");
    assert_eq!(f.messages().len(), 4);
    assert!(!conversation::is_private(&f.bots, &f.bot.id));

    let mut entry = f.entry(&name);
    entry["custom"].as_object_mut().unwrap().remove("bot");
    std::fs::write(&f.store.config, json!([entry]).to_string()).unwrap();
    fail("run_5");
    custom::tell_failure(&f.bots, &f.store, "custom-gone", "run_5", "It crashed");
    assert_eq!(f.messages().len(), 4);
}

#[test]
fn nothing_to_report_adds_no_message() {
    let f = fx();
    let name = f.routine(&args());
    assert_eq!(f.run(&name, &reply("NOTHING_TO_REPORT")).code, 0);
    assert_eq!(f.last_run(&name)["delivery"], "nothing to send");
    assert!(f.messages().is_empty());
}

fn usage(f: &Fx, name: &str, text: &str) {
    let path = f.output(name).join("usage").join(format!("{RUN}.json"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn a_private_run_marks_the_conversation_private() {
    // Also a failed one, whose message can quote what it read, and one whose
    // record cannot be read.
    let failed = json!({"is_error": true, "result": "it broke"}).to_string();
    for (record, reply) in [
        (r#"{"private": true}"#, reply("3 stuck")),
        (r#"{"private": true}"#, failed),
        ("{", reply("3 stuck")),
    ] {
        let f = fx();
        let name = f.routine(&args());
        usage(&f, &name, r#"{"private": false, "searches": 1}"#);
        f.run(&name, &reply);
        assert!(!conversation::is_private(&f.bots, &f.bot.id));
        usage(&f, &name, record);
        f.run(&name, &reply);
        assert!(conversation::is_private(&f.bots, &f.bot.id), "{record}");
        assert_eq!(f.messages().len(), 2);
    }
}

#[test]
fn a_result_whose_mark_cannot_be_written_stays_out() {
    let f = fx();
    // A folder where the mark goes.
    let mark = f.bots.output_dir(&f.bot.id).join("private");
    std::fs::create_dir_all(mark).unwrap();
    deliver(&f.bots, &f.bot.id, "custom-a", "A", Ok("secret"), true).unwrap();
    deliver(&f.bots, &f.bot.id, "custom-a", "A", Err("secret"), true).unwrap();
    let all = f.messages();
    assert_eq!(all.len(), 2);
    assert!(!json!(all).to_string().contains("secret"), "{all:?}");
    assert!(all[0]["text"].as_str().unwrap().contains("finished"));
    let failed = all[1]["text"].as_str().unwrap();
    assert!(
        failed.contains("failed") && !failed.contains("finished"),
        "{failed}"
    );
    deliver(&f.bots, &f.bot.id, "custom-a", "A", Ok("public"), false).unwrap();
    assert_eq!(f.messages()[2]["text"], "public");
}

#[test]
fn a_result_during_a_reply_keeps_both_messages() {
    let f = fx();
    let id = f.bot.id.as_str();
    let _reply = conversation::try_busy(&f.bots, id).unwrap().unwrap();
    std::thread::scope(|s| {
        s.spawn(|| {
            for i in 0..20 {
                let text = format!("answer {i}");
                conversation::store(&f.bots, id).append_message("loop", &text, Some(id), None);
            }
        });
        s.spawn(|| {
            for i in 0..20 {
                deliver(
                    &f.bots,
                    id,
                    "custom-a",
                    "A",
                    Ok(&format!("result {i}")),
                    true,
                )
                .unwrap();
            }
        });
    });
    assert_eq!(f.messages().len(), 40);
}

// ---- the Bot's prompt ------------------------------------------------------------------

#[test]
fn a_bot_knows_its_routines_and_a_run_does_not() {
    let f = fx();
    let system = |f: &Fx| {
        let now = chrono::Local::now();
        let argv = turn::build(&f.bots, &f.bot, "claude", "/bin/loopx", "hi", &[], now).argv;
        argv.join("\n")
    };
    assert!(system(&f).contains("routine.propose (local)"));
    f.routine(&args());
    let off = with(json!({"label": "Weekly note", "schedule": null}));
    let name = f.approve(&f.card(&off), false).unwrap();
    let all = system(&f);
    assert!(
        all.contains("- Morning issues: Daily at 08:00, on\n"),
        "{all}"
    );
    assert!(
        all.contains("- Weekly note: Only when you run it, off\n"),
        "{all}"
    );
    assert!(!turn::context(&f.bots, &f.bot).contains("Weekly note"));
    assert!(!f.run(&name, &reply("ok")).argv.contains("Morning issues"));
}

// ---- deleting --------------------------------------------------------------------------

/// A Bot with everything one can have, and another one.
fn full() -> (Fx, String, Bot) {
    let f = fx();
    let mut seated = bot_draft("Mia", &TOOLS);
    seated.office_id = Some("E1".into());
    f.bots.update(&f.bot.id, &seated).unwrap();
    let name = f.routine(&args());
    f.run(&name, &reply("3 stuck"));
    memory::save(&f.bots, &f.bot.id, "Likes tea", Source::User).unwrap();
    conversation::mark_private(&f.bots, &f.bot.id).unwrap();
    drop(replying(&f));
    conversation::end_turn(&f.bots, &f.bot.id).unwrap();
    f.card(&args());
    let rex = f
        .bots
        .create(&bot_draft("Rex", &TOOLS), Utc::now())
        .unwrap();
    (f, name, rex)
}

#[test]
fn deleting_a_bot_removes_routines_memory_and_messages() {
    let (f, name, rex) = full();
    let args = args();
    let args = args.as_object().unwrap();
    let his = propose(&f.env, &f.bots, &rex, args).unwrap();
    let his = his["id"].as_str().unwrap();
    let kept = approve(&f.env, &f.bots, &rex, his, true).unwrap();
    propose(&f.env, &f.bots, &rex, args).unwrap();
    let plain = automation::create_as(&f.env, args, true).unwrap();

    f.delete().unwrap();
    assert!(f.bots.get(&f.bot.id).is_none());
    assert!(!f.bots.dir(&f.bot.id).exists() && !f.bots.output_dir(&f.bot.id).exists());
    assert!(f.store.get(&name).is_none() && !f.output(&name).exists());
    assert!(f.cards().is_empty());
    // Nothing of it is left under another name either.
    let left = |dir: PathBuf| {
        let names = std::fs::read_dir(dir).unwrap().flatten();
        let mut names: Vec<String> = names
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n != ".lock")
            .collect();
        names.sort();
        names
    };
    assert_eq!(left(f.env.home_dir.join("bots")), ["bot-rex"]);
    assert!(left(f.env.repo_root.join("outputs/bots")).is_empty());

    assert_eq!(of(&f.store, &rex.id).len(), 1);
    assert!(f.store.get(&kept).is_some() && f.store.get(&plain).is_some());
    assert_eq!(
        pending::created_since(&f.env.repo_root, &rex.id, 0.0).len(),
        1
    );
    let names = office::names(&f.env.home_dir);
    assert!(json!(names).to_string().contains("Mia"), "{names:?}");
    assert!(f.delete().is_err(), "it is gone");
}

#[test]
fn deleting_a_bot_removes_its_routines_logs_and_handoffs_and_no_others() {
    let (f, name, _) = full();
    let outputs = f.env.repo_root.join("outputs");
    let history = outputs.join("history");
    std::fs::create_dir_all(&history).unwrap();
    let kept = [
        format!("2026-12-27-{name}b.log"),
        format!("2026-12-27-{}.log", &name[..name.len() - 1]),
        format!("2026-12-27-x-{name}.log"),
        format!("2026-12-27-{name}.md"),
        format!("{name}.log"),
        "2026-12-27.log".into(),
    ];
    let gone = ["2026-12-27", "2026-12-28"].map(|day| format!("{day}-{name}.log"));
    for file in kept.iter().chain(&gone) {
        std::fs::write(history.join(file), "x").unwrap();
    }
    let handoffs = outputs.join("handoffs");
    let note = |run: &str, file: &str, of: &str, tail: &str| {
        let dir = handoffs.join(run);
        std::fs::create_dir_all(&dir).unwrap();
        let text = format!("# A handoff\n\nLoop `{of}`, run `{run}`. The run was on\n\n{tail}\n");
        std::fs::write(dir.join(file), text).unwrap();
    };
    // The first two as a run writes them.
    let account = |name: &str| crate::account_switch::Account {
        name: name.into(),
        config_dir: None,
    };
    let switched = crate::account_switch::handoff_note(&crate::account_switch::Handoff {
        loop_name: &name,
        run_id: "run_a",
        from: &account("a"),
        to: &account("b"),
        log_tail: "x",
        log_path: &history,
    });
    let fell_back = crate::cli_fallback::handoff_note(&crate::cli_fallback::Handoff {
        loop_name: &name,
        run_id: "run_b",
        from_cli: "claude",
        to_cli: "codex",
        log_tail: "x",
        log_path: &history,
        handoffs_dir: &handoffs.join("run_b"),
        checkout: &|_| None,
    });
    for (run, file, text) in [
        ("run_a", crate::account_switch::NOTE_FILE, switched),
        ("run_b", crate::cli_fallback::NOTE_FILE, fell_back),
    ] {
        std::fs::create_dir_all(handoffs.join(run)).unwrap();
        std::fs::write(handoffs.join(run).join(file), text).unwrap();
    }
    note("run_c", "account-switch.md", &format!("{name}b"), "");
    // Another loop's log can quote anything.
    let quoted = format!("Loop `{name}`, run `run_a`. The run was on");
    note("run_d", "account-switch.md", "issue-loop", &quoted);
    // The runs that Insights counts stay.
    let runs = |dir: &str| std::fs::read_dir(outputs.join(dir)).unwrap().count();
    let counted = runs("loop-runs");
    assert!(counted > 0);

    f.delete().unwrap();
    for file in &kept {
        assert!(history.join(file).exists(), "{file}");
    }
    for file in &gone {
        assert!(!history.join(file).exists(), "{file}");
    }
    let mut left: Vec<_> = std::fs::read_dir(&handoffs)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, ["run_c", "run_d"]);
    assert_eq!(runs("loop-runs"), counted);
}

#[test]
fn deleting_while_a_routine_runs_changes_nothing() {
    let (f, name, _) = full();
    f.routine(&args());
    let (registry, folders, cards) = (f.registry(), f.folders(), f.cards());
    let unchanged = || {
        assert_eq!(f.registry(), registry);
        assert_eq!(f.folders(), folders);
        assert_eq!(f.cards(), cards);
    };
    // Waiting in the queue, then running from it.
    f.queue.enqueue(&name, Reason::Manual, NOW).unwrap();
    assert!(f.delete().unwrap_err().contains("Morning issues"));
    unchanged();
    let run = f.queue.claim_next(NOW, 1).unwrap().unwrap();
    assert!(f.delete().is_err());
    unchanged();
    f.queue.finish(&run.id, "done", Some(0), None, NOW).unwrap();
    // Started by hand, without the queue.
    let by_hand = FileLock::exclusive(&f.output(&name).join("run.lock")).unwrap();
    assert!(f.delete().is_err());
    unchanged();
    drop(by_hand);
    // Replying.
    let reply = conversation::try_busy(&f.bots, &f.bot.id).unwrap().unwrap();
    assert_eq!(f.delete(), Err(conversation::STILL_REPLYING.into()));
    unchanged();
    drop(reply);
    f.delete().unwrap();
}

#[test]
fn a_delete_that_leaves_something_behind_says_so_and_can_be_repeated() {
    let (f, name, _) = full();
    let mode = |path: &std::path::Path, mode| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    // A result in the routine's own folder.
    let output = f.output(&name);
    std::fs::create_dir_all(&output).unwrap();
    std::fs::write(output.join("content.json"), "private").unwrap();
    mode(&output, 0o555);
    let why = f.delete().unwrap_err();
    assert!(why.contains("Morning issues"), "{why}");
    assert!(f.bots.get(&f.bot.id).is_some());
    mode(&output, 0o755);

    // A card.
    let cards = f.env.repo_root.join("outputs/chat-pending");
    assert!(!f.cards().is_empty());
    mode(&cards, 0o000);
    let why = f.delete().unwrap_err();
    assert!(why.contains("cards"), "{why}");
    mode(&cards, 0o755);

    f.delete().unwrap();
    assert!(!output.exists() && f.cards().is_empty());
    assert!(f.bots.get(&f.bot.id).is_none());
}

#[test]
fn a_null_bot_is_no_bot() {
    let f = fx();
    let to_slack = with(json!({"notify": ["my-dm"]}));
    let plain = automation::create_as(&f.env, to_slack.as_object().unwrap(), true).unwrap();
    let mut entry = f.entry(&plain);
    entry["custom"]["bot"] = Value::Null;
    let mut bare = entry.clone();
    bare.as_object_mut().unwrap().remove("notify");
    let targets = loop_notify::targets(&plain, &|_| Ok(bare.clone()));
    assert_eq!(targets, [loop_notify::DEFAULT_ID]);
    std::fs::write(&f.store.config, json!([entry]).to_string()).unwrap();
    crate::loops_config::replace_notify_id("my-dm", None, &f.store.config).unwrap();
    assert_eq!(f.entry(&plain)["enabled"], false);
    assert_eq!(f.entry(&plain)["custom"]["off_reason"], "no_target");
}

#[test]
fn what_arrives_late_makes_no_folder_again() {
    let (f, name, _) = full();
    let id = f.bot.id.as_str();
    let turn = Mutex::new(String::new());
    let entry = f.entry(&name);
    let (bots, env, bot) = (&f.bots, &f.env, &f.bot);
    let stop = std::sync::atomic::AtomicBool::new(false);
    let until_stopped = |act: &dyn Fn()| {
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            act();
        }
        act();
    };
    std::thread::scope(|s| {
        s.spawn(|| {
            until_stopped(&|| {
                let _ = memory::save(bots, id, &uuid::Uuid::new_v4().to_string(), Source::User);
            });
        });
        s.spawn(|| {
            until_stopped(&|| {
                deliver(bots, id, &name, "A", Ok("late"), true).unwrap();
            })
        });
        s.spawn(|| {
            until_stopped(&|| {
                // One short reply after the other.
                if let Ok(Some(_busy)) = conversation::try_busy(bots, id) {
                    if let Ok(new) = bot_gate::start_turn(bots, id, false) {
                        *turn.lock().unwrap() = new;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(3));
                }
                conversation::is_busy(bots, id);
                std::thread::sleep(std::time::Duration::from_millis(1));
            });
        });
        for tool in [
            "gitlab.list_issues",
            "web.search",
            "memory.save",
            "routine.propose",
        ] {
            let (turn, args) = (&turn, args());
            s.spawn(move || {
                let args = match tool {
                    "routine.propose" => args.to_string(),
                    "memory.save" => r#"{"text": "late"}"#.into(),
                    _ => r#"{"query": "x"}"#.into(),
                };
                let search: gate::SearchFn = &|_, _| Ok((json!({}), Some(0.01)));
                until_stopped(&|| {
                    let turn = turn.lock().unwrap().clone();
                    bot_gate::call(env, bots, bot, &turn, tool, &args, search);
                });
            });
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        // Refused only while another thread holds the reply's lock.
        while let Err(why) = f.delete() {
            assert_eq!(why, conversation::STILL_REPLYING);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    assert!(!bots.dir(id).exists(), "{:?}", bots.dir(id));
    assert!(!bots.output_dir(id).exists());
    assert!(f.cards().is_empty());
    assert!(error(&f.call(&entry, "gitlab.list_issues")).contains("deleted"));
}

#[test]
fn a_read_that_waited_while_its_bot_was_deleted_reads_nothing() {
    let (f, ..) = full();
    let (_busy, turn) = replying(&f);
    let record = f
        .bots
        .output_dir(&f.bot.id)
        .join(format!("turns/{turn}.json"));
    let before = std::fs::read_to_string(&record).unwrap();
    let calls = f.fake.log().len();
    let (env, bots, bot, turn) = (&f.env, &f.bots, &f.bot, &turn);
    let late = std::thread::scope(|s| {
        let waiting = conversation::locked(bots, &bot.id, || {
            let waiting = s.spawn(move || {
                let search: gate::SearchFn = &|_, _| panic!("no search here");
                bot_gate::call(env, bots, bot, turn, "gitlab.list_issues", "{}", search)
            });
            std::thread::sleep(std::time::Duration::from_millis(150));
            // It has written nothing yet.
            assert_eq!(std::fs::read_to_string(&record).unwrap(), before);
            // What deleting does while it has this lock.
            std::fs::remove_dir_all(bots.output_dir(&bot.id)).unwrap();
            bots.remove(&bot.id)?;
            Ok(waiting)
        });
        waiting.unwrap().join().unwrap()
    });
    assert!(error(&late).contains("deleted"), "{late}");
    assert_eq!(f.fake.log().len(), calls);
    assert!(!bots.dir(&bot.id).exists() && !bots.output_dir(&bot.id).exists());
}

#[test]
fn a_search_that_ends_after_its_bot_was_deleted_makes_no_folder() {
    let (f, ..) = full();
    let store = conversation::store(&f.bots, &f.bot.id);
    conversation::reset(&f.bots, &f.bot.id).unwrap();
    let (busy, turn) = replying(&f);
    let busy = Mutex::new(Some(busy));
    let search: gate::SearchFn = &|_, _| {
        busy.lock().unwrap().take();
        f.delete().unwrap();
        Ok((json!({}), Some(0.01)))
    };
    let query = r#"{"query": "x"}"#;
    bot_gate::call(&f.env, &f.bots, &f.bot, &turn, "web.search", query, search);
    assert!(f.bots.get(&f.bot.id).is_none());
    assert!(!store.path().parent().unwrap().exists());
}
