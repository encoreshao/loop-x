//! The sidebar as every page serves it.

use super::routes::UiRequest;
use super::state::UiState;
use super::{nav, tasks};
use loopx_core::work::{Group, Kind, Task};
use serde_json::{json, Value};

const LOOPS: &str = r#"[{"name": "issue-loop", "enabled": true},
    {"name": "topic-loop", "enabled": false},
    {"name": "rss-watch-loop", "label": "RSS <Watch>", "enabled": true}]"#;

fn sandbox() -> (tempfile::TempDir, UiState) {
    let dir = tempfile::tempdir().unwrap();
    let (repo, home) = (dir.path().join("repo"), dir.path().join("home"));
    std::fs::create_dir_all(repo.join("outputs/status")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("loops.json"), LOOPS).unwrap();
    std::fs::write(
        home.join("projects.json"),
        r#"{"projects": {"web<b>": {"project_id": "9"}}}"#,
    )
    .unwrap();
    let bot = json!({"id": "bot-mia", "name": "Mia <3", "job": "j", "tools": ["web.search"], "budget_usd": 0.5,
        "office_id": null, "created_at": "2026-12-28T08:00:00.000Z", "last_read_at": null});
    std::fs::create_dir_all(home.join("bots/bot-mia")).unwrap();
    std::fs::write(home.join("bots/bot-mia/bot.json"), bot.to_string()).unwrap();
    let state = UiState::explicit(&repo, &home, dir.path(), dir.path(), "tok", None);
    (dir, state)
}

fn get(state: &UiState, path: &str) -> String {
    let r = state
        .registry
        .dispatch(state, &UiRequest::get(path))
        .unwrap_or_else(|| panic!("{path}"));
    r.body_text()
}

fn between<'a>(html: &'a str, from: &str, to: &str) -> &'a str {
    let start = html.find(from).unwrap_or_else(|| panic!("no {from}"));
    let end = html[start..]
        .find(to)
        .unwrap_or_else(|| panic!("no {to} after {from}"));
    &html[start..start + end]
}

/// The six views and Settings.
fn views(html: &str) -> String {
    let side = between(html, "<aside class=\"sidebar\">", "</aside>");
    format!(
        "{}{}",
        between(side, "<nav class='sidebar-nav nav-views'", "</nav>"),
        between(side, "<nav class='sidebar-nav nav-foot'", "</nav>")
    )
}

fn list(html: &str) -> &str {
    between(html, "<nav class='sidebar-nav nav-list'", "</nav>")
}

fn hrefs(html: &str) -> Vec<&str> {
    html.split("href='")
        .skip(1)
        .filter_map(|s| s.split('\'').next())
        .filter(|h| !h.starts_with('#'))
        .collect()
}

/// The addresses of the links marked as the current one.
fn current(html: &str) -> Vec<&str> {
    html.split("<a ")
        .skip(1)
        .filter(|a| a.split('>').next().unwrap().contains("aria-current="))
        .flat_map(|a| hrefs(a).into_iter().take(1))
        .collect()
}

/// `n` Fix now jobs under way on project `web<b>`.
fn fixing(state: &UiState, n: usize) {
    let jobs = loopx_core::mr_fix::jobs::jobs_dir(&state.home_dir);
    for i in 1..=n {
        loopx_core::mr_fix::jobs::start(
            &jobs,
            &format!("work:9!{i}"),
            &format!("Fix <{i}>"),
            &|_| Ok(i64::from(std::process::id())),
        )
        .unwrap();
    }
}

#[test]
fn every_page_has_the_same_views_and_marks_its_own() {
    let (_d, state) = sandbox();
    for (path, view) in [
        ("/?view=overview", "/?view=overview"),
        ("/?view=activity", "/?view=overview"),
        ("/needs-you", "/?view=overview"),
        ("/tasks", "/tasks"),
        ("/projects", "/projects"),
        ("/projects?project=web%3Cb%3E&view=memory", "/projects"),
        ("/bots", "/bots"),
        ("/bots?new=1", "/bots"),
        ("/bots/bot-mia", "/bots"),
        ("/bots/bot-mia?view=settings", "/bots"),
        ("/loops", "/loops"),
        ("/loops/issue-loop", "/loops"),
        ("/loops/rss-watch-loop", "/loops"),
        ("/insights", "/insights"),
        ("/runs?view=logs", "/insights"),
        ("/harness", "/insights"),
        ("/terminal", "/insights"),
        ("/settings", "/settings"),
        ("/connectors", "/settings"),
        ("/update", "/settings"),
    ] {
        let html = get(&state, path);
        assert_eq!(
            hrefs(&views(&html)),
            [
                "/?view=overview",
                "/tasks",
                "/projects",
                "/bots",
                "/loops",
                "/insights",
                "/settings"
            ],
            "{path}"
        );
        assert_eq!(current(&views(&html)), [view], "{path}");
    }
}

