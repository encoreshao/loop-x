//! The Projects pages as the browser gets them, on real files.

use crate::ui::routes::{UiRequest, UiResponse};
use crate::ui::state::UiState;
use axum::http::Method;
use chrono::{DateTime, Utc};
use loopx_core::approvals::{self, NewApproval};
use serde_json::{json, Value};

const NOW: &str = "2026-12-26T12:00:00Z";
const ODD: &str = "a/b&c'<d>";

struct Fx {
    d: tempfile::TempDir,
    st: UiState,
}

fn time(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().to_utc()
}

/// `web` works in its checkout, `idle` is a GitLab alias only, `issues` has no checkout,
/// `hub` is on GitHub, `off` is untracked, `old` has only memory, and one odd name.
fn fx() -> Fx {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    for dir in ["events", "outputs", "user/.gitlab", "home/memory/old", "repo"] {
        std::fs::create_dir_all(p.join(dir)).unwrap();
    }
    std::fs::write(p.join("home/memory/old/SETUP.md"), "x").unwrap();
    let git = json!({"instances": {"g": {"url": "https://g.example", "token": "t"}},
        "projects": {"web": {"project_id": "group/web", "instance": "g"}, "idle": {"project_id": "group/idle", "instance": "g"}}});
    std::fs::write(p.join("user/.gitlab/config.json"), git.to_string()).unwrap();
    let accounts = json!([{"id": "gh-work", "type": "github", "label": "Work", "settings": {"api_url": "https://ghe.example/api/v3", "username": "u"}}]);
    std::fs::write(p.join("home/connectors.json"), accounts.to_string()).unwrap();
    let projects = json!({"projects": {
            "web": {"project_id": "group/web", "instance": "g", "local_path": p.join("repo"), "target_branch": "main",
                "setup_cmd": "npm ci", "custom_instructions": "Use <b>tabs</b>."},
            "issues": {"project_id": "group/issues", "instance": "g"},
            "hub": {"code_host": {"account": "gh-work", "repo": "octo/web"}},
            ODD: {"project_id": "group/odd", "instance": "g"}},
        "untracked": {"off": {"project_id": "group/off", "instance": "g"}, "web": {"project_id": "stale"}}});
    std::fs::write(p.join("home/projects.json"), projects.to_string()).unwrap();
    let st = UiState::explicit(p, &p.join("home"), &p.join("user"), &p.join("update"), "tok", Some(time(NOW)))
        .with_events_dir(&p.join("events"));
    Fx { d, st }
}

impl Fx {
    fn send(&self, req: UiRequest) -> UiResponse {
        self.st.registry.dispatch(&self.st, &req).unwrap()
    }
    fn get(&self, path: &str) -> String {
        let r = self.send(UiRequest::get(path));
        assert_eq!(r.status, 200, "{path}");
        let html = r.body_text();
        // The page itself, without the sidebar and the search list.
        let start = html.find("<div class='prj'>").unwrap_or_else(|| panic!("{path}: no page"));
        html[start..].split("<footer class=\"status-bar\">").next().unwrap().to_string()
    }
    fn to(&self, path: &str) -> String {
        let r = self.send(UiRequest::get(path));
        assert_eq!(r.status, 301, "{path}");
        r.header("Location").unwrap().to_string()
    }
    /// Where a form post leads, without the message.
    fn post(&self, path: &str, body: &str) -> String {
        let r = self.send(UiRequest::new(Method::POST, path).with_body(format!("csrf_token=tok&{body}")));
        assert_eq!(r.status, 303, "{path}");
        let to = r.header("Location").unwrap();
        to.split(['?', '&']).filter(|q| !q.starts_with("flash=") && !q.starts_with("ok=")).collect::<Vec<_>>().join(" ")
    }
    fn issue(&self, project: &str, iid: i64, kind: &str, data: Value, minutes: i64) {
        let at = time(NOW) - chrono::Duration::minutes(minutes);
        let e = json!({"event_type": kind, "run_id": "r1", "issue_run_id": format!("r1_{project}_{iid}"),
            "project": project, "issue_iid": iid, "data": data, "timestamp": loopx_core::events::fmt_timestamp(at)});
        let file = self.d.path().join(format!("events/{}.jsonl", at.format("%Y-%m-%d")));
        loopx_core::events::append_line(&file, &format!("{e}\n")).unwrap();
    }
    fn proposal(&self, alias: &str) {
        let new = NewApproval {
            kind: loopx_core::profile_sync::KIND.into(),
            project: alias.into(),
            title: "Update".into(),
            timeout_seconds: 10 * 365 * 24 * 3600,
            target: Some(json!({"section": "stack", "alias": alias, "old": "a", "new": "b"})),
            ..Default::default()
        };
        approvals::create(&self.d.path().join("outputs/approvals"), &new, time(NOW)).unwrap();
    }
}

