use loopx_core::command_hints::command_hints;
use loopx_core::config::{changes_code, default_config_path, use_worktree, Config, ConfigError};
use loopx_core::pyjson;
use serde_json::{json, Value};
use std::path::Path;
use std::process::ExitCode;

/// Print one `projects.json` reading: `aliases`, `local-paths`, `worktree-root`,
/// `assignee`, `instance`, or `project`/`command-hints` with the alias in `rest`.
/// What `loopx project list|get|hints` and `loopx config get <key>` run.
pub fn run(command: &str, rest: &[String]) -> ExitCode {
    match dispatch(command, rest) {
        Ok(out) => {
            println!("{out}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{}", e.message());
            ExitCode::from(1)
        }
    }
}

/// The text [`run`] would print for a no-argument reading, or its error.
pub fn value(command: &str) -> Result<String, String> {
    dispatch(command, &[]).map_err(|e| e.message())
}

enum Failure {
    Usage(String),
    Config(ConfigError),
}

impl Failure {
    fn message(&self) -> String {
        match self {
            Failure::Usage(msg) => msg.clone(),
            Failure::Config(e) => e.to_string(),
        }
    }
}

impl From<ConfigError> for Failure {
    fn from(e: ConfigError) -> Self {
        Failure::Config(e)
    }
}

fn dispatch(command: &str, rest: &[String]) -> Result<String, Failure> {
    // `project` also reads the GitLab config, the file `gitlab project-info` read.
    let gitlab = (command == "project")
        .then(loopx_core::gitlab::load_config)
        .flatten();
    dispatch_with(&default_config_path(), gitlab.as_ref(), command, rest)
}

/// `project_id` (default: the alias), `instance` and `bundle` (default: null),
/// each taken from the alias's GitLab-config entry where the view lacks it: the
/// keys `gitlab project-info` printed, so `project get` is a superset of both.
fn with_project_info(view: &mut Value, alias: &str, entry: Option<&Value>) {
    for (key, default) in [
        ("project_id", json!(alias)),
        ("instance", Value::Null),
        ("bundle", Value::Null),
    ] {
        if view.get(key).is_none_or(Value::is_null) {
            view[key] = entry.and_then(|e| e.get(key)).cloned().unwrap_or(default);
        }
    }
}

/// A project as the agent sees it: the stored commands under `hints` (they
/// are starting points, not orders), and `use_worktree` and `code_changes`
/// (false for an issues-only project, which has no checkout) always present.
fn agent_view(mut project: Value, connectors: &loopx_core::connectors_config::Paths) -> Value {
    let mut hints = serde_json::Map::new();
    if let Some(obj) = project.as_object_mut() {
        for kind in ["install", "lint", "test"] {
            let cmd = obj
                .shift_remove(&format!("{kind}_cmd"))
                .unwrap_or(json!(""));
            hints.insert(kind.into(), cmd);
        }
    }
    // A connector-bound project (GitHub, ...): its account and repository are
    // the `<instance> <project_id>` the cache and memory helpers key on.
    if loopx_core::hosted::is_hosted(&project) {
        project["instance"] = json!(loopx_core::hosted::data_instance(&project, connectors));
        project["project_id"] = project["code_host"]["repo"].clone();
    }
    project["use_worktree"] = json!(use_worktree(&project));
    project["code_changes"] = json!(changes_code(&project));
    project["hints"] = Value::Object(hints);
    project
}

/// What `loopx project get <alias>` prints, as JSON: the `instance` and
/// `project_id` every `<alias>`-taking reference leaf keys on.
pub fn project_view(alias: &str) -> Result<Value, String> {
    let gitlab = loopx_core::gitlab::load_config();
    project_view_with(&default_config_path(), gitlab.as_ref(), alias).map_err(|e| e.message())
}

fn project_view_with(path: &Path, gitlab: Option<&Value>, alias: &str) -> Result<Value, Failure> {
    // connectors.json sits beside projects.json.
    let connectors = loopx_core::connectors_config::Paths {
        config_path: path.parent().map(|d| d.join("connectors.json")),
        ..Default::default()
    };
    let entry = gitlab
        .and_then(|c| c.get("projects"))
        .and_then(|p| p.get(alias));
    let mut view = match (Config::load(path).and_then(|c| c.project(alias)), entry) {
        (Ok(project), _) => agent_view(project, &connectors),
        // Known only to the GitLab config: what `gitlab project-info` printed.
        (Err(_), Some(_)) => json!({}),
        (Err(e), None) => return Err(e.into()),
    };
    with_project_info(&mut view, alias, entry);
    Ok(view)
}