#[test]
fn no_registered_page_is_without_a_view() {
    let (_d, state) = sandbox();
    let mut seen = 0;
    let paths: Vec<&str> = state
        .registry
        .routes()
        .filter(|r| r.method == axum::http::Method::GET)
        .map(|r| r.pattern)
        .collect();
    for path in paths
        .into_iter()
        .filter(|p| !p.contains(':') && !p.contains('*'))
    {
        let Some(r) = state.registry.dispatch(&state, &UiRequest::get(path)) else {
            continue;
        };
        let html = r.body_text();
        if r.status == 200 && html.contains("<aside class=\"sidebar\">") {
            seen += 1;
            assert_eq!(current(&views(&html)).len(), 1, "{path}");
        }
    }
    assert!(seen > 10, "{seen}");
}

#[test]
fn the_list_follows_the_view_and_marks_the_open_item() {
    let (_d, state) = sandbox();
    let home = get(&state, "/?view=activity");
    assert_eq!(
        hrefs(list(&home)),
        [
            "/?view=overview",
            "/?view=activity",
            "/needs-you",
            "/office"
        ]
    );
    assert_eq!(current(list(&home)), ["/?view=activity"]);
    let insights = get(&state, "/insights?view=cost");
    assert_eq!(
        hrefs(list(&insights)),
        [
            "/runs",
            "/insights?view=analytics",
            "/insights?view=cost",
            "/insights?view=budget",
            "/harness",
            "/terminal"
        ]
    );
    assert_eq!(current(list(&insights)), ["/insights?view=cost"]);
    assert_eq!(
        current(list(&get(&state, "/insights"))),
        ["/insights?view=analytics"]
    );
    assert_eq!(
        current(list(&get(&state, "/insights?view=nope"))),
        ["/insights?view=analytics"]
    );
    assert_eq!(current(list(&get(&state, "/runs?view=logs"))), ["/runs"]);
    let settings = get(&state, "/settings?view=skills");
    assert_eq!(
        hrefs(list(&settings)),
        [
            "/settings?tab=appearance",
            "/settings?tab=notifications",
            "/settings?tab=ai-cli",
            "/settings?tab=instructions",
            "/settings?tab=voice",
            "/connectors",
            "/settings?view=daemons",
            "/settings?view=skills",
            "/settings?view=chat",
            "/update"
        ]
    );
    assert_eq!(current(list(&settings)), ["/settings?view=skills"]);
    for (path, open, title) in [
        ("/settings", "/settings?tab=appearance", "Appearance"),
        (
            "/settings?view=general",
            "/settings?tab=appearance",
            "Appearance",
        ),
        (
            "/settings?tab=nope",
            "/settings?tab=appearance",
            "Appearance",
        ),
        ("/settings?tab=voice", "/settings?tab=voice", "Voice"),
        ("/settings?tab=ai-cli", "/settings?tab=ai-cli", "AI CLI"),
    ] {
        let html = get(&state, path);
        assert_eq!(current(list(&html)), [open], "{path}");
        assert!(html.contains(&format!("<h1>{title}</h1>")), "{path}");
        assert!(!html.contains("data-tab-target='"), "{path}");
    }
}

#[test]
fn the_bots_list_names_every_bot_and_marks_the_open_one() {
    let (_d, state) = sandbox();
    let html = get(&state, "/bots");
    let side = list(&html);
    assert_eq!(hrefs(side), ["/bots", "/bots/bot-mia", "/bots?new=1"]);
    assert!(
        side.contains("Mia &lt;3") && !side.contains("Mia <3"),
        "{side}"
    );
    assert_eq!(current(side), ["/bots"]);
    let open = |path: &str| current(list(&get(&state, path))).join(" ");
    assert_eq!(open("/bots/bot-mia"), "/bots/bot-mia");
    assert_eq!(open("/bots/bot-mia?view=settings"), "/bots/bot-mia");
    assert_eq!(open("/bots?new=1"), "/bots?new=1");
}

