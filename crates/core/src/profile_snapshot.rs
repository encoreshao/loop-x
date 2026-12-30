//! The latest target branch of a project that has its own local checkout, for
//! Memory to read. The branch is fetched in the user's repository (with the git
//! access the issue loop already uses) and checked out in a detached worktree
//! LoopX owns, so the user's branch, files, index and local branches never change;
//! only `refs/remotes/origin/<target>` moves.
//!
//! Layout: `<home>/snapshots/<alias>/repo` is the worktree and
//! `<home>/snapshots/<alias>/source.json` says which `local_path` it was made from
//! and which folder to read. Both are disposable.

use crate::profile_checkout::{clone_lock, failure_line, run_quiet};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

/// What a snapshot was made from, and the folder in it that matches `local_path`.
#[derive(Serialize, Deserialize)]
struct Source {
    local_path: PathBuf,
    dir: PathBuf,
}

fn root_of(home: &Path, alias: &str) -> PathBuf {
    home.join("snapshots").join(alias)
}

fn source_file(root: &Path) -> PathBuf {
    root.join("source.json")
}

fn read_source(root: &Path) -> Option<Source> {
    serde_json::from_str(&std::fs::read_to_string(source_file(root)).ok()?).ok()
}

/// One git command in `dir` with the user's own git access, but no hooks.
fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(dir)
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(["-c", "submodule.recurse=false"])
        .args(args)
        .env("GCM_INTERACTIVE", "never");
    run_quiet(cmd).map_err(|text| failure_line(&text))
}

/// [`git`] that talks to the remote: ssh must fail rather than ask, unless the user
/// set their own ssh command.
fn git_remote(repo: &Path, args: &[&str]) -> Result<String, String> {
    let own_ssh = std::env::var_os("GIT_SSH_COMMAND").is_some()
        || std::env::var_os("GIT_SSH").is_some()
        || git(repo, &["config", "--get", "core.sshCommand"]).is_ok();
    if own_ssh {
        return git(repo, args);
    }
    let mut all = vec!["-c", "core.sshCommand=ssh -o BatchMode=yes"];
    all.extend(args);
    git(repo, &all)
}

