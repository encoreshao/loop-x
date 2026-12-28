use crate::ui::routes::{UiRequest, UiResponse};
use crate::ui::state::UiState;
use loopx_core::chat_tools::{self, pending};
use loopx_core::loops_config;
use serde_json::{json, Value};

const NAME: &str = "custom-stale-issues";
const SESSION: &str = "s1";

struct Fx {
    dir: tempfile::TempDir,
    st: UiState,
}

fn entry() -> Value {
    json!({
        "name": NAME, "label": "Stale issues", "description": "", "entry_point": format!("custom:{NAME}"),
        "enabled": false, "routes_notifications": true, "notify": ["my-dm"],
        "schedule": {"frequency": "weekly", "weekdays": [1, 2, 3, 4, 5], "hour": 9, "minute": 0},
        "custom": {"instructions": "List <b>my</b> stale issues.", "tools": ["gitlab.list_issues"], "budget_usd": 2.0},
    })
}

fn fx() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(dir.path().join("repo/outputs")).unwrap();
    let st = UiState::explicit(&dir.path().join("repo"), &home, &dir.path().join("user"), &dir.path().join("update"), "tok", None);
    let f = Fx { dir, st };
    f.set_loops(json!([{"name": "rss-watch-loop", "enabled": true}, entry()]));
    f.write(
        "connectors.json",
        json!([
            {"id": "gl", "type": "gitlab", "label": "Work GitLab", "enabled": true, "settings": {"url": "https://gl.test"}},
            {"id": "work", "type": "mailbox", "label": "Work mail", "enabled": true, "settings": {}},
            {"id": "my-dm", "type": "slack", "label": "My DM", "enabled": true, "settings": {}},
        ]),
    );
    f
}

impl Fx {
    fn write(&self, file: &str, v: Value) {
        std::fs::write(self.dir.path().join("home").join(file), v.to_string()).unwrap();
    }
    fn set_loops(&self, v: Value) {
        self.write("loops.json", v);
    }
    fn get(&self, path: &str) -> String {
        let r = self.st.registry.dispatch(&self.st, &UiRequest::get(path)).unwrap();
        assert_eq!(r.status, 200, "{path}");
        r.body_text()
    }
    fn post(&self, path: &str, body: &str) -> UiResponse {
        let req = UiRequest::new(axum::http::Method::POST, path).with_body(format!("csrf_token=tok&{body}"));
        self.st.registry.dispatch(&self.st, &req).unwrap()
    }
    fn entry(&self, name: &str) -> Option<Value> {
        loops_config::get_loop(name, &self.st.loops_config_path(), None).ok()
    }
    fn queued(&self) -> usize {
        std::fs::read_to_string(self.dir.path().join("home/run_queue.json"))
            .map_or(0, |t| t.matches("\"custom-news\"").count())
    }
    fn draft(&self, tool: &str, args: Value) -> String {
        let env = crate::chat_tool::tools_env(&self.st);
        let out = chat_tools::run(&env, tool, &args.to_string(), SESSION);
        out["id"].as_str().unwrap_or_else(|| panic!("{out}")).to_string()
    }
    fn is_waiting(&self, id: &str) -> bool {
        pending::lookup(&crate::chat_tool::tools_env(&self.st), id, SESSION, None).is_some()
    }
}

const FORM: &str = "label=News&instructions=Find+news.&frequency=Weekly&weekday=1&weekday=3&time=08:30&source=web&notify=my-dm&budget_usd=1.5";

fn news() -> Value {
    json!({"label": "News", "instructions": "Find <i>news</i>.", "tools": ["web.search"], "notify": ["my-dm"],
        "schedule": {"frequency": "daily", "hour": 8, "minute": 0}, "budget_usd": 1})
}

