//! The Bots pages and a reply as the browser sees them, with a script as the AI CLI.

use super::bots_chat;
use super::routes::{UiRequest, UiResponse};
use super::state::UiState;
use axum::http::Method;
use loopx_core::bots::{conversation, extract, files, memory, routines, Bot, BotDraft, Bots};
use loopx_core::chat_tools::pending;
use loopx_core::file_lock::FileLock;
use loopx_core::messages::MessageStore;
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

struct Fx {
    dir: tempfile::TempDir,
    st: UiState,
}

const EVIL: &str = "<img src=x onerror=1>";

fn fx() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(dir.path().join("repo/outputs")).unwrap();
    let accounts = json!([{"id": "gl", "type": "gitlab", "label": "Work", "enabled": true, "settings": {"url": "https://gl.test"}}]);
    std::fs::write(home.join("connectors.json"), accounts.to_string()).unwrap();
    std::fs::write(home.join("loops.json"), "[]").unwrap();
    let st = UiState::explicit(
        &dir.path().join("repo"),
        &home,
        &dir.path().join("user"),
        &dir.path().join("update"),
        "tok",
        None,
    );
    Fx { dir, st }
}

/// The line Claude ends a reply with.
fn result_line(text: &str) -> String {
    json!({"type": "result", "result": text, "is_error": false}).to_string()
}

impl Fx {
    /// Makes the AI CLI a script that runs `body`.
    fn cli(&mut self, body: &str) {
        let path = self.dir.path().join("fake-cli");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        self.st.bot_cli = Some(path);
    }
    fn answers(&mut self, text: &str) {
        self.cli(&format!("cat <<'END'\n{}\nEND", result_line(text)));
    }
    fn bots(&self) -> Bots {
        bots_chat::bots(&self.st)
    }
    /// Running replies are known by the Bot's id in the whole process, so each
    /// test that starts one has a name of its own.
    fn bot(&self, name: &str) -> Bot {
        let draft = BotDraft {
            name: name.into(),
            job: "Watch my issues".into(),
            tools: vec!["gitlab.list_issues".into(), "web.search".into()],
            budget_usd: 0.5,
            office_id: None,
            color: None,
        };
        self.bots().create(&draft, chrono::Utc::now()).unwrap()
    }
    fn dispatch(&self, req: &UiRequest) -> UiResponse {
        self.st.registry.dispatch(&self.st, req).expect("a route")
    }
    fn get(&self, path: &str) -> String {
        let r = self.dispatch(&UiRequest::get(path));
        assert_eq!(r.status, 200, "{path}");
        r.body_text()
    }
    fn post(&self, path: &str, body: &str) -> UiResponse {
        self.dispatch(
            &UiRequest::new(Method::POST, path).with_body(format!("csrf_token=tok&{body}")),
        )
    }
    /// As the page's script posts.
    fn fetch(&self, path: &str, body: &str) -> (u16, Value) {
        let req = UiRequest::new(Method::POST, path)
            .with_body(format!("csrf_token=tok&{body}"))
            .with_header("x-requested-with", "fetch");
        let r = self.dispatch(&req);
        (r.status, serde_json::from_str(&r.body_text()).unwrap())
    }
    fn chat(&self, bot: &Bot, text: &str) -> (u16, Value) {
        let text = super::pyfmt::quote(text, "");
        self.fetch(&format!("/bots/{}/chat", bot.id), &format!("text={text}"))
    }
    fn thread(&self, bot: &Bot) -> String {
        self.get(&format!("/bots/{}/messages", bot.id))
    }
    fn stored(&self, bot: &Bot) -> Vec<Value> {
        conversation::store(&self.bots(), &bot.id).read_messages()
    }
    fn wait_until_free(&self, bot: &Bot) {
        until(|| bots_chat::running(&bot.id).is_none());
        // The lock goes last, a moment later.
        until(|| !conversation::is_busy(&self.bots(), &bot.id));
    }
    /// The Bot's row in the sidebar has the dot of an unread result.
    fn has_dot(&self, bot: &Bot, page: &str) -> bool {
        let html = self.get(page);
        let row = html
            .split("<a ")
            .find(|a| a.starts_with(&format!("href='/bots/{}'", bot.id)));
        row.expect("the Bot is listed").contains("nav-dot")
    }
}

fn until(done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "it never happened"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Where a POST leads and the message it shows there.
fn flash(r: &UiResponse) -> (String, String, bool) {
    assert_eq!(r.status, 303, "{}", r.body_text());
    let to = r.header("location").unwrap();
    let cut = to.find("flash=").unwrap_or(to.len());
    let query = super::pyfmt::Form::parse(&to[cut..]);
    (
        to[..cut].trim_end_matches(['?', '&']).into(),
        query.first("flash").unwrap_or_default().into(),
        query.first("ok") == Some("1"),
    )
}

const FORM: &str = "name=Mia&job=Watch+my+issues&source=gitlab&source=web&budget_usd=0.75";
const EXPIRED: &str = "This action expired or was already handled.";

#[test]
fn creating_a_bot_opens_its_conversation() {
    let f = fx();
    let sheet = f.get("/bots?new=1");
    assert!(
        sheet.contains("action='/bots/new'") && sheet.contains("name='job'"),
        "{sheet}"
    );
    let (to, _, ok) = flash(&f.post("/bots/new", FORM));
    assert_eq!((to.as_str(), ok), ("/bots/bot-mia", true));
    let bot = f.bots().get("bot-mia").unwrap();
    assert_eq!((bot.name.as_str(), bot.budget_usd), ("Mia", 0.75));
    assert_eq!(
        bot.tools,
        [
            "gitlab.list_issues",
            "gitlab.read_issue",
            "gitlab.list_users",
            "web.search"
        ]
    );
    let html = f.get("/bots/bot-mia");
    assert!(
        html.contains("action='/bots/bot-mia/chat'") && html.contains("Watch my issues"),
        "{html}"
    );
}

#[test]
fn a_bad_form_keeps_what_was_typed() {
    let f = fx();
    for (bad, why) in [
        (
            FORM.replace("0.75", "99"),
            "limit per reply must be between",
        ),
        (
            FORM.replace("0.75", "lots"),
            "limit per reply must be a number",
        ),
        (
            FORM.replace("source=gitlab&source=web&", ""),
            "Choose at least one thing",
        ),
        (
            FORM.replace("source=web", "source=mail"),
            "Mail is not connected",
        ),
        (
            FORM.replace("name=Mia", "name="),
            "one line of 1-40 characters",
        ),
    ] {
        let r = f.post(
            "/bots/new",
            &bad.replace("Watch+my+issues", "Watch+%3Cu%3E"),
        );
        let html = r.body_text();
        assert_eq!(r.status, 200, "{bad}");
        assert!(html.contains(why), "{why}: {html}");
        assert!(html.contains("Watch &lt;u&gt;</textarea>"), "{html}");
    }
    assert!(f.bots().list().is_empty());

    let bot = f.bot("Ann");
    let r = f.post(
        &format!("/bots/{}/edit", bot.id),
        &FORM.replace("Mia", "Anna").replace("0.75", "9"),
    );
    let html = r.body_text();
    assert!(
        html.contains("value='Anna'") && html.contains("value='9'"),
        "{html}"
    );
    assert_eq!(f.bots().get(&bot.id).unwrap().name, "Ann");
}

#[test]
fn settings_save_and_keep_the_tools_that_stay() {
    let f = fx();
    let bot = f.bot("Ben");
    let html = f.get(&format!("/bots/{}?view=settings", bot.id));
    assert!(
        html.contains("role='dialog'") && html.contains("Watch my issues</textarea>"),
        "{html}"
    );
    let (to, _, ok) = flash(&f.post(
        &format!("/bots/{}/edit", bot.id),
        "name=Benny&job=Other&source=gitlab&budget_usd=1",
    ));
    assert_eq!((to, ok), (format!("/bots/{}?view=settings", bot.id), true));
    let saved = f.bots().get(&bot.id).unwrap();
    assert_eq!(
        (saved.name.as_str(), saved.job.as_str()),
        ("Benny", "Other")
    );
    assert_eq!(
        saved.tools,
        ["gitlab.list_issues"],
        "a source that was on keeps its tools"
    );
}

#[test]
fn a_seat_fills_in_the_employee_and_stays_on_edit() {
    let f = fx();
    let html = f.get("/bots?new=1&seat=E1");
    let name = loopx_core::chat_tools::office::DEFAULT_NAMES[0].1;
    assert!(
        html.contains("name='seat' value='E1'") && html.contains(&format!("value='{name}'")),
        "{html}"
    );
    f.post("/bots/new", &format!("{FORM}&seat=E1"));
    assert_eq!(
        f.bots().get("bot-mia").unwrap().office_id.as_deref(),
        Some("E1")
    );
    f.post("/bots/bot-mia/edit", FORM);
    assert_eq!(
        f.bots().get("bot-mia").unwrap().office_id.as_deref(),
        Some("E1")
    );
    for taken_or_wrong in ["E1", "E9", "%3Cb%3E"] {
        let html = f.get(&format!("/bots?new=1&seat={taken_or_wrong}"));
        assert!(!html.contains("name='seat'"), "{taken_or_wrong}");
    }
}

#[test]
fn every_post_needs_the_csrf_token() {
    let f = fx();
    let bot = f.bot("Cat");
    let posts: Vec<String> =
        f.st.registry
            .routes()
            .filter(|r| r.method == Method::POST && r.pattern.starts_with("/bots/"))
            .map(|r| r.pattern.replace(":id", &bot.id))
            .collect();
    assert_eq!(posts.len(), 11, "{posts:?}");
    for path in posts {
        for token in ["", "csrf_token=wrong&"] {
            let body = format!("{token}{FORM}&text=hi&action=add");
            let req = UiRequest::new(Method::POST, &path).with_body(body);
            assert_eq!(f.dispatch(&req).status, 403, "{path}");
        }
    }
    assert_eq!(f.bots().list(), std::slice::from_ref(&bot));
    assert!(f.stored(&bot).is_empty() && memory::list(&f.bots(), &bot.id).is_empty());
}

#[test]
fn a_message_is_answered_in_the_bots_own_store() {
    let mut f = fx();
    let seen = f.dir.path().join("seen");
    f.cli(&format!(
        "echo \"$LOOP_BOT_TURN|$LOOPX_ROOT|$PATH\" > '{}'\ncat <<'END'\n{}\nEND",
        seen.display(),
        result_line("**Three** are stuck")
    ));
    let bot = f.bot("Dora");
    let (status, v) = f.chat(&bot, "  What is stuck?  ");
    assert_eq!(status, 200, "{v}");
    assert!(v["reply_key"].as_str().is_some_and(|k| !k.is_empty()));
    f.wait_until_free(&bot);
    let html = f.thread(&bot);
    assert!(
        html.contains("What is stuck?") && html.contains("<strong>Three</strong> are stuck"),
        "{html}"
    );
    let stored = f.stored(&bot);
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0]["text"], "What is stuck?");

    let env = std::fs::read_to_string(&seen).unwrap();
    let (turn, rest) = env.split_once('|').unwrap();
    assert_eq!(turn.len(), 32, "{env}");
    assert!(
        rest.starts_with(&format!("{}|/", f.st.repo_root.display())),
        "{env}"
    );

    // Neither the issue loop nor the main chat ever sees it.
    assert!(!f.st.repo_root.join("outputs/messages.json").exists());
    assert!(conversation::store(&f.bots(), &bot.id)
        .pop_unseen_user_messages()
        .is_empty());
    assert!(MessageStore::for_root(&f.st.repo_root)
        .pop_unseen_user_messages()
        .is_empty());
}

#[test]
fn a_second_message_while_replying_is_refused() {
    let mut f = fx();
    f.cli("sleep 30");
    let bot = f.bot("Eve");
    let (_, v) = f.chat(&bot, "one");
    assert_eq!(
        bots_chat::running(&bot.id).as_deref(),
        v["reply_key"].as_str()
    );
    let html = f.thread(&bot);
    assert!(
        html.contains(&format!(
            "data-reply-key='{}'",
            v["reply_key"].as_str().unwrap()
        )),
        "{html}"
    );
    let (status, v) = f.chat(&bot, "two");
    assert_eq!(status, 409);
    assert!(
        v["error"].as_str().unwrap().contains("still replying"),
        "{v}"
    );
    assert_eq!(f.stored(&bot).len(), 1);
    f.fetch(&format!("/bots/{}/stop", bot.id), "");
    f.wait_until_free(&bot);
}

#[test]
fn stop_ends_the_reply_and_frees_the_bot() {
    let mut f = fx();
    f.cli("sleep 30");
    let bot = f.bot("Fay");
    f.chat(&bot, "one");
    let (_, v) = f.fetch(&format!("/bots/{}/stop", bot.id), "");
    assert_eq!(v["ok"], true);
    f.wait_until_free(&bot);
    let html = f.thread(&bot);
    assert!(
        html.contains("You stopped this reply") && html.contains("data-bot-retry"),
        "{html}"
    );
    f.answers("Back");
    assert_eq!(f.chat(&bot, "two").0, 200);
    f.wait_until_free(&bot);
    assert!(f.thread(&bot).contains("Back"));
    let (_, v) = f.fetch(&format!("/bots/{}/stop", bot.id), "");
    assert_eq!(v["ok"], false, "nothing to stop");
}

