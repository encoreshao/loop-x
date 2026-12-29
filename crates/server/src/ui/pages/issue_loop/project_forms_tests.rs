//! The project settings as the browser posts them, against real config files.

use crate::ui::routes::UiRequest;
use crate::ui::state::UiState;
use axum::http::Method;
use serde_json::{json, Value};
use std::path::PathBuf;

struct Fx {
    dir: tempfile::TempDir,
    state: UiState,
}

/// One tracked GitLab project (`app`), one GitHub project (`hub`), one GitLab alias
/// that is not tracked (`idle`).
fn fx() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let (home, loopx) = (dir.path().join("home"), dir.path().join("loopx"));
    std::fs::create_dir_all(home.join(".gitlab")).unwrap();
    std::fs::create_dir_all(&loopx).unwrap();
    let state = UiState::explicit(dir.path(), &loopx, &home, dir.path(), "tok", None);
    let f = Fx { dir, state };
    let repo = f.repo("repo");
    f.write(
        &f.gitlab(),
        &json!({"instances": {"g": {"url": "https://g.example", "token": "keychain:loop-engineering.config/gitlab/instances/g/token"}},
            "projects": {"app": {"project_id": "g/app", "instance": "g"}, "idle": {"project_id": "g/idle", "instance": "g"}}}),
    );
    f.write(
        &loopx.join("connectors.json"),
        &json!([{"id": "gh-work", "type": "github", "label": "Work", "settings": {"api_url": "https://ghe.example/api/v3", "username": "u"}}]),
    );
    f.write(
        &f.projects(),
        &json!({"assignee_username": "dev", "projects": {
            "app": {"project_id": "g/app", "instance": "g", "local_path": repo, "target_branch": "main",
                "use_worktree": false, "setup_cmd": "npm ci", "custom_instructions": "Be brief.", "test_cmd": "make test"},
            "hub": {"code_host": {"account": "gh-work", "repo": "octo/web"}, "assignee_username": "octo",
                "local_path": repo, "target_branch": "main", "use_worktree": true}}}),
    );
    f
}

impl Fx {
    fn gitlab(&self) -> PathBuf {
        self.state.user_home.join(".gitlab/config.json")
    }
    fn projects(&self) -> PathBuf {
        self.state.home_dir.join("projects.json")
    }
    fn write(&self, path: &PathBuf, v: &Value) {
        std::fs::write(path, v.to_string()).unwrap();
    }
    fn read(&self, path: &PathBuf) -> Value {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }
    fn repo(&self, name: &str) -> String {
        let p = self.dir.path().join(name);
        if p.exists() {
            return p.display().to_string();
        }
        std::fs::create_dir_all(&p).unwrap();
        for args in [
            &["init", "-q"][..],
            &["remote", "add", "origin", "https://example.invalid/x.git"],
        ] {
            let out = std::process::Command::new("git").arg("-C").arg(&p).args(args).output();
            assert!(out.unwrap().status.success());
        }
        p.display().to_string()
    }
    /// `(saved, message)` of a form post.
    fn post(&self, path: &str, fields: &[(&str, &str)]) -> (bool, String) {
        let mut body = "csrf_token=tok".to_string();
        for (k, v) in fields {
            body.push_str(&format!("&{k}={}", crate::ui::pyfmt::quote(v, "")));
        }
        let mut req = UiRequest::new(Method::POST, path).with_body(body.as_str());
        req.headers.insert("x-requested-with", "fetch".parse().unwrap());
        let r = self.state.registry.dispatch(&self.state, &req).unwrap();
        let v: Value = serde_json::from_str(&r.body_text()).unwrap_or_else(|_| panic!("{path}: {}", r.body_text()));
        (v["ok"] == true, v["message"].as_str().unwrap().to_string())
    }
    fn aliases(&self) -> Vec<String> {
        loopx_core::config::Config::load(&self.projects()).unwrap().aliases().unwrap()
    }
}

#[test]
fn tracked_off_and_on_restores_every_setting() {
    let f = fx();
    for alias in ["app", "hub"] {
        let before = f.read(&f.projects())["projects"][alias].clone();
        let (ok, msg) = f.post(&format!("/settings/loop-projects/{alias}/delete"), &[]);
        assert!(ok, "{msg}");
        let off = f.read(&f.projects());
        assert!(off["projects"].get(alias).is_none(), "{off}");
        assert_eq!(off["untracked"][alias], before);
        assert!(!f.aliases().contains(&alias.to_string()), "no automation sees it");
        let (ok, msg) = f.post(&format!("/settings/loop-projects/{alias}/track"), &[]);
        assert!(ok, "{msg}");
        let on = f.read(&f.projects());
        assert_eq!(on["projects"][alias], before);
        assert!(on["untracked"].get(alias).is_none(), "{on}");
    }
}

#[test]
fn track_starts_an_alias_that_never_was_for_issues_only() {
    let f = fx();
    assert!(f.post("/settings/loop-projects/idle/track", &[]).0);
    assert_eq!(f.read(&f.projects())["projects"]["idle"], json!({"project_id": "g/idle", "instance": "g"}));
    assert!(!f.post("/settings/loop-projects/nope/track", &[]).0);
}

