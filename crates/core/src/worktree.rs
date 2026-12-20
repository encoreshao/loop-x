//! Per-issue git worktrees for the loop: branch `feature#<iid>-<slug>` or
//! `bug#<iid>-<slug>` (see [`crate::providers::branch`]; an older
//! `loop/issue-<iid>` branch is reused as is), path
//! `<worktree_root>/<repo>-issue-<iid>`.

use std::path::Path;
use std::process::Command;

/// A failure with the message to show and the exit code to end with.
#[derive(Debug)]
pub struct Failure {
    pub message: String,
    pub code: i32,
}

impl Failure {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: 1,
        }
    }
}

/// What a new issue branch is named from: the issue's title and labels.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BranchSeed {
    pub title: String,
    pub labels: Vec<String>,
}

fn issue_number(issue_iid: &str) -> Result<u64, Failure> {
    issue_iid
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0 && issue_iid.chars().all(|c| c.is_ascii_digit()))
        .ok_or_else(|| Failure::new(format!("not an issue number: {issue_iid}")))
}

/// Every local loop branch of `repo_path` with its issue number.
fn local_issue_branches(repo_path: &str) -> Result<Vec<(u64, String)>, Failure> {
    let claimed = claimed_branches(repo_path)?;
    Ok(
        local_branches(repo_path, crate::providers::branch::issue_of_branch)?
            .into_iter()
            .filter(|(_, b)| !claimed.contains(b))
            .collect(),
    )
}

fn claimed_branches(repo_path: &str) -> Result<std::collections::BTreeSet<String>, Failure> {
    crate::linked_branches::claimed(repo_path)
        .map_err(|e| Failure::new(format!("cannot read linked branch claims: {e}")))
}

fn unclaimed_name(base: String, claimed: &std::collections::BTreeSet<String>) -> String {
    if !claimed.contains(&base) {
        return base;
    }
    (2..)
        .map(|k| format!("{base}-{k}"))
        .find(|name| !claimed.contains(name))
        .expect("an unclaimed suffix exists")
}

fn local_branches(
    repo_path: &str,
    number_of: fn(&str) -> Option<u64>,
) -> Result<Vec<(u64, String)>, Failure> {
    Ok(git_stdout(
        repo_path,
        &["for-each-ref", "--format=%(refname:short)", "refs/heads/"],
    )?
    .lines()
    .filter_map(|b| Some((number_of(b)?, b.to_string())))
    .collect())
}

/// The local branch the loop works on for issue `issue_iid`, whatever its
/// type and slug (or the legacy `loop/issue-<iid>`), if there is one.
pub fn find_issue_branch(repo_path: &str, issue_iid: &str) -> Result<Option<String>, Failure> {
    let n = issue_number(issue_iid)?;
    Ok(local_issue_branches(repo_path)?
        .into_iter()
        .find(|(i, _)| *i == n)
        .map(|(_, b)| b))
}

/// The branch for issue `issue_iid` on `origin`, if it was pushed.
pub fn remote_issue_branch(repo_path: &str, issue_iid: &str) -> Result<Option<String>, Failure> {
    let n = issue_number(issue_iid)?;
    let claimed = claimed_branches(repo_path)?;
    Ok(git_stdout(repo_path, &["ls-remote", "--heads", "origin"])?
        .lines()
        .filter_map(|l| l.split_whitespace().nth(1)?.strip_prefix("refs/heads/"))
        .filter(|b| !claimed.contains(*b))
        .find(|b| crate::providers::branch::is_loop_branch(b, n))
        .map(str::to_string))
}

/// The existing branch for the issue, else a new name from `seed`, else
/// `feature#<iid>` when the issue's title and labels are not known.
fn branch_for_issue(
    repo_path: &str,
    issue_iid: &str,
    seed: Option<&BranchSeed>,
) -> Result<String, Failure> {
    let n = issue_number(issue_iid)?;
    if let Some(b) = find_issue_branch(repo_path, issue_iid)? {
        return Ok(b);
    }
    let seed = seed.cloned().unwrap_or_default();
    Ok(unclaimed_name(
        crate::providers::branch::new_branch_name(n, &seed.title, &seed.labels),
        &claimed_branches(repo_path)?,
    ))
}

/// The worktree path exactly as the shell script built it (plain concatenation).
pub fn worktree_path(repo_path: &str, issue_iid: &str, worktree_root: &str) -> String {
    let name = Path::new(repo_path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{worktree_root}/{name}-issue-{issue_iid}")
}

/// Run `git -C <dir> <args>` with all of git's output sent to stderr, so
/// stdout carries only the final worktree path. Returns whether it succeeded.
fn git(dir: &str, args: &[&str]) -> Result<bool, Failure> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .map_err(|e| Failure::new(format!("failed to run git: {e}")))?;
    eprint!("{}", String::from_utf8_lossy(&out.stdout));
    eprint!("{}", String::from_utf8_lossy(&out.stderr));
    Ok(out.status.success())
}

fn git_ok(dir: &str, args: &[&str]) -> Result<(), Failure> {
    if git(dir, args)? {
        Ok(())
    } else {
        Err(Failure::new(format!("git {} failed", args.join(" "))))
    }
}

fn git_stdout(dir: &str, args: &[&str]) -> Result<String, Failure> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .map_err(|e| Failure::new(format!("failed to run git: {e}")))?;
    if !out.status.success() {
        eprint!("{}", String::from_utf8_lossy(&out.stderr));
        return Err(Failure::new(format!("git {} failed", args.join(" "))));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Why a configured checkout cannot host per-issue worktrees.
#[derive(Debug, PartialEq, Eq)]
pub enum CheckoutProblem {
    Empty,
    NotAbsolute,
    NotADirectory,
    NotAGitRepo,
    NoOrigin,
}

/// Why a configured worktree root cannot be used.
#[derive(Debug, PartialEq, Eq)]
pub enum RootProblem {
    Empty,
    NotAbsolute,
    /// The root lies inside this checkout, so worktrees would nest in the repo.
    InsideCheckout(String),
    CannotCreate(String),
}

/// Expand a leading `~` / `~/` against `home`.
pub fn expand_home(path: &str, home: &Path) -> String {
    if path == "~" {
        return home.display().to_string();
    }
    match path.strip_prefix("~/") {
        Some(rest) => home.join(rest).display().to_string(),
        None => path.to_string(),
    }
}

fn git_succeeds(dir: &str, args: &[&str]) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Whether `local_path` is an absolute path to a git work tree with an `origin`
/// remote, which is everything `new_worktree` needs before it can fetch.
pub fn check_checkout(local_path: &str) -> Result<(), CheckoutProblem> {
    if local_path.trim().is_empty() {
        return Err(CheckoutProblem::Empty);
    }
    let path = Path::new(local_path);
    if !path.is_absolute() {
        return Err(CheckoutProblem::NotAbsolute);
    }
    if !path.is_dir() {
        return Err(CheckoutProblem::NotADirectory);
    }
    if !git_succeeds(local_path, &["rev-parse", "--is-inside-work-tree"]) {
        return Err(CheckoutProblem::NotAGitRepo);
    }
    if !git_succeeds(local_path, &["remote", "get-url", "origin"]) {
        return Err(CheckoutProblem::NoOrigin);
    }
    Ok(())
}

/// Whether `root` is an absolute directory (created if missing, so the agent's
/// `--add-dir` always points at something) outside every checkout in `checkouts`.
pub fn check_worktree_root(root: &str, checkouts: &[String]) -> Result<(), RootProblem> {
    if root.trim().is_empty() {
        return Err(RootProblem::Empty);
    }
    let path = Path::new(root);
    if !path.is_absolute() {
        return Err(RootProblem::NotAbsolute);
    }
    if let Some(repo) = checkouts
        .iter()
        .find(|c| !c.is_empty() && path.starts_with(c.as_str()))
    {
        return Err(RootProblem::InsideCheckout(repo.clone()));
    }
    std::fs::create_dir_all(path).map_err(|e| RootProblem::CannotCreate(e.to_string()))
}

fn usable_checkout(repo_path: &str) -> Result<(), Failure> {
    check_checkout(repo_path).map_err(|p| {
        Failure::new(match p {
            CheckoutProblem::Empty => "No local_path configured for this project".to_string(),
            CheckoutProblem::NotAbsolute => format!("local_path must be absolute: {repo_path}"),
            CheckoutProblem::NotADirectory => format!("local_path is not a directory: {repo_path}"),
            CheckoutProblem::NotAGitRepo => {
                format!("local_path is not a git repository: {repo_path}")
            }
            CheckoutProblem::NoOrigin => {
                format!("local_path has no `origin` remote to fetch from: {repo_path}")
            }
        })
    })
}

/// Held around every change to a checkout's branches and worktrees. Issues run
/// in parallel, and two `git fetch` / `git worktree add` calls on one checkout at
/// once fail on git's own ref locks. The lock file lives in the shared git dir,
/// so every worktree of the checkout (and every process) takes the same one.
pub(crate) fn checkout_lock(repo_path: &str) -> Result<crate::file_lock::FileLock, Failure> {
    let common = git_stdout(repo_path, &["rev-parse", "--git-common-dir"])?;
    let common = Path::new(repo_path).join(common.trim());
    crate::file_lock::FileLock::exclusive(&common.join("loopx-checkout.lock"))
        .map_err(|e| Failure::new(format!("cannot lock {repo_path}: {e}")))
}

/// Create (or bring up to date) the worktree for an issue and return its path.
/// A new branch is named from `seed`; an existing one for the issue is reused.
pub fn new_worktree(
    repo_path: &str,
    default_branch: &str,
    issue_iid: &str,
    worktree_root: &str,
    seed: Option<&BranchSeed>,
) -> Result<String, Failure> {
    if default_branch.trim().is_empty() {
        return Err(Failure::new(
            "No target branch configured for this project (set target_branch in projects.json)",
        ));
    }
    usable_checkout(repo_path)?;
    let _lock = checkout_lock(repo_path)?;
    new_worktree_locked(repo_path, default_branch, issue_iid, worktree_root, seed)
}

fn new_worktree_locked(
    repo_path: &str,
    default_branch: &str,
    issue_iid: &str,
    worktree_root: &str,
    seed: Option<&BranchSeed>,
) -> Result<String, Failure> {
    if !Path::new(worktree_root).is_absolute() {
        return Err(Failure::new(format!(
            "worktree_root must be an absolute path: {worktree_root}"
        )));
    }
    let branch = branch_for_issue(repo_path, issue_iid, seed)?;
    let wt = worktree_path(repo_path, issue_iid, worktree_root);
    sync_issue_worktree(repo_path, default_branch, &branch, &wt, worktree_root)?;
    Ok(wt)
}

fn sync_issue_worktree(
    repo_path: &str,
    default_branch: &str,
    branch: &str,
    wt: &str,
    worktree_root: &str,
) -> Result<(), Failure> {
    std::fs::create_dir_all(worktree_root)
        .map_err(|e| Failure::new(format!("cannot create {worktree_root}: {e}")))?;

    pull_target(repo_path, default_branch)?;

    let ref_name = format!("refs/heads/{branch}");
    let origin_ref = format!("origin/{default_branch}");
    if git(repo_path, &["show-ref", "--verify", "--quiet", &ref_name])? {
        if !Path::new(wt).is_dir() {
            git_ok(repo_path, &["worktree", "add", wt, branch])?;
        }
        // A runner stopped mid browser check can leave the worktree detached
        // at the merge-base; merging there would build on the wrong commit.
        crate::ui_check::recover_base_checkout(Path::new(wt)).map_err(|e| {
            Failure::new(format!(
                "Worktree was left on the merge-base by a browser check and could not be restored ({e}): {wt}"
            ))
        })?;
        // Merging into a dirty worktree would mix leftover edits into the sync.
        if !git_stdout(wt, &["status", "--porcelain"])?
            .trim()
            .is_empty()
        {
            return Err(Failure::new(format!(
                "Worktree has uncommitted changes, refusing to sync: {wt}"
            )));
        }
        // On conflict abort the merge: a dangling MERGE_HEAD would wedge every later run.
        if !git(wt, &["merge", "--no-edit", &origin_ref])? {
            git_ok(wt, &["merge", "--abort"])?;
            return Err(Failure::new(format!(
                "Merge conflict pulling in {default_branch}, aborted: {wt}"
            )));
        }
    } else {
        git_ok(
            repo_path,
            &["worktree", "add", "-b", branch, wt, &origin_ref],
        )?;
    }

    prepare_worktree(repo_path, wt)
}

pub const BRANCH_EXISTS_CODE: i32 = 3;

fn remote_has_branch(repo_path: &str, branch: &str) -> Result<bool, Failure> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_path)
        .args(["ls-remote", "--exit-code", "--heads", "origin"])
        .arg(format!("refs/heads/{branch}"))
        .output()
        .map_err(|e| Failure::new(format!("failed to run git: {e}")))?;
    match out.status.code() {
        Some(0) => Ok(true),
        Some(2) => Ok(false),
        _ => Err(Failure::new(format!(
            "cannot list origin's branches of {repo_path}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))),
    }
}

/// Records `claim` in `repo_path` after checking no unclaimed branch of that
/// name exists locally or on origin.
pub fn claim_linked_branch(
    repo_path: &str,
    claim: &crate::linked_branches::Claim,
) -> Result<(), Failure> {
    if crate::providers::branch::issue_of_branch(&claim.branch) != Some(issue_number(&claim.iid)?) {
        return Err(Failure::new(format!(
            "not a loop branch for #{}: {}",
            claim.iid, claim.branch
        )));
    }
    let existing = crate::linked_branches::claim_of(repo_path, &claim.home, &claim.iid)
        .map_err(|e| Failure::new(format!("cannot read linked branch claims: {e}")))?;
    if existing.as_ref() == Some(claim) {
        return Ok(());
    }
    let _lock = checkout_lock(repo_path)?;
    let local = git(
        repo_path,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{}", claim.branch),
        ],
    )?;
    if local || remote_has_branch(repo_path, &claim.branch)? {
        return Err(Failure {
            message: format!(
                "branch_exists: {} already exists in {repo_path} and was not created for {}#{}",
                claim.branch, claim.home, claim.iid
            ),
            code: BRANCH_EXISTS_CODE,
        });
    }
    crate::linked_branches::record(repo_path, claim).map_err(Failure::new)
}

pub fn linked_worktree_path(
    repo_path: &str,
    home_alias: &str,
    issue_iid: &str,
    worktree_root: &str,
) -> String {
    let name = Path::new(repo_path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let home: String = home_alias
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    format!("{worktree_root}/{name}-{home}-issue-{issue_iid}")
}

/// Creates or syncs the worktree of the branch claimed for
/// `home_alias#issue_iid`; returns its path and the branch.
pub fn new_linked_worktree(
    repo_path: &str,
    default_branch: &str,
    home_alias: &str,
    issue_iid: &str,
    worktree_root: &str,
) -> Result<(String, String), Failure> {
    if default_branch.trim().is_empty() {
        return Err(Failure::new(
            "No target branch configured for this project (set target_branch in projects.json)",
        ));
    }
    usable_checkout(repo_path)?;
    if !Path::new(worktree_root).is_absolute() {
        return Err(Failure::new(format!(
            "worktree_root must be an absolute path: {worktree_root}"
        )));
    }
    let claim = crate::linked_branches::claim_of(repo_path, home_alias, issue_iid)
        .map_err(|e| Failure::new(format!("cannot read linked branch claims: {e}")))?
        .ok_or_else(|| {
            Failure::new(format!(
                "no claimed branch for {home_alias}#{issue_iid} in {repo_path}"
            ))
        })?;
    let branch = claim.branch;
    let _lock = checkout_lock(repo_path)?;
    let ref_name = format!("refs/heads/{branch}");
    if !git(repo_path, &["show-ref", "--verify", "--quiet", &ref_name])?
        && remote_has_branch(repo_path, &branch)?
    {
        let remote = format!("refs/remotes/origin/{branch}");
        git_ok(
            repo_path,
            &["fetch", "origin", &format!("+{ref_name}:{remote}")],
        )?;
        git_ok(repo_path, &["branch", &branch, &remote])?;
    }
    let wt = linked_worktree_path(repo_path, home_alias, issue_iid, worktree_root);
    sync_issue_worktree(repo_path, default_branch, &branch, &wt, worktree_root)?;
    Ok((wt, branch))
}

/// `git pull` of the target branch, so every issue starts from what is on origin
/// now. The explicit refspec updates `origin/<branch>` even when the remote's
/// configured refspec does not cover it (a single-branch clone).
fn pull_target(repo_path: &str, branch: &str) -> Result<(), Failure> {
    let local = format!("refs/heads/{branch}");
    let remote = format!("refs/remotes/origin/{branch}");
    git_ok(
        repo_path,
        &["fetch", "origin", &format!("+{local}:{remote}")],
    )?;
    let behind = git_succeeds(repo_path, &["show-ref", "--verify", "--quiet", &local])
        && git_succeeds(repo_path, &["merge-base", "--is-ancestor", &local, &remote]);
    if !behind {
        return Ok(());
    }
    // The local branch only ever fast-forwards; a checkout with edits is left alone.
    match worktrees(repo_path)?.into_iter().find(|(_, b)| b == branch) {
        Some((dir, _)) => {
            if !is_dirty(&dir)? {
                git(&dir, &["merge", "--ff-only", "-q", &remote])?;
            }
        }
        None => {
            git(repo_path, &["update-ref", &local, &remote])?;
        }
    }
    Ok(())
}

/// What every issue worktree gets after `git worktree add`, on every run:
/// the gitignored per-developer files and initialised submodules.
fn prepare_worktree(repo_path: &str, wt: &str) -> Result<(), Failure> {
    prepare_worktree_with(repo_path, wt, false)
}

/// [`prepare_worktree`]; with `skip_tracked`, a per-developer file the
/// worktree's HEAD tracks is left alone (copying over it would dirty the tree).
fn prepare_worktree_with(repo_path: &str, wt: &str, skip_tracked: bool) -> Result<(), Failure> {
    // Gitignored per-developer files `git worktree add` never brings along;
    // copied on every run so later changes are picked up too.
    for rel in [".ruby-version", "config/database.yml"] {
        let src = Path::new(repo_path).join(rel);
        if skip_tracked && git_succeeds(wt, &["cat-file", "-e", &format!("HEAD:{rel}")]) {
            continue;
        }
        if src.is_file() {
            std::fs::copy(&src, Path::new(&wt).join(rel))
                .map_err(|e| Failure::new(format!("cannot copy {rel} into {wt}: {e}")))?;
        }
    }
    // Rails credentials keys (RAILS_MASTER_KEY and the per-environment ones), so
    // development and test can decrypt the project's own credentials. Never the
    // production key, and only a key the worktree ignores, so it can't be committed.
    for rel in [
        "config/master.key",
        "config/credentials/development.key",
        "config/credentials/test.key",
    ] {
        let src = Path::new(repo_path).join(rel);
        if !src.is_file() || !git(wt, &["check-ignore", "-q", rel])? {
            continue;
        }
        let dst = Path::new(&wt).join(rel);
        if let Some(dir) = dst.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| Failure::new(format!("cannot create {}: {e}", dir.display())))?;
        }
        std::fs::copy(&src, &dst)
            .map_err(|e| Failure::new(format!("cannot copy {rel} into {wt}: {e}")))?;
    }
    for s in
        crate::worktree_include::apply_include(Path::new(repo_path), Path::new(wt), skip_tracked)
    {
        eprintln!("worktree include: skipped {}: {}", s.path, s.reason);
    }

    // Submodule checkouts are per-worktree; init them on every run.
    ensure_submodules(wt)
}