#[test]
fn the_form_creates_one_turned_on_or_off() {
    let f = fx();
    let r = f.post("/loops/new", &format!("{FORM}&turn_on=1"));
    assert_eq!(r.status, 303);
    assert!(r.header("Location").unwrap().starts_with("/loops/custom-news?"));
    let e = f.entry("custom-news").unwrap();
    assert_eq!(e["enabled"], true);
    assert_eq!(e["schedule"], json!({"frequency": "weekly", "weekdays": [1, 3], "hour": 8, "minute": 30}));
    assert_eq!(e["custom"], json!({"instructions": "Find news.", "tools": ["web.search"], "budget_usd": 1.5}));
    assert_eq!(e["notify"], json!(["my-dm"]));
    f.post("/loops/new", FORM);
    assert_eq!(f.entry("custom-news-2").unwrap()["enabled"], false);
    let by_hand = FORM.replace("Weekly", "Manual");
    f.post("/loops/new", &by_hand);
    assert!(f.entry("custom-news-3").unwrap().get("schedule").is_none());
}

#[test]
fn an_invalid_form_keeps_what_was_typed() {
    let f = fx();
    let r = f.post("/loops/new", &FORM.replace("budget_usd=1.5", "budget_usd=99").replace("Find+news.", "Find+%3Cu%3E."));
    let html = r.body_text();
    assert_eq!(r.status, 200);
    assert!(html.contains("limit per run must be"), "{html}");
    assert!(html.contains("Find &lt;u&gt;.") && html.contains("value='News'"), "{html}");
    assert!(html.contains("value='08:30'") && html.contains("value='99'"), "{html}");
    assert!(f.entry("custom-news").is_none());
    let none = f.post("/loops/new", &FORM.replace("source=web&", "")).body_text();
    assert!(none.contains("Choose at least one thing it can use"), "{none}");
    let bad_time = f.post("/loops/new", &FORM.replace("08:30", "soon")).body_text();
    assert!(bad_time.contains("Invalid schedule"), "{bad_time}");
}

#[test]
fn each_post_needs_the_csrf_token() {
    let f = fx();
    for path in ["/loops/new", "/loops/custom-stale-issues/edit", "/loops/custom-stale-issues/delete"] {
        let req = UiRequest::new(axum::http::Method::POST, path).with_body(FORM.to_string());
        assert_eq!(f.st.registry.dispatch(&f.st, &req).unwrap().status, 403, "{path}");
    }
    assert!(f.entry(NAME).is_some());
}

#[test]
fn edit_saves_and_delete_removes() {
    let f = fx();
    let html = f.get("/loops/custom-stale-issues?view=settings");
    assert!(html.contains("action='/loops/custom-stale-issues/edit'"), "{html}");
    let r = f.post(
        "/loops/custom-stale-issues/edit",
        "label=Old+issues&instructions=x&frequency=Daily&time=07:00&source=gitlab&source=mail&budget_usd=2",
    );
    assert_eq!(r.status, 303);
    let e = f.entry(NAME).unwrap();
    assert_eq!(e["label"], "Old issues");
    assert_eq!(e["enabled"], false);
    // A source that was on keeps exactly the tools it had; a new one gets its own.
    assert_eq!(e["custom"]["tools"], json!(["gitlab.list_issues", "mail.search", "mail.read"]));
    let r = f.post("/loops/custom-stale-issues/delete", "");
    assert!(r.header("Location").unwrap().starts_with("/loops?"));
    assert!(f.entry(NAME).is_none());
}

#[test]
fn edit_and_delete_refuse_built_ins() {
    let f = fx();
    for action in ["edit", "delete"] {
        f.post(&format!("/loops/rss-watch-loop/{action}"), FORM);
    }
    let e = f.entry("rss-watch-loop").unwrap();
    assert!(e.get("custom").is_none() && e["enabled"] == true);
    assert!(!f.get("/loops/rss-watch-loop?view=settings").contains("/loops/rss-watch-loop/delete"));
}

#[test]
fn unconnected_tools_are_disabled_with_a_link() {
    let f = fx();
    let html = f.get("/loops?new=1");
    let source = |key: &str| {
        let i = html.find(&format!("name='source' value='{key}'")).unwrap_or_else(|| panic!("{key}"));
        html[i..].split("</label>").next().unwrap().to_string()
    };
    assert!(!source("gitlab").contains("disabled"));
    assert!(!source("web").contains("disabled"));
    assert!(source("github").contains("disabled"));
    assert!(html.contains("href='/connectors"), "{html}");
}