fn dispatch_with(
    path: &Path,
    gitlab: Option<&Value>,
    command: &str,
    rest: &[String],
) -> Result<String, Failure> {
    let load = || Config::load(path);
    let alias = |usage: &str| {
        rest.first()
            .cloned()
            .ok_or_else(|| Failure::Usage(format!("Usage: loopx config {usage} <alias>")))
    };
    Ok(match command {
        "aliases" => load()?.aliases()?.join("\n"),
        "local-paths" => load()?.local_paths()?.join("\n"),
        "worktree-root" => load()?.worktree_root()?,
        "assignee" => load()?.assignee_username()?,
        "instance" => load()?.instance()?,
        "project" => {
            let alias = alias("project")?;
            pyjson::to_string_pretty(&project_view_with(path, gitlab, &alias)?)
        }
        "command-hints" => {
            let alias = alias("command-hints")?;
            let config = load()?;
            config.project(&alias)?;
            pyjson::to_string_pretty(&command_hints(&alias, &config, None))
        }
        other => return Err(Failure::Usage(format!("Unknown command: {other}"))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_output_moves_commands_under_hints() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("projects.json");
        std::fs::write(
            &p,
            json!({"gitlab_instance": "g", "projects": {"web": {
                "local_path": "/w", "target_branch": "main",
                "install_cmd": "bundle install", "lint_cmd": "", "test_cmd": "bundle exec rspec"
            }}})
            .to_string(),
        )
        .unwrap();
        let Ok(out) = dispatch_with(&p, None, "project", &["web".to_string()]) else {
            panic!("dispatch failed");
        };
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(
            v["hints"],
            json!({"install": "bundle install", "lint": "", "test": "bundle exec rspec"})
        );
        assert_eq!(v["use_worktree"], true);
        assert!(v.get("test_cmd").is_none());
        assert_eq!(v["target_branch"], "main");
        assert_eq!(v["code_changes"], true);
    }

    #[test]
    fn a_code_host_project_reads_its_account_and_repo_as_instance_and_project_id() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("projects.json");
        std::fs::write(
            &p,
            json!({"gitlab_instance": "g", "projects": {"hub": {
                "local_path": "/h", "code_host": {"account": "gh-work", "repo": "o/r"}
            }}})
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            d.path().join("connectors.json"),
            r#"[{"id": "gh-work", "type": "github", "settings": {}}]"#,
        )
        .unwrap();
        let Ok(out) = dispatch_with(&p, None, "project", &["hub".to_string()]) else {
            panic!("dispatch failed");
        };
        let v: Value = serde_json::from_str(&out).unwrap();
        // The cache and memory helpers key on these two: `github/<account>`
        // keeps the account's data in its own folder (data/github/gh-work).
        assert_eq!(v["instance"], "github/gh-work");
        assert_eq!(v["project_id"], "o/r");
    }

    #[test]
    fn project_without_a_checkout_is_issues_only() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("projects.json");
        std::fs::write(
            &p,
            json!({"gitlab_instance": "g", "projects": {"q": {"project_id": "g/q"}}}).to_string(),
        )
        .unwrap();
        let Ok(out) = dispatch_with(&p, None, "project", &["q".to_string()]) else {
            panic!("dispatch failed");
        };
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["code_changes"], false);
        assert_eq!(v["local_path"], Value::Null);
        assert_eq!(v["target_branch"], Value::Null);
        assert!(matches!(dispatch_with(&p, None, "local-paths", &[]), Ok(s) if s.is_empty()));
    }

    #[test]
    fn project_fills_project_info_keys_from_the_gitlab_config() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("projects.json");
        std::fs::write(
            &p,
            json!({"gitlab_instance": "g", "projects": {"web": {"local_path": "/w"}}}).to_string(),
        )
        .unwrap();
        let gitlab = json!({"projects": {
            "web": {"project_id": "1", "instance": "other", "bundle": "b"},
            "ops": {"project_id": "grp/ops"}
        }});
        let get = |alias: &str| -> Value {
            let Ok(out) = dispatch_with(&p, Some(&gitlab), "project", &[alias.to_string()]) else {
                panic!("dispatch failed for {alias}");
            };
            serde_json::from_str(&out).unwrap()
        };
        let web = get("web");
        // projects.json wins where it has the key; the GitLab config fills the rest.
        assert_eq!(web["instance"], "g");
        assert_eq!(web["project_id"], "1");
        assert_eq!(web["bundle"], "b");
        assert_eq!(
            get("ops"),
            json!({"project_id": "grp/ops", "instance": null, "bundle": null})
        );
        assert!(dispatch_with(&p, Some(&gitlab), "project", &["nope".to_string()]).is_err());
    }
}