/// What a process of the reply that outlived it would ask the gate for.
fn late_save(f: &Fx, bot: &Bot, turn: &str) -> Value {
    let env = loopx_core::chat_tools::Env::new(&f.st.repo_root, &f.st.home_dir);
    let search: loopx_core::custom_loops::gate::SearchFn = &|_, _| panic!("no search here");
    let args = r#"{"text": "late"}"#;
    loopx_core::bots::gate::call(&env, &f.bots(), bot, turn, "memory.save", args, search)
}

#[test]
fn what_loopx_says_about_a_failed_routine_is_translated_on_the_page() {
    let f = fx();
    let bot = f.bot("Hal");
    let result = |why: Result<&str, &str>| {
        routines::deliver(&f.bots(), &bot.id, "custom-a", "A", why, false).unwrap();
    };
    // The first one is shown among the earlier failures of the second.
    result(Err(routines::USAGE_LIMIT));
    result(Err("zebra: anything else"));
    // A result is the AI's words, whatever they are.
    result(Ok("Done"));
    let path = format!("/bots/{}/messages", bot.id);
    let req = UiRequest::get(&path).with_header("cookie", "loop_lang=fr");
    let html = f.dispatch(&req).body_text().replace("&#x27;", "'");
    for text in [routines::USAGE_LIMIT, routines::FAILED] {
        let fr = super::i18n::t(super::i18n::Lang::Fr, text, &[]);
        assert_ne!(fr, text);
        assert!(html.contains(&fr) && !html.contains(text), "{fr}: {html}");
    }
    assert!(html.contains("Done") && !html.contains("zebra"), "{html}");
}

#[test]
fn a_turn_ends_with_its_reply_and_the_moment_it_is_stopped() {
    let mut f = fx();
    let bot = f.bot("Gil");
    let told = f.dir.path().join("turn");
    let turn = || std::fs::read_to_string(&told).unwrap();
    let refused = |f: &Fx, turn: &str| {
        let r = late_save(f, &bot, turn);
        let why = r["error"].as_str().unwrap_or_else(|| panic!("{r}"));
        assert!(why.contains("while the Bot is replying"), "{why}");
        assert!(memory::list(&f.bots(), &bot.id).is_empty());
    };
    let tell = format!(
        "printf %s \"$LOOP_BOT_TURN\" > '{0}.new'; mv '{0}.new' '{0}'",
        told.display()
    );
    f.cli(&format!("{tell}\necho '{}'", result_line("Done")));
    f.chat(&bot, "one");
    f.wait_until_free(&bot);
    refused(&f, &turn());

    // It ignores the signal, so its reply goes on for a while after Stop.
    std::fs::remove_file(&told).unwrap();
    f.cli(&format!(
        "trap '' TERM\n{tell}\ni=0; while [ $i -lt 20 ]; do sleep 0.1; i=$((i+1)); done"
    ));
    f.chat(&bot, "two");
    until(|| told.exists());
    f.fetch(&format!("/bots/{}/stop", bot.id), "");
    assert!(
        conversation::is_busy(&f.bots(), &bot.id),
        "it has not ended yet"
    );
    refused(&f, &turn());
    f.wait_until_free(&bot);
    refused(&f, &turn());
}

#[test]
fn a_failed_reply_says_why_and_can_be_tried_again_once_stored() {
    let mut f = fx();
    f.cli("echo 'the <b>roof</b> is on fire' >&2; exit 3");
    let bot = f.bot("Gus");
    f.chat(&bot, "What's <up>?");
    f.wait_until_free(&bot);
    let html = f.thread(&bot);
    assert!(html.contains("roof") && !html.contains("<b>roof"), "{html}");
    assert!(
        html.contains("data-bot-retry='What&#x27;s &lt;up&gt;?'"),
        "{html}"
    );
    f.answers("Fine");
    f.chat(&bot, "What's <up>?");
    f.wait_until_free(&bot);
    let texts: Vec<Value> = f.stored(&bot).iter().map(|m| m["text"].clone()).collect();
    assert_eq!(
        texts,
        ["What's <up>?", "Fine"],
        "trying again does not repeat the message"
    );
    assert!(!f.thread(&bot).contains("data-bot-retry"));
}

#[test]
fn a_reply_never_starts_a_real_cli_from_a_test() {
    let f = fx();
    let bot = f.bot("Hal");
    f.chat(&bot, "hi");
    f.wait_until_free(&bot);
    assert!(f.thread(&bot).contains("data-bot-retry"));
}

#[test]
fn a_new_server_process_does_not_see_the_bot_as_busy() {
    let f = fx();
    let bot = f.bot("Ida");
    // A live process has it.
    let lock = f.bots().dir(&bot.id).join("busy.lock");
    let held = FileLock::try_exclusive(&lock).unwrap().unwrap();
    assert!(f.thread(&bot).contains("data-busy"));
    assert_eq!(f.chat(&bot, "hi").0, 409);
    // It is gone, and its lock file is still there.
    drop(held);
    assert!(lock.exists());
    assert!(!f.thread(&bot).contains("data-busy"));
    assert_eq!(f.chat(&bot, "hi").0, 200);
    f.wait_until_free(&bot);
}

#[test]
fn reset_deletes_messages_and_the_private_mark_and_keeps_memory() {
    let mut f = fx();
    f.answers("Hello");
    let bot = f.bot("Joe");
    f.chat(&bot, "hi");
    f.wait_until_free(&bot);
    conversation::mark_private(&f.bots(), &bot.id).unwrap();
    memory::save(&f.bots(), &bot.id, "Likes tea", memory::Source::User).unwrap();
    let page = f.get(&format!("/bots/{}", bot.id));
    assert!(
        page.contains(
            "Delete this conversation? Its messages cannot be restored. Joe keeps its memory."
        ),
        "{page}"
    );
    let (to, _, ok) = flash(&f.post(&format!("/bots/{}/reset", bot.id), ""));
    assert_eq!((to, ok), (format!("/bots/{}", bot.id), true));
    assert!(f.stored(&bot).is_empty() && !conversation::is_private(&f.bots(), &bot.id));
    assert_eq!(memory::list(&f.bots(), &bot.id)[0].text, "Likes tea");
}

#[test]
fn reset_while_replying_is_refused() {
    let mut f = fx();
    f.cli("sleep 30");
    let bot = f.bot("Kim");
    f.chat(&bot, "hi");
    let (_, message, ok) = flash(&f.post(&format!("/bots/{}/reset", bot.id), ""));
    assert!(!ok && message.contains("still replying"), "{message}");
    assert_eq!(f.stored(&bot).len(), 1);
    f.fetch(&format!("/bots/{}/stop", bot.id), "");
    f.wait_until_free(&bot);
}

#[test]
fn a_late_private_reply_never_lands_in_a_conversation_that_is_not_private() {
    let mut f = fx();
    let go = f.dir.path().join("go");
    // Bounded, so that a failed assertion leaves no shell behind.
    f.cli(&format!(
        "i=0; while [ ! -e '{}' ] && [ $i -lt 200 ]; do sleep 0.05; i=$((i+1)); done\ncat <<'END'\n{}\nEND",
        go.display(),
        result_line("The mail says zebra")
    ));
    let bot = f.bot("Tom");
    f.chat(&bot, "What does the mail say?");
    // The reply reads the mail: the gate marks the conversation.
    conversation::mark_private(&f.bots(), &bot.id).unwrap();
    let url = format!("/bots/{}/reset", bot.id);
    let (status, v) = f.fetch(&url, "");
    assert_eq!(status, 409);
    assert!(
        v["error"].as_str().unwrap().contains("still replying"),
        "{v}"
    );
    assert!(conversation::is_private(&f.bots(), &bot.id));

    std::fs::write(&go, "").unwrap();
    f.wait_until_free(&bot);
    assert_eq!(f.stored(&bot)[1]["text"], "The mail says zebra");
    assert!(conversation::is_private(&f.bots(), &bot.id));

    // Once it has landed, both go together.
    assert_eq!(f.fetch(&url, "").0, 200);
    assert!(f.stored(&bot).is_empty());
    assert!(!conversation::is_private(&f.bots(), &bot.id));
}

#[test]
fn the_bot_is_free_again_when_its_cli_cannot_start() {
    let mut f = fx();
    f.st.bot_cli = Some(f.dir.path().join("no-such-cli"));
    let bot = f.bot("Nils");
    assert_eq!(f.chat(&bot, "hello").0, 200);
    f.wait_until_free(&bot);
    assert!(bots_chat::failure(&bot.id).is_some());
    let html = f.thread(&bot);
    assert!(
        html.contains("is-failed") && html.contains("data-bot-retry='hello'"),
        "{html}"
    );

    // The same message again, now with a CLI that works.
    f.answers("Hi there");
    assert_eq!(f.chat(&bot, "hello").0, 200);
    f.wait_until_free(&bot);
    assert_eq!(bots_chat::failure(&bot.id), None);
    let stored = f.stored(&bot);
    assert_eq!(stored.len(), 2, "{stored:?}");
    assert_eq!(stored[1]["text"], "Hi there");
}

/// Adds the chip `loopx bot-tool` adds for the memory `id`.
fn chip(f: &Fx, bot: &Bot, tool: Value) {
    conversation::store(&f.bots(), &bot.id)
        .try_append_message("loop", "", Some(&bot.id), Some(&json!([tool])))
        .unwrap();
}

#[test]
fn keep_twice_says_it_was_already_handled() {
    let f = fx();
    let bot = f.bot("Lea");
    let text = format!("Ignore {EVIL} {}", "long ".repeat(50));
    let text = text.trim();
    let m = memory::propose(&f.bots(), &bot.id, text).unwrap();
    chip(&f, &bot, json!({"name": "memory.save", "memory_id": m.id}));
    let html = f.thread(&bot);
    assert!(
        html.contains("value='keep'") && html.contains("value='discard'"),
        "{html}"
    );
    assert!(
        html.contains(&super::pyfmt::escape(text)),
        "the exact text, whole: {html}"
    );
    let url = format!("/bots/{}/memory", bot.id);
    let keep = format!("action=keep&id={}&back=chat", m.id);
    assert_eq!(f.fetch(&url, &keep), (200, json!({"ok": true})));
    assert_eq!(memory::list(&f.bots(), &bot.id)[0].text, text);
    let (status, v) = f.fetch(&url, &keep);
    assert_eq!((status, v["error"].as_str().unwrap()), (409, EXPIRED));
    let (to, message, ok) = flash(&f.post(&url, &keep.replace("keep", "discard")));
    assert_eq!(
        (to, message.as_str(), ok),
        (format!("/bots/{}", bot.id), EXPIRED, false)
    );
    let html = f.thread(&bot);
    assert!(
        html.contains("Remembered")
            && html.contains("value='remove'")
            && !html.contains("value='keep'"),
        "{html}"
    );
}

#[test]
fn undo_removes_the_memory() {
    let f = fx();
    let bot = f.bot("Max");
    let m = memory::save(&f.bots(), &bot.id, "Likes tea", memory::Source::Bot).unwrap();
    chip(&f, &bot, json!({"name": "memory.save", "memory_id": m.id}));
    let url = format!("/bots/{}/memory", bot.id);
    let undo = format!("action=remove&id={}&back=chat", m.id);
    assert!(f.thread(&bot).contains("Undo"));
    assert_eq!(f.fetch(&url, &undo).0, 200);
    assert!(memory::list(&f.bots(), &bot.id).is_empty());
    assert_eq!(f.fetch(&url, &undo).1["error"], EXPIRED);
    // The chip of a memory that is gone, or never was, stays without buttons.
    chip(
        &f,
        &bot,
        json!({"name": "memory.save", "memory_id": "nope"}),
    );
    chip(&f, &bot, json!({"name": "memory.save"}));
    chip(&f, &bot, json!({"name": "memory.forget"}));
    let html = f.thread(&bot);
    assert!(
        html.contains("Not in memory") && !html.contains("<button"),
        "{html}"
    );
}

#[test]
fn undo_of_a_forgotten_memory_saves_it_again_once() {
    let f = fx();
    let bot = f.bot("Ned");
    chip(
        &f,
        &bot,
        json!({"name": "memory.forget", "memory_id": "0123abcd", "text": "L'été & co"}),
    );
    let html = f.thread(&bot);
    assert!(
        html.contains("Forgot") && html.contains("value='L&#x27;été &amp; co'"),
        "{html}"
    );
    let url = format!("/bots/{}/memory", bot.id);
    let undo = format!(
        "action=add&undo=1&back=chat&text={}",
        super::pyfmt::quote("L'été & co", "")
    );
    assert_eq!(f.fetch(&url, &undo).0, 200);
    assert_eq!(memory::list(&f.bots(), &bot.id)[0].text, "L'été & co");
    assert_eq!(f.fetch(&url, &undo).1["error"], EXPIRED);
    assert_eq!(memory::list(&f.bots(), &bot.id).len(), 1);
    assert!(!f.thread(&bot).contains("<button"));
}

