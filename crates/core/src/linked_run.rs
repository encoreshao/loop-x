//! The runner side of a linked issue that needs no model: per-repository
//! handoff paths, the multi-repository plan check, the coders' order, and the
//! preparation that claims each linked repository's branch.

use crate::config::Config;
use crate::link_state::{LinkState, RepoStatus};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub fn linked_handoff_path(
    run_id: &str,
    home: &str,
    issue_iid: &str,
    alias: &str,
    repo_root: &Path,
) -> PathBuf {
    repo_root
        .join("outputs")
        .join("handoffs")
        .join(run_id)
        .join(format!("{home}-{issue_iid}.{alias}.json"))
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

fn list<'a>(v: &'a Value, key: &str) -> Vec<&'a Value> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default()
}

fn needs_change(entry: &Value) -> bool {
    !list(entry, "steps").is_empty()
}

fn depends_on(entry: &Value) -> Vec<&str> {
    list(entry, "depends_on")
        .into_iter()
        .filter_map(Value::as_str)
        .collect()
}

fn checked_out_branch(dir: &str) -> Option<String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Whether the planner's multi-repository plan covers exactly the issue's
/// linked set, each repository on the set's branch, with an acyclic `depends_on`.
pub fn check_linked_plan(plan: &Value, state: &LinkState) -> Result<(), String> {
    let expected: Vec<&str> = state
        .repos
        .iter()
        .filter(|r| r.status != RepoStatus::Undeclared)
        .map(|r| r.alias.as_str())
        .collect();
    let entries = list(plan, "repos");
    let aliases: Vec<&str> = entries.iter().map(|e| text(e, "alias")).collect();
    for alias in &aliases {
        if !expected.contains(alias) {
            return Err(format!("`{alias}` is not in this issue's linked set"));
        }
    }
    for alias in &expected {
        if !aliases.contains(alias) {
            return Err(format!("the plan has no entry for `{alias}`"));
        }
    }
    if expected.len() > 1 && text(plan, "contract").is_empty() {
        return Err("the plan has no contract".into());
    }
    for entry in &entries {
        let alias = text(entry, "alias");
        if !needs_change(entry) {
            if text(entry, "reason").is_empty() {
                return Err(format!("`{alias}` has no steps and no reason"));
            }
            continue;
        }
        let work_dir = text(entry, "work_dir");
        if work_dir.is_empty() || !Path::new(work_dir).is_dir() {
            return Err(format!(
                "`{alias}` work_dir '{work_dir}' is not a directory"
            ));
        }
        let branch = state.repo(alias).map(|r| r.branch.as_str()).unwrap_or("");
        if checked_out_branch(work_dir).as_deref() != Some(branch) {
            return Err(format!("`{alias}` work_dir is not on {branch}"));
        }
        if list(entry, "acceptance_criteria").is_empty() {
            return Err(format!("`{alias}` has no acceptance_criteria"));
        }
        for dep in depends_on(entry) {
            if !aliases.contains(&dep) {
                return Err(format!("`{alias}` depends_on unknown `{dep}`"));
            }
        }
    }
    let home = state.home.as_str();
    if coder_order(plan, home).len() < entries.iter().filter(|e| needs_change(e)).count() {
        return Err("depends_on has a cycle".into());
    }
    Ok(())
}

/// The repositories to code, each after the ones it depends on; ties go to
/// `home` first, then by name. Repositories in a cycle are left out.
pub fn coder_order(plan: &Value, home: &str) -> Vec<String> {
    let entries: Vec<&Value> = list(plan, "repos")
        .into_iter()
        .filter(|e| needs_change(e))
        .collect();
    let coded: BTreeSet<&str> = entries.iter().map(|e| text(e, "alias")).collect();
    let mut waiting: BTreeMap<&str, BTreeSet<&str>> = entries
        .iter()
        .map(|e| {
            let deps = depends_on(e)
                .into_iter()
                .filter(|d| coded.contains(d))
                .collect();
            (text(e, "alias"), deps)
        })
        .collect();
    let mut order = Vec::new();
    loop {
        let mut ready: Vec<&str> = waiting
            .iter()
            .filter(|(_, deps)| deps.is_empty())
            .map(|(a, _)| *a)
            .collect();
        if ready.is_empty() {
            break;
        }
        ready.sort_by_key(|a| (*a != home, *a));
        let next = ready[0];
        waiting.remove(next);
        for deps in waiting.values_mut() {
            deps.remove(next);
        }
        order.push(next.to_string());
    }
    order
}