#[test]
fn a_chosen_source_that_was_disconnected_is_not_dropped_silently() {
    let f = fx();
    f.write("connectors.json", json!([]));
    let html = f.get("/loops/custom-stale-issues?view=settings");
    assert!(html.contains("name='source' value='gitlab' checked>"), "{html}");
    let r = f.post("/loops/custom-stale-issues/edit", "label=a&instructions=x&frequency=Manual&source=gitlab&source=web&budget_usd=2");
    assert!(r.body_text().contains("needs a gitlab connector"));
}

#[test]
fn the_form_says_what_to_know_first() {
    let f = fx();
    let html = f.get("/loops?new=1");
    assert!(html.contains("Results may include your mail or calendar"));
    assert!(!html.contains("Codex does not report"));
    f.write("ai_cli.json", json!({"cli": "codex"}));
    assert!(f.get("/loops?new=1").contains("Codex does not report its cost"));
    f.write("ai_cli.json", json!({"cli": "kimi"}));
    assert!(f.get("/loops?new=1").contains("Runs on Claude: Kimi CLI"));
}

#[test]
fn instructions_are_escaped() {
    let f = fx();
    for path in ["/loops/custom-stale-issues?view=settings", "/loops/custom-stale-issues", "/loops"] {
        assert!(!f.get(path).contains("<b>my</b>"), "{path}");
    }
    assert!(f.get("/loops/custom-stale-issues?view=settings").contains("List &lt;b&gt;my&lt;/b&gt;"));
}

#[test]
fn a_lost_target_is_explained() {
    let f = fx();
    assert!(!f.get("/loops/custom-stale-issues").contains("was removed"));
    loops_config::replace_notify_id("my-dm", None, &f.st.loops_config_path()).unwrap();
    assert!(f.get("/loops/custom-stale-issues").contains("was removed"));
}

#[test]
fn starters_fill_the_form() {
    let f = fx();
    let empty = f.get("/loops?new=1");
    for (key, label) in [("brief", "Morning brief"), ("stale", "Stale issues"), ("news", "News on a topic")] {
        assert!(empty.contains(&format!("href='/loops?new=1&amp;starter={key}'")), "{key}");
        let html = f.get(&format!("/loops?new=1&starter={key}"));
        assert!(html.contains(&format!("name='label' value='{label}'")), "{key}: {html}");
        assert!(html.contains("checked"));
    }
}

#[test]
fn it_is_labelled_custom_and_its_page_has_the_switch() {
    let f = fx();
    let html = f.get("/loops");
    assert!(html.contains("href='/loops?new=1'"), "{html}");
    let row = html.split("data-loop='custom-stale-issues'").nth(1).unwrap().split("</li>").next().unwrap();
    assert!(row.contains(">Custom<"), "{row}");
    assert!(!row.contains("precheck"), "a shell command is not one of its settings: {row}");
    let other = html.split("data-loop='rss-watch-loop'").nth(1).unwrap().split("</li>").next().unwrap();
    assert!(!other.contains(">Custom<"));
    assert!(f.get("/loops/custom-stale-issues").contains("action='/daemons/loops/custom-stale-issues/enable'"));
    let r = f.post("/daemons/loops/custom-stale-issues/schedule", "time=09:00&frequency=Daily&precheck=rm+x");
    assert!(r.header("Location").unwrap().contains("ok=0"));
}

#[test]
fn the_page_shows_the_whole_latest_result() {
    let f = fx();
    let out = f.dir.path().join("repo/outputs/loops").join(NAME);
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(
        out.join("content.json"),
        json!([{"item_key": "a", "label": "Stale issues", "saved_at": "2026-12-26T09:00:00+00:00",
            "summary": "2 stale", "data": {"markdown": "**2 stale**\n\n- second line <script>x</script>"}}])
        .to_string(),
    )
    .unwrap();
    for path in ["/loops/custom-stale-issues", "/loops/custom-stale-issues?view=content"] {
        let html = f.get(path);
        assert!(html.contains("<strong>2 stale</strong>") && html.contains("second line"), "{path}");
        assert!(!html.contains("<script>x"), "{path}");
    }
}