/// The worktree of the issue's existing branch, re-added when its
/// directory is gone, and prepared like [`new_worktree`]'s, but with no fetch
/// and no merge of the target branch: the branch stays exactly as it is.
pub fn reuse_worktree(
    repo_path: &str,
    issue_iid: &str,
    worktree_root: &str,
) -> Result<String, Failure> {
    usable_checkout(repo_path)?;
    let _lock = checkout_lock(repo_path)?;
    if !Path::new(worktree_root).is_absolute() {
        return Err(Failure::new(format!(
            "worktree_root must be an absolute path: {worktree_root}"
        )));
    }
    let Some(branch) = find_issue_branch(repo_path, issue_iid)? else {
        return Err(Failure::new(format!(
            "no local branch for issue #{issue_iid} to reuse"
        )));
    };
    let wt = worktree_path(repo_path, issue_iid, worktree_root);
    if !Path::new(&wt).is_dir() {
        std::fs::create_dir_all(worktree_root)
            .map_err(|e| Failure::new(format!("cannot create {worktree_root}: {e}")))?;
        // A worktree whose directory was deleted is still registered.
        git_ok(repo_path, &["worktree", "prune"])?;
        git_ok(repo_path, &["worktree", "add", &wt, &branch])?;
    }
    crate::ui_check::recover_base_checkout(Path::new(&wt)).map_err(|e| {
        Failure::new(format!(
            "Worktree was left on the merge-base by a browser check and could not be restored ({e}): {wt}"
        ))
    })?;
    prepare_worktree(repo_path, &wt)?;
    Ok(wt)
}

/// [`reuse_worktree`] for a linked issue's branch claimed in this repository:
/// the worktree on the branch as it is, never synced with the target branch.
pub fn reuse_linked_worktree(
    repo_path: &str,
    home_alias: &str,
    issue_iid: &str,
    worktree_root: &str,
) -> Result<String, Failure> {
    usable_checkout(repo_path)?;
    if !Path::new(worktree_root).is_absolute() {
        return Err(Failure::new(format!(
            "worktree_root must be an absolute path: {worktree_root}"
        )));
    }
    let claim = crate::linked_branches::claim_of(repo_path, home_alias, issue_iid)
        .map_err(|e| Failure::new(format!("cannot read linked branch claims: {e}")))?
        .ok_or_else(|| {
            Failure::new(format!(
                "no claimed branch for {home_alias}#{issue_iid} in {repo_path}"
            ))
        })?;
    let _lock = checkout_lock(repo_path)?;
    let ref_name = format!("refs/heads/{}", claim.branch);
    if !git(repo_path, &["show-ref", "--verify", "--quiet", &ref_name])? {
        return Err(Failure::new(format!(
            "no local branch {} to reuse",
            claim.branch
        )));
    }
    let wt = linked_worktree_path(repo_path, home_alias, issue_iid, worktree_root);
    if !Path::new(&wt).is_dir() {
        std::fs::create_dir_all(worktree_root)
            .map_err(|e| Failure::new(format!("cannot create {worktree_root}: {e}")))?;
        git_ok(repo_path, &["worktree", "prune"])?;
        git_ok(repo_path, &["worktree", "add", &wt, &claim.branch])?;
    }
    crate::ui_check::recover_base_checkout(Path::new(&wt)).map_err(|e| {
        Failure::new(format!(
            "Worktree was left on the merge-base by a browser check and could not be restored ({e}): {wt}"
        ))
    })?;
    prepare_worktree(repo_path, &wt)?;
    Ok(wt)
}

/// Init every submodule of `wt` and fail if any is left empty. An interrupted
/// `submodule update` can leave a checkout that git status still reports as
/// clean, so the status (`-` prefix = not initialised) is checked afterwards.
pub(crate) fn ensure_submodules(wt: &str) -> Result<(), Failure> {
    let args = ["submodule", "update", "--init", "--recursive"];
    let out = Command::new("git")
        .arg("-C")
        .arg(wt)
        .args(args)
        .output()
        .map_err(|e| Failure::new(format!("failed to run git: {e}")))?;
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    eprint!("{}", String::from_utf8_lossy(&out.stdout));
    if !stderr.is_empty() {
        eprintln!("{stderr}");
    }
    // Why the update failed, for the error the agent hands to the doctor.
    let why = if out.status.success() || stderr.is_empty() {
        String::new()
    } else {
        format!("; `git {}` said: {stderr}", args.join(" "))
    };
    let missing = uninitialised_submodules(wt)?;
    if !missing.is_empty() {
        return Err(Failure::new(format!(
            "submodules not initialised: {}{why}",
            missing.join(", ")
        )));
    }
    if !out.status.success() {
        return Err(Failure::new(format!("git {} failed{why}", args.join(" "))));
    }
    Ok(())
}

/// Paths of the submodules (recursively) that `git submodule status` marks
/// with a leading `-`, i.e. not checked out.
fn uninitialised_submodules(wt: &str) -> Result<Vec<String>, Failure> {
    let out = git_stdout(wt, &["submodule", "status", "--recursive"])?;
    Ok(out
        .lines()
        .filter(|l| l.starts_with('-'))
        .filter_map(|l| l[1..].split_whitespace().nth(1))
        .map(str::to_string)
        .collect())
}

/// Branch the checkout itself to the issue's branch (projects with
/// `use_worktree: false`) and return its path. The branch the user was on is
/// recorded so `restore_in_place` can put it back.
pub fn prepare_in_place(
    repo_path: &str,
    default_branch: &str,
    issue_iid: &str,
    seed: Option<&BranchSeed>,
) -> Result<String, Failure> {
    if default_branch.trim().is_empty() {
        return Err(Failure::new(
            "No target branch configured for this project (set target_branch in projects.json)",
        ));
    }
    usable_checkout(repo_path)?;
    let _lock = checkout_lock(repo_path)?;
    let marker = restore_marker(repo_path)?;
    let branch = branch_for_issue(repo_path, issue_iid, seed)?;
    let origin_ref = format!("origin/{default_branch}");
    let is_clean = || -> Result<bool, Failure> {
        Ok(git_stdout(repo_path, &["status", "--porcelain"])?
            .trim()
            .is_empty())
    };
    let sync = || -> Result<(), Failure> {
        // On conflict abort the merge: a dangling MERGE_HEAD would wedge every later run.
        if !git(repo_path, &["merge", "--no-edit", &origin_ref])? {
            git_ok(repo_path, &["merge", "--abort"])?;
            return Err(Failure::new(format!(
                "Merge conflict pulling in {default_branch}, aborted: {repo_path}"
            )));
        }
        Ok(())
    };
    if marker.exists() {
        if current_branch(repo_path)? == branch {
            // A retry of this same issue: bring its branch up to date.
            if !is_clean()? {
                return Err(Failure::new(format!(
                    "checkout has uncommitted changes, refusing to sync: {repo_path}"
                )));
            }
            pull_target(repo_path, default_branch)?;
            sync()?;
            return Ok(repo_path.to_string());
        }
        if !is_clean()? {
            return Err(Failure::new(format!(
                "an earlier in-place run was not restored: {repo_path} (see {})",
                marker.display()
            )));
        }
        // A run that died before restoring: put the user's branch back first.
        restore_in_place_locked(repo_path)?;
    }
    // Never touch the user's own work: no stash, no clean, just refuse.
    if !is_clean()? {
        return Err(Failure::new(format!(
            "checkout has uncommitted or untracked changes: {repo_path}"
        )));
    }
    let original = current_branch(repo_path)?;
    pull_target(repo_path, default_branch)?;

    // Record the way back before leaving the user's branch, and undo both if
    // switching fails part-way.
    std::fs::write(&marker, &original)
        .map_err(|e| Failure::new(format!("cannot write {}: {e}", marker.display())))?;
    let switched = if git(
        repo_path,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    )? {
        git_ok(repo_path, &["checkout", "-q", &branch]).and_then(|_| sync())
    } else {
        git_ok(repo_path, &["checkout", "-q", "-b", &branch, &origin_ref])
    };
    if let Err(e) = switched {
        if current_branch(repo_path).is_ok_and(|b| b != original) {
            let _ = git(repo_path, &["checkout", "-q", &original]);
        }
        let _ = std::fs::remove_file(&marker);
        return Err(e);
    }
    Ok(repo_path.to_string())
}