#[test]
fn a_hub_whose_views_are_in_the_list_has_no_tabs() {
    let (_d, state) = sandbox();
    for key in ["overview", "insights", "settings"] {
        let hub = crate::ui::hub::hub_by_key(key).unwrap();
        for view in &hub.views {
            let html = get(&state, &format!("{}?view={}", hub.path, view.key));
            assert!(
                !html.contains("<nav class='hub-tabs'"),
                "{key} {}",
                view.key
            );
            // General is five pages of its own.
            let listed = match view.key.as_str() {
                "general" => "?tab=appearance".to_string(),
                key => format!("?view={key}"),
            };
            assert!(
                hrefs(list(&html)).iter().any(|h| h.ends_with(&listed)),
                "{key} {}",
                view.key
            );
        }
    }
    assert!(get(&state, "/harness").contains("<nav class='hub-tabs'"));
}

#[test]
fn every_view_has_its_list_beside_the_page_and_not_in_the_sidebar() {
    let (_d, state) = sandbox();
    for path in [
        "/projects",
        "/bots",
        "/bots/bot-mia",
        "/loops",
        "/loops/issue-loop",
        "/projects?project=nope",
        "/?view=overview",
        "/?view=activity",
        "/insights",
        "/runs?view=logs",
        "/harness",
        "/terminal",
        "/settings",
        "/connectors",
        "/update",
    ] {
        let html = get(&state, path);
        let sidebar = between(&html, "<aside class=\"sidebar\">", "</aside>");
        assert!(!sidebar.contains("nav-list"), "{path}");
        let pane = between(&html, "<section class='pane-list'", "</section>");
        assert!(pane.contains("<nav class='sidebar-nav nav-list'"), "{path}");
        // An overview is open too, so a narrow window shows it with a way to the list.
        assert!(
            html.contains(" has-open' id='panes'>") && html.contains("data-pane-list"),
            "{path}"
        );
        assert_eq!(html.matches("id='panes'").count(), 1, "{path}");
    }
    // The Office covers the window.
    assert!(!get(&state, "/office").contains("class='panes-room'"));
    assert!(get(&state, "/needs-you").contains("<a class='pane-up' href='/?view=overview'>"));
}

#[test]
fn the_collapsed_sidebar_can_fetch_the_list_of_any_view() {
    let (_d, state) = sandbox();
    fixing(&state, 1);
    for (view, page) in [
        ("/?view=overview", "/?view=overview"),
        ("/projects", "/projects"),
        ("/bots", "/bots"),
        ("/loops", "/loops"),
        ("/insights", "/insights"),
        ("/settings", "/settings"),
    ] {
        let of = super::pyfmt::quote(view, "");
        let html = get(&state, &format!("/nav/list?of={of}"));
        assert_eq!(hrefs(&html), hrefs(list(&get(&state, page))), "{view}");
        assert!(current(&html).is_empty(), "nothing is open: {html}");
    }
    let r = state
        .registry
        .dispatch(&state, &UiRequest::get("/nav/list?of=/nope"))
        .unwrap();
    assert_eq!(r.status, 404);
}

#[test]
fn the_automations_list_says_how_each_one_stands() {
    let (_d, state) = sandbox();
    let write = |name: &str, v: Value| {
        std::fs::write(state.status_path_for_loop(name), v.to_string()).unwrap()
    };
    let html = get(&state, "/loops/rss-watch-loop");
    assert_eq!(
        hrefs(list(&html)),
        ["/loops", "/loops/issue-loop", "/loops/rss-watch-loop"],
        "a paused one is left out"
    );
    assert_eq!(current(list(&html)), ["/loops/rss-watch-loop"]);
    assert!(list(&html).contains("RSS &lt;Watch&gt;") && !list(&html).contains("RSS <Watch>"));
    write(
        "rss-watch-loop",
        json!({"state": "failed", "updated_at": state.now().to_rfc3339()}),
    );
    write(
        "issue-loop",
        json!({"state": "running", "pid": std::process::id(), "updated_at": state.now().to_rfc3339()}),
    );
    let html = get(&state, "/loops");
    let row =
        |name: &str| between(list(&html), &format!("href='/loops/{name}'"), "</a>").to_string();
    assert!(
        row("rss-watch-loop").contains(">Failed<") && row("rss-watch-loop").contains("nav-dot"),
        "{}",
        row("rss-watch-loop")
    );
    assert!(
        row("issue-loop").contains(">Running<"),
        "{}",
        row("issue-loop")
    );
    let elsewhere = get(&state, "/settings");
    assert!(
        between(&views(&elsewhere), "href='/loops'", "</a>").contains("nav-dot"),
        "seen from every view"
    );
    assert!(!list(&elsewhere).contains("rss-watch-loop"));
}