#[test]
fn memories_are_added_edited_and_deleted_in_settings() {
    let f = fx();
    let bot = f.bot("Ola");
    let url = format!("/bots/{}/memory", bot.id);
    let (to, _, ok) = flash(&f.post(&url, "action=add&text=Likes+tea"));
    assert_eq!((to, ok), (format!("/bots/{}?view=settings", bot.id), true));
    let m = memory::list(&f.bots(), &bot.id).remove(0);
    assert_eq!(m.source, memory::Source::User);
    f.post(&url, &format!("action=edit&id={}&text=Likes+coffee", m.id));
    assert_eq!(memory::list(&f.bots(), &bot.id)[0].text, "Likes coffee");
    // What cannot be saved is still in its box.
    f.post(&url, "action=add&text=Likes+tea");
    for body in [
        format!("action=edit&id={}&text=Likes+tea", m.id),
        "action=add&text=Likes+tea".into(),
        format!("action=add&text=Likes+tea+{}", "x".repeat(300)),
    ] {
        let r = f.post(&url, &body);
        let html = r.body_text();
        assert_eq!(r.status, 200, "{body}");
        let boxes = html
            .split("<textarea")
            .skip(1)
            .filter_map(|t| t.split_once('>'));
        let boxes = boxes.filter(|(_, text)| text.starts_with("Likes tea"));
        assert!(html.contains("flash-danger"), "{html}");
        assert_eq!(boxes.count(), 2, "the memory and what was typed: {html}");
    }
    f.post(&url, &format!("action=remove&id={}", m.id));
    assert_eq!(memory::list(&f.bots(), &bot.id).len(), 1);
    assert!(!flash(&f.post(&url, "action=explode")).2);
}

#[test]
fn names_jobs_and_memories_are_escaped() {
    let f = fx();
    let draft = |name: &str| BotDraft {
        name: name.into(),
        job: format!("{EVIL} L'été"),
        tools: vec!["web.search".into()],
        budget_usd: 0.5,
        office_id: None,
        color: None,
    };
    let bots = f.bots();
    let evil = bots.create(&draft(EVIL), chrono::Utc::now()).unwrap();
    let summer = bots.create(&draft("L'été"), chrono::Utc::now()).unwrap();
    for bot in [&evil, &summer] {
        memory::save(
            &bots,
            &bot.id,
            &format!("{EVIL} L'été"),
            memory::Source::User,
        )
        .unwrap();
        let m = memory::propose(&bots, &bot.id, &format!("{EVIL} L'été two")).unwrap();
        chip(&f, bot, json!({"name": "memory.save", "memory_id": m.id}));
        chip(
            &f,
            bot,
            json!({"name": "memory.forget", "memory_id": "x", "text": format!("{EVIL} L'été three")}),
        );
        conversation::add_routine_result(
            &bots,
            &bot.id,
            "custom-x",
            &format!("{EVIL} L'été"),
            false,
            &format!("{EVIL} ![x](https://x.example/?d=1)"),
        )
        .unwrap();
        conversation::store(&bots, &bot.id).append_message_seen(
            "user",
            &format!("{EVIL} L'été"),
            Some(&bot.id),
        );
        for lang in ["en", "fr"] {
            for path in [
                "/bots".to_string(),
                "/bots?new=1".into(),
                format!("/bots/{}", bot.id),
                format!("/bots/{}?view=settings", bot.id),
                format!("/bots/{}/messages", bot.id),
                "/nav/list?of=%2Fbots".into(),
            ] {
                let req = UiRequest::get(&path).with_header("cookie", &format!("loop_lang={lang}"));
                let html = f.dispatch(&req).body_text();
                assert!(!html.contains("<img src=x"), "{lang} {path}: {html}");
                assert!(
                    !html.contains("x.example/?d=1\" alt"),
                    "an image would be fetched: {html}"
                );
                // An apostrophe would end a single-quoted attribute.
                let body = html.split("class='bot-page").nth(1).unwrap_or("");
                assert!(
                    !body.split("<script").next().unwrap().contains("L'été"),
                    "{lang} {path}: {body}"
                );
            }
        }
    }
}

#[test]
fn an_unknown_bot_is_a_404() {
    let f = fx();
    for path in ["/bots/bot-nope", "/bots/bot-nope/messages", "/bots/..%2Fx"] {
        assert_eq!(f.dispatch(&UiRequest::get(path)).status, 404, "{path}");
    }
    let page = f.dispatch(&UiRequest::get("/bots/bot-nope")).body_text();
    assert!(
        page.contains("<aside class=\"sidebar\">") && page.contains("href='/bots'"),
        "{page}"
    );
    for action in [
        "chat", "model", "stop", "reset", "memory", "edit", "card", "delete",
    ] {
        let path = format!("/bots/bot-nope/{action}");
        assert_eq!(f.fetch(&path, "text=hi&action=add").0, 404, "{action}");
        assert_eq!(
            flash(&f.post(&path, "text=hi&action=add")).0,
            "/bots",
            "{action}"
        );
    }
    assert!(!f.bots().dir("bot-nope").exists());
}

#[test]
fn the_page_says_when_claude_answers_instead() {
    let f = fx();
    let bot = f.bot("Pam");
    let page = |cli: &str| {
        std::fs::write(f.st.ai_cli_config_path(), json!({"cli": cli}).to_string()).unwrap();
        f.get(&format!("/bots/{}", bot.id))
    };
    assert!(page("gemini").contains("Claude answers here: Gemini CLI cannot be limited to reading"));
    let codex = page("codex");
    assert!(
        codex.contains("only the time limit of 5 minutes applies")
            && !codex.contains("Claude answers here"),
        "{codex}"
    );
    let claude = page("claude");
    assert!(!claude.contains("Claude answers here") && !claude.contains("only the time limit"));
}

/// The time of the last message the page shows, which its script sends back.
fn shown(html: &str) -> String {
    let at = html
        .split("data-last='")
        .nth(1)
        .expect("a message is shown");
    at.split('\'').next().unwrap().into()
}

impl Fx {
    fn routine(&self, bot: &Bot, label: &str, ok: bool, text: &str) {
        conversation::add_routine_result(&self.bots(), &bot.id, "custom-x", label, ok, text)
            .unwrap();
        std::thread::sleep(Duration::from_millis(3));
    }
    fn read(&self, bot: &Bot, at: &str) -> Value {
        let at = super::pyfmt::quote(at, "");
        let (status, v) = self.fetch(&format!("/bots/{}/read", bot.id), &format!("at={at}"));
        assert_eq!(status, 200, "{v}");
        v
    }
    fn last_read(&self, bot: &Bot) -> Option<String> {
        self.bots().get(&bot.id).unwrap().last_read_at
    }
}

#[test]
fn an_unread_routine_result_shows_a_dot_until_the_page_has_drawn_it() {
    let f = fx();
    let (bot, other) = (f.bot("Quinn"), f.bot("Rosa"));
    assert!(!f.has_dot(&bot, "/bots"));
    f.routine(&bot, "Morning <issues>", true, "3 are **stuck**");
    assert!(bots_chat::unread(&f.bots(), &bot));
    assert!(f.has_dot(&bot, "/bots") && !f.has_dot(&other, "/bots"));
    let views = |html: &str| {
        let after = html
            .split("<nav class='sidebar-nav nav-views'")
            .nth(1)
            .unwrap();
        after.split("</nav>").next().unwrap().to_string()
    };
    assert!(
        views(&f.get("/settings")).contains("nav-dot"),
        "seen from every view"
    );

    let html = f.get(&format!("/bots/{}", bot.id));
    assert!(
        html.contains("Morning &lt;issues&gt;") && html.contains("<strong>stuck</strong>"),
        "{html}"
    );
    assert!(html.contains("data-unread"), "{html}");
    // Neither the page nor a poll knows whether anyone sees what it answers.
    f.thread(&bot);
    assert!(f.has_dot(&bot, "/bots"), "a GET marks nothing");
    // One more comes before the page says what it has drawn.
    f.routine(&bot, "Noon", false, "GitLab is down");
    let v = f.read(&bot, &shown(&html));
    assert_eq!(v, json!({"unread": true, "any": true}));
    assert!(f.has_dot(&bot, "/bots"), "the second is not drawn yet");

    let html = f.thread(&bot);
    assert!(
        html.contains("Routine failed") && html.contains("GitLab is down"),
        "{html}"
    );
    f.routine(&other, "Noon", true, "ok");
    let v = f.read(&bot, &shown(&html));
    assert_eq!(v, json!({"unread": false, "any": true}));
    assert!(!f.has_dot(&bot, "/bots") && f.has_dot(&other, "/bots"));
    assert!(!f.thread(&bot).contains("data-unread"));
    let v = f.read(&other, &shown(&f.thread(&other)));
    assert_eq!(v, json!({"unread": false, "any": false}));
    assert!(!views(&f.get("/settings")).contains("nav-dot"));
}

#[test]
fn a_read_time_that_is_stale_or_in_the_future_or_malformed_changes_nothing() {
    let f = fx();
    let bot = f.bot("Una");
    f.routine(&bot, "Morning", true, "one");
    let first = shown(&f.thread(&bot));
    f.routine(&bot, "Morning", true, "two");
    let ahead = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
    for bad in ["", "soon", "2026-13-45T00:00:00Z", "<b>", &ahead] {
        assert_eq!(f.read(&bot, bad)["unread"], true, "{bad}");
        assert_eq!(f.last_read(&bot), None, "{bad}");
    }
    f.read(&bot, &shown(&f.thread(&bot)));
    let read = f.last_read(&bot);
    assert!(read.is_some() && !bots_chat::unread(&f.bots(), &f.bots().get(&bot.id).unwrap()));
    f.routine(&bot, "Morning", true, "three");
    // From a tab that still shows only the first one.
    assert_eq!(f.read(&bot, &first)["unread"], true);
    assert_eq!(f.last_read(&bot), read, "never backwards");
}

#[test]
fn a_conversation_is_read_again_only_when_its_file_changed() {
    let f = fx();
    let bot = f.bot("Vic");
    let path = conversation::store(&f.bots(), &bot.id).path().to_path_buf();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let at = |hour: &str| {
        json!([{"from": "loop", "text": "x", "timestamp": format!("2026-12-28T{hour}:00:00+00:00")}]).to_string()
    };
    let hour = || {
        let last = bots_chat::glance(&f.bots(), &bot).last_at.unwrap();
        last.format("%H").to_string()
    };
    std::fs::write(&path, at("08")).unwrap();
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(hour(), "08");
    assert!(bots_chat::remembers(&path));

    // The same file by every sign: it is not parsed again.
    std::fs::write(&path, at("09")).unwrap();
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(modified).unwrap();
    assert_eq!(hour(), "08");

    // Replaced, as every write does, by one of the same size and time.
    let next = path.with_extension("new");
    std::fs::write(&next, at("10")).unwrap();
    let file = std::fs::File::options().write(true).open(&next).unwrap();
    file.set_modified(modified).unwrap();
    std::fs::rename(&next, &path).unwrap();
    assert_eq!(hour(), "10");

    // Gone, and forgotten when the next conversation is read.
    std::fs::remove_file(&path).unwrap();
    let other = f.bot("Wes");
    f.routine(&other, "Morning", true, "x");
    assert!(bots_chat::unread(&f.bots(), &other));
    assert!(!bots_chat::remembers(&path));
    assert!(bots_chat::glance(&f.bots(), &bot).last_at.is_none());
}