#[derive(Debug)]
pub enum PrepareError {
    /// A linked repository already has a branch of the set's name the link did not create.
    BranchConflict {
        alias: String,
        message: String,
    },
    Other(String),
}

/// The issue's link state, created or brought in line with `linked`, with the
/// set's branch claimed in every declared linked repository; saved.
pub fn prepare(
    cfg: &Config,
    memory_root: &Path,
    home: &str,
    issue_iid: &str,
    home_branch: &str,
    linked: &[String],
) -> Result<LinkState, PrepareError> {
    let state =
        match crate::link_state::load(memory_root, home, issue_iid).map_err(PrepareError::Other)? {
            Some(mut s) => {
                s.reconcile(linked);
                s
            }
            None => LinkState::new(home, issue_iid, home_branch, linked),
        };
    for (alias, claim) in state.claims() {
        if state.repo(&alias).map(|r| r.status) == Some(RepoStatus::Undeclared) {
            continue;
        }
        let project = cfg
            .project(&alias)
            .map_err(|e| PrepareError::Other(e.to_string()))?;
        let local_path = project
            .get("local_path")
            .and_then(Value::as_str)
            .unwrap_or("");
        crate::worktree::claim_linked_branch(local_path, &claim).map_err(|f| {
            if f.code == crate::worktree::BRANCH_EXISTS_CODE {
                PrepareError::BranchConflict {
                    alias: alias.clone(),
                    message: f.message,
                }
            } else {
                PrepareError::Other(format!("{alias}: {}", f.message))
            }
        })?;
    }
    crate::link_state::save(memory_root, &state).map_err(PrepareError::Other)?;
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::process::Command;

    fn sh(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args([
                "-c",
                "user.email=t@t",
                "-c",
                "user.name=t",
                "-c",
                "commit.gpgsign=false",
            ])
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// A clone of a fresh bare origin, `main` pushed, checked out on `branch`.
    fn repo(d: &Path, name: &str, branch: &str) -> String {
        let origin = d.join(format!("{name}.git"));
        std::fs::create_dir(&origin).unwrap();
        sh(&origin, &["init", "-q", "--bare", "-b", "main"]);
        let local = d.join(name);
        std::fs::create_dir(&local).unwrap();
        sh(&local, &["init", "-q", "-b", "main"]);
        sh(&local, &["commit", "-q", "--allow-empty", "-m", "init"]);
        sh(
            &local,
            &["remote", "add", "origin", &origin.display().to_string()],
        );
        sh(&local, &["push", "-q", "origin", "main"]);
        if branch != "main" {
            sh(&local, &["checkout", "-q", "-b", branch]);
        }
        local.display().to_string()
    }

    #[test]
    fn each_repo_hands_off_to_its_own_file() {
        assert_eq!(
            linked_handoff_path("r1", "web", "7", "camp", Path::new("/loop")),
            Path::new("/loop/outputs/handoffs/r1/web-7.camp.json")
        );
    }

    fn state() -> LinkState {
        LinkState::new("web", "7", "feature#7-feed", &["camp".to_string()])
    }

    fn plan(web: &str, camp: &str) -> serde_json::Value {
        json!({"action": "plan", "contract": "GET /feed returns {items: [...]}",
               "repos": [
                 {"alias": "web", "work_dir": web, "branch": "feature#7-feed", "depends_on": [],
                  "steps": ["add endpoint"], "acceptance_criteria": [{"id": "AC1"}]},
                 {"alias": "camp", "work_dir": camp, "branch": "feature#7-feed", "depends_on": ["web"],
                  "steps": ["read endpoint"], "acceptance_criteria": [{"id": "AC1"}]}]})
    }

    #[test]
    fn a_complete_multi_repo_plan_passes() {
        let d = tempfile::tempdir().unwrap();
        let web = repo(d.path(), "web", "feature#7-feed");
        let camp = repo(d.path(), "camp", "feature#7-feed");
        assert_eq!(check_linked_plan(&plan(&web, &camp), &state()), Ok(()));
    }

    #[test]
    fn a_multi_repo_plan_is_refused_for_each_gap() {
        let d = tempfile::tempdir().unwrap();
        let web = repo(d.path(), "web", "feature#7-feed");
        let camp = repo(d.path(), "camp", "feature#7-feed");
        let other = repo(d.path(), "other", "feature#7-other");
        let refused = |p: serde_json::Value, needle: &str| {
            let why = check_linked_plan(&p, &state()).unwrap_err();
            assert!(why.contains(needle), "{needle}: {why}");
        };
        let mut p = plan(&web, &camp);
        p["repos"].as_array_mut().unwrap().pop();
        refused(p, "camp");
        let mut p = plan(&web, &camp);
        p["repos"]
            .as_array_mut()
            .unwrap()
            .push(json!({"alias": "docs"}));
        refused(p, "docs");
        let mut p = plan(&web, &camp);
        p["contract"] = json!(" ");
        refused(p, "contract");
        refused(plan(&web, &other), "feature#7-feed");
        refused(
            plan(&web, &d.path().join("gone").display().to_string()),
            "work_dir",
        );
        let mut p = plan(&web, &camp);
        p["repos"][1]["steps"] = json!([]);
        refused(p, "steps");
        let mut p = plan(&web, &camp);
        p["repos"][1]["acceptance_criteria"] = json!([]);
        refused(p, "acceptance_criteria");
        let mut p = plan(&web, &camp);
        p["repos"][1]["depends_on"] = json!(["nope"]);
        refused(p, "depends_on");
        let mut p = plan(&web, &camp);
        p["repos"][0]["depends_on"] = json!(["camp"]);
        refused(p, "cycle");
    }

    #[test]
    fn a_repo_needing_no_change_is_skipped_with_a_reason() {
        let d = tempfile::tempdir().unwrap();
        let web = repo(d.path(), "web", "feature#7-feed");
        let camp = repo(d.path(), "camp", "feature#7-feed");
        let mut p = plan(&web, &camp);
        p["repos"][1] = json!({"alias": "camp", "steps": [], "reason": "already reads the field"});
        assert_eq!(check_linked_plan(&p, &state()), Ok(()));
        p["repos"][1]["reason"] = json!("");
        assert!(check_linked_plan(&p, &state()).is_err());
    }

    #[test]
    fn coders_run_in_dependency_order_home_first_then_by_name() {
        let p = json!({"repos": [
            {"alias": "zeta", "depends_on": ["api"], "steps": ["s"]},
            {"alias": "web", "depends_on": [], "steps": ["s"]},
            {"alias": "api", "depends_on": [], "steps": ["s"]},
            {"alias": "beta", "depends_on": [], "steps": ["s"]},
            {"alias": "skip", "steps": [], "reason": "nothing"}]});
        assert_eq!(coder_order(&p, "web"), ["web", "api", "beta", "zeta"]);
    }

    fn config(d: &Path, camp: &str) -> crate::config::Config {
        let path = d.join("projects.json");
        std::fs::write(
            &path,
            json!({"gitlab_instance": "g", "assignee_username": "me", "worktree_root": "/wt",
                   "projects": {"web": {"project_id": "g/web", "local_path": "/c/web", "related_projects": ["camp"]},
                                "camp": {"project_id": "g/camp", "local_path": camp, "target_branch": "main"}}})
            .to_string(),
        )
        .unwrap();
        crate::config::Config::load(&path).unwrap()
    }

    #[test]
    fn preparing_claims_each_linked_branch_and_saves_the_state() {
        let d = tempfile::tempdir().unwrap();
        let camp = repo(d.path(), "camp", "main");
        let cfg = config(d.path(), &camp);
        let memory = d.path().join("memory");
        let linked = vec!["camp".to_string()];
        let st = prepare(&cfg, &memory, "web", "7", "feature#7-feed", &linked).unwrap();
        assert_eq!(st.repo("camp").unwrap().branch, "feature#7-feed");
        assert_eq!(st.repo("camp").unwrap().status, RepoStatus::Planned);
        assert_eq!(
            crate::linked_branches::claim_of(&camp, "web", "7")
                .unwrap()
                .unwrap()
                .branch,
            "feature#7-feed"
        );
        assert_eq!(
            crate::link_state::load(&memory, "web", "7").unwrap(),
            Some(st.clone())
        );
        let again = prepare(&cfg, &memory, "web", "7", "feature#7-renamed", &linked).unwrap();
        assert_eq!(again, st, "a set keeps the branch it was given first");
    }

    #[test]
    fn an_existing_branch_of_the_same_name_is_a_conflict() {
        let d = tempfile::tempdir().unwrap();
        let camp = repo(d.path(), "camp", "main");
        sh(Path::new(&camp), &["branch", "feature#7-feed"]);
        let cfg = config(d.path(), &camp);
        let memory = d.path().join("memory");
        match prepare(
            &cfg,
            &memory,
            "web",
            "7",
            "feature#7-feed",
            &["camp".to_string()],
        ) {
            Err(PrepareError::BranchConflict { alias, message }) => {
                assert_eq!(alias, "camp");
                assert!(message.starts_with("branch_exists:"), "{message}");
            }
            other => panic!("{other:?}"),
        }
    }
}