#[test]
fn the_tasks_list_shows_each_projects_tasks() {
    let (_d, state) = sandbox();
    let fetch = || get(&state, "/nav/list?of=%2Ftasks");
    let empty = fetch();
    assert!(empty.contains("Nothing in progress"), "{empty}");
    assert!(!views(&get(&state, "/tasks")).contains("nav-count"));
    fixing(&state, 8);
    let html = get(&state, "/tasks");
    let fetched = fetch();
    let side = fetched.as_str();
    assert!(
        side.contains("href='/tasks?project=web%3Cb%3E'")
            && side.contains("web&lt;b&gt;")
            && !side.contains("web<b>"),
        "{side}"
    );
    assert_eq!(side.matches("nav-task").count(), 6, "{side}");
    assert!(
        side.contains("Fix &lt;") && !side.contains("Fix <"),
        "{side}"
    );
    assert!(side.contains("2 more"), "{side}");
    assert!(between(&views(&html), "href='/tasks'", "</a>").contains("nav-count'>8<"));
    assert!(current(side).is_empty(), "{side}");
    // Other views keep the number and not the list.
    let other = get(&state, "/settings");
    assert!(views(&other).contains("nav-count'>8<") && !list(&other).contains("/tasks"));
}

#[test]
fn the_tasks_refresh_carries_the_sidebars_number() {
    let (_d, state) = sandbox();
    fixing(&state, 1);
    let v: Value =
        serde_json::from_str(&get(&state, "/tasks/fragment?project=web%3Cb%3E")).unwrap();
    assert!(
        v["nav_marks"].as_str().unwrap().contains("nav-count'>1<"),
        "{v}"
    );
}

#[test]
fn the_old_addresses_lead_to_tasks() {
    let (_d, state) = sandbox();
    for (old, new) in [
        ("/work", "/tasks"),
        ("/work?project=a&task=b", "/tasks?project=a&task=b"),
        ("/queue", "/tasks"),
        ("/queue?project=a", "/tasks?project=a"),
    ] {
        let r = state
            .registry
            .dispatch(&state, &UiRequest::get(old))
            .unwrap();
        assert_eq!((r.status, r.header("location")), (301, Some(new)), "{old}");
    }
}

#[test]
fn the_progress_pill_shows_only_when_there_is_something_to_say() {
    let (_d, state) = sandbox();
    let pill = |html: &str| between(html, "<a class='topbar-agents", ">").to_string();
    assert!(pill(&get(&state, "/tasks")).ends_with(" hidden"));
    assert!(
        get(&state, "/queue/pill").contains("\"hidden\": true"),
        "{}",
        get(&state, "/queue/pill")
    );
    let q = loopx_core::run_queue::RunQueue::new(state.home_dir.join("run_queue.json"));
    q.enqueue(
        "issue-loop",
        loopx_core::run_queue::Reason::Scheduled,
        "2026-10-27T10:00:00",
    )
    .unwrap();
    assert!(!pill(&get(&state, "/tasks")).ends_with(" hidden"));
}

#[test]
fn search_finds_tasks_by_its_old_names() {
    let (_d, state) = sandbox();
    let html = get(&state, "/settings");
    let at = html
        .find("href='/tasks' data-terms='")
        .or_else(|| html.find("data-terms='tasks"))
        .expect("listed");
    let terms = &html[at..at + 80];
    assert!(
        terms.contains("work") && terms.contains("agents"),
        "{terms}"
    );
}

#[test]
fn home_never_leads_to_the_office() {
    let (_d, state) = sandbox();
    let html = get(&state, "/needs-you");
    let views = views(&html);
    let home = hrefs(&views)[0];
    let r = state
        .registry
        .dispatch(
            &state,
            &UiRequest::get(home).with_header("cookie", "loop_mode=office"),
        )
        .unwrap();
    assert_eq!(r.status, 200);
    assert_eq!(current(list(&r.body_text())), ["/?view=overview"]);
}