fn between<'a>(html: &'a str, from: &str, to: &str) -> &'a str {
    let start = html.find(from).unwrap_or_else(|| panic!("no {from} in {html}"));
    &html[start..start + html[start..].find(to).unwrap()]
}

#[test]
fn every_kind_of_project_is_listed_once_and_opens() {
    let f = fx();
    let html = f.get("/projects");
    let rows: Vec<&str> = html.split("<a class='prj-row' href='").skip(1).map(|r| r.split('\'').next().unwrap()).collect();
    let odd = "/projects?project=a%2Fb%26c%27%3Cd%3E";
    let want = [odd, "/projects?project=hub", "/projects?project=idle", "/projects?project=issues",
        "/projects?project=off", "/projects?project=web", "/projects?project=old"];
    assert_eq!(rows, want);
    let row = |alias: &str| between(&html, &format!("project={alias}'"), "</a>").to_string();
    assert!(row("web").contains(">Tracked<") && row("web").contains("group/web · g · GitLab"), "{}", row("web"));
    assert!(row("issues").contains(">Issues only<") && row("off").contains(">Not tracked<"));
    assert!(row("idle").contains(">Not tracked<") && row("hub").contains("octo/web · gh-work · GitHub"));
    assert!(!html.contains("0 active"));
    assert!(html.contains("a/b&amp;c&#x27;&lt;d&gt;") && !html.contains("<d>"));
    for at in rows {
        for view in ["", "&view=memory", "&view=settings"] {
            let page = f.get(&format!("{at}{view}"));
            assert!(!page.contains("Project not found") && !page.contains("<d>"), "{at}{view}");
            assert_eq!(page.matches("class='hub-tab active'").count(), if view == "&view=settings" && at.ends_with("old") { 2 } else { 1 }, "{at}{view}");
        }
    }
    assert!(f.get(&format!("{odd}&view=settings")).contains("action='/settings/loop-projects/a%2Fb%26c%27%3Cd%3E/settings'"));
}

#[test]
fn an_unknown_project_is_not_found_and_not_echoed() {
    let html = fx().get("/projects?project=%3Cb%3Enope");
    assert!(html.contains("Project not found") && html.contains("href='/projects'"), "{html}");
    assert!(!html.contains("nope"), "{html}");
}

#[test]
fn no_projects_offers_to_add_one_and_a_broken_file_is_named() {
    let f = fx();
    let home = f.d.path().join("home");
    std::fs::write(home.join("projects.json"), "{\"projects\":").unwrap();
    let html = f.get("/projects");
    assert!(html.contains("projects.json is not valid JSON"), "{html}");
    assert!(html.contains("project=web'"), "the GitLab alias is still there");
    std::fs::remove_file(home.join("projects.json")).unwrap();
    std::fs::remove_file(f.d.path().join("user/.gitlab/config.json")).unwrap();
    std::fs::remove_dir_all(home.join("memory")).unwrap();
    let html = f.get("/projects");
    assert!(html.contains("No projects yet") && html.contains("href='/projects?view=add'"), "{html}");
    assert!(!html.contains("not valid JSON"));
}

