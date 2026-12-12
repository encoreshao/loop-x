//! Watches the merge request the issue loop opened for an issue, without a
//! model: a merge conflict gets one rebase per target-branch head (pushed only
//! when the project's own checks pass), a merged or closed MR stops the review
//! rounds, and too many review rounds or unreadable MRs end the watch with a
//! Needs you item.

use crate::events::EventFields;
use crate::issue_runner::RunCtx;
use crate::loop_result::VerificationResult;
use crate::mr_feedback::{Branch, GitWorkspace, Workspace};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const EVENT_NEEDS_YOU: &str = "mr_watch.needs_you";
pub const EVENT_REBASED: &str = "mr_watch.rebased";
pub const EVENT_ENDED: &str = "mr_watch.ended";
pub const EVENT_RESUMED: &str = "mr_watch.resumed";
pub const KIND: &str = "mr_watch";
const DETAIL_MAX_CHARS: usize = 1_000;

/// One issue's watch, in `<memory>/<alias>/mr-watch/<issue_iid>.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Watch {
    #[serde(default)]
    pub mr_iid: Option<i64>,
    #[serde(default)]
    pub mr_web_url: String,
    #[serde(default)]
    pub review_wakes: i64,
    #[serde(default)]
    pub conflict_wakes: i64,
    #[serde(default)]
    pub read_failures: i64,
    /// The target-branch head the last conflict rebase was tried against.
    #[serde(default)]
    pub conflict_tried: Option<String>,
    /// `merged` / `closed` while the MR is.
    #[serde(default)]
    pub finished: Option<String>,
    /// Why the watch stopped (`review_limit`, `unreadable`); sticky until resumed.
    #[serde(default)]
    pub stopped: Option<String>,
    /// The open Needs you item (`reason`, `key`, `detail`, `at`, ...); one
    /// with the same key is not raised again.
    #[serde(default)]
    pub needs_you: Option<Value>,
}

fn path_for(alias: &str, issue_iid: i64, repo: Option<&str>, root: Option<&Path>) -> PathBuf {
    root.map(Path::to_path_buf)
        .unwrap_or_else(crate::memory_store::default_memory_root)
        .join(alias)
        .join("mr-watch")
        .join(crate::mr_threads::record_file(issue_iid, repo))
}

impl Watch {
    /// A missing or corrupt file is a fresh watch.
    pub fn load(alias: &str, issue_iid: i64, root: Option<&Path>) -> Watch {
        Self::load_for(alias, issue_iid, None, root)
    }

    /// The watch of one linked repository's merge request (`repo`), or the home one.
    pub fn load_for(alias: &str, issue_iid: i64, repo: Option<&str>, root: Option<&Path>) -> Watch {
        std::fs::read_to_string(path_for(alias, issue_iid, repo, root))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, alias: &str, issue_iid: i64, root: Option<&Path>) -> std::io::Result<()> {
        self.save_for(alias, issue_iid, None, root)
    }

    pub fn save_for(
        &self,
        alias: &str,
        issue_iid: i64,
        repo: Option<&str>,
        root: Option<&Path>,
    ) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::file_lock::write_atomic(&path_for(alias, issue_iid, repo, root), json.as_bytes())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MrView {
    pub iid: i64,
    pub state: String,
    pub has_conflicts: bool,
    pub target_branch: String,
    pub web_url: String,
}

impl MrView {
    /// GitLab's merge request JSON; `detailed_merge_status: conflict` counts
    /// as a conflict too.
    pub fn from_json(mr: &Value) -> Result<MrView, String> {
        let text = |k: &str| mr.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let iid = mr
            .get("iid")
            .and_then(Value::as_i64)
            .ok_or("the merge request has no iid")?;
        Ok(MrView {
            iid,
            state: text("state"),
            has_conflicts: mr.get("has_conflicts").and_then(Value::as_bool) == Some(true)
                || text("detailed_merge_status") == "conflict",
            target_branch: text("target_branch"),
            web_url: text("web_url"),
        })
    }
}

pub trait WatchGitlab {
    fn find_mr(&self, issue_iid: i64) -> Result<Option<i64>, String>;
    fn mr(&self, mr_iid: i64) -> Result<MrView, String>;
}

/// What came of a rebase that got as far as fetching the target branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rebased {
    Pushed,
    Conflicted(Vec<String>),
    ChecksFailed(String),
    NoChecks,
    PushFailed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attempt {
    /// Not tried: `(reason, detail)`.
    Refused(&'static str, String),
    /// The target branch has not moved since the last try.
    AlreadyTried,
    Done {
        target_sha: String,
        result: Rebased,
    },
}

pub trait Rebaser {
    /// Rebases the MR branch onto `origin/<target_branch>` unless its head
    /// is `tried`; pushes only a clean rebase whose checks pass.
    fn attempt(&self, target_branch: &str, tried: Option<&str>) -> Attempt;
}

pub struct WatchDeps {
    pub gitlab: Box<dyn WatchGitlab>,
    pub rebaser: Box<dyn Rebaser>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub review_wakes: i64,
    pub read_failures: i64,
}

impl Limits {
    pub fn of(definition: &crate::loop_definition::LoopDefinition) -> Limits {
        Limits {
            review_wakes: definition.stop_conditions.mr_review_wakes,
            read_failures: definition.stop_conditions.mr_read_failures,
        }
    }
}

/// Whether the issue's review round may run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Proceed,
    Hold,
}

struct Scope<'a> {
    ctx: &'a RunCtx,
    run_id: &'a str,
    alias: &'a str,
    iid: i64,
    /// A linked repository's merge request of the issue, else the home one.
    repo: Option<&'a str>,
}

