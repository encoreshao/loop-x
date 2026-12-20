//! What a worker leaves behind, and what LoopX makes of it once its process is gone.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;

/// A worker that crashed, got lost, or left neither a report nor a commit is retried
/// until it has had this many attempts; a reported failure is never retried.
pub const MAX_ATTEMPTS: u32 = 3;
const MAX_REPORT_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Succeeded,
    Failed,
    NeedsHuman,
}

/// `.loopx/report.json` in the worker's worktree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub outcome: Outcome,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(default)]
    pub blockers: Vec<String>,
    #[serde(default)]
    pub question: Option<String>,
}

pub fn report_path(wt: &Path) -> std::path::PathBuf {
    wt.join(".loopx").join("report.json")
}

/// The worker's report, or `None` when it is missing, too large or not valid.
pub fn read_report(wt: &Path) -> Option<Report> {
    let p = report_path(wt);
    if std::fs::metadata(&p).ok()?.len() > MAX_REPORT_BYTES {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Settlement {
    /// Merge the branch (`None`: it committed but wrote no report).
    Merge(Option<Report>),
    /// The worker said it failed or needs a human: final, never retried.
    Final(Report),
    /// An infrastructure failure: run it again in a reset worktree.
    Retry(String),
    /// [`MAX_ATTEMPTS`] infrastructure failures: give up.
    CircuitBreak(String),
}

/// Settles a worker whose process has ended. `attempts` counts the one that just ended.
pub fn settle(report: Option<Report>, has_commits: bool, attempts: u32, why: &str) -> Settlement {
    match report {
        Some(r) if r.outcome == Outcome::Succeeded => Settlement::Merge(Some(r)),
        Some(r) => Settlement::Final(r),
        None if has_commits => Settlement::Merge(None),
        None if attempts < MAX_ATTEMPTS => Settlement::Retry(why.to_string()),
        None => Settlement::CircuitBreak(format!("gave up after {attempts} attempts; last: {why}")),
    }
}

/// Adds `.loopx/` to the repository's `info/exclude`, so a report is never committed.
pub fn exclude_loopx_dir(wt: &Path) -> std::io::Result<()> {
    let out = Command::new("git")
        .arg("-C")
        .arg(wt)
        .args(["rev-parse", "--git-path", "info/exclude"])
        .output()?;
    let rel = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || rel.is_empty() {
        return Err(std::io::Error::other("cannot find info/exclude"));
    }
    let path = wt.join(rel);
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    if text.lines().any(|l| l.trim() == ".loopx/") {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let sep = if text.is_empty() || text.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    std::fs::write(&path, format!("{text}{sep}.loopx/\n"))
}

/// Files `branch` changed since `base`.
pub fn changed_files(wt: &Path, base: &str) -> Vec<String> {
    Command::new("git")
        .arg("-C")
        .arg(wt)
        .args(["diff", "--name-only", &format!("{base}...HEAD")])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The `files` no `may_edit` pattern covers. An empty `may_edit` covers everything.
// shortcut: a pattern is a path prefix (`src/api/**`, `src/api/`, `src/api/*.rs` all mean
// "under src/api/"); use a glob matcher if planners start writing finer patterns.
pub fn out_of_scope(files: &[String], may_edit: &[String]) -> Vec<String> {
    if may_edit.is_empty() {
        return vec![];
    }
    let prefixes: Vec<&str> = may_edit
        .iter()
        .map(|p| {
            let p = p.trim().trim_start_matches("./");
            match p.find(['*', '?', '[']) {
                Some(i) => &p[..i],
                None => p,
            }
        })
        .collect();
    files
        .iter()
        .filter(|f| {
            !prefixes.iter().any(|p| {
                p.is_empty()
                    || f.as_str() == p.trim_end_matches('/')
                    || (f.starts_with(p) && (p.ends_with('/') || f[p.len()..].starts_with('/')))
            })
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(outcome: Outcome) -> Report {
        Report {
            outcome,
            summary: "s".into(),
            evidence: vec![],
            blockers: vec![],
            question: None,
        }
    }

    #[test]
    fn a_report_decides_and_only_infrastructure_failures_retry() {
        let ok = report(Outcome::Succeeded);
        assert_eq!(
            settle(Some(ok.clone()), false, 1, ""),
            Settlement::Merge(Some(ok))
        );
        let failed = report(Outcome::Failed);
        assert_eq!(
            settle(Some(failed.clone()), true, 1, ""),
            Settlement::Final(failed.clone())
        );
        assert_eq!(
            settle(Some(failed.clone()), false, MAX_ATTEMPTS, ""),
            Settlement::Final(failed),
            "a reported failure never trips the breaker either"
        );
        let human = report(Outcome::NeedsHuman);
        assert_eq!(
            settle(Some(human.clone()), true, 1, ""),
            Settlement::Final(human)
        );
        assert_eq!(settle(None, true, 1, "exit 1"), Settlement::Merge(None));
        assert_eq!(
            settle(None, false, 1, "lost"),
            Settlement::Retry("lost".into())
        );
        assert_eq!(
            settle(None, false, 2, "lost"),
            Settlement::Retry("lost".into())
        );
        assert!(
            matches!(settle(None, false, 3, "lost"), Settlement::CircuitBreak(m) if m.contains("3 attempts"))
        );
    }

    #[test]
    fn reports_are_read_only_when_valid_and_small() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(read_report(d.path()), None);
        std::fs::create_dir_all(d.path().join(".loopx")).unwrap();
        std::fs::write(
            report_path(d.path()),
            r#"{"outcome":"needs_human","question":"Which API?"}"#,
        )
        .unwrap();
        let r = read_report(d.path()).unwrap();
        assert_eq!(r.outcome, Outcome::NeedsHuman);
        assert_eq!(r.question.as_deref(), Some("Which API?"));
        std::fs::write(report_path(d.path()), r#"{"outcome":"done"}"#).unwrap();
        assert_eq!(read_report(d.path()), None);
        let big = format!(
            r#"{{"outcome":"succeeded","summary":"{}"}}"#,
            "x".repeat(70_000)
        );
        std::fs::write(report_path(d.path()), big).unwrap();
        assert_eq!(read_report(d.path()), None);
    }

    #[test]
    fn the_report_dir_is_excluded_once() {
        let d = tempfile::tempdir().unwrap();
        assert!(Command::new("git")
            .arg("-C")
            .arg(d.path())
            .args(["init", "-q"])
            .status()
            .unwrap()
            .success());
        exclude_loopx_dir(d.path()).unwrap();
        exclude_loopx_dir(d.path()).unwrap();
        let ex = std::fs::read_to_string(d.path().join(".git/info/exclude")).unwrap();
        assert_eq!(ex.matches(".loopx/").count(), 1);
        std::fs::create_dir_all(d.path().join(".loopx")).unwrap();
        std::fs::write(report_path(d.path()), "{}").unwrap();
        let st = Command::new("git")
            .arg("-C")
            .arg(d.path())
            .args(["status", "--porcelain"])
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&st.stdout).trim().is_empty());
    }

    #[test]
    fn files_outside_may_edit_are_listed() {
        let files: Vec<String> = [
            "src/api/a.rs",
            "src/apix.rs",
            "README.md",
            "web/ui.ts",
            "Cargo.lock",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let may = vec![
            "src/api/**".to_string(),
            "./web/".to_string(),
            "Cargo.lock".to_string(),
        ];
        assert_eq!(out_of_scope(&files, &may), ["src/apix.rs", "README.md"]);
        assert!(out_of_scope(&files, &[]).is_empty());
        assert!(out_of_scope(&files, &["**".to_string()]).is_empty());
    }
}