/// The checked-out branch, or the commit when HEAD is detached.
fn current_branch(repo_path: &str) -> Result<String, Failure> {
    match git_stdout(repo_path, &["symbolic-ref", "--quiet", "--short", "HEAD"]) {
        Ok(b) => Ok(b.trim().to_string()),
        Err(_) => Ok(git_stdout(repo_path, &["rev-parse", "HEAD"])?
            .trim()
            .to_string()),
    }
}

/// Whether the tracked project at `local_path` (per the projects.json at
/// `config_path`) uses per-issue worktrees; true unless it says `false`.
pub fn uses_worktree_for(local_path: &str, config_path: &Path) -> bool {
    let Ok(config) = crate::config::Config::load(config_path) else {
        return true;
    };
    config
        .top_level("projects")
        .and_then(serde_json::Value::as_object)
        .into_iter()
        .flat_map(|p| p.values())
        .find(|p| p.get("local_path").and_then(serde_json::Value::as_str) == Some(local_path))
        .is_none_or(crate::config::use_worktree)
}

/// The alias and project of `projects.json` whose checkout is `local_path`.
pub fn project_for_checkout(
    local_path: &str,
    config_path: &Path,
) -> Option<(String, serde_json::Value)> {
    let config = crate::config::Config::load(config_path).ok()?;
    config.aliases().ok()?.into_iter().find_map(|alias| {
        let project = config.project(&alias).ok()?;
        (project
            .get("local_path")
            .and_then(serde_json::Value::as_str)
            == Some(local_path))
        .then_some((alias, project))
    })
}

/// The seed of a GitLab-style issue JSON (`title`, `labels` as strings).
pub fn seed_of_issue(issue: &serde_json::Value) -> BranchSeed {
    BranchSeed {
        title: issue["title"].as_str().unwrap_or("").to_string(),
        labels: issue["labels"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// Put an in-place checkout back on the branch `prepare_in_place` recorded.
/// `None` when there was nothing to restore. A failed switch keeps the record.
pub fn restore_in_place(repo_path: &str) -> Result<Option<String>, Failure> {
    let _lock = checkout_lock(repo_path)?;
    restore_in_place_locked(repo_path)
}

fn restore_in_place_locked(repo_path: &str) -> Result<Option<String>, Failure> {
    let marker = restore_marker(repo_path)?;
    let Ok(original) = std::fs::read_to_string(&marker) else {
        return Ok(None);
    };
    let original = original.trim().to_string();
    let current = git_stdout(repo_path, &["rev-parse", "--abbrev-ref", "HEAD"])
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    // A checkout carries uncommitted edits across, which would land the
    // loop's leftovers on the user's own branch: refuse instead.
    let dirty = !git_stdout(repo_path, &["status", "--porcelain"])?
        .trim()
        .is_empty();
    if dirty || !git(repo_path, &["checkout", "-q", &original])? {
        let why = if dirty {
            " (it has uncommitted changes)"
        } else {
            ""
        };
        return Err(Failure::new(format!(
            "could not switch {repo_path} back from {current} to {original}{why}"
        )));
    }
    let _ = std::fs::remove_file(&marker);
    Ok(Some(original))
}

/// What [`sweep_finished_issue_branches`] did, by branch name.
#[derive(Debug, Default)]
pub struct Sweep {
    pub removed: Vec<String>,
    /// Finished, but kept: the branch and why.
    pub skipped: Vec<(String, String)>,
}

/// Every worktree of `repo_path` as `(path, branch)`, the main checkout first.
fn worktrees(repo_path: &str) -> Result<Vec<(String, String)>, Failure> {
    let mut out = Vec::new();
    let mut path = None;
    for line in git_stdout(repo_path, &["worktree", "list", "--porcelain"])?.lines() {
        if let Some(p) = line.strip_prefix("worktree ") {
            path = Some(p.to_string());
        } else if let Some(b) = line.strip_prefix("branch refs/heads/") {
            if let Some(p) = path.take() {
                out.push((p, b.to_string()));
            }
        }
    }
    Ok(out)
}

/// Delete each local issue branch whose issue `is_finished(iid, branch)` says
/// is done (closed, or its MR merged), removing its worktree first. A worktree
/// with uncommitted changes, or a branch the checkout itself is on, is kept.
pub fn sweep_finished_issue_branches(
    repo_path: &str,
    is_finished: &mut dyn FnMut(&str, &str) -> bool,
) -> Result<Sweep, Failure> {
    // Ask GitLab first, outside the checkout lock: those calls can be slow and
    // must not hold up a parallel issue's `worktree new`.
    let finished: Vec<String> = local_issue_branches(repo_path)?
        .into_iter()
        .filter(|(n, branch)| is_finished(&n.to_string(), branch))
        .map(|(_, branch)| branch)
        .collect();
    remove_clean_branches(repo_path, &finished)
}

/// Delete each local `loop/mr-<iid>` branch and its worktree once
/// `is_finished(iid)` says the merge request is merged or closed, keeping
/// worktrees with uncommitted changes.
pub fn sweep_finished_mr_branches(
    repo_path: &str,
    is_finished: &mut dyn FnMut(&str) -> bool,
) -> Result<Sweep, Failure> {
    let finished: Vec<String> = local_branches(repo_path, mr_of_branch)?
        .into_iter()
        .filter(|(n, _)| is_finished(&n.to_string()))
        .map(|(_, branch)| branch)
        .collect();
    remove_clean_branches(repo_path, &finished)
}

fn remove_clean_branches(repo_path: &str, finished: &[String]) -> Result<Sweep, Failure> {
    if finished.is_empty() {
        return Ok(Sweep::default());
    }
    let _lock = checkout_lock(repo_path)?;
    // A link may have claimed a branch since `finished` was listed outside the lock.
    let claimed = claimed_branches(repo_path)?;
    let unclaimed: Vec<String> = finished
        .iter()
        .filter(|b| !claimed.contains(*b))
        .cloned()
        .collect();
    remove_branches_locked(repo_path, &unclaimed)
}

/// Remove a linked issue's finished branch and its worktree, then release the
/// claim; a dirty worktree, or a claim now held by another link, keeps both.
pub fn remove_linked_branch(
    repo_path: &str,
    claim: &crate::linked_branches::Claim,
) -> Result<Sweep, Failure> {
    let _lock = checkout_lock(repo_path)?;
    let held = crate::linked_branches::claim_of(repo_path, &claim.home, &claim.iid)
        .map_err(|e| Failure::new(format!("cannot read linked branch claims: {e}")))?;
    if held.as_ref().map(|c| &c.branch) != Some(&claim.branch) {
        return Ok(Sweep {
            removed: Vec::new(),
            skipped: vec![(
                claim.branch.clone(),
                format!("not claimed by {}#{}", claim.home, claim.iid),
            )],
        });
    }
    let exists = git(
        repo_path,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{}", claim.branch),
        ],
    )?;
    let sweep = if exists {
        remove_branches_locked(repo_path, std::slice::from_ref(&claim.branch))?
    } else {
        Sweep {
            removed: vec![claim.branch.clone()],
            skipped: Vec::new(),
        }
    };
    if sweep.skipped.is_empty() {
        crate::linked_branches::release(repo_path, &claim.branch).map_err(Failure::new)?;
    }
    Ok(sweep)
}

fn remove_branches_locked(repo_path: &str, branches: &[String]) -> Result<Sweep, Failure> {
    let mut sweep = Sweep::default();
    // Forget worktrees whose directory was deleted by hand.
    git(repo_path, &["worktree", "prune"])?;
    let trees = worktrees(repo_path)?;
    for branch in branches {
        let branch = branch.as_str();
        let tree = trees.iter().position(|(_, b)| b == branch);
        if tree == Some(0) {
            sweep.skipped.push((
                branch.to_string(),
                format!("{branch} is checked out in {repo_path}"),
            ));
            continue;
        }
        if let Some(path) = tree.map(|i| trees[i].0.as_str()) {
            if is_dirty(path)? {
                sweep.skipped.push((
                    branch.to_string(),
                    format!("{path} has uncommitted changes"),
                ));
                continue;
            }
            // Clean, so --force only gets past git's refusal to remove a
            // worktree that has submodules.
            if !git(repo_path, &["worktree", "remove", "--force", path])? {
                sweep
                    .skipped
                    .push((branch.to_string(), format!("could not remove {path}")));
                continue;
            }
        }
        // -D: a squash-merged MR leaves the branch looking unmerged locally.
        if git(repo_path, &["branch", "-D", branch])? {
            forget_checkpoints(repo_path, branch);
            sweep.removed.push(branch.to_string());
        } else {
            sweep
                .skipped
                .push((branch.to_string(), format!("could not delete {branch}")));
        }
    }
    Ok(sweep)
}

/// One local loop branch (an issue's or a merge request's), as the
/// dashboard's Worktrees view lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopBranch {
    /// The issue or merge request number.
    pub iid: String,
    pub branch: String,
    /// The worktree it is checked out in, if any (never the checkout itself).
    pub worktree: Option<String>,
    /// Checked out in the project's own checkout (`use_worktree: false`).
    pub in_checkout: bool,
    /// Its worktree (or the checkout) has uncommitted changes.
    pub dirty: bool,
    /// The tip commit's date, ISO 8601.
    pub last_commit: String,
}

fn is_dirty(dir: &str) -> Result<bool, Failure> {
    Ok(!git_stdout(dir, &["status", "--porcelain"])?
        .trim()
        .is_empty())
}

/// Every local issue branch of `repo_path`, by issue number.
pub fn list_issue_branches(repo_path: &str) -> Result<Vec<LoopBranch>, Failure> {
    let claimed = claimed_branches(repo_path)?;
    Ok(
        list_branches(repo_path, crate::providers::branch::issue_of_branch)?
            .into_iter()
            .filter(|b| !claimed.contains(&b.branch))
            .collect(),
    )
}

/// Every local `loop/mr-<iid>` branch of `repo_path`, by merge request number.
pub fn list_mr_branches(repo_path: &str) -> Result<Vec<LoopBranch>, Failure> {
    list_branches(repo_path, mr_of_branch)
}

fn list_branches(
    repo_path: &str,
    number_of: fn(&str) -> Option<u64>,
) -> Result<Vec<LoopBranch>, Failure> {
    // Forget worktrees whose directory was deleted by hand.
    git(repo_path, &["worktree", "prune"])?;
    let trees = worktrees(repo_path)?;
    let refs = git_stdout(
        repo_path,
        &[
            "for-each-ref",
            "--format=%(refname:short) %(committerdate:iso-strict)",
            "refs/heads/",
        ],
    )?;
    let mut out = Vec::new();
    for line in refs.lines() {
        let (branch, date) = line.split_once(' ').unwrap_or((line, ""));
        let Some(n) = number_of(branch) else {
            continue;
        };
        let tree = trees.iter().position(|(_, b)| b == branch);
        let dirty = match tree {
            Some(i) => is_dirty(&trees[i].0)?,
            None => false,
        };
        out.push(LoopBranch {
            iid: n.to_string(),
            branch: branch.to_string(),
            worktree: tree.filter(|&i| i > 0).map(|i| trees[i].0.clone()),
            in_checkout: tree == Some(0),
            dirty,
            last_commit: date.to_string(),
        });
    }
    out.sort_by_key(|b| b.iid.parse::<u64>().unwrap_or(u64::MAX));
    Ok(out)
}

/// Delete the issue's local branch and its worktree, uncommitted changes and
/// all, and return the branch's name. A branch the checkout itself is on is
/// refused, and the remote branch (if it was pushed) is left alone.
pub fn remove_issue_branch(repo_path: &str, iid: &str) -> Result<String, Failure> {
    issue_number(iid)?;
    let _lock = checkout_lock(repo_path)?;
    let found = list_issue_branches(repo_path)?
        .into_iter()
        .find(|b| b.iid == iid);
    let branch = force_remove_branch(repo_path, found, &format!("issue #{iid}"))?;
    forget_checkpoints(repo_path, &branch);
    Ok(branch)
}

fn forget_checkpoints(repo_path: &str, branch: &str) {
    if let Some(n) = crate::providers::branch::issue_of_branch(branch) {
        if let Err(e) = crate::checkpoints::remove(Path::new(repo_path), &n.to_string()) {
            eprintln!("could not delete the checkpoints of {branch}: {e}");
        }
    }
}

/// [`remove_issue_branch`] for a merge request's `loop/mr-<iid>` branch.
pub fn remove_mr_branch(repo_path: &str, mr_iid: &str) -> Result<String, Failure> {
    check_mr_iid(mr_iid)?;
    let _lock = checkout_lock(repo_path)?;
    let found = list_mr_branches(repo_path)?
        .into_iter()
        .find(|b| b.iid == mr_iid);
    force_remove_branch(repo_path, found, &format!("merge request !{mr_iid}"))
}

fn force_remove_branch(
    repo_path: &str,
    found: Option<LoopBranch>,
    what: &str,
) -> Result<String, Failure> {
    let Some(found) = found else {
        return Err(Failure::new(format!(
            "no local branch for {what} in {repo_path}"
        )));
    };
    let branch = found.branch.clone();
    if found.in_checkout {
        return Err(Failure::new(format!(
            "{branch} is checked out in {repo_path}; switch the checkout to another branch first"
        )));
    }
    if let Some(path) = &found.worktree {
        // Twice: also past a lock, and past uncommitted or untracked files.
        if !git(
            repo_path,
            &["worktree", "remove", "--force", "--force", path],
        )? {
            return Err(Failure::new(format!(
                "could not remove the worktree {path}"
            )));
        }
    }
    git_ok(repo_path, &["branch", "-D", &branch])?;
    Ok(branch)
}

/// Local branch an MR's worktree works on; tracks `origin/<source_branch>`.
fn mr_branch_name(mr_iid: &str) -> String {
    format!("loop/mr-{mr_iid}")
}

/// The merge request number of a `loop/mr-<iid>` branch.
fn mr_of_branch(branch: &str) -> Option<u64> {
    let digits = branch.strip_prefix("loop/mr-")?;
    if digits.is_empty() || digits.starts_with('0') || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// `<worktree_root>/<repo>-mr-<iid>`.
pub fn mr_worktree_path(repo_path: &str, mr_iid: &str, worktree_root: &str) -> String {
    let name = Path::new(repo_path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{worktree_root}/{name}-mr-{mr_iid}")
}

fn check_mr_iid(mr_iid: &str) -> Result<(), Failure> {
    if mr_iid.is_empty() || !mr_iid.chars().all(|c| c.is_ascii_digit()) {
        return Err(Failure::new(format!(
            "not a merge request number: {mr_iid}"
        )));
    }
    Ok(())
}

/// The source branch comes from an untrusted MR, so it is checked before any
/// git call: no option lookalikes, `..`, whitespace or control characters, no
/// `refs/` prefix, and it must be a valid branch name to git itself.
pub(crate) fn check_source_branch(branch: &str) -> Result<(), Failure> {
    let bad = |why: &str| Failure::new(format!("refusing source branch {branch:?}: {why}"));
    if branch.is_empty() {
        return Err(bad("empty"));
    }
    if branch.starts_with('-') {
        return Err(bad("starts with `-`"));
    }
    // Not a branch name: git would resolve these to HEAD.
    if branch == "@" || branch == "HEAD" {
        return Err(bad("not a branch name"));
    }
    if branch.contains("..") || branch.contains("@{") {
        return Err(bad("contains `..` or `@{`"));
    }
    if branch.starts_with("refs/") {
        return Err(bad("starts with `refs/`"));
    }
    if branch.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(bad("contains whitespace or control characters"));
    }
    let ok = Command::new("git")
        .args(["check-ref-format", "--branch", branch])
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        return Err(bad("not a valid git branch name"));
    }
    Ok(())
}

/// Create (or fast-forward, when clean) the worktree of an MR's source branch
/// and return its path. The worktree is on local branch `loop/mr-<iid>`
/// tracking `origin/<source_branch>`. A dirty existing worktree is an error and
/// is never reset; a source branch that can't fast-forward is an error too.
pub fn new_mr_worktree(
    repo_path: &str,
    mr_iid: &str,
    source_branch: &str,
    worktree_root: &str,
) -> Result<String, Failure> {
    check_mr_iid(mr_iid)?;
    check_source_branch(source_branch)?;
    usable_checkout(repo_path)?;
    let _lock = checkout_lock(repo_path)?;
    if !Path::new(worktree_root).is_absolute() {
        return Err(Failure::new(format!(
            "worktree_root must be an absolute path: {worktree_root}"
        )));
    }
    let branch = mr_branch_name(mr_iid);
    let wt = mr_worktree_path(repo_path, mr_iid, worktree_root);
    let origin_ref = format!("origin/{source_branch}");
    let ref_name = format!("refs/heads/{branch}");
    let remote_ref = format!("refs/remotes/{origin_ref}");

    // Before fetching: is every local commit already on origin (as last seen)?
    // Then a later rebase or force push by the author may be followed.
    let nothing_unpushed = git(repo_path, &["show-ref", "--verify", "--quiet", &ref_name])?
        && git(repo_path, &["show-ref", "--verify", "--quiet", &remote_ref])?
        && git(
            repo_path,
            &["merge-base", "--is-ancestor", &ref_name, &remote_ref],
        )?;

    git_ok(repo_path, &["fetch", "origin", "--", source_branch])?;
    if !git(
        repo_path,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/remotes/{origin_ref}"),
        ],
    )? {
        return Err(Failure::new(format!(
            "origin has no branch {source_branch} to fetch"
        )));
    }

    if git(repo_path, &["show-ref", "--verify", "--quiet", &ref_name])? {
        if !Path::new(&wt).is_dir() {
            std::fs::create_dir_all(worktree_root)
                .map_err(|e| Failure::new(format!("cannot create {worktree_root}: {e}")))?;
            // A worktree whose directory was deleted is still registered.
            git_ok(repo_path, &["worktree", "prune"])?;
            git_ok(repo_path, &["worktree", "add", &wt, &branch])?;
        }
        if head_branch(&wt)? != branch {
            return Err(Failure::new(format!(
                "Worktree {wt} is not on {branch}, refusing to reuse it"
            )));
        }
        if is_dirty(&wt)? {
            return Err(Failure::new(format!(
                "Worktree has uncommitted changes, refusing to sync: {wt}"
            )));
        }
        if !git(&wt, &["merge", "--ff-only", &origin_ref])? {
            // Rewritten on origin, and nothing of ours is lost: follow it.
            // The tree is clean (checked above), so the hard reset drops nothing.
            if nothing_unpushed {
                git_ok(&wt, &["reset", "--hard", &origin_ref])?;
                prepare_worktree_with(repo_path, &wt, true)?;
                return Ok(wt);
            }
            return Err(Failure::new(format!(
                "Cannot fast-forward {branch} to {origin_ref} (diverged or force-pushed): {wt}"
            )));
        }
    } else {
        std::fs::create_dir_all(worktree_root)
            .map_err(|e| Failure::new(format!("cannot create {worktree_root}: {e}")))?;
        git_ok(
            repo_path,
            &[
                "worktree",
                "add",
                "--track",
                "-b",
                &branch,
                &wt,
                &origin_ref,
            ],
        )?;
    }

    prepare_worktree_with(repo_path, &wt, true)?;
    Ok(wt)
}