fn valid_branch(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !name.contains([':', '*', '?', '[', '\\', '^', '~'])
        && !name.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// The branch the remote's `HEAD` names.
fn default_branch(repo: &Path) -> Result<String, String> {
    git_remote(repo, &["ls-remote", "--symref", "origin", "HEAD"])?
        .lines()
        .find_map(|l| {
            let name = l.strip_prefix("ref: refs/heads/")?;
            Some(name.split_whitespace().next()?.to_string())
        })
        .ok_or_else(|| "the remote has no default branch".into())
}

fn common_dir(dir: &Path) -> Option<PathBuf> {
    let out = git(dir, &["rev-parse", "--git-common-dir"]).ok()?;
    dir.join(out.trim_end_matches('\n')).canonicalize().ok()
}

/// Whether `tree` is itself a worktree of `repo`. One without its own `.git` file
/// is not: git would look upwards and act on whatever repository is around it. Nor
/// is one whose entry in `repo` names another folder: after a re-clone the user's own
/// worktree can get the entry name an old snapshot still points at, and a reset
/// would move their branch.
fn is_worktree_of(tree: &Path, repo: &Path) -> bool {
    let dot = tree.join(".git");
    let entry_is_ours = || {
        let out = git(tree, &["rev-parse", "--absolute-git-dir"]).ok()?;
        let entry = PathBuf::from(out.trim_end_matches('\n'));
        let named = std::fs::read_to_string(entry.join("gitdir")).ok()?;
        let named = entry.join(named.trim_end_matches('\n'));
        Some(named.canonicalize().ok()? == dot.canonicalize().ok()?)
    };
    dot.is_file()
        && common_dir(tree).is_some_and(|c| Some(c) == common_dir(repo))
        && entry_is_ours() == Some(true)
}

/// Fetch `target` (empty: the remote's default branch) in the repository at
/// `local_path` and return the folder holding exactly that commit. A folder that is
/// not in a git repository, or whose repository has no `origin`, has nothing to
/// fetch and is returned as it is. On `Err` the last snapshot stays.
pub fn update(
    home: &Path,
    alias: &str,
    local_path: &Path,
    target: &str,
) -> Result<PathBuf, String> {
    crate::project_profile::check_alias(alias)?;
    let root = root_of(home, alias);
    let lock = clone_lock(&root);
    let _turn = lock.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(prefix) = git(local_path, &["rev-parse", "--show-prefix"]) else {
        let _ = std::fs::remove_file(source_file(&root));
        return Ok(local_path.to_path_buf());
    };
    if git(local_path, &["config", "--get", "remote.origin.url"]).is_err() {
        let _ = std::fs::remove_file(source_file(&root));
        return Ok(local_path.to_path_buf());
    }
    let prefix = prefix.trim_end_matches('\n').trim_end_matches('/');
    let _repo = crate::worktree::checkout_lock(&local_path.to_string_lossy())
        .map_err(|e| crate::profile_sync::safe_failure_line(&e.message))?;
    let branch = match target {
        "" => default_branch(local_path)?,
        t => t.to_string(),
    };
    if !valid_branch(&branch) {
        return Err("invalid branch name".into());
    }
    let remote_ref = format!("refs/remotes/origin/{branch}");
    git_remote(
        local_path,
        &[
            "fetch",
            "--no-tags",
            "--no-recurse-submodules",
            // Nothing else in the user's repository changes: not FETCH_HEAD, nor
            // what their own fetch refspecs would update.
            "--no-write-fetch-head",
            "--refmap=",
            "origin",
            &format!("+refs/heads/{branch}:{remote_ref}"),
        ],
    )?;
    let tree = root.join("repo");
    // A git killed half way can leave a lock behind that fails every later reset:
    // the snapshot is then made again.
    let updated = is_worktree_of(&tree, local_path)
        && git(&tree, &["reset", "-q", "--hard", &remote_ref])
            .and_then(|_| git(&tree, &["clean", "-q", "-ffdx"]))
            .is_ok();
    if !updated {
        make_private(home, &root)?;
        if tree.exists() {
            std::fs::remove_dir_all(&tree).map_err(|e| e.to_string())?;
        }
        // Forced twice: the folder may still be registered, even locked, from before
        // it was deleted.
        git(
            local_path,
            &[
                "worktree",
                "add",
                "-q",
                "--force",
                "--force",
                "--detach",
                &tree.to_string_lossy(),
                &remote_ref,
            ],
        )?;
    }
    let dir = if prefix.is_empty() {
        tree
    } else {
        tree.join(prefix)
    };
    if !dir.is_dir() {
        return Err(format!("{prefix} is not on {branch}"));
    }
    let source = Source {
        local_path: local_path.to_path_buf(),
        dir: dir.clone(),
    };
    std::fs::write(source_file(&root), crate::pyjson::to_string_pretty(&source))
        .map_err(|e| e.to_string())?;
    Ok(dir)
}

fn make_private(home: &Path, root: &Path) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(
            home.join("snapshots"),
            std::fs::Permissions::from_mode(0o700),
        );
    }
    Ok(())
}

/// The folder the last [`update`] of this `local_path` returned, if it is still
/// there. Reads files only, never git: for page loads.
pub fn current(home: &Path, alias: &str, local_path: &Path) -> Option<PathBuf> {
    crate::project_profile::check_alias(alias).ok()?;
    let s = read_source(&root_of(home, alias))?;
    (s.local_path == local_path && s.dir.is_dir()).then_some(s.dir)
}