#[test]
fn the_open_automation_is_listed_even_when_it_would_not_be() {
    let (_d, state) = sandbox();
    std::fs::write(
        state.home_dir.join("sidebar_pins.json"),
        r#"{"pinned": ["issue-loop"]}"#,
    )
    .unwrap();
    let html = get(&state, "/loops/rss-watch-loop");
    assert_eq!(
        current(list(&html)),
        ["/loops/rss-watch-loop"],
        "not pinned"
    );
    let html = get(&state, "/loops/topic-loop");
    assert_eq!(current(list(&html)), ["/loops/topic-loop"], "paused");
    assert!(list(&html).contains(">Paused<"), "{}", list(&html));
    let html = get(&state, "/loops");
    assert!(
        !list(&html).contains("/loops/topic-loop"),
        "a paused one only while it is open"
    );
    // The enabled ones that are not pinned come after the pinned ones, under a heading.
    let after = between(list(&html), "Other automations", "/loops/rss-watch-loop");
    assert!(!after.contains("/loops/issue-loop"), "{after}");
}

#[test]
fn a_get_never_writes_the_pins_file() {
    let (_d, state) = sandbox();
    assert!(
        list(&get(&state, "/loops")).contains("/loops/rss-watch-loop"),
        "seeded from enabled automations"
    );
    assert!(!state.home_dir.join("sidebar_pins.json").exists());
}

#[test]
fn the_views_keep_their_number_and_dot_for_screen_readers() {
    let (_d, state) = sandbox();
    // An aria-label on the link would replace what is inside it.
    assert!(!get(&state, "/tasks").contains("link.setAttribute('aria-label'"));
}

fn task(project: Option<&str>, id: &str, at: &str, group: Group) -> Task {
    Task {
        id: id.into(),
        kind: Kind::Issue,
        project: project.map(str::to_string),
        iid: None,
        title: id.into(),
        url: String::new(),
        mr_url: String::new(),
        group,
        outcome: None,
        steps: Vec::new(),
        count: None,
        attempt: 1,
        run_ids: Vec::new(),
        started_at: String::new(),
        updated_at: format!("2026-10-27T{at}:00+00:00"),
        reason: String::new(),
        checks: Vec::new(),
        cli: String::new(),
        live: false,
        mr_ref: String::new(),
        cost_usd: None,
        needs: None,
        record: None,
    }
}

#[test]
fn projects_go_by_newest_activity_and_what_needs_you_leads_each() {
    use Group::{Closed, InProgress, NeedsYou, Planned};
    let (_d, state) = sandbox();
    let mut all = vec![
        task(None, "loose", "23:00", InProgress),
        task(Some("old"), "o1", "01:00", InProgress),
        task(Some("new"), "n-old", "02:00", InProgress),
        task(Some("new"), "n-new", "12:00", InProgress),
        task(Some("new"), "n-needs", "01:00", NeedsYou),
        task(Some("new"), "n-closed", "13:00", Closed),
        task(Some("new"), "n-planned", "13:00", Planned),
    ];
    let active = tasks::group(&all);
    assert!(active.count == 5 && active.needs_you);
    let order: Vec<(Option<&str>, Vec<&str>)> = active
        .projects
        .iter()
        .map(|(a, t)| (a.as_deref(), t.iter().map(|t| t.id.as_str()).collect()))
        .collect();
    assert_eq!(
        order,
        [
            (Some("new"), vec!["n-needs", "n-new", "n-old"]),
            (Some("old"), vec!["o1"]),
            (None, vec!["loose"])
        ]
    );
    let marks = nav::tasks_marks_html(super::i18n::Lang::En, &active);
    assert!(
        marks.contains("nav-count'>5<") && marks.contains("nav-dot"),
        "{marks}"
    );
    assert!(
        !nav::tasks_marks_html(super::i18n::Lang::En, &tasks::group(&all[..2])).contains("nav-dot")
    );
    for i in 0..6 {
        all.push(task(
            Some(&format!("p{i}")),
            &format!("t{i}"),
            "20:00",
            InProgress,
        ));
    }
    let req = UiRequest::get("/tasks");
    let html = nav::tasks_list_html(
        &super::routes::UiCtx::new(&state, &req),
        &tasks::group(&all),
    );
    assert_eq!(html.matches("nav-project").count(), 5, "{html}");
}