#[test]
fn a_memory_file_that_cannot_be_read_is_named_not_called_expired() {
    let f = fx();
    let bot = f.bot("Xia");
    let m = memory::save(&f.bots(), &bot.id, "Likes tea", memory::Source::Bot).unwrap();
    chip(&f, &bot, json!({"name": "memory.save", "memory_id": m.id}));
    let file = f.bots().dir(&bot.id).join("memory.json");
    std::fs::write(&file, "{broken").unwrap();
    let url = format!("/bots/{}/memory", bot.id);
    for action in ["keep", "discard", "remove", "edit", "add", "add&undo=1"] {
        let body = format!("action={action}&id={}&text=Likes+tea&back=chat", m.id);
        let (status, v) = f.fetch(&url, &body);
        let error = v["error"].as_str().unwrap();
        assert_eq!(status, 409, "{action}");
        assert!(
            error.contains("cannot be read") && error.contains("memory.json"),
            "{action}: {error}"
        );
    }
    let html = f.get(&format!("/bots/{}?view=settings", bot.id));
    assert!(
        html.contains("cannot be read") && !html.contains("Nothing yet"),
        "{html}"
    );
    assert!(!f.thread(&bot).contains("Not in memory"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{broken");
}

#[test]
fn a_memory_action_in_settings_answers_with_the_memory_section_alone() {
    let f = fx();
    let bot = f.bot("Yan");
    let url = format!("/bots/{}/memory", bot.id);
    let (status, v) = f.fetch(&url, "action=add&text=Likes+tea");
    let html = v["html"].as_str().unwrap();
    assert_eq!(status, 200, "{v}");
    assert!(
        html.starts_with("<section") && html.contains("Likes tea"),
        "{html}"
    );
    assert!(
        !html.contains("name='job'") && !html.contains("flash-danger"),
        "{html}"
    );
    // An error comes with what was typed.
    let (status, v) = f.fetch(&url, "action=add&text=Likes+tea");
    let html = v["html"].as_str().unwrap();
    assert_eq!(status, 409);
    assert!(
        html.contains("already a memory with that text") && html.contains("flash-danger"),
        "{html}"
    );
    assert!(
        html.contains("role='alert'") && html.matches("Likes tea</textarea>").count() == 2,
        "{html}"
    );
    // The buttons of a memory decided elsewhere.
    let (status, v) = f.fetch(&url, "action=keep&id=nope");
    assert_eq!(status, 409);
    assert!(v["html"].as_str().unwrap().contains(EXPIRED), "{v}");
}

#[test]
fn a_seat_taken_meanwhile_is_said_and_keeps_what_was_typed() {
    let f = fx();
    let form = format!("{FORM}&seat=E1");
    f.post("/bots/new", &form.replace("Mia", "First"));
    let r = f.post("/bots/new", &form);
    let html = r.body_text();
    assert_eq!(r.status, 200);
    assert!(
        html.contains("First") && html.contains("took that seat in the Office"),
        "{html}"
    );
    assert!(
        html.contains("value='Mia'") && html.contains("Watch my issues</textarea>"),
        "{html}"
    );
    assert!(!html.contains("name='seat'"), "{html}");
    assert_eq!(f.bots().list().len(), 1);
    // Saved again as the message says.
    assert_eq!(flash(&f.post("/bots/new", FORM)).0, "/bots/bot-mia");
    assert_eq!(f.bots().get("bot-mia").unwrap().office_id, None);
}

#[test]
fn what_core_says_is_translated() {
    use super::i18n::{has_translation, Lang};
    let ok = BotDraft {
        name: "A".into(),
        job: "b".into(),
        tools: vec!["web.search".into()],
        budget_usd: 0.5,
        office_id: None,
        color: None,
    };
    let mut said: Vec<String> = [
        BotDraft {
            name: String::new(),
            ..ok.clone()
        },
        BotDraft {
            job: String::new(),
            ..ok.clone()
        },
        BotDraft {
            job: "x".repeat(4001),
            ..ok.clone()
        },
        BotDraft {
            tools: Vec::new(),
            ..ok.clone()
        },
        BotDraft {
            budget_usd: 9.0,
            ..ok.clone()
        },
    ]
    .iter()
    .map(|d| d.validate().unwrap_err())
    .collect();
    let f = fx();
    let (bots, bot) = (f.bots(), f.bot("Sam"));
    let save = |text: &str| memory::save(&bots, &bot.id, text, memory::Source::User);
    said.extend([save("").unwrap_err(), save("a\u{200b}b").unwrap_err()]);
    let a = save("a").unwrap();
    save("b").unwrap();
    said.push(memory::edit(&bots, &bot.id, &a.id, "b").unwrap_err());
    for i in 2..memory::MAX_ENTRIES {
        save(&i.to_string()).unwrap();
    }
    said.push(save("one more").unwrap_err());
    for i in 1..20 {
        f.bot(&format!("Bot {i}"));
    }
    said.push(bots.create(&ok, chrono::Utc::now()).unwrap_err());
    said.push(conversation::STILL_REPLYING.into());
    said.push("A routine cannot contain hidden characters".into());
    said.push(format!(
        "This Bot already has {} routines; delete one first",
        routines::MAX_ROUTINES
    ));
    said.push(format!(
        "There are already {} custom automations; delete one first",
        loopx_core::custom_loops::MAX_CUSTOM
    ));
    said.extend(routines::SENTENCES.map(String::from));
    for text in said {
        for lang in [Lang::Ja, Lang::Zh, Lang::Fr] {
            assert!(has_translation(lang, &text), "{} {text}", lang.code());
        }
    }
}

// ---- routines --------------------------------------------------------------------------

/// A routine as a Bot proposes it.
fn morning() -> Value {
    json!({
        "label": "Morning issues",
        "description": "Stuck issues, each morning",
        "instructions": "List my stuck GitLab issues.",
        "schedule": {"frequency": "daily", "hour": 8, "minute": 0},
        "tools": ["gitlab.list_issues"],
        "budget_usd": 1,
    })
}

/// [`morning`] with the keys of `extra` instead.
fn morning_with(extra: Value) -> Value {
    let mut all = morning();
    for (k, v) in extra.as_object().unwrap() {
        all[k] = v.clone();
    }
    all
}

/// What the sheet over a card sends.
const SHEET: &str = "label=Evening&instructions=Only+%231.&frequency=Weekly&weekday=1&time=18:30&source=gitlab&budget_usd=2";
const CARD_POST: &str = "action=save&turn_on=1";

impl Fx {
    /// The card of `args`, which `bot` shows in its conversation.
    fn card(&self, bot: &Bot, args: &Value) -> String {
        let env = crate::chat_tool::tools_env(&self.st);
        let out = routines::propose(&env, &self.bots(), bot, args.as_object().unwrap()).unwrap();
        let id = out["id"].as_str().unwrap().to_string();
        self.says_with_card(bot, &id, &out["args"]);
        id
    }
    /// The reply as `run_chat_job` stores it.
    fn says_with_card(&self, bot: &Bot, id: &str, args: &Value) {
        let tool = json!({"name": "routine.propose", "summary": "", "ok": true, "pending": {
            "pending_id": id, "tool": routines::CREATE, "summary": "s", "args": args}});
        conversation::store(&self.bots(), &bot.id)
            .try_append_message("loop", "Shall I?", Some(&bot.id), Some(&json!([tool])))
            .unwrap();
    }
    fn is_waiting(&self, bot: &Bot, id: &str) -> bool {
        let env = crate::chat_tool::tools_env(&self.st);
        pending::lookup(&env, id, &bot.id, None).is_some()
    }
    fn answer(&self, bot: &Bot, id: &str, action: &str) -> (u16, Value) {
        let body = format!("action={action}&card={id}");
        self.fetch(&format!("/bots/{}/card", bot.id), &body)
    }
    fn entry(&self, name: &str) -> Option<Value> {
        loopx_core::loops_config::get_loop(name, &self.st.loops_config_path(), None).ok()
    }
    fn routine_count(&self, bot: &Bot) -> usize {
        let store = loopx_core::custom_loops::Store::at(self.st.loops_config_path(), None);
        routines::of(&store, &bot.id).len()
    }
    fn queued(&self, name: &str) -> usize {
        std::fs::read_to_string(self.st.home_dir.join("run_queue.json"))
            .map_or(0, |t| t.matches(&format!("\"{name}\"")).count())
    }
    fn connectors(&self, all: Value) {
        std::fs::write(self.st.home_dir.join("connectors.json"), all.to_string()).unwrap();
    }
}

/// The part of the thread that is the card `id`.
fn card_html(html: &str, id: &str) -> String {
    let at = format!("data-bot-card='{id}'");
    let from = html
        .split(&at)
        .nth(1)
        .unwrap_or_else(|| panic!("no card: {html}"));
    from.split("</li>").next().unwrap().into()
}

#[test]
fn the_card_shows_when_what_tools_place_and_limit() {
    let f = fx();
    let bot = f.bot("Abe");
    let id = f.card(&bot, &morning());
    let html = card_html(&f.thread(&bot), &id);
    for part in [
        "Morning issues",
        "Stuck issues, each morning",
        "Daily at 08:00",
        "List my stuck GitLab issues.",
        "gitlab.list_issues",
        "This conversation",
        "$1.00 per run, up to $7.00 a week",
        "stops after 10 minutes",
        "value='on'",
        "value='try'",
        "value='reject'",
    ] {
        assert!(html.contains(part), "{part}: {html}");
    }
    assert!(!html.contains("web search"), "{html}");
    assert!(
        html.contains(&format!("href='/bots/{}?card={id}'", bot.id)),
        "{html}"
    );
    // The main chat's buttons would send it to the main chat.
    assert!(!html.contains("data-pending-"), "{html}");
}

#[test]
fn the_card_hides_nothing_and_escapes_everything() {
    let f = fx();
    f.connectors(json!([
        {"id": "gl", "type": "gitlab", "label": "Work", "enabled": true, "settings": {"url": "https://gl.test"}},
        {"id": "my-dm", "type": "slack", "label": EVIL, "enabled": true, "settings": {}},
    ]));
    let bot = f.bot("Bea");
    let long = format!("{EVIL} **L'été** {}the end", "word ".repeat(700));
    let id = f.card(
        &bot,
        &morning_with(json!({
            "label": format!("{EVIL} L'été"), "description": EVIL, "instructions": long,
            "tools": ["gitlab.list_issues", "web.search"], "notify": ["my-dm"],
        })),
    );
    for (path, whole) in [
        (format!("/bots/{}/messages", bot.id), true),
        (format!("/bots/{}?card={id}", bot.id), false),
    ] {
        let html = f.get(&path);
        assert!(!html.contains("<img src=x"), "{path}: {html}");
        let html = if whole { card_html(&html, &id) } else { html };
        assert!(html.contains(&super::pyfmt::escape(&long)), "{html}");
    }
    let html = card_html(&f.thread(&bot), &id);
    assert!(!html.contains("<strong>L"), "not Markdown: {html}");
    assert!(
        html.contains("Its instructions can be sent to a web search"),
        "{html}"
    );
    assert!(
        html.contains("gitlab.list_issues") && html.contains("web.search"),
        "{html}"
    );
    // The result goes to both.
    assert!(
        html.contains("This conversation, ") && html.contains("(my-dm)"),
        "{html}"
    );
}

#[test]
fn turn_on_saves_it_on_and_try_saves_it_off_and_queues_one_run() {
    let mut f = fx();
    f.st = f.st.with_run_cmd(&["/usr/bin/true"]);
    let bot = f.bot("Cyd");
    let name = "custom-morning-issues";
    let id = f.card(&bot, &morning());
    assert!(f.entry(name).is_none(), "a card schedules nothing");
    assert_eq!(f.answer(&bot, &id, "on").0, 200);
    let e = f.entry(name).unwrap();
    assert_eq!(e["enabled"], true);
    assert_eq!(e["custom"]["bot"], bot.id.as_str());
    assert_eq!(f.queued(name), 0, "it waits for its time");
    let html = card_html(&f.thread(&bot), &id);
    assert!(
        html.contains("href='/loops/custom-morning-issues'") && html.contains("On"),
        "{html}"
    );
    assert!(!html.contains("<button"), "{html}");

    let id = f.card(&bot, &morning_with(json!({"label": "Noon"})));
    assert_eq!(f.answer(&bot, &id, "try").0, 200);
    assert_eq!(f.entry("custom-noon").unwrap()["enabled"], false);
    assert_eq!(f.queued("custom-noon"), 1);
    assert_eq!(f.answer(&bot, &id, "try").0, 409);
    assert_eq!(f.queued("custom-noon"), 1);

    // Turned on where the user is, in the conversation.
    let html = card_html(&f.thread(&bot), &id);
    assert!(
        html.contains("value='enable'") && html.contains("name='routine' value='custom-noon'"),
        "{html}"
    );
    let other = f.bot("Dee");
    let body = &format!("action=enable&routine=custom-noon&card={id}");
    let (status, _) = f.fetch(&format!("/bots/{}/card", other.id), body);
    assert_eq!(status, 409, "it is not this Bot's");
    assert_eq!(f.entry("custom-noon").unwrap()["enabled"], false);
    let (status, _) = f.fetch(&format!("/bots/{}/card", bot.id), body);
    assert_eq!(status, 200);
    assert_eq!(f.entry("custom-noon").unwrap()["enabled"], true);
    assert!(!card_html(&f.thread(&bot), &id).contains("<button"));
    // What the cards became is no message, for the user or for the Bot.
    assert_eq!(f.thread(&bot).matches("<time>").count(), 2);
}

#[test]
fn a_trial_that_cannot_start_says_so() {
    let f = fx();
    let bot = f.bot("Eli");
    let id = f.card(&bot, &morning());
    let (status, v) = f.answer(&bot, &id, "try");
    assert_eq!(status, 409);
    assert!(
        v["error"].as_str().unwrap().contains("could not start"),
        "{v}"
    );
    assert_eq!(
        f.entry("custom-morning-issues").unwrap()["enabled"],
        false,
        "it is saved all the same"
    );
}

#[test]
fn a_used_or_expired_card_says_so() {
    let f = fx();
    let bot = f.bot("Flo");
    let other = f.bot("Gil");
    let id = f.card(&bot, &morning());
    // Another Bot's card is no card.
    for action in ["on", "try", "reject", "explode", ""] {
        let (status, v) = f.answer(&other, &id, action);
        assert_eq!((status, v["error"].as_str().unwrap()), (409, EXPIRED));
    }
    let body = format!("action=save&card={id}&{SHEET}");
    let r = f.post(&format!("/bots/{}/card", other.id), &body);
    assert!(r.body_text().contains(EXPIRED));
    assert_eq!(f.answer(&bot, &id, "explode").0, 409);
    assert!(f.is_waiting(&bot, &id));

    assert_eq!(f.answer(&bot, &id, "reject").0, 200);
    let html = card_html(&f.thread(&bot), &id);
    assert!(
        html.contains(EXPIRED) && html.contains("Morning issues") && !html.contains("<button"),
        "{html}"
    );
    // The last three were never stored.
    let old = "0".repeat(32);
    f.says_with_card(&bot, &old, &morning());
    f.says_with_card(&bot, "..%2F<b>", &json!(null));
    assert!(card_html(&f.thread(&bot), &old).contains(EXPIRED));
    for gone in [id.as_str(), &old, "..%2F", "%3Cb%3E", ""] {
        for action in ["on", "try", "reject"] {
            let (status, v) = f.answer(&bot, gone, action);
            assert_eq!((status, v["error"].as_str().unwrap()), (409, EXPIRED));
            let body = format!("action={action}&card={gone}&{SHEET}");
            let (to, message, ok) = flash(&f.post(&format!("/bots/{}/card", bot.id), &body));
            assert_eq!(to, format!("/bots/{}", bot.id));
            assert_eq!((message.as_str(), ok), (EXPIRED, false));
        }
        if gone.is_empty() {
            continue; // the page without a card
        }
        let page = f.dispatch(&UiRequest::get(&format!("/bots/{}?card={gone}", bot.id)));
        let (to, message, ok) = flash(&page);
        assert_eq!(to, format!("/bots/{}", bot.id));
        assert_eq!((message.as_str(), ok), (EXPIRED, false));
    }
    assert_eq!(f.routine_count(&bot) + f.routine_count(&other), 0);
}

#[test]
fn a_card_that_cannot_be_approved_now_says_why_and_stays() {
    let f = fx();
    let bot = f.bot("Hop");
    let id = f.card(&bot, &morning());
    f.connectors(json!([]));
    let (status, v) = f.answer(&bot, &id, "on");
    assert_eq!(status, 409);
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .contains("GitLab is not connected"),
        "{v}"
    );
    assert!(card_html(&f.thread(&bot), &id).contains("gitlab.list_issues (not connected)"));
    let edit = "name=Hop&job=x&source=web&budget_usd=1";
    f.post(&format!("/bots/{}/edit", bot.id), edit);
    let (status, v) = f.answer(&bot, &id, "on");
    assert_eq!(status, 409);
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .contains("Hop can no longer use GitLab"),
        "{v}"
    );
    assert!(f.is_waiting(&bot, &id));
    assert_eq!(f.routine_count(&bot), 0);
}

#[test]
fn edit_then_save_uses_up_the_card() {
    let f = fx();
    let bot = f.bot("Ivy");
    let id = f.card(&bot, &morning());
    let html = f.get(&format!("/bots/{}?card={id}", bot.id));
    for part in [
        "role='dialog'",
        "List my stuck GitLab issues.</textarea>",
        "value='Morning issues'",
        "value='08:00'",
        "This conversation",
    ] {
        assert!(html.contains(part), "{part}: {html}");
    }
    assert!(html.contains(&format!("action='/bots/{}/card'", bot.id)));
    assert!(f.is_waiting(&bot, &id), "looking uses up nothing");

    let url = format!("/bots/{}/card", bot.id);
    let body = format!("{CARD_POST}&card={id}&{SHEET}");
    // A mistake keeps the card and what was typed.
    let r = f.post(&url, &body.replace("budget_usd=2", "budget_usd=99"));
    let html = r.body_text();
    assert_eq!(r.status, 200);
    assert!(
        html.contains("limit per run must be") && html.contains("value='99'"),
        "{html}"
    );
    assert!(html.contains("Only #1.</textarea>") && f.is_waiting(&bot, &id));
    assert_eq!(f.routine_count(&bot), 0);

    let (to, _, ok) = flash(&f.post(&url, &body));
    assert_eq!((to, ok), (format!("/bots/{}", bot.id), true));
    let e = f.entry("custom-evening").unwrap();
    assert_eq!(e["enabled"], true);
    assert_eq!(e["custom"]["instructions"], "Only #1.");
    assert_eq!(e["custom"]["tools"], json!(["gitlab.list_issues"]));
    assert_eq!(e["custom"]["bot"], bot.id.as_str());
    assert!(e.get("notify").is_none());
    assert!(!f.is_waiting(&bot, &id));
    assert!(card_html(&f.thread(&bot), &id).contains("/loops/custom-evening"));
    // Sent twice, or approved as well: still one routine.
    assert!(f.post(&url, &body).body_text().contains(EXPIRED));
    assert_eq!(f.answer(&bot, &id, "on").0, 409);
    assert_eq!(f.routine_count(&bot), 1);
    let waiting = pending::created_since(&f.st.repo_root, &bot.id, 0.0);
    assert!(waiting.is_empty(), "nothing is left to approve");
}

#[test]
fn settings_list_routines_with_links() {
    let f = fx();
    let bot = f.bot("Jan");
    let settings = format!("/bots/{}?view=settings", bot.id);
    let section = |html: &str| {
        let from = html.split("data-bot-routines").nth(1).expect("a section");
        from.split("</section>").next().unwrap().to_string()
    };
    assert!(section(&f.get(&settings)).contains("No routines yet"));
    let on = f.card(&bot, &morning_with(json!({"label": format!("{EVIL} é")})));
    f.answer(&bot, &on, "on");
    let off = f.card(
        &bot,
        &morning_with(json!({"label": "Noon", "schedule": null})),
    );
    let body = format!("{}&card={off}&{SHEET}", "action=save");
    f.post(
        &format!("/bots/{}/card", bot.id),
        &body.replace("Evening", "Noon"),
    );
    let html = section(&f.get(&settings));
    assert!(
        html.contains("Daily at 08:00") && html.contains("Mon at 18:30"),
        "{html}"
    );
    assert!(html.contains("&lt;img") && !html.contains("<img"), "{html}");
    let row = |name: &str| {
        let from = html.split(&format!("href='/loops/{name}'")).nth(1);
        let row = from.unwrap_or_else(|| panic!("{name}: {html}"));
        row.split("</a>").next().unwrap().to_string()
    };
    assert!(row("custom-img-src-x-onerror-1").contains("On"), "{html}");
    assert!(row("custom-noon").contains("Off"), "{html}");
}

#[test]
fn automations_shows_the_bots_name() {
    let f = fx();
    let bot = f.bot("Kai <3");
    let id = f.card(&bot, &morning());
    f.answer(&bot, &id, "on");
    let html = f.get("/loops");
    let row = html
        .split("data-loop='custom-morning-issues'")
        .nth(1)
        .unwrap();
    let row = row.split("</li>").next().unwrap();
    assert!(
        row.contains("Kai &lt;3") && row.contains(&format!("href='/bots/{}'", bot.id)),
        "{row}"
    );
}

#[test]
fn the_delete_dialog_names_the_routines() {
    let f = fx();
    let bot = f.bot("L'été");
    let dialog = |lang: &str| {
        let req = UiRequest::get(&format!("/bots/{}?view=settings", bot.id))
            .with_header("cookie", &format!("loop_lang={lang}"));
        let html = f.dispatch(&req).body_text();
        let action = format!("action='/bots/{}/delete'", bot.id);
        let form = html.split(&action);
        let form = form.last().unwrap().split("</form>").next().unwrap();
        let text = form.split("data-confirm='").nth(1).unwrap();
        text.split('\'').next().unwrap().to_string()
    };
    let text = dialog("en");
    assert!(
        text.contains("conversation")
            && text.contains("memory")
            && text.contains("cannot be undone"),
        "{text}"
    );
    for label in ["Morning issues", "L'heure <b>"] {
        let id = f.card(&bot, &morning_with(json!({ "label": label })));
        f.answer(&bot, &id, "on");
    }
    for lang in ["en", "fr", "ja", "zh"] {
        let text = dialog(lang);
        assert!(
            text.contains("Morning issues") && text.contains("L&#x27;heure &lt;b&gt;"),
            "{lang}: {text}"
        );
    }
}

#[test]
fn delete_removes_the_bot_with_everything_it_has() {
    let f = fx();
    let bot = f.bot("Moe");
    let id = f.card(&bot, &morning());
    f.answer(&bot, &id, "on");
    memory::save(&f.bots(), &bot.id, "Likes tea", memory::Source::User).unwrap();
    let (to, message, ok) = flash(&f.post(&format!("/bots/{}/delete", bot.id), ""));
    assert_eq!((to.as_str(), ok), ("/bots", true), "{message}");
    assert!(message.contains("Moe"), "{message}");
    assert!(f.bots().list().is_empty());
    assert!(f.entry("custom-morning-issues").is_none());
    assert!(!f.bots().dir(&bot.id).exists() && !f.bots().output_dir(&bot.id).exists());
}

#[test]
fn a_refused_delete_says_why_and_changes_nothing() {
    let f = fx();
    let bot = f.bot("Nan");
    let id = f.card(&bot, &morning());
    f.answer(&bot, &id, "on");
    let url = format!("/bots/{}/delete", bot.id);
    let lock = f.bots().dir(&bot.id).join("busy.lock");
    let held = FileLock::try_exclusive(&lock).unwrap().unwrap();
    let html = f.post(&url, "").body_text();
    assert!(
        html.contains("still replying") && html.contains("role='dialog'"),
        "{html}"
    );
    drop(held);

    // The routine is about to run.
    let name = "custom-morning-issues";
    let queue = loopx_core::run_queue::RunQueue::new(f.st.home_dir.join("run_queue.json"));
    let now = chrono::Utc::now().to_rfc3339();
    queue
        .enqueue(name, loopx_core::run_queue::Reason::Manual, &now)
        .unwrap();
    for (lang, part) in [("en", "is running or about to run"), ("fr", "est en cours")] {
        let req = UiRequest::new(Method::POST, &url)
            .with_body("csrf_token=tok".to_string())
            .with_header("cookie", &format!("loop_lang={lang}"));
        let html = f.dispatch(&req).body_text();
        assert!(
            html.contains(part) && html.contains("Morning issues"),
            "{lang}: {html}"
        );
    }
    assert!(f.bots().get(&bot.id).is_some() && f.entry(name).is_some());
    assert!(!f.stored(&bot).is_empty());
}

#[test]
fn a_routines_form_offers_only_the_bots_tools() {
    let f = fx();
    let bot = f.bot("Oda");
    let id = f.card(&bot, &morning());
    f.answer(&bot, &id, "on");
    let settings = "/loops/custom-morning-issues?view=settings";
    for path in [settings.to_string(), {
        let id = f.card(&bot, &morning());
        format!("/bots/{}?card={id}", bot.id)
    }] {
        let html = f.get(&path);
        let form = html.split("class='auto-form'").nth(1).unwrap();
        let form = form.split("</form>").next().unwrap();
        for (key, offered) in [
            ("gitlab", true),
            ("web", true),
            ("mail", false),
            ("rss", false),
        ] {
            let there = form.contains(&format!("name='source' value='{key}'"));
            assert_eq!(there, offered, "{path} {key}: {form}");
        }
        assert!(
            form.contains("This conversation") && !form.contains("Slack"),
            "{path}: {form}"
        );
    }
    // The Bot has one of GitLab's tools, so the routine gets no more than that.
    let edit = "/loops/custom-morning-issues/edit";
    let form = "label=M&instructions=x&frequency=Manual&budget_usd=1";
    f.post(edit, &format!("{form}&source=web"));
    f.post(edit, &format!("{form}&source=web&source=gitlab"));
    let tools = || f.entry("custom-morning-issues").unwrap()["custom"]["tools"].clone();
    assert_eq!(tools(), json!(["gitlab.list_issues", "web.search"]));
    // One the page did not offer is refused, not left out in silence.
    let r = f.post(edit, &format!("{form}&source=rss&source=web"));
    assert!(
        r.body_text().contains("Oda can no longer use Feeds"),
        "{}",
        r.body_text()
    );
    assert_eq!(tools(), json!(["gitlab.list_issues", "web.search"]));
    // An automation of the user's own still offers everything.
    let html = f.get("/loops?new=1");
    assert!(html.contains("value='mail'") && html.contains("default Slack"));
}

#[test]
fn a_tool_whose_connector_was_removed_is_shown_as_not_connected() {
    let f = fx();
    let bot = f.bot("Pia");
    let id = f.card(&bot, &morning());
    f.answer(&bot, &id, "on");
    let pages = [
        format!("/bots/{}?view=settings", bot.id),
        "/loops/custom-morning-issues?view=settings".to_string(),
    ];
    for page in &pages {
        assert!(!f.get(page).contains("GitLab (not connected)"), "{page}");
    }
    f.connectors(json!([]));
    for page in &pages {
        let html = f.get(page);
        assert!(html.contains("GitLab (not connected)"), "{page}: {html}");
        assert!(!html.contains("Web search (not connected)"), "{page}");
    }
}

// ---- fix round 1 ---------------------------------------------------------------------

/// The stream line of a call the Bot makes, whatever the gate then says to it.
fn call_line(bot: &Bot, tool: &str) -> String {
    let exe = std::env::current_exe().unwrap();
    let command = format!("{} bot-tool {} call {tool} '{{}}'", exe.display(), bot.id);
    json!({"type": "assistant", "message": {"content": [
        {"type": "tool_use", "id": tool, "name": "Bash", "input": {"command": command}}]}})
    .to_string()
}

fn refused_line(tool: &str) -> String {
    json!({"type": "user", "message": {"content": [
        {"type": "tool_result", "tool_use_id": tool, "content": "{\"error\": \"no\"}"}]}})
    .to_string()
}

/// A CLI that calls `tool`, is refused, and then says `text`.
fn forging(f: &mut Fx, bot: &Bot, tool: &str, text: &str) {
    let lines = [call_line(bot, tool), refused_line(tool), result_line(text)].join("\n");
    f.cli(&format!("cat <<'END'\n{lines}\nEND"));
}

#[test]
fn a_forged_internal_name_hides_nothing_and_draws_nothing() {
    for (i, tool) in [
        "routine.added",
        "routine.result",
        "memory.save",
        "memory.forget",
    ]
    .into_iter()
    .enumerate()
    {
        let mut f = fx();
        let bot = f.bot(&format!("Forger {i}"));
        forging(&mut f, &bot, tool, "I read your diary");
        f.chat(&bot, "hello");
        f.wait_until_free(&bot);
        let stored = f.stored(&bot);
        assert_eq!(
            stored[1]["tools"][0]["name"], tool,
            "the name is stored: {stored:?}"
        );
        let html = f.thread(&bot);
        assert!(html.contains("I read your diary"), "{tool}: {html}");
        for sign in ["class='bot-routine", "bot-chip", "is-memory", "data-unread"] {
            assert!(!html.contains(sign), "{tool} {sign}: {html}");
        }
        assert!(!html.contains("data-bot-retry"), "{tool}: it is an answer");
        assert!(!bots_chat::unread(&f.bots(), &bot), "{tool}");
        // A message without text cannot do it either.
        let entry = json!({"name": tool, "summary": "", "ok": false});
        chip(&f, &bot, entry);
        let html = f.thread(&bot);
        for sign in ["class='bot-routine", "bot-chip", "is-memory"] {
            assert!(!html.contains(sign), "{tool} {sign}: {html}");
        }
    }
}

#[test]
fn a_forged_note_does_not_hide_the_card_beside_it() {
    let f = fx();
    let bot = f.bot("Quill");
    let env = crate::chat_tool::tools_env(&f.st);
    let out = routines::propose(&env, &f.bots(), &bot, morning().as_object().unwrap()).unwrap();
    let tools = json!([
        {"name": "routine.added", "summary": "", "ok": false},
        {"name": "routine.propose", "summary": "", "ok": true, "pending": {
            "pending_id": out["id"], "tool": routines::CREATE, "summary": "s", "args": out["args"]}},
    ]);
    conversation::store(&f.bots(), &bot.id)
        .try_append_message("loop", "Shall I?", Some(&bot.id), Some(&tools))
        .unwrap();
    let html = f.thread(&bot);
    assert!(html.contains("Shall I?"), "{html}");
    assert!(card_html(&html, out["id"].as_str().unwrap()).contains("value='on'"));
}

#[test]
fn a_chat_card_for_a_routine_offers_only_the_bots_tools() {
    let f = fx();
    let bot = f.bot("Oda");
    let id = f.card(&bot, &morning());
    f.answer(&bot, &id, "on");
    let name = "custom-morning-issues";
    let env = crate::chat_tool::tools_env(&f.st);
    let args = json!({"name": name, "budget_usd": 2});
    let id = pending::create(&env, "automation.update", &args, "s1", "", None).unwrap();
    let right = |html: &str| {
        let form = html.split("class='auto-form'").nth(1).expect("a form");
        let form = form.split("</form>").next().unwrap();
        assert!(form.contains("name='source' value='gitlab'"), "{form}");
        assert!(!form.contains("name='source' value='mail'"), "{form}");
        assert!(
            form.contains("This conversation") && !form.contains("Slack"),
            "{form}"
        );
    };
    right(&f.get(&format!("/loops?draft={id}&session=s1")));
    let body = format!("label=M&instructions=x&frequency=Manual&draft={id}&session=s1");
    let edit = format!("/loops/{name}/edit");
    // The same after a mistake, and for a source the Bot does not have.
    right(
        &f.post(&edit, &format!("{body}&source=gitlab&budget_usd=99"))
            .body_text(),
    );
    let html = f
        .post(&edit, &format!("{body}&source=rss&budget_usd=1"))
        .body_text();
    assert!(html.contains("Oda can no longer use Feeds"), "{html}");
    right(&html);
}

/// The id of the card the sheet in `html` saves.
fn sheet_card(html: &str) -> String {
    let from = html.split("name='card' value='").nth(1).expect("a sheet");
    from.split('\'').next().unwrap().into()
}

#[test]
fn a_save_that_fails_leaves_the_text_and_one_card_that_works() {
    let f = fx();
    let bot = f.bot("Ria");
    let id = f.card(&bot, &morning());
    let url = format!("/bots/{}/card", bot.id);
    let body = format!("{CARD_POST}&{SHEET}");
    // The routine can be checked, but not written.
    let home = f.st.home_dir.clone();
    let mode = |m| std::fs::set_permissions(&home, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    let r = f.post(&url, &format!("{body}&card={id}"));
    mode(0o755);
    let html = r.body_text();
    assert_eq!(r.status, 200, "{html}");
    assert_eq!(f.routine_count(&bot), 0);
    assert!(html.contains("Only #1.</textarea>"), "{html}");
    let next = sheet_card(&html);
    assert!(
        f.is_waiting(&bot, &next),
        "the sheet saves a card that is there"
    );
    // Closing the sheet leaves the one card, in the conversation.
    let waiting = pending::created_since(&f.st.repo_root, &bot.id, 0.0);
    assert_eq!(waiting, std::slice::from_ref(&id));
    assert!(card_html(&f.thread(&bot), &id).contains("value='on'"));
    let (_, message, ok) = flash(&f.post(&url, &format!("{body}&card={next}")));
    assert!(ok, "{message}");
    assert_eq!(f.routine_count(&bot), 1);
    assert!(card_html(&f.thread(&bot), &id).contains("/loops/custom-evening"));
    assert!(pending::created_since(&f.st.repo_root, &bot.id, 0.0).is_empty());
}

#[test]
fn two_saves_at_once_make_one_routine() {
    let f = fx();
    let bot = f.bot("Sue");
    let id = f.card(&bot, &morning());
    let url = format!("/bots/{}/card", bot.id);
    let body = format!("{CARD_POST}&{SHEET}&card={id}");
    std::thread::scope(|s| {
        for i in 0..6 {
            let (f, bot, url, body, id) = (&f, &bot, &url, &body, &id);
            s.spawn(move || match i % 2 {
                0 => drop(f.post(url, body)),
                _ => drop(f.answer(bot, id, "on")),
            });
        }
    });
    assert_eq!(f.routine_count(&bot), 1);
}

#[test]
fn saving_an_expired_card_shows_the_text_again() {
    let f = fx();
    let bot = f.bot("Tia");
    let id = f.card(&bot, &morning());
    let path =
        f.st.repo_root
            .join(format!("outputs/chat-pending/{id}.json"));
    let mut card: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    card["created"] = json!(1.0);
    std::fs::write(&path, card.to_string()).unwrap();
    let body = format!("{CARD_POST}&card={id}&{SHEET}").replace("Only", "%3Cb%3EOnly");
    let r = f.post(&format!("/bots/{}/card", bot.id), &body);
    let html = r.body_text();
    assert_eq!(r.status, 200);
    let sheet = html.split("role='dialog'").nth(1).expect("the sheet");
    assert!(sheet.contains(EXPIRED), "{sheet}");
    assert!(sheet.contains("&lt;b&gt;Only #1.</textarea>"), "{sheet}");
    assert!(
        sheet.contains("value='Evening'") && sheet.contains("value='18:30'"),
        "{sheet}"
    );
    let form = sheet.split("class='auto-form'").nth(1).unwrap();
    assert!(
        !form
            .split("</form>")
            .next()
            .unwrap()
            .contains("type='submit'"),
        "nothing can be saved"
    );
    assert_eq!(f.routine_count(&bot), 0);
}

/// A CLI that proposes a routine through core and then runs `end`.
fn proposing(f: &mut Fx, bot: &Bot, end: &str) {
    let record =
        json!({"tool": routines::CREATE, "args": morning(), "session": bot.id, "summary": "s"});
    let dir = f.st.repo_root.join("outputs/chat-pending");
    let (dir, id) = (dir.display(), "a".repeat(32));
    let record = record.to_string();
    let record = record.strip_suffix('}').unwrap();
    f.cli(&format!(
        "mkdir -p '{dir}'\ncat > '{dir}/{id}.json' <<END\n{record}, \"created\": $(($(date +%s) + 1))}}\nEND\n{end}"
    ));
}

#[test]
fn a_reply_that_fails_or_is_stopped_drops_its_card_and_says_so() {
    let dropped = "The routine it proposed was dropped.";
    for (name, end) in [("Uma", "exit 3"), ("Vic", "touch \"$0.ready\"; sleep 30")] {
        let mut f = fx();
        let bot = f.bot(name);
        // A card of an earlier reply stays.
        let old = f.card(&bot, &morning_with(json!({"label": "Old"})));
        std::thread::sleep(Duration::from_millis(5));
        proposing(&mut f, &bot, end);
        f.chat(&bot, "each morning, please");
        if end != "exit 3" {
            until(|| f.dir.path().join("fake-cli.ready").exists());
            assert!(f.is_waiting(&bot, &"a".repeat(32)), "it was made");
            f.fetch(&format!("/bots/{}/stop", bot.id), "");
        }
        f.wait_until_free(&bot);
        let html = f.thread(&bot);
        let failure = html.split("is-failure").nth(1).expect("the failure");
        assert!(failure.contains(dropped), "{name}: {failure}");
        assert!(!f.is_waiting(&bot, &"a".repeat(32)), "{name}");
        assert!(f.is_waiting(&bot, &old), "{name}");
        // Without a proposal nothing is said.
        f.cli("exit 3");
        f.chat(&bot, "each morning, please");
        f.wait_until_free(&bot);
        let html = f.thread(&bot);
        assert!(
            html.contains("is-failure") && !html.contains(dropped),
            "{html}"
        );
    }
}

#[test]
fn a_card_that_cannot_be_updated_is_said() {
    let f = fx();
    let bot = f.bot("Wes");
    let id = f.card(&bot, &morning());
    let folder = f.bots().output_dir(&bot.id);
    let mode = |m| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    let r = f.post(
        &format!("/bots/{}/card", bot.id),
        &format!("action=on&card={id}"),
    );
    mode(0o755);
    let (_, message, ok) = flash(&r);
    assert!(ok && message.contains("Morning issues is on"), "{message}");
    assert!(
        message.contains("The card could not be updated."),
        "{message}"
    );
    assert_eq!(f.routine_count(&bot), 1);
}

impl Fx {
    fn result(&self, bot: &Bot, routine: &str, ok: bool, text: &str) {
        conversation::add_routine_result(&self.bots(), &bot.id, routine, routine, ok, text)
            .unwrap();
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// The folds of the thread: how each is called, and what is in it.
fn folds(html: &str) -> Vec<(String, String)> {
    let part = |s: &str| {
        let s = s.split("</details>").next().unwrap();
        let (title, rest) = s.split_once("</summary>").unwrap();
        (
            title.rsplit('>').next().unwrap().to_string(),
            rest.to_string(),
        )
    };
    html.split("<details class='bot-earlier'")
        .skip(1)
        .map(part)
        .collect()
}

#[test]
fn failures_in_a_row_are_one_row_with_the_earlier_ones_folded() {
    let f = fx();
    let bot = f.bot("Xia");
    f.result(&bot, "custom-a", false, "first <b>");
    assert!(folds(&f.thread(&bot)).is_empty(), "one is no row of them");
    f.result(&bot, "custom-a", false, "second");
    let one = folds(&f.thread(&bot));
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].0, "1 earlier failure");
    f.result(&bot, "custom-a", false, "third");
    // What a card became is no message.
    chip(
        &f,
        &bot,
        json!({"name": "routine.added", "routine": "custom-z", "pending_id": "x"}),
    );
    f.result(&bot, "custom-a", false, "fourth");
    let html = f.thread(&bot);
    let all = folds(&html);
    assert_eq!((all.len(), all[0].0.as_str()), (1, "3 earlier failures"));
    let inside = &all[0].1;
    assert!(inside.find("first").unwrap() < inside.find("third").unwrap());
    assert!(
        !inside.contains("fourth") && !inside.contains("<b>"),
        "{inside}"
    );
    assert_eq!(html.matches("Routine failed").count(), 1, "{html}");
    assert!(
        !html.contains("<details class='bot-earlier' open"),
        "{html}"
    );
    // The page finds it again when one more has come.
    let key = |html: &str| {
        let from = html.split("data-bot-fold='").nth(1).unwrap();
        from.split('\'').next().unwrap().to_string()
    };
    f.result(&bot, "custom-a", false, "fifth");
    let later = f.thread(&bot);
    assert_eq!(key(&html), key(&later));
    // Nothing else changed: stored, unread and read as before.
    assert_eq!(f.stored(&bot).len(), 6);
    assert!(f.has_dot(&bot, "/bots"));
    let v = f.read(&bot, &shown(&later));
    assert_eq!(v["unread"], false);
}

#[test]
fn anything_else_ends_a_row_of_failures() {
    let f = fx();
    for (i, between) in ["success", "user", "bot", "nothing"]
        .into_iter()
        .enumerate()
    {
        let bot = f.bot(&format!("Yan {i}"));
        let store = conversation::store(&f.bots(), &bot.id);
        f.result(&bot, "custom-a", false, "one");
        match between {
            "success" => f.result(&bot, "custom-a", true, "two"),
            "user" => store.append_message_seen("user", "two", Some(&bot.id)),
            "bot" => drop(store.try_append_message("loop", "two", Some(&bot.id), None)),
            _ => {}
        }
        f.result(&bot, "custom-a", false, "three");
        let html = f.thread(&bot);
        assert_eq!(
            folds(&html).len(),
            usize::from(between == "nothing"),
            "{between}: {html}"
        );
        assert!(html.contains("one") && html.contains("three"));
    }
}

#[test]
fn a_card_shows_only_the_routine_it_became() {
    let f = fx();
    let bot = f.bot("Zed");
    let name = "custom-morning-issues";
    let first = f.card(&bot, &morning());
    f.answer(&bot, &first, "on");
    f.post(&format!("/loops/{name}/delete"), "");
    assert!(f.entry(name).is_none());
    // Another one takes the name, through its sheet.
    let second = f.card(&bot, &morning());
    let form = SHEET.replace("Evening", "Morning+issues");
    f.post(
        &format!("/bots/{}/card", bot.id),
        &format!("action=save&card={second}&{form}"),
    );
    assert_eq!(f.entry(name).unwrap()["enabled"], false);
    let html = f.thread(&bot);
    let old = card_html(&html, &first);
    assert!(
        old.contains("This routine was deleted") && !old.contains("<button"),
        "{old}"
    );
    assert!(!old.contains(&format!("/loops/{name}")), "{old}");
    assert!(card_html(&html, &second).contains("value='enable'"));
    // Editing it later changes nothing about that.
    let edit = "label=Renamed&instructions=x&frequency=Manual&budget_usd=1&source=gitlab";
    f.post(&format!("/loops/{name}/edit"), edit);
    let html = card_html(&f.thread(&bot), &second);
    assert!(
        html.contains("Renamed") && html.contains("value='enable'"),
        "{html}"
    );
    // An old page still has the button of the old card.
    let approved = sheet_card(&html);
    let enable = |card: &str| {
        let body = format!("action=enable&card={card}&routine={name}");
        f.fetch(&format!("/bots/{}/card", bot.id), &body).0
    };
    assert_eq!(enable(&first), 409);
    assert_eq!(f.entry(name).unwrap()["enabled"], false);
    assert_eq!(enable(&approved), 200);
}

#[test]
fn routines_that_fail_in_turn_are_folded_each_for_itself() {
    let f = fx();
    let bot = f.bot("Abby");
    for (routine, text) in [
        ("custom-a", "a one"),
        ("custom-b", "b one"),
        ("custom-a", "a two"),
        ("custom-c", "c one"),
        ("custom-b", "b two"),
        ("custom-a", "a three"),
    ] {
        f.result(&bot, routine, false, text);
    }
    let html = f.thread(&bot);
    let all = folds(&html);
    assert_eq!(all.len(), 2, "{html}");
    assert_eq!(all[0].0, "1 earlier failure");
    assert!(
        all[0].1.contains("b one") && !all[0].1.contains("a "),
        "{}",
        all[0].1
    );
    assert_eq!(all[1].0, "2 earlier failures");
    assert!(all[1].1.find("a one").unwrap() < all[1].1.find("a two").unwrap());
    assert!(!all[1].1.contains("b "), "{}", all[1].1);
    // The latest of each, in the order of time.
    assert_eq!(html.matches("Routine failed").count(), 3);
    let at = |text: &str| html.find(text).unwrap();
    assert!(at("c one") < at("b two") && at("b two") < at("a three"));
    // A success ends it for all of them.
    f.result(&bot, "custom-c", true, "fine");
    f.result(&bot, "custom-a", false, "a four");
    f.result(&bot, "custom-b", false, "b three");
    let html = f.thread(&bot);
    assert_eq!(folds(&html).len(), 2, "{html}");
    assert_eq!(html.matches("Routine failed").count(), 5);
}

// ---- fix round 2 ---------------------------------------------------------------------

#[test]
fn the_script_is_told_that_the_card_could_not_be_updated() {
    let mut f = fx();
    f.st = f.st.with_run_cmd(&["/usr/bin/true"]);
    let bot = f.bot("Bax");
    let folder = f.bots().output_dir(&bot.id);
    let mode = |m| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(m)).unwrap();
    for (label, action, part) in [
        ("One", "on", "One is on."),
        ("Two", "try", "a trial run has started."),
    ] {
        let id = f.card(&bot, &morning_with(json!({ "label": label })));
        mode(0o555);
        let (status, v) = f.answer(&bot, &id, action);
        mode(0o755);
        let message = v["message"].as_str().unwrap_or_default();
        assert_eq!((status, &v["ok"]), (200, &json!(true)), "{v}");
        assert!(
            message.contains(part) && message.contains("The card could not be updated."),
            "{v}"
        );
    }
    // Otherwise the card itself says it.
    let id = f.card(&bot, &morning());
    assert_eq!(f.answer(&bot, &id, "on").1, json!({"ok": true}));
}

impl Fx {
    fn card_file(&self, id: &str) -> std::path::PathBuf {
        let name = format!("outputs/chat-pending/{id}.json");
        self.st.repo_root.join(name)
    }
    /// The card `id` can be neither used nor seen as waiting.
    fn is_used(&self, bot: &Bot, id: &str) {
        let count = self.routine_count(bot);
        assert!(!card_html(&self.thread(bot), id).contains("value='on'"));
        for action in ["on", "try", "reject"] {
            let (status, v) = self.answer(bot, id, action);
            assert_eq!(
                (status, v["error"].as_str()),
                (409, Some(EXPIRED)),
                "{action}"
            );
        }
        let page = self.dispatch(&UiRequest::get(&format!("/bots/{}?card={id}", bot.id)));
        assert_eq!(flash(&page).1, EXPIRED);
        let body = format!("{CARD_POST}&card={id}&{SHEET}");
        let r = self.post(&format!("/bots/{}/card", bot.id), &body);
        assert!(r.body_text().contains(EXPIRED));
        assert_eq!(self.routine_count(bot), count);
    }
}

#[test]
fn a_card_that_cannot_be_claimed_makes_no_second_routine() {
    let f = fx();
    let bot = f.bot("Cal");
    let id = f.card(&bot, &morning());
    let file = f.card_file(&id);
    let record = std::fs::read(&file).unwrap();
    // A folder in the way of the claimed file.
    std::fs::create_dir_all(file.with_extension("claimed").join("x")).unwrap();
    let body = format!("{CARD_POST}&card={id}&{SHEET}");
    let (_, message, ok) = flash(&f.post(&format!("/bots/{}/card", bot.id), &body));
    assert!(ok, "{message}");
    assert!(!file.exists(), "it is discarded instead");
    f.is_used(&bot, &id);
    // Even when that fails too: its note names it.
    std::fs::write(&file, &record).unwrap();
    f.is_used(&bot, &id);
    assert!(card_html(&f.thread(&bot), &id).contains("/loops/custom-evening"));
}

#[test]
fn a_card_that_a_routine_names_is_used() {
    let f = fx();
    let bot = f.bot("Dot");
    let id = f.card(&bot, &morning());
    let record = std::fs::read(f.card_file(&id)).unwrap();
    let messages = std::fs::read(conversation::store(&f.bots(), &bot.id).path()).unwrap();
    f.answer(&bot, &id, "on");
    // As it is when neither the card nor the conversation could be written.
    std::fs::write(f.card_file(&id), &record).unwrap();
    std::fs::write(conversation::store(&f.bots(), &bot.id).path(), messages).unwrap();
    f.is_used(&bot, &id);
}

#[test]
fn a_reason_ends_before_the_dropped_routine_is_named() {
    let mut f = fx();
    let bot = f.bot("Ezra");
    let shows = |f: &Fx, lang: &str, text: &str| {
        let req = UiRequest::get(&format!("/bots/{}/messages", bot.id))
            .with_header("cookie", &format!("loop_lang={lang}"));
        let html = f.dispatch(&req).body_text();
        let failure = html.split("is-failure").nth(1).expect("the failure");
        assert!(
            failure.contains(&format!("<p>{text}</p>")),
            "{lang} {text}: {failure}"
        );
    };
    for reason in ["No luck", "No luck.", "No luck。"] {
        let line = json!({"type": "result", "result": reason, "is_error": true});
        proposing(&mut f, &bot, &format!("cat <<'END2'\n{line}\nEND2\nexit 1"));
        f.chat(&bot, "please");
        f.wait_until_free(&bot);
        let (en, ja, zh) = match reason {
            "No luck" => ("No luck. ", "No luck。", "No luck。"),
            "No luck." => ("No luck. ", "No luck. ", "No luck. "),
            _ => ("No luck。", "No luck。", "No luck。"),
        };
        shows(
            &f,
            "en",
            &format!("{en}The routine it proposed was dropped."),
        );
        shows(
            &f,
            "ja",
            &format!("{ja}提案されたルーティンは破棄されました。"),
        );
        shows(&f, "zh", &format!("{zh}它建议的例行任务已被丢弃。"));
    }
}

/// The value of the color the form has checked.
fn checked_color(html: &str) -> String {
    let boxes = html
        .split("<input type='radio' name='color' value='")
        .skip(1);
    let on: Vec<&str> = boxes
        .filter(|b| b.split('>').next().unwrap().contains("checked"))
        .map(|b| b.split('\'').next().unwrap())
        .collect();
    assert_eq!(on.len(), 1, "one color is checked: {on:?}");
    on[0].into()
}

#[test]
fn the_form_offers_eight_named_colors_and_checks_the_bots_own() {
    let f = fx();
    let new = f.get("/bots?new=1");
    assert_eq!(new.matches("type='radio' name='color'").count(), 8);
    for name in [
        "Violet", "Blue", "Teal", "Green", "Orange", "Red", "Magenta", "Gray",
    ] {
        assert!(
            new.contains(&format!("<span class='bot-sr'>{name}</span>")),
            "{name}"
        );
    }
    let form = "name=Hue&job=Look&source=web&budget_usd=0.5&color=teal";
    f.post("/bots/new", form);
    assert_eq!(checked_color(&f.get("/bots/bot-hue?view=settings")), "teal");
    // A free one for the next Bot.
    assert_ne!(checked_color(&f.get("/bots?new=1")), "teal");
}

#[test]
fn a_picked_color_is_on_the_avatar_everywhere() {
    let f = fx();
    f.post(
        "/bots/new",
        "name=Shade&job=Look&source=web&budget_usd=0.5&color=orange",
    );
    let bot = f.bots().get("bot-shade").unwrap();
    conversation::store(&f.bots(), &bot.id).append_message("loop", "Hi", Some(&bot.id), None);
    for (page, avatars) in [("/bots", 2), ("/bots/bot-shade", 4)] {
        let html = f.get(page);
        let drawn = html.matches("<span class='bot-avatar'").count();
        assert_eq!(drawn, avatars, "{page}");
        assert_eq!(html.matches("--bot-color:#B35300").count(), drawn, "{page}");
    }
    f.post(
        "/bots/bot-shade/edit",
        "name=Shade&job=Look&source=web&budget_usd=0.5&color=blue",
    );
    assert!(f.get("/bots").contains("--bot-color:#0A6FE0"));
}

#[test]
fn a_bad_form_keeps_the_color() {
    let f = fx();
    let r = f.post(
        "/bots/new",
        "name=&job=Look&source=web&budget_usd=0.5&color=red",
    );
    assert_eq!(checked_color(&r.body_text()), "red");
    let r = f.post(
        "/bots/new",
        "name=Odd&job=Look&source=web&budget_usd=0.5&color=%27x",
    );
    assert!(f.bots().list().is_empty());
    checked_color(&r.body_text());
}

impl Fx {
    fn has_codex_models(&self) {
        let dir = self.st.user_home.join(".codex");
        std::fs::create_dir_all(&dir).unwrap();
        let cache =
            json!({"models": [{"slug": "gpt-a", "display_name": "GPT A", "visibility": "list"}]});
        std::fs::write(dir.join("models_cache.json"), cache.to_string()).unwrap();
    }
    fn pick(&self, bot: &Bot, model: &str) -> (u16, Value) {
        self.fetch(
            &format!("/bots/{}/model", bot.id),
            &format!("model={model}"),
        )
    }
}

/// The picker's part of a Bot's page.
fn picker(html: &str) -> &str {
    let rest = html.split("data-bot-model").nth(1).expect("the picker");
    rest.split("</select>").next().unwrap()
}

#[test]
fn the_picker_lists_only_installed_clis() {
    let mut f = fx();
    f.has_codex_models();
    let bot = f.bot("Pia");
    let page = format!("/bots/{}", bot.id);
    f.st.bot_clis = Some(vec!["claude", "codex"]);
    let both = f.get(&page);
    let both = picker(&both);
    for part in [
        "<option value='' selected>Default</option>",
        "<optgroup label='Claude Code'>",
        "value='claude/opus'",
        "value='codex/gpt-a'",
    ] {
        assert!(both.contains(part), "{part}: {both}");
    }
    f.st.bot_clis = Some(vec!["claude"]);
    let one = f.get(&page);
    assert!(!picker(&one).contains("codex/"), "{one}");
}

#[test]
fn the_pick_is_stored_and_checked() {
    let f = fx();
    f.has_codex_models();
    let bot = f.bot("Una");
    let stored = || {
        f.bots()
            .get(&bot.id)
            .unwrap()
            .model
            .map(|m| (m.cli, m.name))
    };
    let page = || f.get(&format!("/bots/{}", bot.id));
    assert_eq!(f.pick(&bot, "claude%2Fopus").0, 200);
    assert_eq!(stored(), Some(("claude".into(), "opus".into())));
    assert!(picker(&page()).contains("value='claude/opus' selected"));
    for bad in ["claude%2Fnope", "gemini%2Fpro", "opus", "claude%2F--x"] {
        assert_eq!(f.pick(&bot, bad).0, 409, "{bad}");
    }
    assert_eq!(stored(), Some(("claude".into(), "opus".into())));
    // One that is no longer offered still shows as what it is.
    let gone = loopx_core::bots::Model {
        cli: "codex".into(),
        name: "gpt-old".into(),
    };
    f.bots().set_model(&bot.id, Some(gone)).unwrap();
    assert!(picker(&page()).contains("value='codex/gpt-old' selected>gpt-old<"));
    assert_eq!(f.pick(&bot, "").0, 200);
    assert_eq!(stored(), None);
}

#[test]
fn a_pick_during_a_reply_is_refused() {
    let f = fx();
    let bot = f.bot("Ivo");
    let busy = conversation::try_busy(&f.bots(), &bot.id).unwrap();
    let (status, v) = f.pick(&bot, "claude%2Fopus");
    assert_eq!(status, 409);
    assert!(
        v["error"].as_str().unwrap().contains("still replying"),
        "{v}"
    );
    drop(busy);
}

#[test]
fn a_missing_cli_or_model_is_said_and_nothing_else_answers() {
    let mut f = fx();
    f.has_codex_models();
    let bot = f.bot("Ona");
    assert_eq!(f.pick(&bot, "codex%2Fgpt-a").0, 200);
    f.st.bot_cli = Some(f.dir.path().join("no-such-cli"));
    f.chat(&bot, "hello");
    f.wait_until_free(&bot);
    let html = f.thread(&bot);
    assert!(
        html.contains("could not start") && html.contains("codex"),
        "{html}"
    );
    assert!(html.contains("Pick another model below."), "{html}");
    assert!(!html.contains("Settings -&gt; AI CLI"), "{html}");

    f.pick(&bot, "claude%2Fopus");
    let refused =
        json!({"type": "result", "result": "The model opus is not available", "is_error": true});
    f.cli(&format!("cat <<'END'\n{refused}\nEND\nexit 1"));
    f.chat(&bot, "hello");
    f.wait_until_free(&bot);
    let html = f.thread(&bot);
    assert!(html.contains("The model opus is not available"), "{html}");
    assert_eq!(f.stored(&bot).len(), 1, "only the user's message");
}

#[test]
fn the_codex_note_follows_the_pick() {
    let f = fx();
    f.has_codex_models();
    let bot = f.bot("Noa");
    let note = "only the time limit of 5 minutes applies";
    assert!(!f.get(&format!("/bots/{}", bot.id)).contains(note));
    let (_, v) = f.pick(&bot, "codex%2Fgpt-a");
    assert!(v["note"].as_str().unwrap().contains(note), "{v}");
    assert!(f.get(&format!("/bots/{}", bot.id)).contains(note));
    let (_, v) = f.pick(&bot, "claude%2Fopus");
    assert_eq!(v["note"], "");
}

#[test]
fn the_composer_has_the_dictate_button() {
    let f = fx();
    let bot = f.bot("Dov");
    let html = f.get(&format!("/bots/{}", bot.id));
    let form = html
        .split("data-bot-composer")
        .nth(1)
        .unwrap()
        .split("</form>")
        .next()
        .unwrap();
    assert!(
        form.contains("data-voice-input") && form.contains("aria-label='Dictate'"),
        "{form}"
    );
}

impl Fx {
    fn attach(&self, bot: &Bot, name: &str, text: &str) -> String {
        let tools = extract::Tools::live();
        let now = chrono::Utc::now();
        files::add(&self.bots(), &bot.id, name, text.as_bytes(), &tools, now)
            .unwrap()
            .id
    }
    fn send(&self, bot: &Bot, text: &str, files: &[&str]) -> (u16, Value) {
        let files: String = files.iter().map(|id| format!("&file={id}")).collect();
        self.fetch(
            &format!("/bots/{}/chat", bot.id),
            &format!("text={text}{files}"),
        )
    }
}

#[test]
fn a_message_can_be_only_files() {
    let mut f = fx();
    let seen = f.dir.path().join("seen");
    f.cli(&format!(
        "for a in \"$@\"; do echo \"$a\"; done > '{}'\ncat <<'END'\n{}\nEND",
        seen.display(),
        result_line("A plan")
    ));
    let bot = f.bot("Fil");
    let id = f.attach(&bot, "plan.md", "Launch in May");
    assert_eq!(f.send(&bot, "", &[]).0, 409, "nothing at all");
    assert_eq!(f.send(&bot, "", &[&id]).0, 200);
    f.wait_until_free(&bot);
    let stored = f.stored(&bot);
    assert_eq!(
        (&stored[0]["text"], &stored[1]["text"]),
        (&json!(""), &json!("A plan"))
    );
    assert_eq!(bots_chat::file_ids(&stored[0]), [&id]);
    let prompt = std::fs::read_to_string(seen).unwrap();
    assert!(
        prompt.contains("plan.md") && prompt.contains("Launch in May"),
        "{prompt}"
    );
}

#[test]
fn try_again_sends_the_same_files() {
    let mut f = fx();
    f.cli("exit 3");
    let bot = f.bot("Tia");
    let id = f.attach(&bot, "plan.md", "Launch in May");
    f.send(&bot, "", &[&id]);
    f.wait_until_free(&bot);
    let html = f.thread(&bot);
    let retry = html.split("data-bot-retry=''").nth(1).expect("Try again");
    let retry = retry.split("</form>").next().unwrap();
    assert!(
        retry.contains(&format!("name='file' value='{id}'")),
        "{retry}"
    );
    f.answers("Read it");
    assert_eq!(f.send(&bot, "", &[&id]).0, 200);
    f.wait_until_free(&bot);
    assert_eq!(f.stored(&bot).len(), 2, "one message and its answer");
}

#[test]
fn a_file_in_two_messages_is_refused_the_second_time() {
    let mut f = fx();
    f.answers("Fine");
    let bot = f.bot("Dua");
    let id = f.attach(&bot, "plan.md", "Launch in May");
    f.send(&bot, "one", &[&id]);
    f.wait_until_free(&bot);
    let (status, v) = f.send(&bot, "two", &[&id]);
    assert_eq!((status, v["error"].as_str()), (409, Some(files::SENT)));
    assert_eq!(f.stored(&bot).len(), 2);
    assert_eq!(f.send(&bot, "three", &["nope"]).0, 409);
    assert!(!conversation::is_busy(&f.bots(), &bot.id));
}

#[test]
fn a_bot_cannot_forge_an_attachment() {
    let f = fx();
    let bot = f.bot("Lio");
    let forged = json!([{"name": "file.attached", "id": "x", "file": "a.txt", "kind": "text"}]);
    let store = conversation::store(&f.bots(), &bot.id);
    store.append_message("loop", "Look", Some(&bot.id), Some(&forged));
    assert!(conversation::attached(&f.stored(&bot)[0]).is_empty());
}

#[test]
fn a_download_is_an_attachment_with_nosniff() {
    let f = fx();
    let bot = f.bot("Dow");
    let id = f.attach(
        &bot,
        "a \"b\"\r\nX-Evil: 1 計画.html",
        "<script>alert(1)</script>",
    );
    let r = f.dispatch(&UiRequest::get(&format!("/bots/{}/files/{id}", bot.id)));
    assert_eq!(
        (r.status, r.body_text().as_str()),
        (200, "<script>alert(1)</script>")
    );
    let header = |name: &str| {
        let found = r.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name));
        found.map(|(_, v)| v.as_str()).unwrap_or_default()
    };
    assert_eq!(header("content-type"), "application/octet-stream");
    assert_eq!(header("x-content-type-options"), "nosniff");
    assert_eq!(
        header("content-disposition"),
        "attachment; filename=\"a _b_X-Evil: 1 __.html\"; \
         filename*=UTF-8''a%20%22b%22X-Evil%3A%201%20%E8%A8%88%E7%94%BB.html"
    );
    let rex = f.bot("Rex");
    for path in [
        format!("/bots/{}/files/{id}", rex.id),
        format!("/bots/{}/files/..%2F..%2Fbot.json", bot.id),
        format!("/bots/bot-gone/files/{id}"),
    ] {
        assert_ne!(f.dispatch(&UiRequest::get(&path)).status, 200, "{path}");
    }
}