impl Scope<'_> {
    fn log(&self, text: &str) {
        let repo = self.repo.map(|r| format!(" ({r})")).unwrap_or_default();
        self.ctx.log(&format!(
            "mr watch {} #{}{repo}: {text}",
            self.alias, self.iid
        ));
    }

    fn emit(&self, event_type: &str, data: Value) {
        self.ctx.emit(
            event_type,
            Some(self.run_id),
            EventFields {
                issue_run_id: Some(format!("{}_{}_{}", self.run_id, self.alias, self.iid)),
                project: Some(self.alias.to_string()),
                issue_iid: Some(self.iid),
                data: Some(data),
            },
        );
    }

    fn save(&self, w: &Watch) {
        if let Err(e) = w.save_for(
            self.alias,
            self.iid,
            self.repo,
            self.ctx.memory_root.as_deref(),
        ) {
            self.log(&format!("saving the watch failed: {e}"));
        }
    }

    /// One Needs you item per distinct `key`; raising the same key again is quiet.
    fn needs_you(&self, w: &mut Watch, reason: &str, key: &str, detail: &str, extra: Value) {
        if w.needs_you.as_ref().is_some_and(|n| n["key"] == key) {
            return;
        }
        let detail: String = detail.chars().take(DETAIL_MAX_CHARS).collect();
        let mut data = json!({
            "mr_iid": w.mr_iid,
            "mr_web_url": w.mr_web_url,
            "reason": reason,
            "key": key,
            "detail": detail,
        });
        if let (Some(d), Value::Object(e)) = (data.as_object_mut(), extra) {
            d.extend(e);
        }
        if let Some(repo) = self.repo {
            data["repo"] = json!(repo);
        }
        self.log(&format!("needs you: {reason}"));
        self.emit(EVENT_NEEDS_YOU, data.clone());
        data["at"] = json!(crate::events::fmt_timestamp(chrono::Utc::now()));
        w.needs_you = Some(data);
    }
}

fn short(sha: &str) -> &str {
    &sha[..sha.len().min(12)]
}

/// Checks the issue's merge request before its review round. Never fails:
/// what goes wrong is logged, counted, or raised as Needs you.
pub fn check(
    ctx: &RunCtx,
    run_id: &str,
    alias: &str,
    issue_iid: i64,
    deps: &WatchDeps,
    limits: Limits,
) -> Gate {
    check_for(ctx, run_id, alias, issue_iid, None, deps, limits)
}

/// [`check`] for one linked repository's merge request (`repo`), or the home one.
pub fn check_for(
    ctx: &RunCtx,
    run_id: &str,
    alias: &str,
    issue_iid: i64,
    repo: Option<&str>,
    deps: &WatchDeps,
    limits: Limits,
) -> Gate {
    let s = Scope {
        ctx,
        run_id,
        alias,
        iid: issue_iid,
        repo,
    };
    let mut w = Watch::load_for(alias, issue_iid, repo, ctx.memory_root.as_deref());
    if let Some(why) = &w.stopped {
        s.log(&format!("stopped ({why}); resume it from Needs you"));
        return Gate::Hold;
    }
    let read = deps
        .gitlab
        .find_mr(issue_iid)
        .and_then(|mr| mr.map(|i| deps.gitlab.mr(i)).transpose());
    let mr = match read {
        Ok(Some(mr)) => mr,
        Ok(None) => return Gate::Proceed,
        Err(e) => {
            w.read_failures += 1;
            s.log(&format!(
                "reading the merge request failed ({}/{}): {e}",
                w.read_failures, limits.read_failures
            ));
            if w.read_failures >= limits.read_failures {
                w.stopped = Some("unreadable".into());
                s.needs_you(&mut w, "unreadable", "unreadable", &e, json!({}));
            }
            s.save(&w);
            return Gate::Hold;
        }
    };
    if w.mr_iid != Some(mr.iid) {
        w = Watch {
            mr_iid: Some(mr.iid),
            ..Watch::default()
        };
    }
    w.mr_web_url = mr.web_url.clone();
    w.read_failures = 0;
    let gate = match mr.state.as_str() {
        "merged" | "closed" => {
            if w.finished.as_deref() != Some(mr.state.as_str()) {
                w.finished = Some(mr.state.clone());
                w.needs_you = None;
                s.log(&format!("the merge request was {}", mr.state));
                s.emit(EVENT_ENDED, json!({"mr_iid": mr.iid, "reason": mr.state}));
            }
            Gate::Hold
        }
        "opened" => {
            w.finished = None;
            if mr.has_conflicts {
                conflict(&s, &mut w, deps, &mr);
            }
            Gate::Proceed
        }
        _ => Gate::Proceed,
    };
    s.save(&w);
    gate
}