#[test]
fn delete_removes_the_project_everywhere_and_keeps_its_memory() {
    let f = fx();
    let memory = f.state.home_dir.join("memory/app/PROFILE.md");
    std::fs::create_dir_all(memory.parent().unwrap()).unwrap();
    std::fs::write(&memory, "kept").unwrap();
    let (ok, msg) = f.post("/settings/gitlab/projects/app/delete", &[]);
    assert!(ok && msg == "Deleted project app", "{msg}");
    assert!(f.post("/settings/loop-projects/hub/delete", &[]).0, "parked first");
    assert!(f.post("/settings/loop-projects/hub/remove", &[]).0);
    let v = f.read(&f.projects());
    assert_eq!(v["projects"], json!({}));
    assert_eq!(v["untracked"], json!({}));
    assert!(f.read(&f.gitlab())["projects"].get("app").is_none());
    assert_eq!(std::fs::read_to_string(memory).unwrap(), "kept");
    assert!(!f.post("/settings/gitlab/projects/app/delete", &[]).0, "already gone");
}

#[test]
fn one_save_writes_every_field() {
    let f = fx();
    let repo = f.repo("moved");
    let (ok, msg) = f.post(
        "/settings/loop-projects/app/settings",
        &[
            ("project_id", "g/app2"),
            ("instance", "g"),
            ("local_path", &repo),
            ("target_branch", "dev"),
            ("setup_cmd", "pnpm install"),
            ("custom_instructions", "Small diffs."),
        ],
    );
    assert!(ok, "{msg}");
    assert_eq!(f.read(&f.gitlab())["projects"]["app"]["project_id"], "g/app2");
    assert_eq!(
        f.read(&f.projects())["projects"]["app"],
        json!({"project_id": "g/app2", "instance": "g", "local_path": repo, "target_branch": "dev",
            "use_worktree": false, "setup_cmd": "pnpm install", "custom_instructions": "Small diffs.", "test_cmd": "make test"})
    );
    let (ok, msg) = f.post(
        "/settings/loop-projects/hub/settings",
        &[
            ("account", "gh-work"),
            ("repo", "octo/web2"),
            ("setup_cmd", "npm ci"),
            ("custom_instructions", "Ask first."),
        ],
    );
    assert!(ok, "{msg}");
    assert_eq!(
        f.read(&f.projects())["projects"]["hub"],
        json!({"code_host": {"account": "gh-work", "repo": "octo/web2"}, "setup_cmd": "npm ci", "custom_instructions": "Ask first."}),
        "no folder and no branch means issues only"
    );
}

#[test]
fn a_refused_field_saves_nothing() {
    let f = fx();
    let repo = f.repo("repo");
    let long = "a".repeat(loopx_core::prompt::MAX_PROJECT_INSTRUCTIONS + 1);
    let app = [("project_id", "g/other"), ("instance", "g"), ("local_path", repo.as_str()), ("target_branch", "dev")];
    let hub = [("account", "gh-work"), ("repo", "octo/other"), ("local_path", repo.as_str()), ("target_branch", "dev")];
    let before = (std::fs::read(f.gitlab()).unwrap(), std::fs::read(f.projects()).unwrap());
    for (path, good, wrong) in [
        ("/settings/loop-projects/app/settings", app, ("instance", "nope")),
        ("/settings/loop-projects/app/settings", app, ("project_id", "")),
        ("/settings/loop-projects/hub/settings", hub, ("account", "nope")),
        ("/settings/loop-projects/hub/settings", hub, ("repo", "not a repo")),
        ("/settings/loop-projects/app/settings", app, ("target_branch", "")),
        ("/settings/loop-projects/app/settings", app, ("local_path", "/no/such/folder")),
        ("/settings/loop-projects/app/settings", app, ("setup_cmd", "npm ci && curl x")),
        ("/settings/loop-projects/hub/settings", hub, ("setup_cmd", "npm ci && curl x")),
        ("/settings/loop-projects/app/settings", app, ("custom_instructions", &long)),
        ("/settings/loop-projects/hub/settings", hub, ("custom_instructions", &long)),
    ] {
        let mut fields: Vec<(&str, &str)> = good.into_iter().filter(|(k, _)| *k != wrong.0).collect();
        fields.push(wrong);
        let (ok, msg) = f.post(path, &fields);
        assert!(!ok && !msg.is_empty(), "{path} {}", wrong.0);
        let after = (std::fs::read(f.gitlab()).unwrap(), std::fs::read(f.projects()).unwrap());
        assert!(after == before, "{path} {} wrote something", wrong.0);
    }
}