/// Remove the snapshots of every alias not in `keep`.
pub fn prune(home: &Path, keep: &[String]) {
    let Ok(entries) = std::fs::read_dir(home.join("snapshots")) else {
        return;
    };
    for e in entries.flatten() {
        let alias = e.file_name().to_string_lossy().into_owned();
        if keep.contains(&alias) {
            continue;
        }
        let root = e.path();
        let lock = clone_lock(&root);
        let _turn = lock.lock().unwrap_or_else(|e| e.into_inner());
        let tree = root.join("repo");
        if let Some(s) = read_source(&root).filter(|s| is_worktree_of(&tree, &s.local_path)) {
            // Also drops its entry in the user's repository.
            let _repo = crate::worktree::checkout_lock(&s.local_path.to_string_lossy());
            let _ = git(
                &s.local_path,
                &[
                    "worktree",
                    "remove",
                    "--force",
                    "--force",
                    &tree.to_string_lossy(),
                ],
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile_checkout::tests::{commit, fixture, git, Fixture};
    use crate::profile_scan::head_sha;

    /// A remote, and the user's own clone of it at `mine`.
    struct Fx {
        f: Fixture,
        home: PathBuf,
        mine: PathBuf,
    }

    fn clone_to(f: &Fixture, dir: &Path) {
        let url = format!("file://{}", f.bare.display());
        git(&f.work, &["clone", "-q", &url, &dir.to_string_lossy()]);
    }

    fn fx() -> Fx {
        let f = fixture();
        let base = f.base.parent().unwrap().to_path_buf();
        let mine = base.join("mine");
        clone_to(&f, &mine);
        Fx {
            home: base.join("home"),
            mine,
            f,
        }
    }

    impl Fx {
        fn update(&self, target: &str) -> Result<PathBuf, String> {
            update(&self.home, "app", &self.mine, target)
        }
    }

    fn out(dir: &Path, args: &[&str]) -> String {
        let o = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).into_owned()
    }

    #[test]
    fn reads_the_latest_target_branch() {
        let x = fx();
        commit(&x.f, "two");
        let dir = x.update("main").unwrap();
        assert!(dir.join("two").is_file());
        assert_eq!(head_sha(&dir), head_sha(&x.f.work));
        assert!(!x.mine.join("two").exists(), "the checkout was not pulled");
    }

    #[test]
    fn a_second_update_follows_a_new_commit() {
        let x = fx();
        let first = x.update("main").unwrap();
        std::fs::write(first.join("stray"), "x").unwrap();
        git(&x.f.work, &["rm", "-q", "one"]);
        commit(&x.f, "two");
        let second = x.update("main").unwrap();
        assert_eq!(first, second);
        assert!(second.join("two").is_file());
        assert!(!second.join("one").exists());
        assert!(!second.join("stray").exists());
    }

    #[test]
    fn the_users_checkout_is_left_alone() {
        let x = fx();
        git(&x.mine, &["checkout", "-q", "-b", "feature"]);
        std::fs::write(x.mine.join("one"), "edited").unwrap();
        std::fs::write(x.mine.join("new"), "untracked").unwrap();
        commit(&x.f, "two");
        let state = || {
            (
                out(&x.mine, &["status", "--porcelain"]),
                out(&x.mine, &["symbolic-ref", "HEAD"]),
                out(&x.mine, &["for-each-ref", "refs/heads", "refs/tags"]),
            )
        };
        let before = state();
        let dir = x.update("main").unwrap();
        assert_eq!(state(), before);
        assert_eq!(std::fs::read_to_string(dir.join("one")).unwrap(), "one");
        assert!(dir.join("two").is_file() && !dir.join("new").exists());
    }

    #[test]
    fn an_empty_target_uses_the_remote_default() {
        let x = fx();
        commit(&x.f, "two");
        assert!(x.update("").unwrap().join("two").is_file());
    }

    fn push_develop(f: &Fixture) {
        git(&f.work, &["checkout", "-q", "-b", "develop"]);
        std::fs::write(f.work.join("dev"), "dev").unwrap();
        git(&f.work, &["add", "."]);
        git(&f.work, &["commit", "-q", "-m", "dev"]);
        let url = format!("file://{}", f.bare.display());
        git(&f.work, &["push", "-q", &url, "develop"]);
    }

    #[test]
    fn a_non_default_target_is_followed() {
        let x = fx();
        x.update("main").unwrap();
        push_develop(&x.f);
        assert!(x.update("develop").unwrap().join("dev").is_file());
    }

    #[test]
    fn a_folder_without_git_or_origin_is_read_as_it_is() {
        let tmp = tempfile::tempdir().unwrap();
        let (home, plain) = (tmp.path().join("home"), tmp.path().join("plain"));
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(update(&home, "app", &plain, "main").unwrap(), plain);
        git(&plain, &["init", "-q", "-b", "main"]);
        assert_eq!(update(&home, "app", &plain, "main").unwrap(), plain);
        assert!(!home.join("snapshots").exists());
    }

    #[test]
    fn a_folder_inside_a_repository_maps_to_the_same_folder() {
        let x = fx();
        std::fs::create_dir_all(x.f.work.join("app")).unwrap();
        commit(&x.f, "app/inner");
        git(&x.mine, &["pull", "-q"]);
        let sub = x.mine.join("app");
        let dir = update(&x.home, "app", &sub, "main").unwrap();
        assert!(dir.join("inner").is_file() && !dir.join("one").exists());
        assert_eq!(current(&x.home, "app", &sub), Some(dir));
    }

    #[test]
    fn a_folder_missing_on_the_target_branch_is_an_error() {
        let x = fx();
        let sub = x.mine.join("local-only");
        std::fs::create_dir_all(&sub).unwrap();
        let err = update(&x.home, "app", &sub, "main").unwrap_err();
        assert_eq!(err, "local-only is not on main");
    }

    #[test]
    fn a_recloned_repository_rebuilds_the_snapshot() {
        let x = fx();
        x.update("main").unwrap();
        std::fs::remove_dir_all(&x.mine).unwrap();
        clone_to(&x.f, &x.mine);
        commit(&x.f, "two");
        assert!(x.update("main").unwrap().join("two").is_file());
    }

    /// A snapshot that lost its `.git` inside an outer repository: resetting or
    /// cleaning there would hit the outer one.
    #[test]
    fn a_damaged_snapshot_never_touches_an_outer_repository() {
        let mut x = fx();
        let outer = x.f.base.parent().unwrap().join("outer");
        clone_to(&x.f, &outer);
        x.home = outer.join("home");
        let dir = x.update("main").unwrap();
        std::fs::remove_file(dir.join(".git")).unwrap();
        std::fs::write(outer.join("one"), "edited").unwrap();
        std::fs::write(outer.join("keep"), "x").unwrap();
        assert!(x.update("main").unwrap().join("one").is_file());
        assert_eq!(
            std::fs::read_to_string(outer.join("one")).unwrap(),
            "edited"
        );
        assert!(outer.join("keep").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn hooks_do_not_run() {
        use std::os::unix::fs::PermissionsExt;
        let x = fx();
        let ran = x.home.with_file_name("hook-ran");
        let hook = x.mine.join(".git/hooks/post-checkout");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", ran.display())).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        x.update("main").unwrap();
        assert!(!ran.exists());
    }

    #[test]
    fn a_failed_fetch_is_an_error_and_keeps_the_last_snapshot() {
        let x = fx();
        let dir = x.update("main").unwrap();
        std::fs::remove_dir_all(&x.f.bare).unwrap();
        assert!(x.update("main").is_err());
        assert!(dir.join("one").is_file());
        assert_eq!(current(&x.home, "app", &x.mine), Some(dir));
    }

    #[test]
    fn a_missing_target_branch_is_an_error() {
        let x = fx();
        assert!(x.update("nope").is_err());
        assert!(x.update("main").is_ok());
    }

    #[test]
    fn a_target_that_looks_like_an_option_is_refused() {
        let x = fx();
        for bad in ["--upload-pack=x", "a:b", "a*", "a b"] {
            assert_eq!(x.update(bad).unwrap_err(), "invalid branch name", "{bad}");
        }
    }

    #[test]
    fn an_unsafe_alias_is_refused() {
        let x = fx();
        assert!(update(&x.home, "..", &x.mine, "main").is_err());
        assert_eq!(current(&x.home, "..", &x.mine), None);
    }

    #[test]
    fn current_is_none_for_another_local_path() {
        let x = fx();
        assert_eq!(current(&x.home, "app", &x.mine), None);
        let dir = x.update("main").unwrap();
        assert_eq!(current(&x.home, "app", &x.mine), Some(dir));
        assert_eq!(current(&x.home, "app", &x.f.work), None);
    }

    #[test]
    fn a_checkout_that_lost_its_origin_is_read_directly_again() {
        let x = fx();
        x.update("main").unwrap();
        git(&x.mine, &["remote", "remove", "origin"]);
        assert_eq!(x.update("main").unwrap(), x.mine);
        assert_eq!(current(&x.home, "app", &x.mine), None);
    }

    /// After a re-clone git may give the user's own worktree the entry name the old
    /// snapshot still points at.
    #[test]
    fn a_users_worktree_that_took_over_the_entry_is_left_alone() {
        let x = fx();
        let dir = x.update("main").unwrap();
        std::fs::remove_dir_all(&x.mine).unwrap();
        clone_to(&x.f, &x.mine);
        let theirs = x.home.with_file_name("theirs").join("repo");
        let path = theirs.to_string_lossy().into_owned();
        git(&x.mine, &["worktree", "add", "-q", "-b", "feature", &path]);
        std::fs::write(theirs.join("wip"), "wip").unwrap();
        git(&theirs, &["add", "."]);
        git(&theirs, &["commit", "-q", "-m", "wip"]);
        let before = head_sha(&theirs);
        commit(&x.f, "two");
        assert_eq!(x.update("main").unwrap(), dir);
        assert_eq!(head_sha(&theirs), before);
        assert!(out(&theirs, &["status", "--porcelain"]).is_empty());
        assert!(dir.join("two").is_file() && !dir.join("wip").exists());
        prune(&x.home, &[]);
        assert_eq!(head_sha(&theirs), before);
    }

    #[test]
    fn a_leftover_git_lock_is_recovered() {
        let x = fx();
        let dir = x.update("main").unwrap();
        let git_dir = out(&dir, &["rev-parse", "--absolute-git-dir"]);
        std::fs::write(Path::new(git_dir.trim()).join("index.lock"), "").unwrap();
        commit(&x.f, "two");
        assert!(x.update("main").unwrap().join("two").is_file());
    }

    #[test]
    fn a_deleted_snapshot_with_a_locked_entry_is_recovered() {
        let x = fx();
        let dir = x.update("main").unwrap();
        git(&x.mine, &["worktree", "lock", &dir.to_string_lossy()]);
        std::fs::remove_dir_all(x.home.join("snapshots")).unwrap();
        assert!(x.update("main").unwrap().join("one").is_file());
    }

    #[test]
    fn only_the_target_ref_moves_in_the_users_repository() {
        let x = fx();
        git(&x.mine, &["fetch", "-q"]);
        // A custom refspec would copy the branch somewhere else too.
        let extra = "+refs/heads/*:refs/custom/*";
        git(&x.mine, &["config", "--add", "remote.origin.fetch", extra]);
        let fetch_head = || std::fs::read_to_string(x.mine.join(".git/FETCH_HEAD")).unwrap();
        let before = fetch_head();
        commit(&x.f, "two");
        x.update("main").unwrap();
        assert_eq!(fetch_head(), before);
        assert_eq!(out(&x.mine, &["for-each-ref", "refs/custom"]), "");
        let moved = out(&x.mine, &["rev-parse", "refs/remotes/origin/main"]);
        assert_eq!(Some(moved.trim().to_string()), head_sha(&x.f.work));
    }

    #[test]
    fn prune_removes_only_untracked_snapshots() {
        let x = fx();
        let kept = x.update("main").unwrap();
        let gone = update(&x.home, "old", &x.mine, "main").unwrap();
        prune(&x.home, &["app".to_string()]);
        assert!(kept.join("one").is_file());
        assert!(!gone.exists() && !x.home.join("snapshots/old").exists());
        let listed = out(&x.mine, &["worktree", "list"]);
        assert!(listed.contains("snapshots/app") && !listed.contains("snapshots/old"));
        assert!(x.update("main").is_ok());
    }
}