fn conflict(s: &Scope, w: &mut Watch, deps: &WatchDeps, mr: &MrView) {
    match deps
        .rebaser
        .attempt(&mr.target_branch, w.conflict_tried.as_deref())
    {
        Attempt::AlreadyTried => {}
        Attempt::Refused(reason, detail) => s.needs_you(w, reason, reason, &detail, json!({})),
        Attempt::Done { target_sha, result } => {
            w.conflict_wakes += 1;
            w.conflict_tried = Some(target_sha.clone());
            let key = |reason: &str| format!("{reason}:{}", short(&target_sha));
            let at = json!({"target_branch": mr.target_branch, "target_sha": target_sha});
            match result {
                Rebased::Pushed => {
                    w.needs_you = None;
                    s.log(&format!("rebased onto {} and pushed", mr.target_branch));
                    s.emit(
                        EVENT_REBASED,
                        json!({"mr_iid": mr.iid, "target_branch": mr.target_branch, "target_sha": target_sha}),
                    );
                }
                Rebased::Conflicted(files) => {
                    let mut extra = at;
                    extra["files"] = json!(files);
                    s.needs_you(
                        w,
                        "conflicted",
                        &key("conflicted"),
                        &files.join(", "),
                        extra,
                    );
                }
                Rebased::ChecksFailed(out) => {
                    s.needs_you(w, "checks_failed", &key("checks_failed"), &out, at)
                }
                Rebased::NoChecks => s.needs_you(w, "no_checks", &key("no_checks"), "", at),
                Rebased::PushFailed(out) => {
                    s.needs_you(w, "push_failed", &key("push_failed"), &out, at)
                }
            }
        }
    }
}

/// Counts a review round that did work; the one that reaches the limit
/// ends the watch.
pub fn after_round(ctx: &RunCtx, run_id: &str, alias: &str, issue_iid: i64, limits: Limits) {
    after_round_for(ctx, run_id, alias, issue_iid, None, limits);
}

/// [`after_round`] for one linked repository's merge request (`repo`), or the home one.
pub fn after_round_for(
    ctx: &RunCtx,
    run_id: &str,
    alias: &str,
    issue_iid: i64,
    repo: Option<&str>,
    limits: Limits,
) {
    let s = Scope {
        ctx,
        run_id,
        alias,
        iid: issue_iid,
        repo,
    };
    let mut w = Watch::load_for(alias, issue_iid, repo, ctx.memory_root.as_deref());
    w.review_wakes += 1;
    if w.review_wakes >= limits.review_wakes && w.stopped.is_none() {
        w.stopped = Some("review_limit".into());
        let detail = format!("{} review rounds", w.review_wakes);
        s.needs_you(&mut w, "review_limit", "review_limit", &detail, json!({}));
    }
    s.save(&w);
}

/// Whether the watch of this merge request stopped, so its rounds wait for the user.
pub fn held_for(
    alias: &str,
    issue_iid: i64,
    repo: Option<&str>,
    memory_root: Option<&Path>,
) -> bool {
    Watch::load_for(alias, issue_iid, repo, memory_root)
        .stopped
        .is_some()
}

/// Starts a stopped watch again with fresh counts.
pub fn resume(
    alias: &str,
    issue_iid: i64,
    memory_root: Option<&Path>,
    events_dir: Option<&Path>,
) -> Result<(), String> {
    resume_for(alias, issue_iid, None, memory_root, events_dir)
}