#[test]
fn saving_an_untracked_project_does_not_start_tracking_it() {
    let f = fx();
    let repo = f.repo("repo");
    let fields = [
        ("project_id", "g/idle"),
        ("instance", "g"),
        ("local_path", repo.as_str()),
        ("target_branch", "main"),
        ("custom_instructions", "Later."),
    ];
    let (ok, msg) = f.post("/settings/loop-projects/idle/settings", &fields);
    assert!(ok, "{msg}");
    assert!(!f.aliases().contains(&"idle".to_string()));
    assert_eq!(f.read(&f.projects())["untracked"]["idle"]["custom_instructions"], "Later.");
    assert!(f.post("/settings/loop-projects/idle/track", &[]).0);
    let on = f.read(&f.projects())["projects"]["idle"].clone();
    assert_eq!((&on["local_path"], &on["custom_instructions"]), (&json!(repo), &json!("Later.")));
}

#[test]
fn adding_a_project_replaces_a_parked_one_with_its_name() {
    let f = fx();
    assert!(f.post("/settings/loop-projects/hub/delete", &[]).0);
    let add = [("alias", "hub"), ("account", "gh-work"), ("repo", "octo/new")];
    let (ok, msg) = f.post("/settings/loop-projects/connected", &add);
    assert!(ok, "{msg}");
    let v = f.read(&f.projects());
    assert_eq!(v["projects"]["hub"], json!({"code_host": {"account": "gh-work", "repo": "octo/new"}}));
    assert!(v["untracked"].get("hub").is_none(), "{v}");
}

#[test]
fn a_broken_config_file_is_never_overwritten() {
    let f = fx();
    let broken = "{\"projects\": {\"app\": ";
    std::fs::write(f.projects(), broken).unwrap();
    let repo = f.repo("repo");
    let save = [("project_id", "g/x"), ("instance", "g"), ("local_path", repo.as_str()), ("target_branch", "main")];
    let root = f.dir.path().join("wt").display().to_string();
    let gitlab = std::fs::read(f.gitlab()).unwrap();
    for (path, fields) in [
        ("/settings/loop-projects/app/settings", &save[..]),
        ("/settings/loop-projects/app/track", &[][..]),
        ("/settings/loop-projects/app/delete", &[][..]),
        ("/settings/gitlab/projects/app/delete", &[][..]),
        ("/settings/loop-projects/connected", &[("alias", "n"), ("account", "gh-work"), ("repo", "o/n")][..]),
        ("/settings/loop-config", &[("assignee_username", "x"), ("worktree_root", root.as_str())][..]),
    ] {
        let (ok, msg) = f.post(path, fields);
        assert!(!ok, "{path}: {msg}");
        assert_eq!(std::fs::read_to_string(f.projects()).unwrap(), broken, "{path}");
        assert_eq!(std::fs::read(f.gitlab()).unwrap(), gitlab, "{path}");
    }
}

#[test]
fn a_second_click_on_track_changes_nothing() {
    let f = fx();
    let before = f.read(&f.projects());
    assert!(f.post("/settings/loop-projects/app/delete", &[]).0);
    for _ in 0..2 {
        let (ok, msg) = f.post("/settings/loop-projects/app/track", &[]);
        assert!(ok, "{msg}");
        assert_eq!(f.read(&f.projects())["projects"]["app"], before["projects"]["app"]);
    }
}

#[test]
fn a_project_without_its_own_instance_stays_on_the_default_one() {
    let f = fx();
    let mut gitlab = f.read(&f.gitlab());
    gitlab["instances"] = json!({"a": {"url": "https://a.example", "token": "keychain:loop-engineering.config/gitlab/instances/g/token"}, "g": {"url": "https://g.example", "token": "keychain:loop-engineering.config/gitlab/instances/g/token"}});
    gitlab["projects"]["app"].as_object_mut().unwrap().remove("instance");
    f.write(&f.gitlab(), &gitlab);
    let mut config = f.read(&f.projects());
    config["projects"]["app"].as_object_mut().unwrap().remove("instance");
    f.write(&f.projects(), &config);
    let page = f.state.registry.dispatch(&f.state, &UiRequest::get("/projects?project=app&view=settings")).unwrap().body_text();
    assert!(page.contains("<option value='' selected>Default GitLab instance</option>"), "the form shows no instance as chosen: {page}");
    let fields = |instance: &'static str| [("project_id", "g/app"), ("instance", instance), ("custom_instructions", "New.")];
    let (ok, msg) = f.post("/settings/loop-projects/app/settings", &fields(""));
    assert!(ok, "{msg}");
    assert!(f.read(&f.gitlab())["projects"]["app"].get("instance").is_none());
    let app = f.read(&f.projects())["projects"]["app"].clone();
    assert!(app.get("instance").is_none() && app["custom_instructions"] == "New.", "{app}");
    // One that names its instance cannot lose it, and a gone one is not swapped for another.
    assert!(!f.post("/settings/loop-projects/idle/settings", &fields("")).0);
    gitlab["projects"]["idle"]["instance"] = json!("gone");
    f.write(&f.gitlab(), &gitlab);
    let page = f.state.registry.dispatch(&f.state, &UiRequest::get("/projects?project=idle&view=settings")).unwrap().body_text();
    assert!(page.contains("<option value='gone' selected>"), "{page}");
}