#[test]
fn the_add_form_follows_its_source() {
    let f = fx();
    let git = f.get("/projects?view=add");
    assert!(git.contains("action='/settings/gitlab/projects'") && git.contains("name='instance'"), "{git}");
    let hub = f.get("/projects?view=add&source=github");
    assert!(hub.contains("action='/settings/loop-projects/connected'") && hub.contains("value='gh-work'"), "{hub}");
    // A project that only has memory left: the same form, with its name filled in.
    let old = f.get("/projects?project=old&view=settings&source=github");
    assert!(old.contains("name='alias' value='old'") && old.contains("action='/settings/loop-projects/connected'"), "{old}");
}

#[test]
fn every_form_returns_to_the_project_it_is_about() {
    let f = fx();
    let own = "/projects project=web view=settings";
    let hub = "/projects project=hub view=settings";
    assert_eq!(f.post("/settings/loop-projects/web/settings", "project_id=group%2Fweb&instance=g"), own);
    assert_eq!(f.post("/settings/loop-projects/web/settings", "project_id=&instance=g"), own, "refused");
    assert_eq!(f.post("/settings/loop-projects/web/worktree/on", ""), own);
    assert_eq!(f.post("/settings/loop-projects/web/delete", ""), own);
    assert_eq!(f.post("/settings/loop-projects/web/track", ""), own);
    assert_eq!(f.post("/settings/loop-projects/web/instructions", "custom_instructions=x"), own);
    assert_eq!(f.post("/settings/loop-projects/hub/remove", ""), "/projects");
    assert_eq!(f.post("/settings/loop-projects/connected", "alias=hub&account=gh-work&repo=octo%2Fnew"), hub);
    assert_eq!(f.post("/settings/loop-projects/connected", "alias=x&account=gh-work&repo=bad"), "/projects view=add source=github");
    assert_eq!(f.post("/settings/gitlab/projects", "alias=new&project_id=g%2Fn&instance=g"), "/projects project=new view=settings");
    assert_eq!(f.post("/settings/gitlab/projects", "alias=new&project_id=&instance=g"), "/projects view=add source=gitlab");
    assert_eq!(f.post("/settings/gitlab/projects/web/delete", ""), "/projects");
    assert_eq!(f.post("/settings/gitlab/default", "instance=g"), "/connectors");
    assert_eq!(f.post("/settings/loop-config", "assignee_username=x"), "/projects view=setup");
}

#[test]
fn worktrees_and_setup_are_tabs_of_projects() {
    let f = fx();
    for (old, new) in [
        ("view=projects", "/projects?view=setup"),
        ("view=setup", "/projects?view=setup"),
        ("view=worktrees", "/projects?view=worktrees"),
        ("view=worktrees&alias=web&iid=7&seq=2", "/projects?view=worktrees&alias=web&iid=7&seq=2"),
        ("view=worktrees&alias=web&iid=x%0d%0ay", "/projects?view=worktrees"),
    ] {
        assert_eq!(f.to(&format!("/loops/issue-loop?{old}")), new);
    }
    let html = f.get("/projects?view=setup");
    for part in ["action='/settings/loop-config'", "name='worktree_root'", "name='assignee_username'", "name='gitlab_instance'", "href='/connectors'"] {
        assert!(html.contains(part), "{part}: {html}");
    }
    assert!(!html.contains("/settings/gitlab/") && !html.contains("type='password'"), "{html}");
    let html = f.get("/projects?view=worktrees");
    assert!(html.contains("id='wt-snippet'") && html.contains("Merge request worktrees"), "{html}");
    assert!(html.contains("class='hub-tab active' href='/projects?view=worktrees'"), "{html}");
    let issues = f.send(UiRequest::get("/loops/issue-loop")).body_text();
    assert!(!issues.contains("issue-loop?view=setup") && !issues.contains("issue-loop?view=worktrees"));
}