/// [`resume`] for one linked repository's merge request (`repo`), or the home one.
pub fn resume_for(
    alias: &str,
    issue_iid: i64,
    repo: Option<&str>,
    memory_root: Option<&Path>,
    events_dir: Option<&Path>,
) -> Result<(), String> {
    let w = Watch::load_for(alias, issue_iid, repo, memory_root);
    let fresh = Watch {
        mr_iid: w.mr_iid,
        mr_web_url: w.mr_web_url,
        conflict_tried: w.conflict_tried,
        ..Watch::default()
    };
    fresh
        .save_for(alias, issue_iid, repo, memory_root)
        .map_err(|e| e.to_string())?;
    crate::events::emit(
        EVENT_RESUMED,
        "mr_watch",
        EventFields {
            issue_run_id: None,
            project: Some(alias.to_string()),
            issue_iid: Some(issue_iid),
            data: Some(json!({"mr_iid": fresh.mr_iid})),
        },
        events_dir,
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// The rebase on the issue's real worktree.
pub struct GitRebaser {
    pub workspace: GitWorkspace,
    /// The project's own checks, run in the given worktree.
    pub verify: Box<dyn Fn(&Path) -> VerificationResult>,
}

const GIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C").arg(dir).args(args);
    // A rebase that stops must not open an editor.
    cmd.env("GIT_EDITOR", "true");
    match crate::proc::run(&mut cmd, None, Some(GIT_TIMEOUT)) {
        Ok(o) if o.timed_out => Err(format!("git {} timed out", args.join(" "))),
        Ok(o) if o.success() => Ok(o.stdout.trim().to_string()),
        Ok(o) => Err(format!("{}{}", o.stdout, o.stderr).trim().to_string()),
        Err(e) => Err(format!("git {}: {e}", args.join(" "))),
    }
}

fn ran_a_check(result: &VerificationResult) -> bool {
    result
        .evidence
        .get("commands")
        .and_then(Value::as_array)
        .is_some_and(|c| !c.is_empty())
}

impl GitRebaser {
    fn undo(&self, wt: &Path, head: &str) {
        let _ = git(wt, &["reset", "--hard", head]);
    }
}

impl Rebaser for GitRebaser {
    fn attempt(&self, target_branch: &str, tried: Option<&str>) -> Attempt {
        let ws = &self.workspace;
        let remote = match ws.sync() {
            Ok(Branch::InSync(sha)) => sha,
            Ok(Branch::Ahead(_)) => {
                return Attempt::Refused("not_in_sync", "the branch has unpushed commits".into())
            }
            Ok(Branch::Diverged) => {
                return Attempt::Refused("not_in_sync", "someone else pushed to the branch".into())
            }
            Err(e) => return Attempt::Refused("not_in_sync", e),
        };
        let wt = match ws.ensure() {
            Ok(wt) => wt,
            Err(e) => return Attempt::Refused("no_worktree", e),
        };
        match git(&wt, &["status", "--porcelain"]) {
            Ok(s) if s.is_empty() => {}
            Ok(s) => return Attempt::Refused("worktree_dirty", s),
            Err(e) => return Attempt::Refused("worktree_dirty", e),
        }
        let remote_target = format!("refs/remotes/origin/{target_branch}");
        let fetched = {
            let _lock = match crate::worktree::checkout_lock(&ws.local_path) {
                Ok(l) => l,
                Err(f) => return Attempt::Refused("not_in_sync", f.message),
            };
            git(
                &wt,
                &[
                    "fetch",
                    "origin",
                    &format!("+refs/heads/{target_branch}:{remote_target}"),
                ],
            )
            .and_then(|_| git(&wt, &["rev-parse", &remote_target]))
        };
        let target_sha = match fetched {
            Ok(sha) => sha,
            Err(e) => return Attempt::Refused("not_in_sync", e),
        };
        if tried == Some(target_sha.as_str()) {
            return Attempt::AlreadyTried;
        }
        let done = |result| Attempt::Done {
            target_sha: target_sha.clone(),
            result,
        };
        if let Err(e) = git(
            &wt,
            &["-c", "core.hooksPath=/dev/null", "rebase", &target_sha],
        ) {
            let files = git(&wt, &["diff", "--name-only", "--diff-filter=U"])
                .map(|out| out.lines().map(str::to_owned).collect::<Vec<_>>())
                .unwrap_or_default();
            if git(&wt, &["rebase", "--abort"]).is_err() {
                self.undo(&wt, &remote);
            }
            return done(Rebased::Conflicted(if files.is_empty() {
                vec![e]
            } else {
                files
            }));
        }
        let checks = (self.verify)(&wt);
        if !ran_a_check(&checks) {
            self.undo(&wt, &remote);
            return done(Rebased::NoChecks);
        }
        if !checks.passed {
            self.undo(&wt, &remote);
            return done(Rebased::ChecksFailed(checks.output));
        }
        let branch = ws.branch();
        let lease = format!("--force-with-lease=refs/heads/{branch}:{remote}");
        match git(
            &wt,
            &[
                "push",
                &lease,
                "origin",
                &format!("HEAD:refs/heads/{branch}"),
            ],
        ) {
            Ok(_) => done(Rebased::Pushed),
            Err(e) => {
                self.undo(&wt, &remote);
                done(Rebased::PushFailed(e))
            }
        }
    }
}

impl WatchGitlab for crate::mr_feedback::RealMrGitlab {
    fn find_mr(&self, issue_iid: i64) -> Result<Option<i64>, String> {
        crate::mr_feedback::MrGitlab::find_mr(self, issue_iid)
    }

    fn mr(&self, mr_iid: i64) -> Result<MrView, String> {
        MrView::from_json(&self.merge_request(mr_iid)?)
    }
}

impl WatchDeps {
    /// The real GitLab and worktree for `alias`; `None` for a project whose
    /// merge requests the loop does not watch (hosted, issues-only, or
    /// working in the checkout itself).
    pub fn real(
        ctx: &RunCtx,
        alias: &str,
        issue_iid: &str,
        definition: &crate::loop_definition::LoopDefinition,
    ) -> Result<Option<WatchDeps>, String> {
        let config_path = crate::issue_runner::project_config_path(ctx);
        let config = crate::config::Config::load(&config_path).map_err(|e| e.to_string())?;
        let project = config.project(alias).map_err(|e| e.to_string())?;
        let text = |k: &str| {
            project
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let local_path = text("local_path");
        if crate::hosted::is_hosted(&project)
            || !crate::config::changes_code(&project)
            || !crate::config::use_worktree(&project)
            || !crate::worktree::uses_worktree_for(&local_path, &config_path)
        {
            return Ok(None);
        }
        let project_id = text("project_id");
        if project_id.is_empty() {
            return Err(format!("project {alias} has no project_id"));
        }
        let verify = {
            let (alias, iid) = (alias.to_string(), issue_iid.to_string());
            let (config_path, definition) = (ctx.config_path.clone(), definition.clone());
            let timeout = definition.stop_conditions.max_runtime_minutes * 60.0;
            Box::new(move |_: &Path| {
                use crate::loop_verifiers::{ProjectCommandsVerifier, Verifier};
                ProjectCommandsVerifier::new("mr_watch_checks", &alias, &iid, timeout)
                    .with_config_path(config_path.clone())
                    .verify(&crate::loop_runtime::LoopContext {
                        iteration: 1,
                        definition: &definition,
                        previous: None,
                    })
            })
        };
        Ok(Some(WatchDeps {
            gitlab: Box::new(crate::mr_feedback::RealMrGitlab {
                mr: None,
                project_id,
                instance: project
                    .get("instance")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            }),
            rebaser: Box::new(GitRebaser {
                workspace: GitWorkspace {
                    local_path,
                    target_branch: text("target_branch"),
                    issue_iid: issue_iid.to_string(),
                    worktree_root: config.worktree_root().map_err(|e| e.to_string())?,
                    linked: None,
                },
                verify,
            }),
        }))
    }

    /// The watch's dependencies for one linked repository's merge request of
    /// `home`'s issue: that project's GitLab and merge request, and a rebase
    /// in its worktree on the claimed branch, checked with its own commands.
    pub fn real_linked(
        ctx: &RunCtx,
        home: &str,
        issue_iid: &str,
        repo: &crate::link_state::RepoState,
        definition: &crate::loop_definition::LoopDefinition,
    ) -> Result<Option<WatchDeps>, String> {
        let Some(mr) = repo
            .mr_url
            .as_deref()
            .and_then(crate::mr_feedback::mr_iid_of)
        else {
            return Ok(None);
        };
        let config_path = crate::issue_runner::project_config_path(ctx);
        let config = crate::config::Config::load(&config_path).map_err(|e| e.to_string())?;
        let project = config.project(&repo.alias).map_err(|e| e.to_string())?;
        if crate::hosted::is_hosted(&project) {
            return Ok(None);
        }
        let text = |k: &str| {
            project
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let local_path = text("local_path");
        let worktree_root = config.worktree_root().map_err(|e| e.to_string())?;
        let work_dir = std::path::PathBuf::from(crate::worktree::linked_worktree_path(
            &local_path,
            home,
            issue_iid,
            &worktree_root,
        ));
        let verify = {
            let (alias, iid) = (repo.alias.clone(), issue_iid.to_string());
            let (config_path, definition) = (ctx.config_path.clone(), definition.clone());
            let timeout = definition.stop_conditions.max_runtime_minutes * 60.0;
            Box::new(move |_: &Path| {
                use crate::loop_verifiers::{ProjectCommandsVerifier, Verifier};
                ProjectCommandsVerifier::new("mr_watch_checks", &alias, &iid, timeout)
                    .with_config_path(config_path.clone())
                    .with_work_dir(work_dir.clone())
                    .verify(&crate::loop_runtime::LoopContext {
                        iteration: 1,
                        definition: &definition,
                        previous: None,
                    })
            })
        };
        Ok(Some(WatchDeps {
            gitlab: Box::new(crate::mr_feedback::RealMrGitlab {
                mr: Some(mr),
                project_id: text("project_id"),
                instance: project
                    .get("instance")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            }),
            rebaser: Box::new(GitRebaser {
                workspace: GitWorkspace {
                    local_path,
                    target_branch: text("target_branch"),
                    issue_iid: issue_iid.to_string(),
                    worktree_root,
                    linked: Some((home.to_string(), repo.branch.clone())),
                },
                verify,
            }),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linked_watch_lives_beside_the_home_one() {
        let root = tempfile::tempdir().unwrap();
        let r = Some(root.path());
        let w = Watch {
            review_wakes: 3,
            ..Watch::default()
        };
        w.save_for("web", 7, Some("camp"), r).unwrap();
        assert!(root.path().join("web/mr-watch/7.camp.json").exists());
        assert_eq!(Watch::load("web", 7, r), Watch::default());
        assert_eq!(Watch::load_for("web", 7, Some("camp"), r), w);
    }
    use std::cell::RefCell;
    use std::rc::Rc;

    type Shared<T> = Rc<RefCell<T>>;
    type Read = Shared<Result<Option<MrView>, String>>;
    type Calls = Shared<Vec<(String, Option<String>)>>;

    struct FakeGitlab {
        mr: Read,
    }

    impl WatchGitlab for FakeGitlab {
        fn find_mr(&self, _: i64) -> Result<Option<i64>, String> {
            self.mr.borrow().clone().map(|m| m.map(|m| m.iid))
        }
        fn mr(&self, _: i64) -> Result<MrView, String> {
            self.mr.borrow().clone().map(|m| m.unwrap())
        }
    }

    struct FakeRebaser {
        next: Shared<Vec<Attempt>>,
        calls: Calls,
    }

    impl Rebaser for FakeRebaser {
        fn attempt(&self, target: &str, tried: Option<&str>) -> Attempt {
            self.calls
                .borrow_mut()
                .push((target.into(), tried.map(str::to_owned)));
            self.next.borrow_mut().remove(0)
        }
    }

    struct H {
        _dir: tempfile::TempDir,
        ctx: RunCtx,
        mr: Read,
        next: Shared<Vec<Attempt>>,
        calls: Calls,
    }

    const LIMITS: Limits = Limits {
        review_wakes: 3,
        read_failures: 2,
    };

    fn open(conflicts: bool) -> MrView {
        MrView {
            iid: 31,
            state: "opened".into(),
            has_conflicts: conflicts,
            target_branch: "main".into(),
            web_url: "https://gitlab.example/g/p/-/merge_requests/31".into(),
        }
    }

    impl H {
        fn new() -> H {
            let dir = tempfile::tempdir().unwrap();
            let mut ctx = RunCtx::new(dir.path().to_path_buf());
            ctx.events_dir = Some(dir.path().join("events"));
            ctx.memory_root = Some(dir.path().join("memory"));
            ctx.unified_log = dir.path().join("log.txt");
            H {
                _dir: dir,
                ctx,
                mr: Rc::new(RefCell::new(Ok(Some(open(false))))),
                next: Rc::default(),
                calls: Rc::default(),
            }
        }

        fn check(&self) -> Gate {
            let deps = WatchDeps {
                gitlab: Box::new(FakeGitlab {
                    mr: self.mr.clone(),
                }),
                rebaser: Box::new(FakeRebaser {
                    next: self.next.clone(),
                    calls: self.calls.clone(),
                }),
            };
            check(&self.ctx, "r1", "p", 7, &deps, LIMITS)
        }

        fn check_for(&self, repo: Option<&str>) -> Gate {
            let deps = WatchDeps {
                gitlab: Box::new(FakeGitlab {
                    mr: self.mr.clone(),
                }),
                rebaser: Box::new(FakeRebaser {
                    next: self.next.clone(),
                    calls: self.calls.clone(),
                }),
            };
            check_for(&self.ctx, "r1", "p", 7, repo, &deps, LIMITS)
        }

        fn watch(&self) -> Watch {
            Watch::load("p", 7, self.ctx.memory_root.as_deref())
        }

        fn events(&self) -> Vec<Value> {
            crate::events::iter_events(self.ctx.events_dir.as_deref(), None, None)
        }

        fn of_type(&self, t: &str) -> Vec<Value> {
            self.events()
                .into_iter()
                .filter(|e| e["event_type"] == t)
                .collect()
        }

        fn done(&self, sha: &str, result: Rebased) {
            self.next.borrow_mut().push(Attempt::Done {
                target_sha: sha.into(),
                result,
            });
        }
    }

    #[test]
    fn a_linked_merge_requests_conflict_and_merge_live_in_its_own_watch() {
        let h = H::new();
        let root = h.ctx.memory_root.clone();
        let camp = || Watch::load_for("p", 7, Some("camp"), root.as_deref());
        *h.mr.borrow_mut() = Ok(Some(open(true)));
        h.done("aaa111", Rebased::Conflicted(vec!["a.rs".into()]));
        assert_eq!(h.check_for(Some("camp")), Gate::Proceed);
        assert_eq!(camp().conflict_tried.as_deref(), Some("aaa111"));
        let raised = h.of_type(EVENT_NEEDS_YOU);
        assert_eq!(raised.len(), 1);
        assert_eq!(raised[0]["data"]["repo"], "camp");
        assert!(camp().needs_you.is_some());
        assert_eq!(h.watch(), Watch::default(), "the home watch is untouched");

        *h.mr.borrow_mut() = Ok(Some(MrView {
            state: "merged".into(),
            ..open(false)
        }));
        assert_eq!(h.check_for(Some("camp")), Gate::Hold);
        assert_eq!(camp().finished.as_deref(), Some("merged"));
        assert!(
            camp().needs_you.is_none(),
            "a merged merge request needs nothing"
        );
    }

    #[test]
    fn a_clean_open_merge_request_lets_the_round_run_and_tries_no_rebase() {
        let h = H::new();
        assert_eq!(h.check(), Gate::Proceed);
        assert!(h.calls.borrow().is_empty());
        assert_eq!(h.watch().mr_iid, Some(31));
        assert!(h.events().is_empty());
    }

    #[test]
    fn no_merge_request_yet_is_left_alone() {
        let h = H::new();
        *h.mr.borrow_mut() = Ok(None);
        assert_eq!(h.check(), Gate::Proceed);
        assert_eq!(h.watch(), Watch::default());
    }

    #[test]
    fn a_conflict_is_rebased_once_per_target_head() {
        let h = H::new();
        *h.mr.borrow_mut() = Ok(Some(open(true)));
        h.done("aaa111", Rebased::Pushed);
        assert_eq!(h.check(), Gate::Proceed);
        let rebased = h.of_type(EVENT_REBASED);
        assert_eq!(rebased.len(), 1);
        assert_eq!(rebased[0]["data"]["target_sha"], "aaa111");
        assert_eq!(h.watch().conflict_tried.as_deref(), Some("aaa111"));
        assert_eq!(h.watch().conflict_wakes, 1);

        // Still conflicting against the same head: the rebaser is told.
        h.next.borrow_mut().push(Attempt::AlreadyTried);
        h.check();
        assert_eq!(h.calls.borrow()[1], ("main".into(), Some("aaa111".into())));
        assert_eq!(h.watch().conflict_wakes, 1);
        assert!(h.of_type(EVENT_NEEDS_YOU).is_empty());
    }

    #[test]
    fn a_rebase_that_does_not_apply_goes_to_needs_you_once() {
        let h = H::new();
        *h.mr.borrow_mut() = Ok(Some(open(true)));
        h.done("bbb222", Rebased::Conflicted(vec!["src/a.rs".into()]));
        h.check();
        let raised = h.of_type(EVENT_NEEDS_YOU);
        assert_eq!(raised.len(), 1);
        let d = &raised[0]["data"];
        assert_eq!(d["reason"], "conflicted");
        assert_eq!(d["key"], "conflicted:bbb222");
        assert_eq!(d["files"], json!(["src/a.rs"]));
        assert_eq!(
            d["mr_web_url"],
            "https://gitlab.example/g/p/-/merge_requests/31"
        );

        h.next.borrow_mut().push(Attempt::AlreadyTried);
        h.check();
        assert_eq!(h.of_type(EVENT_NEEDS_YOU).len(), 1);

        // The target moves on and the new try fails its checks: a new item.
        h.done(
            "ccc333",
            Rebased::ChecksFailed("$ make test: failed".into()),
        );
        h.check();
        let raised = h.of_type(EVENT_NEEDS_YOU);
        assert_eq!(raised.len(), 2);
        assert_eq!(raised[1]["data"]["reason"], "checks_failed");
        assert_eq!(raised[1]["data"]["detail"], "$ make test: failed");
        let open = h.watch().needs_you.unwrap();
        assert_eq!(open["key"], "checks_failed:ccc333");
        assert!(open["at"].as_str().is_some());

        // A later head rebases cleanly: the item is settled.
        h.done("ddd444", Rebased::Pushed);
        h.check();
        assert_eq!(h.watch().needs_you, None);
    }

    #[test]
    fn a_refused_rebase_is_raised_once_while_it_repeats() {
        let h = H::new();
        *h.mr.borrow_mut() = Ok(Some(open(true)));
        for _ in 0..2 {
            h.next
                .borrow_mut()
                .push(Attempt::Refused("worktree_dirty", " M a.rs".into()));
            h.check();
        }
        let raised = h.of_type(EVENT_NEEDS_YOU);
        assert_eq!(raised.len(), 1);
        assert_eq!(raised[0]["data"]["reason"], "worktree_dirty");
        assert_eq!(h.watch().conflict_tried, None, "a refusal is not a try");
    }

    #[test]
    fn a_merged_merge_request_holds_the_round_and_ends_once() {
        let h = H::new();
        *h.mr.borrow_mut() = Ok(Some(MrView {
            state: "merged".into(),
            ..open(true)
        }));
        assert_eq!(h.check(), Gate::Hold);
        assert_eq!(h.check(), Gate::Hold);
        assert!(h.calls.borrow().is_empty(), "no rebase on a merged MR");
        let ended = h.of_type(EVENT_ENDED);
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0]["data"]["reason"], "merged");

        // Reopened: watched again.
        *h.mr.borrow_mut() = Ok(Some(open(false)));
        assert_eq!(h.check(), Gate::Proceed);
        assert_eq!(h.watch().finished, None);
    }

    #[test]
    fn repeated_read_failures_stop_the_watch_until_resumed() {
        let h = H::new();
        *h.mr.borrow_mut() = Err("502 Bad Gateway".into());
        assert_eq!(h.check(), Gate::Hold);
        assert!(h.of_type(EVENT_NEEDS_YOU).is_empty());
        assert_eq!(h.check(), Gate::Hold);
        let raised = h.of_type(EVENT_NEEDS_YOU);
        assert_eq!(raised.len(), 1);
        assert_eq!(raised[0]["data"]["reason"], "unreadable");
        assert_eq!(h.watch().stopped.as_deref(), Some("unreadable"));

        // GitLab is back, but a stopped watch stays stopped.
        *h.mr.borrow_mut() = Ok(Some(open(false)));
        assert_eq!(h.check(), Gate::Hold);

        resume(
            "p",
            7,
            h.ctx.memory_root.as_deref(),
            h.ctx.events_dir.as_deref(),
        )
        .unwrap();
        assert_eq!(h.of_type(EVENT_RESUMED).len(), 1);
        assert_eq!(h.check(), Gate::Proceed);
        assert_eq!(h.watch().read_failures, 0);
    }

    #[test]
    fn one_good_read_resets_the_failure_count() {
        let h = H::new();
        *h.mr.borrow_mut() = Err("timeout".into());
        h.check();
        *h.mr.borrow_mut() = Ok(Some(open(false)));
        h.check();
        *h.mr.borrow_mut() = Err("timeout".into());
        h.check();
        assert!(h.watch().stopped.is_none());
    }

    #[test]
    fn the_review_round_that_reaches_the_limit_stops_the_watch() {
        let h = H::new();
        h.check();
        for _ in 0..3 {
            after_round(&h.ctx, "r1", "p", 7, LIMITS);
        }
        let raised = h.of_type(EVENT_NEEDS_YOU);
        assert_eq!(raised.len(), 1);
        assert_eq!(raised[0]["data"]["reason"], "review_limit");
        assert_eq!(h.check(), Gate::Hold);
        after_round(&h.ctx, "r1", "p", 7, LIMITS);
        assert_eq!(h.of_type(EVENT_NEEDS_YOU).len(), 1);
    }

    #[test]
    fn a_linked_merge_request_counts_its_own_review_rounds() {
        let h = H::new();
        for _ in 0..3 {
            after_round_for(&h.ctx, "r1", "p", 7, Some("camp"), LIMITS);
        }
        let root = h.ctx.memory_root.as_deref();
        let camp = Watch::load_for("p", 7, Some("camp"), root);
        assert_eq!(camp.stopped.as_deref(), Some("review_limit"));
        assert!(held_for("p", 7, Some("camp"), root));
        assert_eq!(
            Watch::load("p", 7, root).review_wakes,
            0,
            "the home watch is untouched"
        );
        assert!(!held_for("p", 7, None, root));
    }

    #[test]
    fn a_new_merge_request_starts_a_fresh_watch() {
        let h = H::new();
        h.check();
        after_round(&h.ctx, "r1", "p", 7, LIMITS);
        after_round(&h.ctx, "r1", "p", 7, LIMITS);
        assert_eq!(h.watch().review_wakes, 2);
        *h.mr.borrow_mut() = Ok(Some(MrView {
            iid: 40,
            ..open(false)
        }));
        h.check();
        assert_eq!(h.watch().mr_iid, Some(40));
        assert_eq!(h.watch().review_wakes, 0);
    }

    #[test]
    fn merge_request_json_reads_either_conflict_field() {
        let base = json!({"iid": 3, "state": "opened", "target_branch": "main", "web_url": "u"});
        assert!(!MrView::from_json(&base).unwrap().has_conflicts);
        let mut a = base.clone();
        a["has_conflicts"] = json!(true);
        assert!(MrView::from_json(&a).unwrap().has_conflicts);
        let mut b = base.clone();
        b["detailed_merge_status"] = json!("conflict");
        assert!(MrView::from_json(&b).unwrap().has_conflicts);
        assert!(MrView::from_json(&json!({})).is_err());
    }

    // Real git: origin, a checkout, and the issue's pushed branch.
    fn sh(dir: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn commit(dir: &Path, file: &str, text: &str) -> String {
        std::fs::write(dir.join(file), text).unwrap();
        sh(dir, &["add", file]);
        sh(dir, &["commit", "-qm", file]);
        sh(dir, &["rev-parse", "HEAD"])
    }

    struct Repo {
        _d: tempfile::TempDir,
        p: PathBuf,
        origin: PathBuf,
        repo: PathBuf,
    }

    fn identify(dir: &Path, name: &str) {
        sh(dir, &["config", "user.name", name]);
        sh(
            dir,
            &["config", "user.email", &format!("{name}@example.com")],
        );
        sh(dir, &["config", "commit.gpgsign", "false"]);
    }

    fn repo() -> Repo {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().to_path_buf();
        let origin = p.join("origin.git");
        let url = origin.display().to_string();
        sh(&p, &["init", "-q", "--bare", "-b", "main", &url]);
        sh(&p, &["clone", "-q", &url, "repo"]);
        let repo = p.join("repo");
        identify(&repo, "t");
        sh(&repo, &["checkout", "-q", "-b", "main"]);
        commit(&repo, "a.txt", "1\n");
        sh(&repo, &["push", "-q", "origin", "main"]);
        sh(&repo, &["checkout", "-q", "-b", "loop/issue-7"]);
        commit(&repo, "b.txt", "loop fix\n");
        sh(&repo, &["push", "-q", "origin", "loop/issue-7"]);
        sh(&repo, &["checkout", "-q", "main"]);
        Repo {
            _d: d,
            p,
            origin,
            repo,
        }
    }

    /// Someone else pushes `file` with `text` to the target branch.
    fn advance_main(r: &Repo, file: &str, text: &str) -> String {
        let other = r.p.join("other");
        if !other.exists() {
            sh(
                &r.p,
                &["clone", "-q", &r.origin.display().to_string(), "other"],
            );
            identify(&other, "o");
        }
        sh(&other, &["pull", "-q", "origin", "main"]);
        let sha = commit(&other, file, text);
        sh(&other, &["push", "-q", "origin", "main"]);
        sha
    }

    fn checks(passed: bool, ran: bool) -> Box<dyn Fn(&Path) -> VerificationResult> {
        Box::new(move |_| VerificationResult {
            name: "c".into(),
            passed,
            exit_code: Some(if passed { 0 } else { 1 }),
            duration_ms: 0,
            output: "$ make test: failed (exit 1)".into(),
            evidence: json!({"commands": if ran { json!([{"kind": "test"}]) } else { json!([]) }}),
        })
    }

    fn rebaser(r: &Repo, verify: Box<dyn Fn(&Path) -> VerificationResult>) -> GitRebaser {
        GitRebaser {
            workspace: GitWorkspace {
                local_path: r.repo.display().to_string(),
                target_branch: "main".into(),
                issue_iid: "7".into(),
                worktree_root: r.p.join("wt").display().to_string(),
                linked: None,
            },
            verify,
        }
    }

    fn remote_branch(r: &Repo) -> String {
        sh(&r.origin, &["rev-parse", "refs/heads/loop/issue-7"])
    }

    #[test]
    fn a_clean_rebase_with_passing_checks_is_pushed_with_a_lease() {
        let r = repo();
        let main = advance_main(&r, "m.txt", "on main\n");
        let rb = rebaser(&r, checks(true, true));
        assert_eq!(
            rb.attempt("main", None),
            Attempt::Done {
                target_sha: main.clone(),
                result: Rebased::Pushed
            }
        );
        let tip = remote_branch(&r);
        assert_eq!(sh(&r.origin, &["rev-parse", &format!("{tip}~1")]), main);
        assert_eq!(rb.attempt("main", Some(&main)), Attempt::AlreadyTried);
    }

    #[test]
    fn a_rebase_that_conflicts_is_aborted_and_nothing_is_pushed() {
        let r = repo();
        let before = remote_branch(&r);
        advance_main(&r, "b.txt", "main's own b\n");
        let rb = rebaser(&r, checks(true, true));
        let Attempt::Done { result, .. } = rb.attempt("main", None) else {
            panic!("expected a try");
        };
        assert_eq!(result, Rebased::Conflicted(vec!["b.txt".into()]));
        assert_eq!(remote_branch(&r), before);
        let wt = rb.workspace.ensure().unwrap();
        assert_eq!(sh(&wt, &["rev-parse", "HEAD"]), before);
        assert_eq!(sh(&wt, &["status", "--porcelain"]), "");
    }

    #[test]
    fn failing_or_missing_checks_put_the_branch_back_unpushed() {
        for (verify, want) in [
            (
                checks(false, true),
                Rebased::ChecksFailed("$ make test: failed (exit 1)".into()),
            ),
            (checks(true, false), Rebased::NoChecks),
        ] {
            let r = repo();
            let before = remote_branch(&r);
            advance_main(&r, "m.txt", "on main\n");
            let rb = rebaser(&r, verify);
            let Attempt::Done { result, .. } = rb.attempt("main", None) else {
                panic!("expected a try");
            };
            assert_eq!(result, want);
            assert_eq!(remote_branch(&r), before);
            let wt = rb.workspace.ensure().unwrap();
            assert_eq!(sh(&wt, &["rev-parse", "HEAD"]), before);
        }
    }

    #[test]
    fn a_dirty_worktree_or_unpushed_commits_are_refused() {
        let r = repo();
        advance_main(&r, "m.txt", "on main\n");
        let rb = rebaser(&r, checks(true, true));
        let wt = rb.workspace.ensure().unwrap();
        std::fs::write(wt.join("scratch.txt"), "x").unwrap();
        assert!(matches!(
            rb.attempt("main", None),
            Attempt::Refused("worktree_dirty", _)
        ));
        std::fs::remove_file(wt.join("scratch.txt")).unwrap();
        commit(&wt, "c.txt", "not pushed\n");
        assert!(matches!(
            rb.attempt("main", None),
            Attempt::Refused("not_in_sync", _)
        ));
    }
}