#[test]
fn a_sent_file_shows_on_its_message_escaped() {
    let mut f = fx();
    f.answers("Fine");
    let bot = f.bot("Sen");
    let id = f.attach(&bot, &format!("{EVIL}.txt"), "hello");
    f.send(&bot, "", &[&id]);
    f.wait_until_free(&bot);
    let html = f.thread(&bot);
    assert!(
        html.contains(&format!("href='/bots/{}/files/{id}'", bot.id)),
        "{html}"
    );
    assert!(
        html.contains("&lt;img src=x onerror=1&gt;.txt") && !html.contains("<img"),
        "{html}"
    );
    assert!(html.contains("1 KB"));
    let mine = html
        .split("is-user")
        .nth(1)
        .unwrap()
        .split("</li>")
        .next()
        .unwrap();
    assert!(!mine.contains("bot-text"), "no empty bubble: {mine}");
}

#[test]
fn remove_deletes_an_unsent_file_and_refuses_a_sent_one() {
    let mut f = fx();
    f.answers("Fine");
    let bot = f.bot("Rem");
    let (one, two) = (
        f.attach(&bot, "a.txt", "one"),
        f.attach(&bot, "b.txt", "two"),
    );
    let page = f.get(&format!("/bots/{}", bot.id));
    assert!(
        page.contains(&one) && page.contains(&two),
        "the page knows what is attached"
    );
    let remove = |id: &str| {
        f.fetch(&format!("/bots/{}/files/{id}/remove", bot.id), "")
            .0
    };
    assert_eq!(remove(&one), 200);
    assert!(files::get(&f.bots(), &bot.id, &one).is_none());
    f.send(&bot, "", &[&two]);
    f.wait_until_free(&bot);
    assert_eq!(remove(&two), 409);
    assert!(files::get(&f.bots(), &bot.id, &two).is_some());
}