#[test]
fn connectors_edits_gitlab_instances_and_access_bundles() {
    let f = fx();
    let page = |path: &str| f.send(UiRequest::get(path)).body_text();
    let html = page("/connectors");
    for part in ["/connectors?view=add&amp;gitlab=instance&amp;name=g", "/settings/gitlab/instances/g/delete", "GitLab access bundles", "/connectors?view=add&amp;gitlab=bundle'"] {
        assert!(html.contains(part), "{part}: {html}");
    }
    let form = page("/connectors?view=add&gitlab=instance&name=g");
    assert!(form.contains("action='/settings/gitlab/instances'") && form.contains("value=\"g\"") && form.contains(" readonly>"), "{form}");
    assert!(!form.contains("keychain:loop"), "{form}");
    assert!(page("/connectors?view=add&type=gitlab&id=g").contains("action='/settings/gitlab/instances'"));
    let odd = page("/connectors?view=add&gitlab=bundle&name=%3Cb%3E");
    assert!(odd.contains("action='/settings/access-bundles'") && !odd.contains("value=\"<b>"), "{odd}");
    assert!(page("/connectors?view=add&type=gitlab").contains("gitlab=instance"));
    assert_eq!(f.post("/settings/gitlab/instances", "alias=new&url="), "/connectors view=add gitlab=instance name=new");
    assert_eq!(f.post("/settings/gitlab/instances", "alias=g&url=https%3A%2F%2Fn.example"), "/connectors");
    assert_eq!(f.post("/settings/access-bundles", "name=b&instance=g"), "/connectors view=add gitlab=bundle name=b");
}

#[test]
fn settings_shows_every_field_of_a_project_with_one_save() {
    let f = fx();
    let html = f.get("/projects?project=web&view=settings");
    for part in ["value='group/web'", "value='main'", "value='npm ci'", "Use &lt;b&gt;tabs&lt;/b&gt;.", "name='local_path'",
        "/settings/loop-projects/web/worktree/off", "/settings/loop-projects/web/delete", "/settings/gitlab/projects/web/delete"] {
        assert!(html.contains(part), "{part}: {html}");
    }
    assert_eq!(html.matches("btn btn-primary prj-save").count(), 1);
    let hub = f.get("/projects?project=hub&view=settings");
    assert!(hub.contains("name='setup_cmd'") && hub.contains("name='assignee_username'") && hub.contains("/settings/loop-projects/hub/remove"));
    assert!(!hub.contains("/worktree/"), "no checkout, no worktree switch");
    assert!(f.get("/projects?project=off&view=settings").contains("/settings/loop-projects/off/track"));
}

#[test]
fn overview_shows_what_needs_you_what_runs_and_what_ended() {
    let f = fx();
    std::fs::write(f.d.path().join("outputs/status.json"), json!({"state": "running", "pid": std::process::id()}).to_string()).unwrap();
    f.issue("web", 41, "issue.queued", json!({"title": "Fix <Pay>"}), 20);
    f.issue("web", 41, "issue.agent_started", json!({}), 10);
    f.issue("web", 38, "issue.queued", json!({"title": "Slow search"}), 90);
    f.issue("web", 38, "issue.completed", json!({"action": "fix", "mr_url": "https://g.example/mr/7"}), 80);
    f.issue("issues", 5, "issue.queued", json!({"title": "Elsewhere"}), 20);
    f.proposal("web");
    f.proposal("web");
    let html = f.get("/projects?project=web");
    let part = |title: &str| between(&html, &format!("<h2>{title}</h2>"), "</section>").to_string();
    let running = part("In progress");
    assert!(running.contains("href='/tasks?project=web&amp;task=issue%3Aweb%3A41'") && running.contains("Fix &lt;Pay&gt;"), "{running}");
    assert!(running.contains("href='/tasks?project=web'"));
    assert!(part("Recent").contains("Slow search"), "{html}");
    let needs = part("Needs you");
    assert!(needs.contains("2 memory proposals to review") && needs.contains("project=web&amp;view=memory&amp;page=proposals"), "{needs}");
    assert!(!html.contains("Elsewhere"));
    let setup = part("Setup");
    assert!(setup.contains("Found") && setup.contains("<code>main</code>") && setup.contains("npm ci"), "{setup}");
    // A quiet project shows no empty sections and no zeros.
    let quiet = f.get("/projects?project=hub");
    for title in ["Needs you", "In progress", "Recent"] {
        assert!(!quiet.contains(&format!("<h2>{title}</h2>")), "{title}");
    }
    assert!(!quiet.contains(">0<") && quiet.contains("<h2>Memory</h2>") && quiet.contains("<h2>Setup</h2>"), "{quiet}");
}

