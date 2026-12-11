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
    fn a_malformed_claim_file_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        let r = repo(d.path());
        std::fs::write(claims_path(&r).unwrap(), "{not json").unwrap();
        assert!(claims(&r).is_err());
        assert!(claimed(&r).is_err());
    }
}
