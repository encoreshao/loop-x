//! The state of a linked issue: every repository of the set, its branch,
//! worktree, merge request and status, at `<memory root>/<home>/linked/<iid>.json`.

use crate::linked_branches::Claim;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepoStatus {
    Planned,
    Coded,
    Verified,
    MrOpened,
    Merged,
    Closed,
    Skipped,
    Undeclared,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoState {
    pub alias: String,
    pub branch: String,
    pub work_dir: Option<String>,
    pub mr_url: Option<String>,
    pub status: RepoStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The status an `undeclared` repo had, restored if it is declared again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<RepoStatus>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkState {
    pub home: String,
    pub iid: String,
    pub repos: Vec<RepoState>,
    /// The planner's shared contract, for the feedback rounds on the merge requests.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub contract: String,
}

pub fn path(memory_root: &Path, home: &str, iid: &str) -> PathBuf {
    memory_root
        .join(home)
        .join("linked")
        .join(format!("{iid}.json"))
}

pub fn load(memory_root: &Path, home: &str, iid: &str) -> Result<Option<LinkState>, String> {
    let p = path(memory_root, home, iid);
    match std::fs::read_to_string(&p) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| format!("{} is not a valid link state: {e}", p.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {}: {e}", p.display())),
    }
}

pub fn save(memory_root: &Path, state: &LinkState) -> Result<(), String> {
    let p = path(memory_root, &state.home, &state.iid);
    let value = serde_json::to_value(state).map_err(|e| e.to_string())?;
    crate::settings_store::atomic_write_json(&value, &p)
        .map_err(|e| format!("cannot write {}: {e}", p.display()))
}

fn planned(alias: &str, branch: &str) -> RepoState {
    RepoState {
        alias: alias.to_string(),
        branch: branch.to_string(),
        work_dir: None,
        mr_url: None,
        status: RepoStatus::Planned,
        reason: None,
        was: None,
    }
}

impl LinkState {
    pub fn new(home: &str, iid: &str, branch: &str, linked: &[String]) -> Self {
        let mut state = Self {
            home: home.to_string(),
            iid: iid.to_string(),
            repos: vec![planned(home, branch)],
            contract: String::new(),
        };
        state.reconcile(linked);
        state
    }

    pub fn repo(&self, alias: &str) -> Option<&RepoState> {
        self.repos.iter().find(|r| r.alias == alias)
    }

    pub fn repo_mut(&mut self, alias: &str) -> Option<&mut RepoState> {
        self.repos.iter_mut().find(|r| r.alias == alias)
    }

    /// Brings the set in line with the declared `linked` aliases: a dropped repo
    /// is removed while only planned, otherwise kept as `undeclared`.
    pub fn reconcile(&mut self, linked: &[String]) {
        let home = self.home.clone();
        self.repos.retain(|r| {
            r.alias == home || linked.contains(&r.alias) || r.status != RepoStatus::Planned
        });
        for r in self.repos.iter_mut().filter(|r| r.alias != home) {
            let declared = linked.contains(&r.alias);
            if !declared && r.status != RepoStatus::Undeclared {
                r.was = Some(r.status);
                r.status = RepoStatus::Undeclared;
            } else if declared && r.status == RepoStatus::Undeclared {
                r.status = r.was.take().unwrap_or(RepoStatus::Planned);
            }
        }
        let branch = self.repos[0].branch.clone();
        for alias in linked {
            if alias != &home && self.repo(alias).is_none() {
                self.repos.push(planned(alias, &branch));
            }
        }
    }

    pub fn finished(&self) -> bool {
        use RepoStatus::*;
        let done = |r: &RepoState| match r.status {
            Merged | Closed | Skipped => true,
            Undeclared => r.mr_url.is_none(),
            _ => false,
        };
        self.repos.iter().all(done)
            && self
                .repos
                .iter()
                .any(|r| matches!(r.status, Merged | Closed))
    }

    pub fn claims(&self) -> Vec<(String, Claim)> {
        self.repos
            .iter()
            .filter(|r| r.alias != self.home)
            .map(|r| {
                (
                    r.alias.clone(),
                    Claim {
                        branch: r.branch.clone(),
                        home: self.home.clone(),
                        iid: self.iid.clone(),
                    },
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    fn state() -> LinkState {
        LinkState::new("web", "123", "feature#123-feed", &s(&["camp", "scraper"]))
    }

    fn aliases(st: &LinkState) -> Vec<&str> {
        st.repos.iter().map(|r| r.alias.as_str()).collect()
    }

    #[test]
    fn new_state_lists_home_first_on_one_branch() {
        let st = state();
        assert_eq!(aliases(&st), ["web", "camp", "scraper"]);
        assert!(st
            .repos
            .iter()
            .all(|r| r.branch == "feature#123-feed" && r.status == RepoStatus::Planned));
        let st = LinkState::new("web", "1", "feature#1", &s(&["web", "camp"]));
        assert_eq!(aliases(&st), ["web", "camp"]);
    }

    #[test]
    fn save_and_load_round_trip_and_a_missing_file_is_none() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(load(d.path(), "web", "123").unwrap(), None);
        let mut st = state();
        st.repo_mut("camp").unwrap().status = RepoStatus::MrOpened;
        st.repo_mut("camp").unwrap().mr_url = Some("https://g/camp/-/merge_requests/4".into());
        save(d.path(), &st).unwrap();
        assert_eq!(
            path(d.path(), "web", "123"),
            d.path().join("web/linked/123.json")
        );
        assert_eq!(load(d.path(), "web", "123").unwrap(), Some(st));
        let raw = std::fs::read_to_string(path(d.path(), "web", "123")).unwrap();
        assert!(raw.contains("\"mr_opened\""), "{raw}");
        assert!(!raw.contains("reason"), "{raw}");
    }

    #[test]
    fn a_malformed_file_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        let p = path(d.path(), "web", "123");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "{nope").unwrap();
        assert!(load(d.path(), "web", "123").is_err());
    }

    #[test]
    fn a_dropped_project_is_removed_while_planned_and_kept_as_undeclared_after_work() {
        let mut st = state();
        st.repo_mut("scraper").unwrap().status = RepoStatus::MrOpened;
        st.repo_mut("scraper").unwrap().mr_url = Some("u".into());
        st.reconcile(&[]);
        assert_eq!(aliases(&st), ["web", "scraper"]);
        let scraper = st.repo("scraper").unwrap();
        assert_eq!(scraper.status, RepoStatus::Undeclared);
        assert_eq!(scraper.mr_url.as_deref(), Some("u"));
        assert_eq!(st.repo("web").unwrap().status, RepoStatus::Planned);
        st.reconcile(&s(&["docs"]));
        assert_eq!(aliases(&st), ["web", "scraper", "docs"]);
        assert_eq!(st.repo("docs").unwrap().branch, "feature#123-feed");
        assert_eq!(st.repo("docs").unwrap().status, RepoStatus::Planned);
    }

    #[test]
    fn a_re_added_project_gets_its_status_back() {
        let mut st = state();
        st.repo_mut("camp").unwrap().status = RepoStatus::Verified;
        st.reconcile(&s(&["scraper"]));
        assert_eq!(st.repo("camp").unwrap().status, RepoStatus::Undeclared);
        st.reconcile(&s(&["camp", "scraper"]));
        assert_eq!(st.repo("camp").unwrap().status, RepoStatus::Verified);
        assert_eq!(st.repo("camp").unwrap().was, None);
    }

    #[test]
    fn finished_needs_every_open_repo_merged_or_closed() {
        let mut st = state();
        assert!(!st.finished());
        st.repo_mut("web").unwrap().status = RepoStatus::Merged;
        st.repo_mut("camp").unwrap().status = RepoStatus::Closed;
        st.repo_mut("scraper").unwrap().status = RepoStatus::Skipped;
        assert!(st.finished());
        st.repo_mut("scraper").unwrap().status = RepoStatus::MrOpened;
        assert!(!st.finished());
        st.repo_mut("scraper").unwrap().status = RepoStatus::Undeclared;
        assert!(st.finished());
        st.repo_mut("scraper").unwrap().mr_url = Some("u".into());
        assert!(!st.finished());
        let mut skipped = state();
        for r in &mut skipped.repos {
            r.status = RepoStatus::Skipped;
        }
        assert!(!skipped.finished());
    }

    #[test]
    fn claims_cover_the_linked_repos_only() {
        let claims = state().claims();
        let got: Vec<_> = claims
            .iter()
            .map(|(a, c)| {
                (
                    a.as_str(),
                    c.branch.as_str(),
                    c.home.as_str(),
                    c.iid.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("camp", "feature#123-feed", "web", "123"),
                ("scraper", "feature#123-feed", "web", "123")
            ]
        );
    }
}