// ---- the chat card ----

fn approve(f: &Fx, id: &str, extra: &str) -> Value {
    serde_json::from_str(&f.post("/activity/chat/approve", &format!("id={id}&session={SESSION}{extra}")).body_text()).unwrap()
}

#[test]
fn turn_on_creates_it_on_once() {
    let f = fx();
    let id = f.draft("automation.create", news());
    assert_eq!(approve(&f, &id, "")["ok"], true);
    assert_eq!(f.entry("custom-news").unwrap()["enabled"], true);
    assert_eq!(f.queued(), 0, "it waits for its time");
    assert_eq!(approve(&f, &id, "")["ok"], false);
    assert!(f.entry("custom-news-2").is_none());
}

#[test]
fn try_creates_it_off_and_queues_one_run() {
    let mut f = fx();
    f.st = f.st.with_run_cmd(&["/usr/bin/true"]);
    let id = f.draft("automation.create", news());
    let out = approve(&f, &id, "&choice=try");
    assert_eq!(out["ok"], true, "{out}");
    assert_eq!(out["result"]["result"]["web_url"], "/loops/custom-news");
    assert_eq!(f.entry("custom-news").unwrap()["enabled"], false);
    assert_eq!(f.queued(), 1);
}

#[test]
fn try_is_only_for_a_new_automation() {
    let f = fx();
    let id = f.draft("automation.update", json!({"name": NAME, "budget_usd": 3}));
    assert_eq!(approve(&f, &id, "&choice=try")["ok"], false);
    assert!(f.is_waiting(&id));
    assert_eq!(f.entry(NAME).unwrap()["custom"]["budget_usd"], 2.0);
}

#[test]
fn saving_an_edited_draft_uses_up_the_card() {
    let f = fx();
    let id = f.draft("automation.create", news());
    let html = f.get(&format!("/loops?draft={id}&session={SESSION}"));
    assert!(html.contains("Find &lt;i&gt;news&lt;/i&gt;.") && html.contains(&format!("name='draft' value='{id}'")), "{html}");
    let body = format!("{FORM}&turn_on=1&draft={id}&session={SESSION}");
    // A mistake in the form does not use it up.
    f.post("/loops/new", &body.replace("budget_usd=1.5", "budget_usd=99"));
    assert!(f.is_waiting(&id));
    f.post("/loops/new", &body);
    assert!(!f.is_waiting(&id));
    assert_eq!(f.entry("custom-news").unwrap()["custom"]["budget_usd"], 1.5);
    // Sent twice, or after the card was approved: still one automation.
    f.post("/loops/new", &body);
    assert!(f.entry("custom-news-2").is_none());
}

#[test]
fn an_update_card_edits_that_automation() {
    let f = fx();
    let id = f.draft("automation.update", json!({"name": NAME, "budget_usd": 3}));
    let html = f.get(&format!("/loops?draft={id}&session={SESSION}"));
    assert!(html.contains("action='/loops/custom-stale-issues/edit'") && html.contains("value='3'"), "{html}");
}

#[test]
fn the_card_shows_every_fact_with_its_own_buttons() {
    use crate::ui::i18n::Lang;
    use crate::ui::pages::chat::pending_card;
    let f = fx();
    let id = f.draft("automation.create", news());
    let record = pending::lookup(&crate::chat_tool::tools_env(&f.st), &id, SESSION, None).unwrap().to_value();
    let html = pending_card(&f.st, Lang::En, &id, SESSION, &record);
    for part in ["News", "Daily at 08:00", "Find &lt;i&gt;news&lt;/i&gt;.", "Web search (read only)", "My DM", "$1.00 per run, up to $7.00 a week",
        "data-pending-approve", "data-pending-try", "Turn on", "Try it now", "data-pending-reject"] {
        assert!(html.contains(part), "{part}: {html}");
    }
    assert!(html.contains(&format!("href='/loops?draft={id}&amp;session={SESSION}'")), "{html}");
    // The live reply shows the very same card.
    assert_eq!(f.get(&format!("/activity/chat/card?id={id}&session={SESSION}")), html);
    let update = f.draft("automation.update", json!({"name": NAME, "budget_usd": 3}));
    let html = f.get(&format!("/activity/chat/card?id={update}&session={SESSION}"));
    assert!(html.contains("$10.00") && html.contains("$15.00") && !html.contains("data-pending-try"), "{html}");
    // Every other tool keeps its card.
    let other = json!({"tool": "mail.send", "summary": "s", "args": {"to": "a"}});
    assert_eq!(
        pending_card(&f.st, Lang::En, "x", SESSION, &other),
        crate::ui::pages::chat::pending_card_html(Lang::En, "x", SESSION, &other)
    );
}