fn head_branch(wt: &str) -> Result<String, Failure> {
    Ok(git_stdout(wt, &["rev-parse", "--abbrev-ref", "HEAD"])?
        .trim()
        .to_string())
}

/// Remove an MR's worktree and its local `loop/mr-<iid>` branch. A worktree
/// with uncommitted changes is refused (nothing is forced); one already gone
/// is fine. The remote branch is left alone.
///
/// Unpushed commits on `loop/mr-<iid>` are discarded with the branch
/// (`branch -D`); the worktree is refused only for uncommitted or untracked
/// changes.
pub fn remove_mr_worktree(
    repo_path: &str,
    mr_iid: &str,
    worktree_root: &str,
) -> Result<(), Failure> {
    check_mr_iid(mr_iid)?;
    usable_checkout(repo_path)?;
    let _lock = checkout_lock(repo_path)?;
    let branch = mr_branch_name(mr_iid);
    let wt = mr_worktree_path(repo_path, mr_iid, worktree_root);
    if Path::new(&wt).is_dir() {
        if is_dirty(&wt)? {
            return Err(Failure::new(format!(
                "Worktree has uncommitted changes, refusing to remove: {wt}"
            )));
        }
        git_ok(repo_path, &["worktree", "remove", &wt])?;
    }
    git_ok(repo_path, &["worktree", "prune"])?;
    if git(
        repo_path,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    )? {
        git_ok(repo_path, &["branch", "-D", &branch])?;
    }
    Ok(())
}