#[test]
fn a_waiting_task_is_under_needs_you() {
    let f = fx();
    let r: loopx_core::orchestrate::record::Record = serde_json::from_value(json!({
        "id": "20261225-110000-abcd", "task": "Export", "project": "web", "repo_path": "/r",
        "default_branch": "main", "cli": "claude", "phase": "awaiting_approval", "pid": null,
        "integration_branch": "o/x", "plan": [{"id": "s1", "title": "a", "prompt": "p", "done_when": "d"}],
        "subtasks": {}, "created_at": "2026-12-26T11:00:00Z", "updated_at": "2026-12-26T11:30:00Z",
    }))
    .unwrap();
    let runs = loopx_core::orchestrate::record::runs_dir(&f.d.path().join("home"));
    loopx_core::orchestrate::record::create(&runs, &r).unwrap();
    let html = f.get("/projects?project=web");
    let needs = between(&html, "<h2>Needs you</h2>", "</section>");
    assert!(needs.contains("task=orch%3A20261225-110000-abcd") && needs.contains("Export"), "{needs}");
    assert!(between(&f.get("/projects"), "project=web'", "</a>").contains("1 active"));
}

#[test]
fn a_missing_folder_and_a_corrupt_profile_each_stay_in_their_own_section() {
    let f = fx();
    std::fs::remove_dir_all(f.d.path().join("repo")).unwrap();
    std::fs::create_dir_all(f.d.path().join("home/memory/web")).unwrap();
    std::fs::write(f.d.path().join("home/memory/web/PROFILE.md"), "---\nbroken: [\n").unwrap();
    let html = f.get("/projects?project=web");
    assert!(html.contains("<a class='prj-problem' href='/projects?project=web&amp;view=settings'>Folder is missing</a>"), "{html}");
    assert!(html.contains(">Unreadable<") && html.contains("<h2>Setup</h2>"), "{html}");
    assert!(between(&html, "prj-refresh'", ">").contains("disabled"), "nothing to read");
    assert!(f.get("/projects").contains(">Unreadable<"));
}

#[test]
fn the_old_addresses_lead_to_the_new_pages() {
    let f = fx();
    for (old, new) in [
        ("/insights?view=memory", "/projects"),
        ("/insights?view=memory&graph=1", "/projects?view=graph"),
        ("/insights?view=memory&project=web", "/projects?project=web&view=memory"),
        ("/insights?view=memory&project=web&page=stack", "/projects?project=web&view=memory&page=stack"),
        ("/insights?view=memory&project=web&page=nope", "/projects?project=web&view=memory"),
        ("/insights?view=memory&project=nope&page=stack", "/projects"),
        ("/memory", "/projects"),
        ("/memory?project=old", "/projects?project=old&view=memory"),
        ("/learnings?x=1", "/projects"),
    ] {
        assert_eq!(f.to(old), new, "{old}");
    }
}