#[test]
fn every_text_of_the_card_is_translated() {
    for text in loopx_core::custom_loops::describe::TEXTS {
        for lang in ["ja", "zh", "fr"] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("locales/{lang}.json"));
            let all: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
            assert!(all.get(text).is_some(), "{lang}: {text}");
        }
    }
}

#[test]
fn a_finished_run_shows_its_report_once_and_a_failed_one_says_why() {
    let f = fx();
    let out = f.dir.path().join("repo/outputs/loops").join(NAME);
    std::fs::create_dir_all(&out).unwrap();
    let record = json!([{"run_id": "r1", "item_key": "a", "label": "Stale issues", "saved_at": "2026-12-26T09:00:00+00:00",
        "summary": "**2 stale**", "data": {"markdown": "**2 stale**"}}]);
    std::fs::write(out.join("content.json"), record.to_string()).unwrap();
    let live = |run: &str, status: &str, summary: &str| {
        let last = json!({"run_id": run, "outcomes": [{"item_key": "a", "label": "Stale issues", "status": status, "summary": summary}]});
        std::fs::write(out.join("last-run.json"), last.to_string()).unwrap();
        f.get("/loops/custom-stale-issues")
    };
    let done = live("r1", "done", "**2 stale**");
    assert!(done.contains("<strong>2 stale</strong>") && !done.contains("**2 stale**"), "{done}");
    let failed = live("r2", "failed", "it reached its cost limit");
    assert!(failed.contains("it reached its cost limit") && failed.contains("<strong>2 stale</strong>"));
    // A quiet run after it: the older report must not pass for the news.
    let quiet = live("r3", "done", "Nothing to report");
    assert!(quiet.contains("Nothing to report"));
}

#[test]
fn the_daemons_list_links_to_its_own_form() {
    let f = fx();
    let html = f.get("/settings?view=daemons");
    assert!(html.contains("href='/loops/custom-stale-issues?view=settings'"), "{html}");
    assert!(!html.contains("action='/daemons/loops/custom-stale-issues/schedule'"));
    assert!(html.contains("action='/daemons/loops/rss-watch-loop/schedule'"));
}

#[test]
fn the_list_says_why_one_was_turned_off() {
    let f = fx();
    let mut e = entry();
    e["enabled"] = json!(false);
    e["custom"]["off_reason"] = json!("no_target");
    e.as_object_mut().unwrap().remove("notify");
    f.set_loops(json!([e]));
    assert!(f.get("/loops").contains("the place it sent results to was removed"));
}

#[test]
fn the_main_chat_leaves_a_bots_routine_card_alone() {
    let f = fx();
    let bot = "bot-mia";
    let env = crate::chat_tool::tools_env(&f.st);
    let create = loopx_core::bots::routines::CREATE;
    let id = pending::create(&env, create, &news(), bot, "News", None).unwrap();
    let before = std::fs::read_to_string(f.st.loops_config_path()).unwrap();
    for (route, extra) in [("approve", ""), ("approve", "&choice=try"), ("reject", "")] {
        let body = format!("id={id}&session={bot}{extra}");
        let r = f.post(&format!("/activity/chat/{route}"), &body);
        let v: Value = serde_json::from_str(&r.body_text()).unwrap();
        assert_eq!(v["ok"], false, "{route}{extra}");
        assert!(pending::lookup(&env, &id, bot, None).is_some(), "{route}{extra} used it up");
    }
    assert_eq!(std::fs::read_to_string(f.st.loops_config_path()).unwrap(), before);
    assert_eq!(f.queued(), 0);
}