/// An orchestration worktree: `<root>/<repo>-orch-<name>`, where `name` is the run id
/// (the integration worktree) or `<id>-<sub>` (a worker's).
pub fn orch_worktree_path(repo_path: &str, worktree_root: &str, name: &str) -> String {
    let repo = Path::new(repo_path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{}/{repo}-orch-{name}", worktree_root.trim_end_matches('/'))
}

/// Fetches `default_branch` from origin (fast-forwarding the local one when clean) and
/// returns `origin/<default_branch>`'s commit: the base an orchestration starts from.
pub fn fetch_orch_base(repo_path: &str, default_branch: &str) -> Result<String, Failure> {
    if default_branch.trim().is_empty() {
        return Err(Failure::new("No target branch configured for this project"));
    }
    usable_checkout(repo_path)?;
    let _lock = checkout_lock(repo_path)?;
    pull_target(repo_path, default_branch)?;
    Ok(git_stdout(
        repo_path,
        &["rev-parse", &format!("origin/{default_branch}")],
    )?
    .trim()
    .to_string())
}

/// Creates the worktree of `branch` at [`orch_worktree_path`], the branch new from
/// `from_ref`, and prepares it like an issue worktree (`.worktreeinclude`, submodules).
/// A worktree already on `branch` there is reused as it is (a resumed run).
pub fn new_orch_worktree(
    repo_path: &str,
    worktree_root: &str,
    name: &str,
    branch: &str,
    from_ref: &str,
) -> Result<String, Failure> {
    if !Path::new(worktree_root).is_absolute() {
        return Err(Failure::new(format!(
            "worktree_root must be an absolute path: {worktree_root}"
        )));
    }
    usable_checkout(repo_path)?;
    let _lock = checkout_lock(repo_path)?;
    std::fs::create_dir_all(worktree_root)
        .map_err(|e| Failure::new(format!("cannot create {worktree_root}: {e}")))?;
    let wt = orch_worktree_path(repo_path, worktree_root, name);
    let real = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    let on_branch = worktrees(repo_path)?
        .into_iter()
        .any(|(p, b)| b == branch && real(&p) == real(&wt));
    if !on_branch {
        if Path::new(&wt).exists() {
            return Err(Failure::new(format!(
                "{wt} exists and is not the worktree of {branch}"
            )));
        }
        if git_succeeds(
            repo_path,
            &[
                "show-ref",
                "--verify",
                "--quiet",
                &format!("refs/heads/{branch}"),
            ],
        ) {
            git_ok(repo_path, &["worktree", "add", &wt, branch])?;
        } else {
            git_ok(repo_path, &["worktree", "add", "-b", branch, &wt, from_ref])?;
        }
    }
    prepare_worktree(repo_path, &wt)?;
    Ok(wt)
}

/// Puts a worker's worktree back on `to_ref` for a retry: its commits, edits and
/// untracked files go (ignored files such as `.env` and dependencies stay).
pub fn reset_orch_worktree(wt: &str, to_ref: &str) -> Result<(), Failure> {
    git_ok(wt, &["reset", "-q", "--hard", to_ref])?;
    git_ok(wt, &["clean", "-q", "-fd"])?;
    let _ = std::fs::remove_dir_all(Path::new(wt).join(".loopx"));
    Ok(())
}

/// Removes an orchestration worktree and deletes its branch. A worktree with
/// uncommitted changes is refused unless `force`.
pub fn remove_orch_worktree(
    repo_path: &str,
    wt: &str,
    branch: &str,
    force: bool,
) -> Result<(), Failure> {
    let _lock = checkout_lock(repo_path)?;
    if Path::new(wt).is_dir() {
        if !force && is_dirty(wt)? {
            return Err(Failure::new(format!(
                "Worktree has uncommitted changes, refusing to remove: {wt}"
            )));
        }
        git_ok(repo_path, &["worktree", "remove", "--force", wt])?;
    }
    if git_succeeds(
        repo_path,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    ) {
        git_ok(repo_path, &["branch", "-D", branch])?;
    }
    Ok(())
}

/// `<git-dir>/loopx-restore-branch`: the branch to return an in-place checkout to.
fn restore_marker(repo_path: &str) -> Result<std::path::PathBuf, Failure> {
    let git_dir = git_stdout(repo_path, &["rev-parse", "--absolute-git-dir"])?;
    Ok(Path::new(git_dir.trim()).join("loopx-restore-branch"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_is_plain_concatenation_of_basename() {
        assert_eq!(
            worktree_path("/src/kurrant.web", "42", "/wt"),
            "/wt/kurrant.web-issue-42"
        );
        assert_eq!(worktree_path("/src/app/", "7", "/wt/"), "/wt//app-issue-7");
    }

    fn git_repo(dir: &Path, with_origin: bool) {
        let run = |args: &[&str]| {
            assert!(Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(args)
                .output()
                .unwrap()
                .status
                .success());
        };
        run(&["init", "-q"]);
        if with_origin {
            run(&["remote", "add", "origin", "https://example.invalid/x.git"]);
        }
    }

    #[test]
    fn checkout_must_be_an_absolute_git_repo_with_origin() {
        let d = tempfile::tempdir().unwrap();
        let p = |n: &str| d.path().join(n).display().to_string();
        assert_eq!(check_checkout(""), Err(CheckoutProblem::Empty));
        assert_eq!(
            check_checkout("rel/repo"),
            Err(CheckoutProblem::NotAbsolute)
        );
        assert_eq!(
            check_checkout(&p("missing")),
            Err(CheckoutProblem::NotADirectory)
        );
        std::fs::create_dir(p("plain")).unwrap();
        assert_eq!(
            check_checkout(&p("plain")),
            Err(CheckoutProblem::NotAGitRepo)
        );
        std::fs::create_dir(p("local")).unwrap();
        git_repo(&d.path().join("local"), false);
        assert_eq!(check_checkout(&p("local")), Err(CheckoutProblem::NoOrigin));
        std::fs::create_dir(p("ok")).unwrap();
        git_repo(&d.path().join("ok"), true);
        assert_eq!(check_checkout(&p("ok")), Ok(()));
    }

    #[test]
    fn worktree_root_is_absolute_created_and_outside_checkouts() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(check_worktree_root("", &[]), Err(RootProblem::Empty));
        assert_eq!(
            check_worktree_root("wt", &[]),
            Err(RootProblem::NotAbsolute)
        );
        assert_eq!(
            check_worktree_root("~/wt", &[]),
            Err(RootProblem::NotAbsolute)
        );
        let repo = d.path().join("repo").display().to_string();
        let inside = d.path().join("repo/wt").display().to_string();
        assert_eq!(
            check_worktree_root(&inside, std::slice::from_ref(&repo)),
            Err(RootProblem::InsideCheckout(repo))
        );
        let fresh = d.path().join("a/b/wt");
        assert_eq!(
            check_worktree_root(&fresh.display().to_string(), &[]),
            Ok(())
        );
        assert!(fresh.is_dir());
    }

    #[test]
    fn tilde_expands_against_home_only_at_the_start() {
        let home = Path::new("/h");
        assert_eq!(expand_home("~", home), "/h");
        assert_eq!(expand_home("~/wt", home), "/h/wt");
        assert_eq!(expand_home("/a/~/b", home), "/a/~/b");
        assert_eq!(expand_home("~other", home), "~other");
    }

    #[test]
    fn new_worktree_names_the_misconfiguration() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("wt").display().to_string();
        let msg = |r: &str, b: &str, w: &str| new_worktree(r, b, "1", w, None).unwrap_err().message;
        assert!(msg("/nope", "main", &root).contains("not a directory"));
        assert!(msg("/nope", "", &root).contains("target branch"));
        let repo = d.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        git_repo(&repo, true);
        let repo = repo.display().to_string();
        assert!(msg(&repo, "main", "~/wt").contains("absolute"));
    }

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
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// A clone of a bare origin whose `main` has one commit, checked out on
    /// `feature-x`.
    fn clone_on_feature(d: &Path) -> String {
        let origin = d.join("origin.git");
        std::fs::create_dir(&origin).unwrap();
        sh(&origin, &["init", "-q", "--bare", "-b", "main"]);
        let local = d.join("local");
        sh(d, &["clone", "-q", &origin.display().to_string(), "local"]);
        sh(&local, &["checkout", "-q", "-b", "main"]);
        std::fs::write(local.join("a.txt"), "1").unwrap();
        sh(&local, &["add", "."]);
        sh(&local, &["commit", "-qm", "init"]);
        sh(&local, &["push", "-q", "origin", "main"]);
        sh(&local, &["checkout", "-q", "-b", "feature-x"]);
        local.display().to_string()
    }

    fn head(repo: &str) -> String {
        sh(Path::new(repo), &["rev-parse", "--abbrev-ref", "HEAD"])
    }

    #[test]
    fn in_place_refuses_dirty_checkout_untouched() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        std::fs::write(Path::new(&repo).join("stray.txt"), "s").unwrap();
        let before = sh(Path::new(&repo), &["status", "--porcelain"]);
        let err = prepare_in_place(&repo, "main", "7", None).unwrap_err();
        assert!(
            err.message.contains("uncommitted or untracked"),
            "{}",
            err.message
        );
        assert_eq!(sh(Path::new(&repo), &["status", "--porcelain"]), before);
        assert_eq!(head(&repo), "feature-x");
        assert_eq!(restore_in_place(&repo).unwrap(), None);
    }

    #[test]
    fn in_place_creates_issue_branch_and_restore_returns() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        assert_eq!(prepare_in_place(&repo, "main", "7", None).unwrap(), repo);
        assert_eq!(head(&repo), "feature#7");
        assert_eq!(
            restore_in_place(&repo).unwrap(),
            Some("feature-x".to_string())
        );
        assert_eq!(head(&repo), "feature-x");
        assert_eq!(restore_in_place(&repo).unwrap(), None);
        // A second run reuses the existing issue branch.
        prepare_in_place(&repo, "main", "7", None).unwrap();
        assert_eq!(head(&repo), "feature#7");
    }

    #[test]
    fn in_place_refuses_an_unrestored_dirty_checkout() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        prepare_in_place(&repo, "main", "7", None).unwrap();
        std::fs::write(Path::new(&repo).join("a.txt"), "leftover").unwrap();
        let err = prepare_in_place(&repo, "main", "8", None).unwrap_err();
        assert!(err.message.contains("was not restored"), "{}", err.message);
        assert_eq!(head(&repo), "feature#7");
    }

    #[test]
    fn in_place_retry_on_the_same_issue_reuses_the_branch() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        prepare_in_place(&repo, "main", "7", None).unwrap();
        assert_eq!(prepare_in_place(&repo, "main", "7", None).unwrap(), repo);
        assert_eq!(head(&repo), "feature#7");
        assert_eq!(
            restore_in_place(&repo).unwrap(),
            Some("feature-x".to_string())
        );
    }

    #[test]
    fn a_stale_record_on_a_clean_checkout_is_restored_first() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        prepare_in_place(&repo, "main", "7", None).unwrap();
        // The runner died before restoring; the next issue heals it.
        prepare_in_place(&repo, "main", "8", None).unwrap();
        assert_eq!(head(&repo), "feature#8");
        assert_eq!(
            restore_in_place(&repo).unwrap(),
            Some("feature-x".to_string())
        );
    }

    #[test]
    fn restore_refuses_leftover_edits_and_keeps_the_record() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        prepare_in_place(&repo, "main", "7", None).unwrap();
        std::fs::write(Path::new(&repo).join("a.txt"), "agent leftover").unwrap();
        let err = restore_in_place(&repo).unwrap_err();
        assert!(
            err.message.contains("feature#7") && err.message.contains("feature-x"),
            "{}",
            err.message
        );
        assert_eq!(head(&repo), "feature#7");
        assert!(restore_marker(&repo).unwrap().exists());
    }

    #[test]
    fn worktree_is_skipped_only_for_a_project_that_turned_it_off() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("projects.json");
        std::fs::write(
            &p,
            r#"{"projects": {"a": {"local_path": "/a", "use_worktree": false}, "b": {"local_path": "/b"}}}"#,
        )
        .unwrap();
        assert!(!uses_worktree_for("/a", &p));
        assert!(uses_worktree_for("/b", &p));
        assert!(uses_worktree_for("/unknown", &p));
        assert!(uses_worktree_for("/a", &d.path().join("missing.json")));
    }

    #[test]
    fn the_checkouts_project_and_an_issues_seed_are_found() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("projects.json");
        std::fs::write(
            &p,
            r#"{"projects": {"a": {"local_path": "/a", "project_id": "g/a"}, "b": {"local_path": "/b"}}}"#,
        )
        .unwrap();
        let (alias, project) = project_for_checkout("/a", &p).unwrap();
        assert_eq!(
            (alias.as_str(), project["project_id"].as_str()),
            ("a", Some("g/a"))
        );
        assert!(project_for_checkout("/c", &p).is_none());
        let seed = seed_of_issue(
            &serde_json::json!({"title": "Dashboard scrollbar", "labels": ["bug", 3]}),
        );
        assert_eq!(
            seed,
            BranchSeed {
                title: "Dashboard scrollbar".into(),
                labels: vec!["bug".into()]
            }
        );
    }

    #[test]
    fn restore_without_marker_is_noop() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        assert_eq!(restore_in_place(&repo).unwrap(), None);
        assert_eq!(head(&repo), "feature-x");
    }

    /// The checkout's branches other than `main` and `feature-x`.
    fn branches(repo: &str) -> String {
        sh(
            Path::new(repo),
            &["for-each-ref", "--format=%(refname:short)", "refs/heads/"],
        )
        .lines()
        .filter(|b| !["main", "feature-x"].contains(b))
        .collect::<Vec<_>>()
        .join("\n")
    }

    /// Push a commit adding `file` to origin's `main` from a scratch clone and
    /// return it.
    fn advance_origin_main(d: &Path, repo: &str, file: &str) -> String {
        let origin = sh(Path::new(repo), &["remote", "get-url", "origin"]);
        let other = d.join(format!("other-{file}"));
        sh(
            d,
            &[
                "clone",
                "-q",
                "-b",
                "main",
                &origin,
                &other.display().to_string(),
            ],
        );
        std::fs::write(other.join(file), "new").unwrap();
        sh(&other, &["add", "."]);
        sh(&other, &["commit", "-qm", "newer"]);
        sh(&other, &["push", "-q", "origin", "main"]);
        sh(&other, &["rev-parse", "HEAD"])
    }

    #[test]
    fn a_new_issue_branch_starts_from_origins_latest_target_even_with_a_narrow_refspec() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        sh(
            Path::new(&repo),
            &[
                "config",
                "remote.origin.fetch",
                "+refs/heads/feature-x:refs/remotes/origin/feature-x",
            ],
        );
        let tip = advance_origin_main(d.path(), &repo, "b.txt");
        let root = d.path().join("wt").display().to_string();
        let wt = new_worktree(&repo, "main", "5", &root, None).unwrap();
        assert_eq!(sh(Path::new(&wt), &["rev-parse", "HEAD"]), tip);
    }

    #[test]
    fn the_local_target_branch_is_fast_forwarded_like_a_pull() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let tip = advance_origin_main(d.path(), &repo, "b.txt");
        let root = d.path().join("wt").display().to_string();
        new_worktree(&repo, "main", "5", &root, None).unwrap();
        assert_eq!(sh(Path::new(&repo), &["rev-parse", "main"]), tip);

        sh(Path::new(&repo), &["checkout", "-q", "main"]);
        let tip = advance_origin_main(d.path(), &repo, "c.txt");
        new_worktree(&repo, "main", "6", &root, None).unwrap();
        assert_eq!(sh(Path::new(&repo), &["rev-parse", "HEAD"]), tip);
        assert!(Path::new(&repo).join("c.txt").is_file());
        assert_eq!(sh(Path::new(&repo), &["status", "--porcelain"]), "");
    }

    #[test]
    fn a_dirty_checkout_on_the_target_branch_is_left_alone() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        sh(Path::new(&repo), &["checkout", "-q", "main"]);
        let before = sh(Path::new(&repo), &["rev-parse", "HEAD"]);
        std::fs::write(Path::new(&repo).join("a.txt"), "mine").unwrap();
        let tip = advance_origin_main(d.path(), &repo, "b.txt");
        let root = d.path().join("wt").display().to_string();
        let wt = new_worktree(&repo, "main", "5", &root, None).unwrap();
        assert_eq!(sh(Path::new(&wt), &["rev-parse", "HEAD"]), tip);
        assert_eq!(sh(Path::new(&repo), &["rev-parse", "HEAD"]), before);
        assert_eq!(
            std::fs::read_to_string(Path::new(&repo).join("a.txt")).unwrap(),
            "mine"
        );
    }

    #[test]
    fn parallel_issues_of_one_checkout_all_get_their_worktree() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        let results: Vec<Result<String, Failure>> = std::thread::scope(|s| {
            let handles: Vec<_> = (1..=8)
                .map(|iid| {
                    let (repo, root) = (&repo, &root);
                    s.spawn(move || new_worktree(repo, "main", &iid.to_string(), root, None))
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for (i, r) in results.iter().enumerate() {
            assert!(
                r.is_ok(),
                "issue {}: {}",
                i + 1,
                r.as_ref().unwrap_err().message
            );
        }
    }

    #[test]
    fn finished_issue_branches_and_their_worktrees_are_removed() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        let wt3 = new_worktree(&repo, "main", "3", &root, None).unwrap();
        let wt4 = new_worktree(&repo, "main", "4", &root, None).unwrap();
        let wt5 = new_worktree(&repo, "main", "5", &root, None).unwrap();
        std::fs::write(Path::new(&wt5).join("wip.txt"), "x").unwrap();
        sh(Path::new(&repo), &["branch", "loop/issue-6"]);
        sh(Path::new(&repo), &["branch", "loop/other"]);
        let mut asked = Vec::new();
        let sweep = sweep_finished_issue_branches(&repo, &mut |iid, _| {
            asked.push(iid.to_string());
            iid != "4"
        })
        .unwrap();
        assert_eq!(asked, ["3", "4", "5", "6"]);
        assert_eq!(sweep.removed, ["feature#3", "loop/issue-6"]);
        assert_eq!(sweep.skipped.len(), 1);
        assert_eq!(sweep.skipped[0].0, "feature#5");
        assert!(
            sweep.skipped[0].1.contains("uncommitted"),
            "{:?}",
            sweep.skipped
        );
        assert!(!Path::new(&wt3).exists());
        assert!(Path::new(&wt4).exists() && Path::new(&wt5).exists());
        assert_eq!(branches(&repo), "feature#4\nfeature#5\nloop/other");
    }

    #[test]
    fn sweeping_a_finished_issue_deletes_its_checkpoints_only() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        let wt3 = new_worktree(&repo, "main", "3", &root, None).unwrap();
        let wt4 = new_worktree(&repo, "main", "4", &root, None).unwrap();
        for wt in [&wt3, &wt4] {
            std::fs::write(Path::new(wt).join("work.txt"), wt.as_str()).unwrap();
        }
        crate::checkpoints::capture(Path::new(&wt3), "3", "r", 1)
            .unwrap()
            .unwrap();
        crate::checkpoints::capture(Path::new(&wt4), "4", "r", 1)
            .unwrap()
            .unwrap();
        sh(Path::new(&wt3), &["add", "-A"]);
        sh(Path::new(&wt3), &["commit", "-qm", "done"]);
        sweep_finished_issue_branches(&repo, &mut |iid, _| iid == "3").unwrap();
        assert!(crate::checkpoints::list(Path::new(&repo), "3")
            .unwrap()
            .is_empty());
        assert_eq!(
            crate::checkpoints::list(Path::new(&repo), "4")
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn removing_an_issue_branch_deletes_its_checkpoints() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        let wt5 = new_worktree(&repo, "main", "5", &root, None).unwrap();
        std::fs::write(Path::new(&wt5).join("wip.txt"), "x").unwrap();
        crate::checkpoints::capture(Path::new(&wt5), "5", "r", 1)
            .unwrap()
            .unwrap();
        remove_issue_branch(&repo, "5").unwrap();
        assert!(crate::checkpoints::list(Path::new(&repo), "5")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_reused_worktree_is_prepared_without_merging_the_target_branch() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let local = Path::new(&repo);
        sh(local, &["checkout", "-q", "main"]);
        std::fs::write(
            local.join(".gitignore"),
            "/.ruby-version\n/config/database.yml\n",
        )
        .unwrap();
        std::fs::create_dir_all(local.join("config")).unwrap();
        std::fs::write(local.join("config/application.rb"), "app").unwrap();
        sh(local, &["add", ".gitignore", "config/application.rb"]);
        sh(local, &["commit", "-qm", "ignore"]);
        sh(local, &["push", "-q", "origin", "main"]);
        sh(local, &["branch", "loop/issue-7"]);
        // main moves on after the MR branch was cut.
        std::fs::write(local.join("later.txt"), "x").unwrap();
        sh(local, &["add", "later.txt"]);
        sh(local, &["commit", "-qm", "later"]);
        sh(local, &["push", "-q", "origin", "main"]);
        std::fs::create_dir_all(local.join("config")).unwrap();
        std::fs::write(local.join(".ruby-version"), "3.3.0").unwrap();
        std::fs::write(local.join("config/database.yml"), "test: {}").unwrap();
        let root = d.path().join("wt").display().to_string();
        let wt = reuse_worktree(&repo, "7", &root).unwrap();
        let wt_path = Path::new(&wt);
        assert_eq!(head(&wt), "loop/issue-7");
        assert!(!wt_path.join("later.txt").exists(), "no merge of main");
        assert_eq!(
            std::fs::read_to_string(wt_path.join(".ruby-version")).unwrap(),
            "3.3.0"
        );
        assert_eq!(
            std::fs::read_to_string(wt_path.join("config/database.yml")).unwrap(),
            "test: {}"
        );
        assert_eq!(sh(wt_path, &["status", "--porcelain"]), "");
        // Removed and re-added: prepared again.
        std::fs::remove_dir_all(wt_path).unwrap();
        let again = reuse_worktree(&repo, "7", &root).unwrap();
        assert_eq!(again, wt);
        assert!(wt_path.join("config/database.yml").is_file());
        // No branch: nothing to reuse.
        assert!(reuse_worktree(&repo, "8", &root).is_err());
    }

    #[test]
    fn rails_keys_are_copied_only_when_gitignored() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let local = Path::new(&repo);
        sh(local, &["checkout", "-q", "main"]);
        std::fs::write(
            local.join(".gitignore"),
            "/config/master.key\n/config/credentials/development.key\n/config/credentials/production.key\n",
        )
        .unwrap();
        sh(local, &["add", ".gitignore"]);
        sh(local, &["commit", "-qm", "ignore keys"]);
        sh(local, &["push", "-q", "origin", "main"]);
        std::fs::create_dir_all(local.join("config/credentials")).unwrap();
        for (rel, body) in [
            ("config/master.key", "m"),
            ("config/credentials/development.key", "d"),
            // Not gitignored: never copied, so it can't be committed by accident.
            ("config/credentials/test.key", "t"),
            // Gitignored, but production secrets have no place in a worktree.
            ("config/credentials/production.key", "p"),
        ] {
            std::fs::write(local.join(rel), body).unwrap();
        }
        let root = d.path().join("wt").display().to_string();
        let wt = new_worktree(&repo, "main", "7", &root, None).unwrap();
        let read = |rel: &str| std::fs::read_to_string(Path::new(&wt).join(rel)).ok();
        assert_eq!(read("config/master.key").as_deref(), Some("m"));
        assert_eq!(
            read("config/credentials/development.key").as_deref(),
            Some("d")
        );
        assert_eq!(read("config/credentials/test.key"), None);
        assert_eq!(read("config/credentials/production.key"), None);
        assert_eq!(sh(Path::new(&wt), &["status", "--porcelain"]), "");
    }

    #[test]
    fn worktreeinclude_entries_are_copied_into_new_worktrees() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let local = Path::new(&repo);
        sh(local, &["checkout", "-q", "main"]);
        std::fs::write(local.join(".gitignore"), "/.env\n/.worktreeinclude\n").unwrap();
        sh(local, &["add", ".gitignore"]);
        sh(local, &["commit", "-qm", "ignore env"]);
        sh(local, &["push", "-q", "origin", "main"]);
        std::fs::write(local.join(".worktreeinclude"), ".env\n").unwrap();
        std::fs::write(local.join(".env"), "TOKEN=x\n").unwrap();
        let root = d.path().join("wt").display().to_string();
        let wt = new_worktree(&repo, "main", "8", &root, None).unwrap();
        assert_eq!(
            std::fs::read_to_string(Path::new(&wt).join(".env")).unwrap(),
            "TOKEN=x\n"
        );
        assert_eq!(sh(Path::new(&wt), &["status", "--porcelain"]), "");
    }

    #[test]
    fn a_worktree_left_on_the_merge_base_is_put_back_before_it_is_reused() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        let wt = new_worktree(&repo, "main", "7", &root, None).unwrap();
        let w = Path::new(&wt);
        let branch = sh(w, &["symbolic-ref", "--short", "HEAD"]);
        std::fs::write(w.join("fix.txt"), "fix").unwrap();
        sh(w, &["add", "fix.txt"]);
        sh(w, &["commit", "-qm", "fix"]);
        let sha = sh(w, &["rev-parse", "HEAD"]);
        let guard = crate::ui_check::BaseCheckout::switch(w, "main", true).unwrap();
        std::mem::forget(guard);
        assert_ne!(sh(w, &["rev-parse", "HEAD"]), sha);
        let again = new_worktree(&repo, "main", "7", &root, None).unwrap();
        assert_eq!(again, wt);
        assert_eq!(sh(w, &["symbolic-ref", "--short", "HEAD"]), branch);
        assert_eq!(sh(w, &["rev-parse", "HEAD"]), sha);
        let guard = crate::ui_check::BaseCheckout::switch(w, "main", true).unwrap();
        std::mem::forget(guard);
        reuse_worktree(&repo, "7", &root).unwrap();
        assert_eq!(sh(w, &["rev-parse", "HEAD"]), sha);
    }

    /// `clone_on_feature` plus an MR source branch `fix/mr-src` pushed to origin
    /// with one extra commit (`mr.txt`). Returns the repo path.
    fn repo_with_mr_branch(d: &Path) -> String {
        let repo = clone_on_feature(d);
        let local = Path::new(&repo);
        sh(local, &["checkout", "-q", "-b", "fix/mr-src", "main"]);
        std::fs::write(local.join("mr.txt"), "1").unwrap();
        sh(local, &["add", "mr.txt"]);
        sh(local, &["commit", "-qm", "mr"]);
        sh(local, &["push", "-q", "origin", "fix/mr-src"]);
        sh(local, &["checkout", "-q", "feature-x"]);
        repo
    }

    #[test]
    fn mr_path_is_repo_name_mr_iid() {
        assert_eq!(
            mr_worktree_path("/src/kurrant.web", "42", "/wt"),
            "/wt/kurrant.web-mr-42"
        );
    }

    #[test]
    fn creates_a_worktree_on_the_source_branch() {
        let d = tempfile::tempdir().unwrap();
        let repo = repo_with_mr_branch(d.path());
        let root = d.path().join("wt").display().to_string();
        let wt = new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap();
        assert_eq!(wt, mr_worktree_path(&repo, "9", &root));
        assert_eq!(head(&wt), "loop/mr-9");
        assert!(Path::new(&wt).join("mr.txt").is_file());
        assert_eq!(
            sh(
                Path::new(&wt),
                &["rev-parse", "--abbrev-ref", "@{upstream}"]
            ),
            "origin/fix/mr-src"
        );
    }

    #[test]
    fn reuses_a_clean_worktree_and_fast_forwards() {
        let d = tempfile::tempdir().unwrap();
        let repo = repo_with_mr_branch(d.path());
        let local = Path::new(&repo);
        let root = d.path().join("wt").display().to_string();
        let wt = new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap();
        // The author pushes another commit to the source branch.
        sh(local, &["checkout", "-q", "fix/mr-src"]);
        std::fs::write(local.join("more.txt"), "2").unwrap();
        sh(local, &["add", "more.txt"]);
        sh(local, &["commit", "-qm", "more"]);
        sh(local, &["push", "-q", "origin", "fix/mr-src"]);
        sh(local, &["checkout", "-q", "feature-x"]);
        let again = new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap();
        assert_eq!(again, wt);
        assert!(Path::new(&wt).join("more.txt").is_file());
        // Directory deleted by hand: re-added on the same branch.
        std::fs::remove_dir_all(&wt).unwrap();
        let third = new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap();
        assert_eq!(head(&third), "loop/mr-9");
        assert!(Path::new(&third).join("more.txt").is_file());
    }

    #[test]
    fn refuses_a_dirty_worktree() {
        let d = tempfile::tempdir().unwrap();
        let repo = repo_with_mr_branch(d.path());
        let root = d.path().join("wt").display().to_string();
        let wt = new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap();
        std::fs::write(Path::new(&wt).join("mr.txt"), "edited").unwrap();
        std::fs::write(Path::new(&wt).join("new.txt"), "n").unwrap();
        let err = new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap_err();
        assert!(err.message.contains("uncommitted"), "{}", err.message);
        // Nothing was reset or discarded.
        assert_eq!(
            std::fs::read_to_string(Path::new(&wt).join("mr.txt")).unwrap(),
            "edited"
        );
        assert!(Path::new(&wt).join("new.txt").is_file());
    }

    #[test]
    fn copies_the_untracked_config_files() {
        let d = tempfile::tempdir().unwrap();
        let repo = repo_with_mr_branch(d.path());
        let local = Path::new(&repo);
        // Like a Rails app: config/ is tracked, the two files are gitignored.
        sh(local, &["checkout", "-q", "fix/mr-src"]);
        std::fs::create_dir_all(local.join("config")).unwrap();
        std::fs::write(local.join("config/application.rb"), "app").unwrap();
        std::fs::write(
            local.join(".gitignore"),
            "/.ruby-version\n/config/database.yml\n",
        )
        .unwrap();
        sh(local, &["add", ".gitignore", "config/application.rb"]);
        sh(local, &["commit", "-qm", "rails"]);
        sh(local, &["push", "-q", "origin", "fix/mr-src"]);
        sh(local, &["checkout", "-q", "feature-x"]);
        std::fs::create_dir_all(local.join("config")).unwrap();
        std::fs::write(local.join(".ruby-version"), "3.3.0").unwrap();
        std::fs::write(local.join("config/database.yml"), "test: {}").unwrap();
        let root = d.path().join("wt").display().to_string();
        let wt = new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap();
        assert_eq!(
            std::fs::read_to_string(Path::new(&wt).join(".ruby-version")).unwrap(),
            "3.3.0"
        );
        assert_eq!(
            std::fs::read_to_string(Path::new(&wt).join("config/database.yml")).unwrap(),
            "test: {}"
        );
        assert_eq!(sh(Path::new(&wt), &["status", "--porcelain"]), "");
    }

    #[test]
    fn tracked_config_files_are_not_overwritten_but_untracked_ones_are_copied() {
        let d = tempfile::tempdir().unwrap();
        let repo = repo_with_mr_branch(d.path());
        let local = Path::new(&repo);
        // The MR branch tracks .ruby-version; database.yml stays untracked.
        sh(local, &["checkout", "-q", "fix/mr-src"]);
        std::fs::create_dir_all(local.join("config")).unwrap();
        std::fs::write(local.join("config/application.rb"), "app").unwrap();
        std::fs::write(local.join(".ruby-version"), "3.2.0").unwrap();
        std::fs::write(local.join(".gitignore"), "/config/database.yml\n").unwrap();
        sh(
            local,
            &[
                "add",
                ".gitignore",
                ".ruby-version",
                "config/application.rb",
            ],
        );
        sh(local, &["commit", "-qm", "track ruby-version"]);
        sh(local, &["push", "-q", "origin", "fix/mr-src"]);
        sh(local, &["checkout", "-q", "feature-x"]);
        // The checkout's own copies differ from the tracked content.
        std::fs::create_dir_all(local.join("config")).unwrap();
        std::fs::write(local.join(".ruby-version"), "3.3.0").unwrap();
        std::fs::write(local.join("config/database.yml"), "test: {}").unwrap();
        let root = d.path().join("wt").display().to_string();
        let wt = new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap();
        let w = Path::new(&wt);
        assert_eq!(
            std::fs::read_to_string(w.join(".ruby-version")).unwrap(),
            "3.2.0"
        );
        assert_eq!(
            std::fs::read_to_string(w.join("config/database.yml")).unwrap(),
            "test: {}"
        );
        assert_eq!(sh(w, &["status", "--porcelain"]), "");
        // Reuse still works: the worktree stayed clean.
        new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap();
        assert_eq!(sh(w, &["status", "--porcelain"]), "");
    }

    #[test]
    fn refuses_a_diverged_remote_and_keeps_the_local_commit() {
        let d = tempfile::tempdir().unwrap();
        let repo = repo_with_mr_branch(d.path());
        let local = Path::new(&repo);
        let root = d.path().join("wt").display().to_string();
        let wt = new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap();
        let w = Path::new(&wt);
        std::fs::write(w.join("mine.txt"), "m").unwrap();
        sh(w, &["add", "mine.txt"]);
        sh(w, &["commit", "-qm", "unpushed"]);
        let mine = sh(w, &["rev-parse", "HEAD"]);
        // The author force-pushes a different history to the source branch.
        sh(local, &["checkout", "-q", "fix/mr-src"]);
        sh(local, &["reset", "-q", "--hard", "main"]);
        std::fs::write(local.join("other.txt"), "o").unwrap();
        sh(local, &["add", "other.txt"]);
        sh(local, &["commit", "-qm", "rewritten"]);
        sh(local, &["push", "-q", "--force", "origin", "fix/mr-src"]);
        sh(local, &["checkout", "-q", "feature-x"]);
        let err = new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap_err();
        assert!(err.message.contains("fast-forward"), "{}", err.message);
        assert_eq!(sh(w, &["rev-parse", "HEAD"]), mine);
        assert!(w.join("mine.txt").is_file());
        assert!(!w.join("other.txt").exists());
    }

    #[test]
    fn remove_deletes_it() {
        let d = tempfile::tempdir().unwrap();
        let repo = repo_with_mr_branch(d.path());
        let root = d.path().join("wt").display().to_string();
        let wt = new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap();
        remove_mr_worktree(&repo, "9", &root).unwrap();
        assert!(!Path::new(&wt).exists());
        assert!(!branches(&repo).contains("loop/mr-9"));
        // Removing again is fine.
        remove_mr_worktree(&repo, "9", &root).unwrap();
    }

    #[test]
    fn mr_branches_are_listed_apart_from_issue_branches() {
        let d = tempfile::tempdir().unwrap();
        let repo = repo_with_mr_branch(d.path());
        let root = d.path().join("wt").display().to_string();
        let wt9 = new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap();
        std::fs::write(Path::new(&wt9).join("wip.txt"), "x").unwrap();
        sh(Path::new(&repo), &["branch", "loop/mr-12"]);
        sh(Path::new(&repo), &["branch", "loop/mr-x"]);
        new_worktree(&repo, "main", "3", &root, None).unwrap();
        let list = list_mr_branches(&repo).unwrap();
        let iids: Vec<_> = list.iter().map(|b| b.iid.as_str()).collect();
        assert_eq!(iids, ["9", "12"]);
        let canon = |p: &str| std::fs::canonicalize(p).unwrap();
        assert_eq!(list[0].branch, "loop/mr-9");
        assert_eq!(canon(list[0].worktree.as_deref().unwrap()), canon(&wt9));
        assert!(list[0].dirty);
        assert_eq!(list[1].worktree, None);
        let issues: Vec<_> = list_issue_branches(&repo)
            .unwrap()
            .into_iter()
            .map(|b| b.iid)
            .collect();
        assert_eq!(issues, ["3"]);
    }

    #[test]
    fn removing_an_mr_branch_takes_its_worktree_and_uncommitted_work() {
        let d = tempfile::tempdir().unwrap();
        let repo = repo_with_mr_branch(d.path());
        let root = d.path().join("wt").display().to_string();
        let wt = new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap();
        std::fs::write(Path::new(&wt).join("wip.txt"), "x").unwrap();
        assert_eq!(remove_mr_branch(&repo, "9").unwrap(), "loop/mr-9");
        assert!(!Path::new(&wt).exists());
        assert!(!branches(&repo).contains("loop/mr-9"));
        let err = remove_mr_branch(&repo, "9").unwrap_err();
        assert!(err.message.contains("!9"), "{}", err.message);
    }

    #[test]
    fn finished_mr_branches_are_swept_but_dirty_ones_kept() {
        let d = tempfile::tempdir().unwrap();
        let repo = repo_with_mr_branch(d.path());
        let root = d.path().join("wt").display().to_string();
        let wt9 = new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap();
        let wt10 = new_mr_worktree(&repo, "10", "fix/mr-src", &root).unwrap();
        let wt11 = new_mr_worktree(&repo, "11", "fix/mr-src", &root).unwrap();
        std::fs::write(Path::new(&wt11).join("wip.txt"), "x").unwrap();
        let wt3 = new_worktree(&repo, "main", "3", &root, None).unwrap();
        let mut asked = Vec::new();
        let sweep = sweep_finished_mr_branches(&repo, &mut |iid| {
            asked.push(iid.to_string());
            iid != "10"
        })
        .unwrap();
        asked.sort_by_key(|n| n.parse::<u64>().unwrap());
        assert_eq!(asked, ["9", "10", "11"]);
        assert_eq!(sweep.removed, ["loop/mr-9"]);
        assert_eq!(sweep.skipped.len(), 1);
        assert!(
            sweep.skipped[0].1.contains("uncommitted"),
            "{:?}",
            sweep.skipped
        );
        assert!(!Path::new(&wt9).exists());
        assert!(Path::new(&wt10).exists() && Path::new(&wt11).exists() && Path::new(&wt3).exists());
    }

    #[test]
    fn remove_refuses_a_dirty_worktree() {
        let d = tempfile::tempdir().unwrap();
        let repo = repo_with_mr_branch(d.path());
        let root = d.path().join("wt").display().to_string();
        let wt = new_mr_worktree(&repo, "9", "fix/mr-src", &root).unwrap();
        std::fs::write(Path::new(&wt).join("new.txt"), "n").unwrap();
        assert!(remove_mr_worktree(&repo, "9", &root).is_err());
        assert!(Path::new(&wt).join("new.txt").is_file());
    }

    #[test]
    fn untrusted_branch_and_iid_are_refused_before_any_git_call() {
        let d = tempfile::tempdir().unwrap();
        let repo = repo_with_mr_branch(d.path());
        let root = d.path().join("wt").display().to_string();
        let marker = d.path().join("pwned");
        for bad in [
            "",
            "-x",
            &format!("--upload-pack=touch {}", marker.display()),
            "a..b",
            "a b",
            "a\tb",
            "a\nb",
            "refs/heads/x",
            "refs/../x",
            "a:b",
            "a~1",
            "a^",
            "a?",
            "a*",
            "a[",
            "a\\b",
            "a@{u}",
            "x.lock",
            "/x",
            "x/",
            "a//b",
            "@",
            "x\u{7f}",
        ] {
            let err = new_mr_worktree(&repo, "9", bad, &root).unwrap_err();
            assert!(
                err.message.contains("refusing source branch"),
                "{bad:?}: {}",
                err.message
            );
        }
        // Validation fired before git: origin was never contacted.
        assert!(!marker.exists());
        assert!(!Path::new(&repo).join(".git/FETCH_HEAD").exists());
        for bad in ["", "-1", "1; rm", "1/../2", "a", "1 2", "../1"] {
            for err in [
                new_mr_worktree(&repo, bad, "fix/mr-src", &root).unwrap_err(),
                remove_mr_worktree(&repo, bad, &root).unwrap_err(),
            ] {
                assert!(
                    err.message.contains("not a merge request number"),
                    "{bad:?}: {}",
                    err.message
                );
            }
        }
        assert!(!Path::new(&root).exists(), "nothing was created");
    }

    #[test]
    fn a_finished_branch_checked_out_in_place_is_left_alone() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        prepare_in_place(&repo, "main", "7", None).unwrap();
        let sweep = sweep_finished_issue_branches(&repo, &mut |_, _| true).unwrap();
        assert!(sweep.removed.is_empty());
        assert!(
            sweep.skipped[0].1.contains("checked out"),
            "{:?}",
            sweep.skipped
        );
        assert_eq!(head(&repo), "feature#7");
    }

    #[test]
    fn issue_branches_are_listed_with_their_worktree_and_state() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        let wt3 = new_worktree(&repo, "main", "3", &root, None).unwrap();
        let wt4 = new_worktree(&repo, "main", "4", &root, None).unwrap();
        std::fs::write(Path::new(&wt4).join("wip.txt"), "x").unwrap();
        sh(Path::new(&repo), &["branch", "loop/issue-6"]);
        sh(Path::new(&repo), &["branch", "loop/other"]);
        let list = list_issue_branches(&repo).unwrap();
        let iids: Vec<_> = list.iter().map(|b| b.iid.as_str()).collect();
        assert_eq!(iids, ["3", "4", "6"]);
        let canon = |p: &str| std::fs::canonicalize(p).unwrap();
        assert_eq!(list[0].branch, "feature#3");
        assert_eq!(canon(list[0].worktree.as_deref().unwrap()), canon(&wt3));
        assert!(!list[0].dirty && !list[0].in_checkout);
        assert!(list[1].dirty);
        assert_eq!(list[2].worktree, None);
        assert!(!list[2].dirty);
        assert!(list.iter().all(|b| !b.last_commit.is_empty()));
    }

    #[test]
    fn removing_an_issue_branch_takes_its_worktree_and_uncommitted_work() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        let wt5 = new_worktree(&repo, "main", "5", &root, None).unwrap();
        std::fs::write(Path::new(&wt5).join("wip.txt"), "x").unwrap();
        sh(Path::new(&repo), &["branch", "loop/issue-6"]);
        remove_issue_branch(&repo, "5").unwrap();
        assert!(!Path::new(&wt5).exists());
        remove_issue_branch(&repo, "6").unwrap();
        assert_eq!(branches(&repo), "");
        let err = remove_issue_branch(&repo, "9").unwrap_err();
        assert!(err.message.contains("issue #9"), "{}", err.message);
        let err = remove_issue_branch(&repo, "../main").unwrap_err();
        assert!(err.message.contains("issue number"), "{}", err.message);
    }

    #[test]
    fn an_issue_branch_checked_out_in_place_is_listed_but_not_removed() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        prepare_in_place(&repo, "main", "7", None).unwrap();
        let list = list_issue_branches(&repo).unwrap();
        assert!(list[0].in_checkout, "{list:?}");
        let err = remove_issue_branch(&repo, "7").unwrap_err();
        assert!(err.message.contains("checked out"), "{}", err.message);
        assert_eq!(head(&repo), "feature#7");
    }

    fn link_claim(branch: &str, home: &str, iid: &str) -> crate::linked_branches::Claim {
        crate::linked_branches::Claim {
            branch: branch.into(),
            home: home.into(),
            iid: iid.into(),
        }
    }

    #[test]
    fn own_issue_lookups_skip_a_branch_claimed_by_a_link() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        sh(Path::new(&repo), &["branch", "feature#123-other-thing"]);
        sh(
            Path::new(&repo),
            &["branch", "feature#123-add-listing-feed"],
        );
        crate::linked_branches::record(
            &repo,
            &link_claim("feature#123-add-listing-feed", "kurrant.web", "123"),
        )
        .unwrap();
        assert_eq!(
            find_issue_branch(&repo, "123").unwrap().as_deref(),
            Some("feature#123-other-thing")
        );
        let listed: Vec<_> = list_issue_branches(&repo)
            .unwrap()
            .into_iter()
            .filter(|b| b.iid == "123")
            .map(|b| b.branch)
            .collect();
        assert_eq!(listed, ["feature#123-other-thing"]);
        let mut asked = Vec::new();
        let sweep = sweep_finished_issue_branches(&repo, &mut |iid, branch| {
            asked.push((iid.to_string(), branch.to_string()));
            true
        })
        .unwrap();
        assert_eq!(sweep.removed, ["feature#123-other-thing"]);
        assert_eq!(
            asked,
            [("123".to_string(), "feature#123-other-thing".to_string())]
        );
        assert!(branches(&repo).contains("feature#123-add-listing-feed"));
        sh(
            Path::new(&repo),
            &["push", "-q", "origin", "feature#123-add-listing-feed"],
        );
        assert_eq!(remote_issue_branch(&repo, "123").unwrap(), None);
    }

    #[test]
    fn a_branch_claimed_while_the_sweep_asks_about_it_is_kept() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        sh(
            Path::new(&repo),
            &["branch", "feature#123-add-listing-feed"],
        );
        let sweep = sweep_finished_issue_branches(&repo, &mut |_, branch| {
            crate::linked_branches::record(&repo, &link_claim(branch, "kurrant.web", "123"))
                .unwrap();
            true
        })
        .unwrap();
        assert!(sweep.removed.is_empty(), "{:?}", sweep.removed);
        assert!(branches(&repo).contains("feature#123-add-listing-feed"));
    }

    #[test]
    fn a_new_own_branch_steps_around_a_claimed_name() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        crate::linked_branches::record(
            &repo,
            &link_claim("feature#7-add-listing-feed", "kurrant.web", "7"),
        )
        .unwrap();
        let seed = BranchSeed {
            title: "Add listing feed".into(),
            labels: vec![],
        };
        let wt = new_worktree(&repo, "main", "7", &root, Some(&seed)).unwrap();
        assert_eq!(head(&wt), "feature#7-add-listing-feed-2");
        crate::linked_branches::record(&repo, &link_claim("feature#8", "h", "8")).unwrap();
        let wt8 = new_worktree(&repo, "main", "8", &root, None).unwrap();
        assert_eq!(head(&wt8), "feature#8-2");
    }

    #[test]
    fn a_corrupt_claim_file_stops_own_issue_lookups() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        std::fs::write(
            crate::linked_branches::claims_path(&repo).unwrap(),
            "{not json",
        )
        .unwrap();
        let e = find_issue_branch(&repo, "1").unwrap_err();
        assert!(e.message.contains("linked branch claims"), "{}", e.message);
        assert!(sweep_finished_issue_branches(&repo, &mut |_, _| true).is_err());
    }

    fn feed_claim() -> crate::linked_branches::Claim {
        link_claim("feature#123-add-listing-feed", "kurrant.web", "123")
    }

    #[test]
    fn a_claimed_branch_gets_its_own_worktree_beside_the_repos_own_issue() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        sh(Path::new(&repo), &["branch", "feature#123-other-thing"]);
        let c = feed_claim();
        claim_linked_branch(&repo, &c).unwrap();
        let (wt, branch) = new_linked_worktree(&repo, "main", "kurrant.web", "123", &root).unwrap();
        assert_eq!(branch, c.branch);
        assert_eq!(head(&wt), c.branch);
        assert_eq!(wt, format!("{root}/local-kurrant.web-issue-123"));
        let own = new_worktree(&repo, "main", "123", &root, None).unwrap();
        assert_eq!(own, format!("{root}/local-issue-123"));
        assert_eq!(head(&own), "feature#123-other-thing");
    }

    #[test]
    fn an_unclaimed_local_or_remote_branch_of_the_same_name_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let c = feed_claim();
        sh(Path::new(&repo), &["branch", &c.branch]);
        let tip = sh(Path::new(&repo), &["rev-parse", &c.branch]);
        let e = claim_linked_branch(&repo, &c).unwrap_err();
        assert_eq!(e.code, BRANCH_EXISTS_CODE);
        assert!(e.message.starts_with("branch_exists:"), "{}", e.message);
        assert!(crate::linked_branches::claims(&repo).unwrap().is_empty());
        assert_eq!(sh(Path::new(&repo), &["rev-parse", &c.branch]), tip);

        let d2 = tempfile::tempdir().unwrap();
        let repo2 = clone_on_feature(d2.path());
        let origin = sh(Path::new(&repo2), &["remote", "get-url", "origin"]);
        let other = d2.path().join("other");
        sh(
            d2.path(),
            &[
                "clone",
                "-q",
                "-b",
                "main",
                &origin,
                &other.display().to_string(),
            ],
        );
        sh(
            &other,
            &["push", "-q", "origin", &format!("main:{}", c.branch)],
        );
        let e = claim_linked_branch(&repo2, &c).unwrap_err();
        assert_eq!(e.code, BRANCH_EXISTS_CODE);
        assert!(crate::linked_branches::claims(&repo2).unwrap().is_empty());
    }

    #[test]
    fn re_running_the_same_link_reuses_its_branch() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        let c = feed_claim();
        claim_linked_branch(&repo, &c).unwrap();
        let (wt, _) = new_linked_worktree(&repo, "main", "kurrant.web", "123", &root).unwrap();
        std::fs::write(Path::new(&wt).join("feed.txt"), "x").unwrap();
        sh(Path::new(&wt), &["add", "feed.txt"]);
        sh(Path::new(&wt), &["commit", "-qm", "feed"]);
        let commit = sh(Path::new(&wt), &["rev-parse", "HEAD"]);
        sh(Path::new(&repo), &["push", "-q", "origin", &c.branch]);
        claim_linked_branch(&repo, &c).unwrap();
        let (again, _) = new_linked_worktree(&repo, "main", "kurrant.web", "123", &root).unwrap();
        assert_eq!(again, wt);
        assert!(sh(
            Path::new(&wt),
            &["merge-base", "--is-ancestor", &commit, "HEAD"]
        )
        .is_empty());
    }

    #[test]
    fn a_linked_branch_only_on_origin_is_checked_out_from_origin() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        let c = feed_claim();
        claim_linked_branch(&repo, &c).unwrap();
        let (wt, _) = new_linked_worktree(&repo, "main", "kurrant.web", "123", &root).unwrap();
        std::fs::write(Path::new(&wt).join("feed.txt"), "x").unwrap();
        sh(Path::new(&wt), &["add", "feed.txt"]);
        sh(Path::new(&wt), &["commit", "-qm", "feed"]);
        let commit = sh(Path::new(&wt), &["rev-parse", "HEAD"]);
        sh(Path::new(&repo), &["push", "-q", "origin", &c.branch]);
        sh(Path::new(&repo), &["worktree", "remove", "--force", &wt]);
        sh(Path::new(&repo), &["branch", "-D", &c.branch]);
        let (wt, _) = new_linked_worktree(&repo, "main", "kurrant.web", "123", &root).unwrap();
        assert_eq!(sh(Path::new(&wt), &["rev-parse", "HEAD"]), commit);
    }

    #[test]
    fn a_finished_linked_branch_is_removed_and_released_only_when_clean() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        let c = feed_claim();
        claim_linked_branch(&repo, &c).unwrap();
        let (wt, _) = new_linked_worktree(&repo, "main", "kurrant.web", "123", &root).unwrap();
        std::fs::write(Path::new(&wt).join("wip.txt"), "x").unwrap();
        let kept = remove_linked_branch(&repo, &c).unwrap();
        assert!(
            kept.removed.is_empty() && kept.skipped.len() == 1,
            "{kept:?}"
        );
        assert!(Path::new(&wt).is_dir());
        assert_eq!(
            crate::linked_branches::claims(&repo).unwrap(),
            vec![c.clone()]
        );

        std::fs::remove_file(Path::new(&wt).join("wip.txt")).unwrap();
        let done = remove_linked_branch(&repo, &c).unwrap();
        assert_eq!(done.removed, vec![c.branch.clone()]);
        assert!(!Path::new(&wt).exists());
        assert!(sh(Path::new(&repo), &["branch", "--list", &c.branch]).is_empty());
        assert!(crate::linked_branches::claims(&repo).unwrap().is_empty());
    }

    #[test]
    fn a_branch_claimed_by_another_link_is_not_removed() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let c = feed_claim();
        claim_linked_branch(&repo, &c).unwrap();
        sh(Path::new(&repo), &["branch", &c.branch]);
        let other = crate::linked_branches::Claim {
            iid: "999".into(),
            ..c.clone()
        };
        let kept = remove_linked_branch(&repo, &other).unwrap();
        assert!(
            kept.removed.is_empty() && kept.skipped.len() == 1,
            "{kept:?}"
        );
        assert!(!sh(Path::new(&repo), &["branch", "--list", &c.branch]).is_empty());
        assert_eq!(crate::linked_branches::claims(&repo).unwrap(), vec![c]);
    }

    #[test]
    fn linked_worktree_paths_are_one_segment() {
        assert_eq!(
            linked_worktree_path("/r/app", "vacuum/http scraper", "5", "/wt"),
            "/wt/app-vacuum-http-scraper-issue-5"
        );
    }

    #[test]
    fn new_linked_worktree_without_a_claim_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        let e = new_linked_worktree(&repo, "main", "kurrant.web", "9", &root).unwrap_err();
        assert!(
            e.message.contains("no claimed branch for kurrant.web#9"),
            "{}",
            e.message
        );
    }

    #[test]
    fn a_new_branch_is_named_from_the_seed_and_an_existing_one_is_reused() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        let seed = BranchSeed {
            title: "Dashboard scrollbar".into(),
            labels: vec!["Bug".into()],
        };
        let wt = new_worktree(&repo, "main", "1303", &root, Some(&seed)).unwrap();
        assert_eq!(head(&wt), "bug#1303-dashboard-scrollbar");
        // A later title or label edit never renames the branch.
        let edited = BranchSeed {
            title: "Something else".into(),
            labels: vec![],
        };
        new_worktree(&repo, "main", "1303", &root, Some(&edited)).unwrap();
        assert_eq!(head(&wt), "bug#1303-dashboard-scrollbar");
        assert_eq!(
            find_issue_branch(&repo, "1303").unwrap().as_deref(),
            Some("bug#1303-dashboard-scrollbar")
        );
        // No seed: the type defaults to feature and there is no slug.
        let wt2 = new_worktree(&repo, "main", "1412", &root, None).unwrap();
        assert_eq!(head(&wt2), "feature#1412");
        // A legacy branch is reused as is.
        sh(Path::new(&repo), &["branch", "loop/issue-9"]);
        let wt9 = new_worktree(&repo, "main", "9", &root, Some(&seed)).unwrap();
        assert_eq!(head(&wt9), "loop/issue-9");
        assert_eq!(find_issue_branch(&repo, "8").unwrap(), None);
        assert!(find_issue_branch(&repo, "x").is_err());
    }

    #[test]
    fn the_pushed_issue_branch_is_found_on_origin() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        let seed = BranchSeed {
            title: "Org website liveness".into(),
            labels: vec![],
        };
        new_worktree(&repo, "main", "1412", &root, Some(&seed)).unwrap();
        assert_eq!(remote_issue_branch(&repo, "1412").unwrap(), None);
        sh(
            Path::new(&repo),
            &["push", "-q", "origin", "feature#1412-org-website-liveness"],
        );
        assert_eq!(
            remote_issue_branch(&repo, "1412").unwrap().as_deref(),
            Some("feature#1412-org-website-liveness")
        );
        assert_eq!(remote_issue_branch(&repo, "141").unwrap(), None);
    }

    /// A repo with one committed submodule at `sub`, whose source is `<dir>/lib`.
    fn repo_with_submodule(dir: &Path) -> String {
        let run = |cwd: &Path, args: &[&str]| {
            let out = Command::new("git")
                .arg("-C")
                .arg(cwd)
                .args(["-c", "protocol.file.allow=always"])
                .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "{args:?}: {out:?}");
        };
        let lib = dir.join("lib");
        let main = dir.join("main");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::create_dir_all(&main).unwrap();
        run(&lib, &["init", "-q"]);
        std::fs::write(lib.join("f"), "x").unwrap();
        run(&lib, &["add", "f"]);
        run(&lib, &["commit", "-q", "-m", "lib"]);
        run(&main, &["init", "-q"]);
        run(
            &main,
            &["submodule", "add", "-q", &lib.display().to_string(), "sub"],
        );
        run(&main, &["commit", "-q", "-m", "add sub"]);
        main.display().to_string()
    }

    fn deinit(main: &str) {
        assert!(Command::new("git")
            .args(["-C", main, "submodule", "deinit", "-f", "sub"])
            .output()
            .unwrap()
            .status
            .success());
    }

    #[test]
    fn uninitialised_submodules_lists_dash_entries() {
        let d = tempfile::tempdir().unwrap();
        let main = repo_with_submodule(d.path());
        assert_eq!(
            uninitialised_submodules(&main).unwrap(),
            Vec::<String>::new()
        );
        deinit(&main);
        assert_eq!(uninitialised_submodules(&main).unwrap(), vec!["sub"]);
    }

    #[test]
    fn new_worktree_fails_when_a_submodule_stays_empty() {
        let d = tempfile::tempdir().unwrap();
        let main = repo_with_submodule(d.path());
        deinit(&main);
        // Neither the source nor the cached clone is left, so the update
        // cannot populate the submodule.
        std::fs::remove_dir_all(d.path().join("lib")).unwrap();
        std::fs::remove_dir_all(d.path().join("main/.git/modules")).unwrap();
        let err = ensure_submodules(&main).unwrap_err();
        assert!(
            err.message.contains("submodules not initialised: sub"),
            "{}",
            err.message
        );
        // Why the update could not populate it.
        assert!(
            err.message.contains("git submodule update"),
            "{}",
            err.message
        );
        assert!(err.message.contains("fatal:"), "{}", err.message);
    }
    #[test]
    fn orchestration_worktrees_are_created_reused_reset_and_removed() {
        let d = tempfile::tempdir().unwrap();
        let repo = clone_on_feature(d.path());
        let root = d.path().join("wt").display().to_string();
        assert_eq!(
            orch_worktree_path("/src/app", "/wt/", "20261220-141503-a3f9"),
            "/wt/app-orch-20261220-141503-a3f9"
        );
        let base = fetch_orch_base(&repo, "main").unwrap();
        assert_eq!(base.len(), 40);

        let integ = new_orch_worktree(&repo, &root, "id1", "loopx/orch-id1", &base).unwrap();
        assert_eq!(head(&integ), "loopx/orch-id1");
        std::fs::write(Path::new(&integ).join("b.txt"), "2").unwrap();
        sh(Path::new(&integ), &["add", "."]);
        sh(Path::new(&integ), &["commit", "-qm", "integrated"]);

        let w = new_orch_worktree(
            &repo,
            &root,
            "id1-api",
            "loopx/orch-id1-api",
            "loopx/orch-id1",
        )
        .unwrap();
        assert!(
            Path::new(&w).join("b.txt").is_file(),
            "a worker starts from the integration branch"
        );
        assert_eq!(
            new_orch_worktree(
                &repo,
                &root,
                "id1-api",
                "loopx/orch-id1-api",
                "loopx/orch-id1"
            )
            .unwrap(),
            w,
            "reused on resume"
        );
        assert!(new_orch_worktree(&repo, &root, "id1-api", "loopx/orch-other", "main").is_err());

        std::fs::write(Path::new(&w).join("c.txt"), "3").unwrap();
        sh(Path::new(&w), &["add", "."]);
        sh(Path::new(&w), &["commit", "-qm", "work"]);
        std::fs::create_dir_all(Path::new(&w).join(".loopx")).unwrap();
        std::fs::write(Path::new(&w).join("scratch.txt"), "x").unwrap();
        reset_orch_worktree(&w, "loopx/orch-id1").unwrap();
        assert!(!Path::new(&w).join("c.txt").exists());
        assert!(!Path::new(&w).join("scratch.txt").exists());
        assert!(!Path::new(&w).join(".loopx").exists());

        std::fs::write(Path::new(&w).join("a.txt"), "dirty").unwrap();
        assert!(remove_orch_worktree(&repo, &w, "loopx/orch-id1-api", false).is_err());
        remove_orch_worktree(&repo, &w, "loopx/orch-id1-api", true).unwrap();
        assert!(!Path::new(&w).exists());
        assert!(!branches(&repo).contains("loopx/orch-id1-api"));
        assert!(branches(&repo).contains("loopx/orch-id1"));
    }
}
