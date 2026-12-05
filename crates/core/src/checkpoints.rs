//! Per-iteration snapshots of an issue's worktree, kept as hidden commits under
//! `refs/loopx/checkpoints/<iid>/<seq>` so the dashboard can show what each agent
//! iteration changed. Each snapshot's parent is the issue's previous one (the
//! merge base with the default branch for the first), so a snapshot's own diff
//! is what that iteration did. The working tree, the index and every branch are
//! left alone, and pushes name the branch, so these refs never leave the machine.

use std::path::{Path, PathBuf};
use std::process::Command;

pub const REF_ROOT: &str = "refs/loopx/checkpoints";
pub const DIFF_LINE_CAP: usize = 2_000;
const SUBJECT_PREFIX: &str = "loopx checkpoint ";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoint {
    pub seq: u32,
    pub commit: String,
    pub run_id: String,
    pub iteration: i64,
    /// ISO 8601.
    pub created: String,
    pub files: u32,
    pub insertions: u32,
    pub deletions: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diff {
    pub text: String,
    pub truncated: bool,
}

fn git(dir: &Path, args: &[&str], env: &[(&str, &Path)]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir).args(args);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("failed to run git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
}

fn check_iid(iid: &str) -> Result<(), String> {
    if !iid.is_empty() && iid.len() <= 12 && iid.chars().all(|c| c.is_ascii_digit()) {
        Ok(())
    } else {
        Err(format!("not an issue number: {iid}"))
    }
}

fn prefix(iid: &str) -> String {
    format!("{REF_ROOT}/{iid}/")
}

/// Snapshot `dir` (tracked and untracked files, ignored ones left out) as issue
/// `iid`'s next checkpoint. `None` when nothing changed since the previous one.
pub fn capture(
    dir: &Path,
    iid: &str,
    run_id: &str,
    iteration: i64,
) -> Result<Option<Checkpoint>, String> {
    check_iid(iid)?;
    let tree = snapshot_tree(dir)?;
    let previous = list(dir, iid)?.into_iter().last();
    let parent = match &previous {
        Some(c) => c.commit.clone(),
        None => base(dir)?,
    };
    if git(dir, &["rev-parse", &format!("{parent}^{{tree}}")], &[])? == tree {
        return Ok(None);
    }
    let subject = format!("{SUBJECT_PREFIX}{run_id} #{iteration}");
    let ident = Path::new("LoopX");
    let email = Path::new("loopx@localhost");
    let commit = git(
        dir,
        &["commit-tree", &tree, "-p", &parent, "-m", &subject],
        &[
            ("GIT_AUTHOR_NAME", ident),
            ("GIT_AUTHOR_EMAIL", email),
            ("GIT_COMMITTER_NAME", ident),
            ("GIT_COMMITTER_EMAIL", email),
        ],
    )?;
    let seq = previous.map_or(1, |c| c.seq + 1);
    git(
        dir,
        &["update-ref", &format!("{}{seq:06}", prefix(iid)), &commit],
        &[],
    )?;
    Ok(list(dir, iid)?.into_iter().find(|c| c.seq == seq))
}

/// The tree of the worktree as it is now, built in a scratch copy of the index.
fn snapshot_tree(dir: &Path) -> Result<String, String> {
    let git_dir = PathBuf::from(git(dir, &["rev-parse", "--absolute-git-dir"], &[])?);
    let real_index = git_dir.join("index");
    let scratch = git_dir.join(format!("loopx-checkpoint-index-{}", std::process::id()));
    if real_index.is_file() {
        std::fs::copy(&real_index, &scratch).map_err(|e| format!("copy index: {e}"))?;
    }
    let env = [("GIT_INDEX_FILE", scratch.as_path())];
    let tree = git(dir, &["add", "-A"], &env).and_then(|_| git(dir, &["write-tree"], &env));
    let _ = std::fs::remove_file(&scratch);
    tree
}

/// Where the issue's work started: the merge base with the remote default
/// branch, else `HEAD`.
fn base(dir: &Path) -> Result<String, String> {
    let default = git(
        dir,
        &["symbolic-ref", "-q", "refs/remotes/origin/HEAD"],
        &[],
    )
    .ok();
    let candidates = default.into_iter().chain([
        "refs/remotes/origin/main".into(),
        "refs/remotes/origin/master".into(),
    ]);
    for target in candidates {
        if let Ok(b) = git(dir, &["merge-base", "HEAD", &target], &[]) {
            return Ok(b);
        }
    }
    git(dir, &["rev-parse", "HEAD"], &[])
}

/// Issue `iid`'s checkpoints in `repo` (the checkout or any of its worktrees),
/// oldest first.
pub fn list(repo: &Path, iid: &str) -> Result<Vec<Checkpoint>, String> {
    check_iid(iid)?;
    let out = git(
        repo,
        &[
            "for-each-ref",
            "--format=%(refname)%09%(objectname)%09%(creatordate:iso-strict)%09%(contents:subject)",
            &prefix(iid),
        ],
        &[],
    )?;
    let mut found: Vec<Checkpoint> = out
        .lines()
        .filter_map(|line| {
            let mut f = line.splitn(4, '\t');
            let seq = f.next()?.rsplit('/').next()?.parse().ok()?;
            let commit = f.next()?.to_string();
            let created = f.next()?.to_string();
            let (run_id, iteration) = f.next()?.strip_prefix(SUBJECT_PREFIX)?.rsplit_once(" #")?;
            Some(Checkpoint {
                seq,
                commit,
                run_id: run_id.to_string(),
                iteration: iteration.parse().ok()?,
                created,
                files: 0,
                insertions: 0,
                deletions: 0,
            })
        })
        .collect();
    found.sort_by_key(|c| c.seq);
    for c in &mut found {
        let stat = git(
            repo,
            &["diff", "--numstat", &format!("{0}^", c.commit), &c.commit],
            &[],
        )?;
        for line in stat.lines() {
            let mut f = line.split('\t');
            c.files += 1;
            c.insertions += f.next().and_then(|n| n.parse().ok()).unwrap_or(0);
            c.deletions += f.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        }
    }
    Ok(found)
}

/// How many checkpoints issue `iid` has, without computing their stats.
pub fn count(repo: &Path, iid: &str) -> usize {
    check_iid(iid)
        .and_then(|_| git(repo, &["for-each-ref", "--format=x", &prefix(iid)], &[]))
        .map(|out| out.lines().count())
        .unwrap_or(0)
}

/// What checkpoint `seq` of issue `iid` changed, capped at [`DIFF_LINE_CAP`] lines.
pub fn diff(repo: &Path, iid: &str, seq: u32) -> Result<Diff, String> {
    check_iid(iid)?;
    let r = format!("{}{seq:06}", prefix(iid));
    let full = git(
        repo,
        &["diff", "--no-color", "--no-ext-diff", &format!("{r}^"), &r],
        &[],
    )?;
    let truncated = full.lines().nth(DIFF_LINE_CAP).is_some();
    let text = if truncated {
        full.lines()
            .take(DIFF_LINE_CAP)
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        full
    };
    Ok(Diff { text, truncated })
}

/// Delete every checkpoint of issue `iid`.
pub fn remove(repo: &Path, iid: &str) -> Result<(), String> {
    check_iid(iid)?;
    let refs = git(
        repo,
        &["for-each-ref", "--format=%(refname)", &prefix(iid)],
        &[],
    )?;
    for r in refs.lines() {
        git(repo, &["update-ref", "-d", r], &[])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(dir: &Path, args: &[&str]) -> String {
        git(dir, args, &[]).unwrap()
    }

    fn repo() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        sh(p, &["init", "-q", "-b", "main"]);
        sh(p, &["config", "user.email", "t@example.com"]);
        sh(p, &["config", "user.name", "T"]);
        std::fs::write(p.join(".gitignore"), "ignored.log\n").unwrap();
        std::fs::write(p.join("a.txt"), "one\n").unwrap();
        sh(p, &["add", "-A"]);
        sh(p, &["commit", "-q", "-m", "init"]);
        d
    }

    #[test]
    fn captures_uncommitted_and_untracked_work_without_touching_the_index() {
        let d = repo();
        let p = d.path();
        std::fs::write(p.join("a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(p.join("new.txt"), "fresh\n").unwrap();
        std::fs::write(p.join("ignored.log"), "noise\n").unwrap();
        let status_before = sh(p, &["status", "--porcelain"]);

        let c = capture(p, "7", "run-1", 1).unwrap().unwrap();

        assert_eq!((c.seq, c.iteration, c.run_id.as_str()), (1, 1, "run-1"));
        assert_eq!((c.files, c.insertions, c.deletions), (2, 2, 0));
        assert_eq!(sh(p, &["status", "--porcelain"]), status_before);
        assert_eq!(sh(p, &["log", "--oneline"]).lines().count(), 1);
        let d1 = diff(p, "7", 1).unwrap();
        assert!(
            d1.text.contains("+fresh") && !d1.text.contains("noise"),
            "{}",
            d1.text
        );
    }

    #[test]
    fn a_same_size_edit_right_after_checkout_is_not_missed() {
        let d = repo();
        let p = d.path();
        let wt = p.join("wt");
        sh(
            p,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "feature#7-x",
                wt.to_str().unwrap(),
            ],
        );
        std::fs::write(wt.join("a.txt"), "two\n").unwrap();
        let c = capture(&wt, "7", "r", 1)
            .unwrap()
            .expect("the edit is a change");
        assert_eq!(c.files, 1);
    }

    #[test]
    fn nothing_changed_means_no_checkpoint() {
        let d = repo();
        assert_eq!(capture(d.path(), "7", "run-1", 1).unwrap(), None);
        std::fs::write(d.path().join("a.txt"), "changed\n").unwrap();
        capture(d.path(), "7", "run-1", 1).unwrap().unwrap();
        assert_eq!(capture(d.path(), "7", "run-1", 2).unwrap(), None);
    }

    #[test]
    fn each_checkpoint_shows_only_its_own_iteration_even_after_a_commit() {
        let d = repo();
        let p = d.path();
        std::fs::write(p.join("a.txt"), "first\n").unwrap();
        capture(p, "7", "run-1", 1).unwrap().unwrap();
        std::fs::write(p.join("b.txt"), "second\n").unwrap();
        sh(p, &["add", "-A"]);
        sh(p, &["commit", "-q", "-m", "agent commit"]);
        let c2 = capture(p, "7", "run-2", 1).unwrap().unwrap();

        assert_eq!((c2.seq, c2.files), (2, 1));
        let d2 = diff(p, "7", 2).unwrap().text;
        assert!(d2.contains("+second") && !d2.contains("+first"), "{d2}");
        let listed = list(p, "7").unwrap();
        assert_eq!(listed.iter().map(|c| c.seq).collect::<Vec<_>>(), vec![1, 2]);
        assert_eq!(count(p, "7"), 2);
        assert_eq!(count(p, "8"), 0);
        assert_eq!(count(p, "x"), 0);
        assert!(list(p, "8").unwrap().is_empty());
    }

    #[test]
    fn a_long_diff_is_capped() {
        let d = repo();
        let body: String = (0..DIFF_LINE_CAP + 50).map(|i| format!("{i}\n")).collect();
        std::fs::write(d.path().join("big.txt"), body).unwrap();
        capture(d.path(), "7", "run-1", 1).unwrap().unwrap();
        let out = diff(d.path(), "7", 1).unwrap();
        assert!(out.truncated);
        assert_eq!(out.text.lines().count(), DIFF_LINE_CAP);
    }

    #[test]
    fn remove_deletes_only_that_issues_checkpoints() {
        let d = repo();
        let p = d.path();
        std::fs::write(p.join("a.txt"), "x\n").unwrap();
        capture(p, "7", "r", 1).unwrap().unwrap();
        std::fs::write(p.join("a.txt"), "y\n").unwrap();
        capture(p, "8", "r", 1).unwrap().unwrap();
        remove(p, "7").unwrap();
        assert!(list(p, "7").unwrap().is_empty());
        assert_eq!(list(p, "8").unwrap().len(), 1);
    }

    #[test]
    fn a_worktree_shares_the_checkouts_checkpoints() {
        let d = repo();
        let wt = tempfile::tempdir().unwrap();
        let wt_path = wt.path().join("wt");
        sh(
            d.path(),
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "feature#7-x",
                wt_path.to_str().unwrap(),
            ],
        );
        std::fs::write(wt_path.join("a.txt"), "from the worktree\n").unwrap();
        capture(&wt_path, "7", "r", 1).unwrap().unwrap();
        assert_eq!(list(d.path(), "7").unwrap().len(), 1);
    }

    #[test]
    fn refuses_a_non_numeric_issue() {
        let d = repo();
        assert!(capture(d.path(), "7/../x", "r", 1).is_err());
        assert!(list(d.path(), "").is_err());
    }
}
