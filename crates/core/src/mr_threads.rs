//! Persisted per-issue state for merge-request review threads: where the loop
//! is with each discussion, plus a ledger of note ids the loop itself posted
//! (it posts with the user's own token, so authorship can't identify them).
//! Stored at `<memory root>/<alias>/mr-threads/<iid>.json`.

use crate::memory_store::default_memory_root;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

/// Marker appended to every note the loop posts; GitLab doesn't render it.
pub const LOOP_SIGNATURE: &str = "<!-- loopx -->";

const LEGACY_SIGNATURE: &str = "<sub>— posted by loopx</sub>";

/// Whether a note body is one the loop posted: it ends with the signature.
/// A reviewer quoting the loop's note carries the signature mid-text, and
/// is still the reviewer's feedback.
pub fn is_signed(body: &str) -> bool {
    let body = body.trim_end();
    body.ends_with(LOOP_SIGNATURE) || body.ends_with(LEGACY_SIGNATURE)
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThreadStatus {
    New,
    Working,
    Answered,
    WaitingOnReviewer,
    NeedsYou,
    Resolved,
    Decided,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ThreadState {
    pub discussion_id: String,
    pub last_note_id: i64,
    pub status: ThreadStatus,
    pub plan_summary: String,
    pub confidence: Option<u8>,
    pub attempts: u8,
    pub updated_at: String,
    /// The planner's full plan for a `needs_you` thread, so a human's
    /// "approve" can execute it as written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<serde_json::Value>,
    /// Why the runner sent the thread to the user (`needs_you` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The commit a code change for this thread started from, kept while it
    /// is `working` so a retry can tell the change was already pushed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// What the user told the loop to do with this thread from Needs you.
    /// Trusted input for the next plan; only the dashboard's authenticated
    /// decision sets it, never anything read from GitLab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_instructions: Option<String>,
    /// The merge request the thread is on, for links.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mr_iid: Option<i64>,
    /// The newest human note the loop read in the thread, shown (escaped) to
    /// the user when the thread needs them. Untrusted text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_comment: Option<ReviewNote>,
}

/// One note of a review thread as shown to the user.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct ReviewNote {
    pub note_id: i64,
    pub author: String,
    pub body: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct IssueThreads {
    #[serde(default)]
    pub threads: BTreeMap<String, ThreadState>,
    #[serde(default)]
    pub ledger: BTreeSet<i64>,
}

fn path_for(alias: &str, issue_iid: i64, repo: Option<&str>, root: Option<&Path>) -> PathBuf {
    root.map(Path::to_path_buf)
        .unwrap_or_else(default_memory_root)
        .join(alias)
        .join("mr-threads")
        .join(record_file(issue_iid, repo))
}

/// `<iid>.json`, or `<iid>.<repo>.json` for a linked repository's merge request.
pub fn record_file(issue_iid: i64, repo: Option<&str>) -> String {
    match repo {
        Some(repo) => format!("{issue_iid}.{repo}.json"),
        None => format!("{issue_iid}.json"),
    }
}

/// The issue and linked repository a record file name names (see [`record_file`]).
pub fn parse_record_file(name: &str) -> Option<(i64, Option<String>)> {
    let stem = name.strip_suffix(".json")?;
    match stem.split_once('.') {
        Some((iid, repo)) if !repo.is_empty() => Some((iid.parse().ok()?, Some(repo.to_string()))),
        Some(_) => None,
        None => Some((stem.parse().ok()?, None)),
    }
}

impl IssueThreads {
    /// A missing or corrupt file yields an empty state.
    pub fn load(alias: &str, issue_iid: i64, root: Option<&Path>) -> IssueThreads {
        Self::load_for(alias, issue_iid, None, root)
    }

    /// The state of one linked repository's merge request (`repo`), or the home one.
    pub fn load_for(
        alias: &str,
        issue_iid: i64,
        repo: Option<&str>,
        root: Option<&Path>,
    ) -> IssueThreads {
        std::fs::read_to_string(path_for(alias, issue_iid, repo, root))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, alias: &str, issue_iid: i64, root: Option<&Path>) -> io::Result<()> {
        self.save_for(alias, issue_iid, None, root)
    }

    pub fn save_for(
        &self,
        alias: &str,
        issue_iid: i64,
        repo: Option<&str>,
        root: Option<&Path>,
    ) -> io::Result<()> {
        let path = path_for(alias, issue_iid, repo, root);
        let json = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        crate::file_lock::write_atomic(&path, json.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signature_is_invisible_and_older_visible_ones_still_count() {
        assert!(LOOP_SIGNATURE.starts_with("<!--") && LOOP_SIGNATURE.ends_with("-->"));
        assert!(is_signed(&format!("Fixed.\n\n{LOOP_SIGNATURE}\n")));
        assert!(is_signed("Fixed.\n\n<sub>— posted by loopx</sub>"));
        assert!(!is_signed(
            "> Fixed.\n> <sub>— posted by loopx</sub>\n\nNo."
        ));
        assert!(!is_signed("Fixed."));
    }

    #[test]
    fn a_linked_thread_state_lives_beside_the_home_one() {
        let root = tempfile::tempdir().unwrap();
        let r = Some(root.path());
        let mut t = IssueThreads::default();
        t.ledger.insert(5);
        t.save_for("web", 7, Some("camp"), r).unwrap();
        assert!(root.path().join("web/mr-threads/7.camp.json").exists());
        assert_eq!(IssueThreads::load("web", 7, r), IssueThreads::default());
        assert_eq!(IssueThreads::load_for("web", 7, Some("camp"), r), t);
    }

    #[test]
    fn state_round_trips_and_corrupt_file_is_empty() {
        let root = tempfile::tempdir().unwrap();
        let r = Some(root.path());
        assert_eq!(IssueThreads::load("p", 7, r), IssueThreads::default());

        let mut t = IssueThreads::default();
        t.ledger.insert(42);
        t.threads.insert(
            "abc".into(),
            ThreadState {
                discussion_id: "abc".into(),
                last_note_id: 9,
                status: ThreadStatus::WaitingOnReviewer,
                plan_summary: "rename x".into(),
                confidence: Some(80),
                attempts: 1,
                updated_at: "2026-11-02T00:00:00Z".into(),
                plan: None,
                reason: None,
                base: None,
                user_instructions: Some("only touch a.rs".into()),
                mr_iid: Some(31),
                last_comment: Some(ReviewNote {
                    note_id: 9,
                    author: "rev".into(),
                    body: "rename <x>".into(),
                }),
            },
        );
        t.save("p", 7, r).unwrap();
        assert!(root.path().join("p/mr-threads/7.json").exists());
        assert_eq!(IssueThreads::load("p", 7, r), t);
        let raw = std::fs::read_to_string(root.path().join("p/mr-threads/7.json")).unwrap();
        assert!(raw.contains("\"waiting_on_reviewer\""));
        t.threads.get_mut("abc").unwrap().status = ThreadStatus::NeedsYou;
        t.save("p", 7, r).unwrap();
        let raw = std::fs::read_to_string(root.path().join("p/mr-threads/7.json")).unwrap();
        assert!(raw.contains("\"needs_you\""));
        assert_eq!(IssueThreads::load("p", 7, r), t);
        let files: Vec<_> = std::fs::read_dir(root.path().join("p/mr-threads"))
            .unwrap()
            .collect();
        assert_eq!(files.len(), 1, "no temp file left behind");

        std::fs::write(root.path().join("p/mr-threads/7.json"), "{not json").unwrap();
        assert_eq!(IssueThreads::load("p", 7, r), IssueThreads::default());
    }
}