#[test]
fn the_projects_list_names_every_project_and_marks_what_waits() {
    let (_d, state) = sandbox();
    let config = json!({"projects": {"web<b>": {"project_id": "9"}, "Api": {"project_id": "8"}},
        "untracked": {"quiet": {"project_id": "7"}}});
    std::fs::write(state.home_dir.join("projects.json"), config.to_string()).unwrap();
    std::fs::create_dir_all(state.home_dir.join("memory/old")).unwrap();
    std::fs::write(state.home_dir.join("memory/old/SETUP.md"), "x").unwrap();
    let html = get(&state, "/projects");
    let side = list(&html);
    assert_eq!(
        hrefs(side),
        [
            "/projects",
            "/projects?project=Api",
            "/projects?project=quiet",
            "/projects?project=web%3Cb%3E",
            "/projects?project=old",
            "/projects?view=add"
        ]
    );
    let (rows, rest) = side.split_once("Not configured").unwrap();
    assert!(rows.contains("quiet") && rest.contains(">old<"), "{side}");
    assert!(side.contains("web&lt;b&gt;") && !side.contains("web<b>"));
    assert_eq!(current(side), ["/projects"]);
    let open = |path: &str| current(list(&get(&state, path))).join(" ");
    assert_eq!(
        open("/projects?project=quiet&view=settings"),
        "/projects?project=quiet"
    );
    assert_eq!(open("/projects?project=nope"), "/projects");
    assert_eq!(open("/projects?view=add"), "/projects?view=add");
    assert!(!side.contains("nav-dot"), "nothing waits");

    let dot = |html: &str, href: &str| {
        between(html, &format!("href='{href}'"), "</a>").contains("nav-dot")
    };
    let raise = |kind: &str, alias: &str| {
        let new = loopx_core::approvals::NewApproval {
            kind: kind.into(),
            project: alias.into(),
            title: "t".into(),
            timeout_seconds: 10 * 365 * 24 * 3600,
            ..Default::default()
        };
        loopx_core::approvals::create(
            &state.repo_root.join("outputs/approvals"),
            &new,
            state.now(),
        )
        .unwrap();
    };
    raise("deploy", "quiet");
    assert!(
        !dot(&views(&get(&state, "/settings")), "/projects"),
        "another kind of approval is not memory"
    );
    for (kind, alias) in [
        (loopx_core::profile_sync::KIND, "Api"),
        (loopx_core::guide_proposal::KIND, "web<b>"),
    ] {
        raise(kind, alias);
        assert!(
            dot(&views(&get(&state, "/settings")), "/projects"),
            "seen from every view"
        );
        let side = get(&state, "/projects");
        assert!(
            dot(list(&side), &super::pages::projects::href(alias, "")),
            "{alias}"
        );
    }
}

#[test]
fn a_waiting_task_marks_its_project_and_not_the_projects_link() {
    let (_d, state) = sandbox();
    let r: loopx_core::orchestrate::record::Record = serde_json::from_value(json!({
        "id": "20261225-110000-abcd", "task": "Export", "project": "web<b>", "repo_path": "/r",
        "default_branch": "main", "cli": "claude", "phase": "awaiting_approval", "pid": null,
        "integration_branch": "o/x", "plan": [{"id": "s1", "title": "a", "prompt": "p", "done_when": "d"}],
        "subtasks": {}, "created_at": state.now().to_rfc3339(), "updated_at": state.now().to_rfc3339(),
    }))
    .unwrap();
    loopx_core::orchestrate::record::create(
        &loopx_core::orchestrate::record::runs_dir(&state.home_dir),
        &r,
    )
    .unwrap();
    let html = get(&state, "/projects");
    let has_dot = |html: &str, href: &str| {
        between(html, &format!("href='{href}'"), "</a>").contains("nav-dot")
    };
    assert!(has_dot(&views(&html), "/tasks"));
    assert!(!has_dot(&views(&html), "/projects"));
    assert!(
        has_dot(list(&html), "/projects?project=web%3Cb%3E"),
        "{}",
        list(&html)
    );
}

#[test]
fn search_finds_projects_by_its_old_name_memory() {
    let (_d, state) = sandbox();
    let html = get(&state, "/settings");
    let items: Vec<&str> = html
        .split("<a class='search-item'")
        .skip(1)
        .map(|a| a.split("</a>").next().unwrap())
        .collect();
    let memory: Vec<&&str> = items
        .iter()
        .filter(|i| i.contains("data-terms='memory"))
        .collect();
    assert_eq!(memory.len(), 1, "{memory:?}");
    assert!(memory[0].contains("href='/projects'"), "{}", memory[0]);
    assert!(!html.contains("/insights?view=memory"));
}
