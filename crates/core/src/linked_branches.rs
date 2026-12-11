//! Branch names claimed in a repository by an issue of another project that
//! links it, kept in the repository's git common dir so every worktree sees them.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const FILE_NAME: &str = "loopx-linked-branches.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub branch: String,
    pub home: String,
    pub iid: String,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    claims: Vec<Claim>,
}

pub fn claims_path(repo_path: &str) -> Result<PathBuf, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_path)
        .args(["rev-parse", "--git-common-dir"])
        .output()
        .map_err(|e| format!("failed to run git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "not a git repository: {repo_path}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let common = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok(Path::new(repo_path).join(common).join(FILE_NAME))
}

fn load(path: &Path) -> Result<File, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|e| format!("{} is not a valid claims file: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(File::default()),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

fn save(path: &Path, mut file: File) -> Result<(), String> {
    file.claims.sort_by(|a, b| a.branch.cmp(&b.branch));
    let value = serde_json::to_value(&file).map_err(|e| e.to_string())?;
    crate::settings_store::atomic_write_json(&value, path)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

pub fn claims(repo_path: &str) -> Result<Vec<Claim>, String> {
    Ok(load(&claims_path(repo_path)?)?.claims)
}

pub fn claimed(repo_path: &str) -> Result<BTreeSet<String>, String> {
    Ok(claims(repo_path)?.into_iter().map(|c| c.branch).collect())
}

pub fn claim_of(repo_path: &str, home: &str, iid: &str) -> Result<Option<Claim>, String> {
    Ok(claims(repo_path)?
        .into_iter()
        .find(|c| c.home == home && c.iid == iid))
}

pub fn record(repo_path: &str, claim: &Claim) -> Result<(), String> {
    let path = claims_path(repo_path)?;
    let mut file = load(&path)?;
    if file.claims.contains(claim) {
        return Ok(());
    }
    if let Some(c) = file.claims.iter().find(|c| c.branch == claim.branch) {
        return Err(format!(
            "{} is already claimed by {}#{}",
            claim.branch, c.home, c.iid
        ));
    }
    if let Some(c) = file
        .claims
        .iter()
        .find(|c| c.home == claim.home && c.iid == claim.iid)
    {
        return Err(format!(
            "{}#{} already claims {}",
            claim.home, claim.iid, c.branch
        ));
    }
    file.claims.push(claim.clone());
    save(&path, file)
}

pub fn release(repo_path: &str, branch: &str) -> Result<(), String> {
    let path = claims_path(repo_path)?;
    let mut file = load(&path)?;
    let before = file.claims.len();
    file.claims.retain(|c| c.branch != branch);
    if file.claims.len() == before {
        return Ok(());
    }
    save(&path, file)
}

/// The branches claimed in the checkout of every tracked project whose
/// `project_id` (or `code_host.repo`) is `project_id`, from the projects file at `config_path`.
pub fn claimed_for_project(
    config_path: &Path,
    project_id: &str,
) -> Result<BTreeSet<String>, String> {
    let text = match std::fs::read_to_string(config_path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(e) => return Err(format!("cannot read {}: {e}", config_path.display())),
    };
    let config: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} is not valid JSON: {e}", config_path.display()))?;
    let mut out = BTreeSet::new();
    for project in config["projects"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
    {
        let id = project["project_id"].as_str().or_else(|| {
            project
                .pointer("/code_host/repo")
                .and_then(serde_json::Value::as_str)
        });
        let local = project["local_path"].as_str().unwrap_or("").trim();
        if id.is_some_and(|id| id.eq_ignore_ascii_case(project_id)) && !local.is_empty() {
            out.extend(claimed(local)?);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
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
    }

    fn repo(d: &Path) -> String {
        let r = d.join("repo");
        std::fs::create_dir(&r).unwrap();
        git(&r, &["init", "-q", "-b", "main"]);
        git(&r, &["commit", "-q", "--allow-empty", "-m", "init"]);
        r.display().to_string()
    }

    fn feed() -> Claim {
        Claim {
            branch: "feature#123-add-listing-feed".into(),
            home: "kurrant.web".into(),
            iid: "123".into(),
        }
    }

    #[test]
    fn claims_live_in_the_common_git_dir_and_are_seen_from_a_worktree() {
        let d = tempfile::tempdir().unwrap();
        let r = repo(d.path());
        let wt = d.path().join("wt");
        git(
            Path::new(&r),
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "w",
                &wt.display().to_string(),
            ],
        );
        record(&r, &feed()).unwrap();
        assert!(claims_path(&r)
            .unwrap()
            .ends_with(".git/loopx-linked-branches.json"));
        let seen = claimed(&wt.display().to_string()).unwrap();
        assert_eq!(
            seen.into_iter().collect::<Vec<_>>(),
            ["feature#123-add-listing-feed"]
        );
    }

    #[test]
    fn a_repo_with_no_claim_file_has_no_claims() {
        let d = tempfile::tempdir().unwrap();
        let r = repo(d.path());
        assert_eq!(claims(&r).unwrap(), vec![]);
    }

    #[test]
    fn recording_is_idempotent_and_refuses_a_second_owner() {
        let d = tempfile::tempdir().unwrap();
        let r = repo(d.path());
        record(&r, &feed()).unwrap();
        record(&r, &feed()).unwrap();
        assert_eq!(claims(&r).unwrap(), vec![feed()]);
        let other_home = Claim {
            home: "other".into(),
            ..feed()
        };
        let e = record(&r, &other_home).unwrap_err();
        assert!(e.contains("kurrant.web#123"), "{e}");
        let other_branch = Claim {
            branch: "feature#123-x".into(),
            ..feed()
        };
        assert!(record(&r, &other_branch).is_err());
        assert_eq!(claims(&r).unwrap(), vec![feed()]);
    }

    #[test]
    fn claim_of_finds_by_home_and_iid_and_release_removes() {
        let d = tempfile::tempdir().unwrap();
        let r = repo(d.path());
        record(&r, &feed()).unwrap();
        assert_eq!(claim_of(&r, "kurrant.web", "123").unwrap(), Some(feed()));
        assert_eq!(claim_of(&r, "kurrant.web", "12").unwrap(), None);
        release(&r, "feature#123-add-listing-feed").unwrap();
        assert_eq!(claim_of(&r, "kurrant.web", "123").unwrap(), None);
        release(&r, "feature#9").unwrap();
    }

    #[test]
    fn claims_are_found_for_a_tracked_project_by_its_path() {
        let d = tempfile::tempdir().unwrap();
        let r = repo(d.path());
        record(&r, &feed()).unwrap();
        let config = d.path().join("projects.json");
        std::fs::write(
            &config,
            serde_json::json!({"projects": {
                "camp": {"project_id": "g/camp", "local_path": r},
                "docs": {"project_id": "g/docs"}}})
            .to_string(),
        )
        .unwrap();
        assert_eq!(
            claimed_for_project(&config, "G/Camp")
                .unwrap()
                .into_iter()
                .collect::<Vec<_>>(),
            ["feature#123-add-listing-feed"]
        );
        assert!(claimed_for_project(&config, "g/docs").unwrap().is_empty());
        assert!(claimed_for_project(&config, "g/other").unwrap().is_empty());
        assert!(claimed_for_project(&d.path().join("none.json"), "g/camp")
            .unwrap()
            .is_empty());
        std::fs::write(claims_path(&r).unwrap(), "{bad").unwrap();
        assert!(claimed_for_project(&config, "g/camp").is_err());
    }

    #[test]
    fn a_malformed_claim_file_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        let r = repo(d.path());
        std::fs::write(claims_path(&r).unwrap(), "{not json").unwrap();
        assert!(claims(&r).is_err());
        assert!(claimed(&r).is_err());
    }
}
