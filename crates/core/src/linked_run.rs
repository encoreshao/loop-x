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
/// `todo` (in coder order) grouped into waves that can run at the same time:
/// a repo joins the first wave after every repo it depends on in `todo`.
pub fn waves(plan: &Value, todo: &[String]) -> Vec<Vec<String>> {
    let deps: BTreeMap<&str, Vec<&str>> = list(plan, "repos")
        .into_iter()
        .map(|e| (text(e, "alias"), depends_on(e)))
        .collect();
    let mut wave_of: BTreeMap<&str, usize> = BTreeMap::new();
    for alias in todo {
        let wave = deps
            .get(alias.as_str())
            .into_iter()
            .flatten()
            .filter_map(|d| wave_of.get(d).map(|w| w + 1))
            .max()
            .unwrap_or(0);
        wave_of.insert(alias, wave);
    }
    let mut out: Vec<Vec<String>> = Vec::new();
    for alias in todo {
        let w = wave_of[alias.as_str()];
        if out.len() <= w {
            out.resize(w + 1, Vec::new());
        }
        out[w].push(alias.clone());
    }
    out
}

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

/// Each repository's check results; the set passes only when every repository does.
pub struct LinkedChecks {
    repos: Vec<(String, Vec<crate::loop_result::VerificationResult>)>,
}

impl LinkedChecks {
    pub fn new(repos: Vec<(String, Vec<crate::loop_result::VerificationResult>)>) -> Self {
        Self { repos }
    }

    pub fn all_passed(&self) -> bool {
        self.failing().is_empty()
    }

    pub fn failing(&self) -> Vec<String> {
        self.repos
            .iter()
            .filter(|(_, results)| results.iter().any(|r| !r.passed))
            .map(|(alias, _)| alias.clone())
            .collect()
    }

    /// The retry feedback for `alias`'s coder, when its checks failed.
    pub fn feedback(&self, alias: &str) -> Option<String> {
        let (_, results) = self.repos.iter().find(|(a, _)| a == alias)?;
        results
            .iter()
            .any(|r| !r.passed)
            .then(|| crate::issue_runner::format_results_feedback(results))
    }
}

const REVIEW_FLOOR_CHARS: usize = 8_000;

/// Every repository's diff under its own heading, within `cap` characters:
/// each keeps up to 8 000, and the rest goes to the larger diffs by size.
pub fn review_diffs(diffs: &[(String, String)], cap: usize) -> String {
    let lens: Vec<usize> = diffs.iter().map(|(_, d)| d.chars().count()).collect();
    let mut budget: Vec<usize> = lens.iter().map(|l| (*l).min(REVIEW_FLOOR_CHARS)).collect();
    let given: usize = budget.iter().sum();
    let rest = cap.saturating_sub(given);
    let over: usize = lens.iter().zip(&budget).map(|(l, b)| l - b).sum();
    if over > 0 {
        for (b, l) in budget.iter_mut().zip(&lens) {
            let extra = l - *b;
            *b += (rest as u128 * extra as u128 / over as u128) as usize;
            *b = (*b).min(*l);
        }
    }
    diffs
        .iter()
        .zip(budget)
        .map(|((alias, diff), keep)| {
            let kept: String = diff.chars().take(keep).collect();
            let cut = if keep < diff.chars().count() {
                "\n[... diff truncated]"
            } else {
                ""
            };
            format!("## {alias}\n{kept}{cut}\n")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The repositories to open a merge request for: linked ones in `order`, the home one last.
pub fn mr_open_order(state: &LinkState, order: &[String]) -> Vec<String> {
    let opens = |alias: &str| {
        state
            .repo(alias)
            .is_some_and(|r| matches!(r.status, RepoStatus::Verified | RepoStatus::MrOpened))
    };
    let mut out: Vec<String> = order
        .iter()
        .filter(|a| **a != state.home && opens(a))
        .cloned()
        .collect();
    if opens(&state.home) {
        out.push(state.home.clone());
    }
    out
}

/// The other merge requests of the set, as a description section (empty when none).
pub fn related_section(state: &LinkState, alias: &str) -> String {
    let lines: Vec<String> = state
        .repos
        .iter()
        .filter(|r| r.alias != alias)
        .filter_map(|r| Some(format!("- {}: {}", r.alias, r.mr_url.as_deref()?)))
        .collect();
    if lines.is_empty() {
        String::new()
    } else {
        format!("\n\n## Related merge requests\n{}", lines.join("\n"))
    }
}

/// `alias`'s merge request description: the home one closes the issue, the
/// others refer to it; both list the set's other merge requests.
pub fn mr_description(
    state: &LinkState,
    alias: &str,
    home_project_id: &str,
    description: &str,
) -> String {
    let lead = if alias == state.home {
        format!("Closes #{}", state.iid)
    } else {
        format!("Related to {home_project_id}#{}", state.iid)
    };
    let own_lead = |l: &str| {
        let l = l.trim().to_lowercase();
        l.is_empty() || l.starts_with("closes #") || l.starts_with("fixes #")
    };
    let body: Vec<&str> = description.lines().skip_while(|l| own_lead(l)).collect();
    format!(
        "{lead}\n\n{}{}",
        body.join("\n").trim(),
        related_section(state, alias)
    )
}

#[derive(Debug, PartialEq, Eq)]
pub struct OpenFailure {
    pub alias: String,
    pub detail: String,
    /// The merge requests opened before it, by URL.
    pub opened: Vec<String>,
}

/// Opens each repository's merge request in `order` through `open`, saving the
/// state after each; stops at the first failure. A repository that already has
/// its merge request is not opened again.
pub fn open_merge_requests(
    state: &mut LinkState,
    memory_root: &Path,
    order: &[String],
    open: &mut dyn FnMut(&crate::link_state::RepoState) -> Result<String, String>,
) -> Result<(), OpenFailure> {
    let mut opened = Vec::new();
    for alias in order {
        let Some(repo) = state.repo(alias).cloned() else {
            continue;
        };
        let failure = |detail: String, opened: Vec<String>| OpenFailure {
            alias: alias.clone(),
            detail,
            opened,
        };
        let pushed = open(&repo).map_err(|e| failure(e, opened.clone()))?;
        let url = match repo
            .mr_url
            .as_deref()
            .filter(|_| repo.status == RepoStatus::MrOpened)
        {
            Some(existing) => existing.to_string(),
            None => pushed,
        };
        if let Some(r) = state.repo_mut(alias) {
            r.mr_url = Some(url.clone());
            r.status = RepoStatus::MrOpened;
        }
        crate::link_state::save(memory_root, state).map_err(|e| failure(e, opened.clone()))?;
        opened.push(url);
    }
    Ok(())
}

/// The one comment on the home issue: every repository's merge request and
/// summary, or why it needed no change.
pub fn issue_comment(state: &LinkState, summaries: &BTreeMap<String, String>) -> String {
    let lines: Vec<String> = state
        .repos
        .iter()
        .filter_map(|r| match (r.status, r.mr_url.as_deref()) {
            (RepoStatus::Skipped, _) => Some(format!(
                "- **{}**: no change needed - {}",
                r.alias,
                r.reason.as_deref().unwrap_or("")
            )),
            (_, Some(url)) => Some(match summaries.get(&r.alias) {
                Some(s) => format!("- **{}**: {url} - {}", r.alias, s.trim()),
                None => format!("- **{}**: {url}", r.alias),
            }),
            _ => None,
        })
        .collect();
    format!(
        "Done: one merge request per project.\n\n{}",
        lines.join("\n")
    )
}

/// Records each open merge request that `lookup` now reports merged or closed
/// (`Ok(None)` while still open, `Err` when unreadable); whether anything changed.
pub fn sync_mr_states(
    state: &mut LinkState,
    lookup: &mut dyn FnMut(&crate::link_state::RepoState) -> Result<Option<RepoStatus>, String>,
) -> bool {
    let mut changed = false;
    for repo in &mut state.repos {
        if repo.status != RepoStatus::MrOpened || repo.mr_url.is_none() {
            continue;
        }
        if let Ok(Some(done @ (RepoStatus::Merged | RepoStatus::Closed))) = lookup(repo) {
            repo.status = done;
            changed = true;
        }
    }
    changed
}

/// Whether the home issue's branch must stay: its linked set has a merge
/// request still open. An unreadable state holds too.
pub fn holds_home_branch(memory_root: &Path, home: &str, issue_iid: &str) -> bool {
    match crate::link_state::load(memory_root, home, issue_iid) {
        Ok(Some(state)) => !state.finished(),
        Ok(None) => false,
        Err(_) => true,
    }
}

fn link_states(memory_root: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Ok(homes) = std::fs::read_dir(memory_root) else {
        return out;
    };
    for home in homes.flatten() {
        let Ok(files) = std::fs::read_dir(home.path().join("linked")) else {
            continue;
        };
        let alias = home.file_name().to_string_lossy().to_string();
        for f in files.flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if let Some(iid) = name.strip_suffix(".json").filter(|s| !s.contains('.')) {
                out.push((alias.clone(), iid.to_string()));
            }
        }
    }
    out.sort();
    out
}

/// Ends the watch and resolves the waiting threads of each linked merge
/// request that was merged or closed, so none stays in Needs you.
fn settle_finished_merge_requests(
    state: &LinkState,
    memory_root: &Path,
    log: &mut dyn FnMut(&str),
) {
    use crate::mr_threads::{IssueThreads, ThreadStatus};
    let Ok(iid) = state.iid.parse::<i64>() else {
        return;
    };
    let root = Some(memory_root);
    for r in state.repos.iter().filter(|r| r.alias != state.home) {
        let ended = match r.status {
            RepoStatus::Merged => "merged",
            RepoStatus::Closed => "closed",
            _ => continue,
        };
        let repo = Some(r.alias.as_str());
        let mut w = crate::mr_watch::Watch::load_for(&state.home, iid, repo, root);
        if w.finished.as_deref() != Some(ended) {
            w.finished = Some(ended.to_string());
            w.needs_you = None;
            if let Err(e) = w.save_for(&state.home, iid, repo, root) {
                log(&format!(
                    "linked cleanup: {} #{iid} ({}): {e}",
                    state.home, r.alias
                ));
            }
        }
        let mut threads = IssueThreads::load_for(&state.home, iid, repo, root);
        let mut changed = false;
        for t in threads.threads.values_mut() {
            if t.status == ThreadStatus::NeedsYou {
                t.status = ThreadStatus::Resolved;
                changed = true;
            }
        }
        if changed {
            if let Err(e) = threads.save_for(&state.home, iid, repo, root) {
                log(&format!(
                    "linked cleanup: {} #{iid} ({}): {e}",
                    state.home, r.alias
                ));
            }
        }
    }
}

/// For every linked set: record merged and closed merge requests, and once all
/// are done remove each linked repository's branch and worktree, release its
/// claim, and forget the state. The home branch is left to the home sweep.
pub fn sweep_linked_sets(
    cfg: &Config,
    memory_root: &Path,
    lookup: &mut dyn FnMut(&crate::link_state::RepoState) -> Result<Option<RepoStatus>, String>,
    log: &mut dyn FnMut(&str),
) {
    for (home, iid) in link_states(memory_root) {
        let mut state = match crate::link_state::load(memory_root, &home, &iid) {
            Ok(Some(s)) => s,
            Ok(None) => continue,
            Err(e) => {
                log(&format!("linked cleanup: {home} #{iid}: {e}"));
                continue;
            }
        };
        if sync_mr_states(&mut state, lookup) {
            if let Err(e) = crate::link_state::save(memory_root, &state) {
                log(&format!("linked cleanup: {home} #{iid}: {e}"));
                continue;
            }
        }
        settle_finished_merge_requests(&state, memory_root, log);
        if !state.finished() {
            continue;
        }
        let mut all_removed = true;
        for (alias, claim) in state.claims() {
            let local_path = cfg.project(&alias).ok().and_then(|p| {
                p.get("local_path")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            });
            let Some(local_path) = local_path else {
                log(&format!(
                    "linked cleanup: kept {} ({alias}): no checkout",
                    claim.branch
                ));
                all_removed = false;
                continue;
            };
            match crate::worktree::remove_linked_branch(&local_path, &claim) {
                Ok(sweep) => {
                    for branch in &sweep.removed {
                        log(&format!(
                            "linked cleanup: deleted {branch} ({alias}: {home} #{iid} is done)"
                        ));
                    }
                    for (branch, why) in &sweep.skipped {
                        log(&format!("linked cleanup: kept {branch} ({alias}): {why}"));
                        all_removed = false;
                    }
                }
                Err(e) => {
                    log(&format!(
                        "linked cleanup: kept {} ({alias}): {}",
                        claim.branch, e.message
                    ));
                    all_removed = false;
                }
            }
        }
        if all_removed {
            let _ = std::fs::remove_file(crate::link_state::path(memory_root, &home, &iid));
        }
    }
}

/// The linked repositories whose merge request gets a feedback round: open,
/// with a known URL, and a watch that has not stopped.
pub fn feedback_targets(
    state: &LinkState,
    memory_root: Option<&Path>,
) -> Vec<crate::link_state::RepoState> {
    let iid: i64 = state.iid.parse().unwrap_or(0);
    state
        .repos
        .iter()
        .filter(|r| r.alias != state.home)
        .filter(|r| r.status == RepoStatus::MrOpened && r.mr_url.is_some())
        .filter(|r| !crate::mr_watch::held_for(&state.home, iid, Some(&r.alias), memory_root))
        .cloned()
        .collect()
}

/// The secret scan of one linked repository's worktree, named `security_scan:<alias>`.
pub fn security_check(
    alias: &str,
    issue_iid: &str,
    handoff: &Path,
    work_dir: &Path,
    config_path: Option<PathBuf>,
) -> crate::security_scan::SecurityScanVerifier {
    let mut work = crate::loop_verifiers::IssueWork::new(alias, issue_iid)
        .with_work_dir(work_dir.to_path_buf());
    work.handoff_path = Some(handoff.to_path_buf());
    work.config_path = config_path;
    crate::security_scan::SecurityScanVerifier::new(&format!("security_scan:{alias}"), work)
}

/// The checks of one linked repository, read at verify time from the linked
/// plan kept beside the home handoff: vacuous when the issue has no linked
/// plan or the repository needs no change, failed when it was planned but has
/// no fix while the home repository does.
pub struct LinkedRepoCheck {
    name: String,
    alias: String,
    issue_iid: String,
    home_handoff: PathBuf,
    handoff: PathBuf,
    timeout_seconds: f64,
    config_path: Option<PathBuf>,
    project: Option<Value>,
}

impl LinkedRepoCheck {
    pub fn new(
        alias: &str,
        issue_iid: &str,
        home_handoff: &Path,
        handoff: &Path,
        timeout_seconds: f64,
    ) -> Self {
        Self {
            name: format!("project_commands:{alias}"),
            alias: alias.into(),
            issue_iid: issue_iid.into(),
            home_handoff: home_handoff.into(),
            handoff: handoff.into(),
            timeout_seconds,
            config_path: None,
            project: None,
        }
    }

    pub fn with_config_path(mut self, path: Option<PathBuf>) -> Self {
        self.config_path = path;
        self
    }

    /// Replace the projects.json lookup.
    pub fn with_project(mut self, project: Value) -> Self {
        self.project = Some(project);
        self
    }

    fn result(
        &self,
        passed: bool,
        output: &str,
        vacuous: bool,
    ) -> crate::loop_result::VerificationResult {
        crate::loop_result::VerificationResult {
            name: self.name.clone(),
            passed,
            exit_code: if vacuous {
                None
            } else {
                Some(if passed { 0 } else { 1 })
            },
            duration_ms: 0,
            output: output.into(),
            evidence: if vacuous {
                serde_json::json!({"vacuous": true})
            } else {
                serde_json::json!({})
            },
        }
    }

    pub fn check(&self) -> crate::loop_result::VerificationResult {
        let read = |p: &Path| -> Option<Value> {
            serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
        };
        let entry = read(&crate::issue_phases::plan_path(&self.home_handoff)).and_then(|plan| {
            list(&plan, "repos")
                .into_iter()
                .find(|e| text(e, "alias") == self.alias)
                .cloned()
        });
        let Some(entry) = entry.filter(needs_change) else {
            return self.result(
                true,
                "no change planned in this project - nothing to verify",
                true,
            );
        };
        let is_fix = |v: Option<Value>| v.is_some_and(|h| text(&h, "action") == "fix");
        if !is_fix(read(&self.handoff)) {
            return if is_fix(read(&self.home_handoff)) {
                self.result(
                    false,
                    &format!("no fix for {} although the plan changes it", self.alias),
                    false,
                )
            } else {
                self.result(true, "no fix handoff - nothing to verify", true)
            };
        }
        let mut v = crate::loop_verifiers::ProjectCommandsVerifier::new(
            &self.name,
            &self.alias,
            &self.issue_iid,
            self.timeout_seconds,
        )
        .with_handoff_path(Some(self.handoff.clone()))
        .with_config_path(self.config_path.clone())
        .with_work_dir(PathBuf::from(text(&entry, "work_dir")));
        if let Some(project) = self.project.clone() {
            v = v.with_project_fn(move |_| Ok(project.clone()));
        }
        v.check()
    }
}

impl crate::loop_verifiers::Verifier for LinkedRepoCheck {
    fn verify(
        &self,
        _context: &crate::loop_runtime::LoopContext<'_>,
    ) -> crate::loop_result::VerificationResult {
        self.check()
    }

    fn name(&self) -> &str {
        &self.name
    }
}

/// The repositories to send back to their coders: each linked repository whose
/// own checks failed, and the home one when any other check failed.
pub fn failing_repos(
    results: &[crate::loop_result::VerificationResult],
    home: &str,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in results.iter().filter(|r| !r.passed) {
        let alias = r.name.split_once(':').map_or(home, |(_, alias)| alias);
        if !out.iter().any(|a| a == alias) {
            out.push(alias.to_string());
        }
    }
    out.sort_by_key(|a| a != home);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link_state::{LinkState, RepoStatus};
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

    fn result(passed: bool, output: &str) -> crate::loop_result::VerificationResult {
        crate::loop_result::VerificationResult {
            name: "project_commands".into(),
            passed,
            exit_code: Some(if passed { 0 } else { 1 }),
            duration_ms: 1,
            output: output.into(),
            evidence: json!({"commands": [{"kind": "test", "command": "make test", "passed": passed, "output": output}]}),
        }
    }

    #[test]
    fn linked_checks_pass_only_together_and_feed_back_per_repo() {
        let checks = LinkedChecks::new(vec![
            ("web".into(), vec![result(true, "ok")]),
            ("camp".into(), vec![result(false, "boom")]),
        ]);
        assert!(!checks.all_passed());
        assert_eq!(checks.failing(), ["camp"]);
        assert_eq!(checks.feedback("web"), None);
        let fb = checks.feedback("camp").unwrap();
        assert!(
            fb.contains("### Project checks") && fb.contains("boom"),
            "{fb}"
        );
        let ok = LinkedChecks::new(vec![("web".into(), vec![result(true, "ok")])]);
        assert!(ok.all_passed() && ok.failing().is_empty());
    }

    #[test]
    fn review_diffs_split_the_cap_by_size_with_a_floor() {
        let big = "+".repeat(100_000);
        let small = "-".repeat(1_000);
        let text = review_diffs(
            &[("web".into(), big), ("camp".into(), small.clone())],
            60_000,
        );
        assert!(
            text.contains("## web\n") && text.contains("## camp\n"),
            "headings"
        );
        assert!(text.contains(&small), "a small diff is kept whole");
        assert!(text.len() <= 60_000 + 200, "{}", text.len());
        let web = text.split("## camp").next().unwrap();
        assert!(
            web.matches('+').count() >= 50_000,
            "the big diff gets the rest"
        );
    }

    fn opened(mut st: LinkState) -> LinkState {
        for r in &mut st.repos {
            r.status = RepoStatus::Verified;
        }
        st
    }

    #[test]
    fn merge_requests_open_linked_first_and_home_last() {
        let mut st = opened(LinkState::new(
            "web",
            "7",
            "feature#7-feed",
            &["camp".into(), "api".into()],
        ));
        st.repo_mut("api").unwrap().status = RepoStatus::Skipped;
        assert_eq!(
            mr_open_order(&st, &["web".into(), "camp".into()]),
            ["camp", "web"]
        );
    }

    #[test]
    fn descriptions_close_the_home_issue_and_relate_the_others() {
        let mut st = opened(state());
        st.repo_mut("camp").unwrap().mr_url = Some("https://g/camp/-/merge_requests/4".into());
        let home = mr_description(&st, "web", "g/web", "Adds the feed.");
        assert!(home.starts_with("Closes #7\n\nAdds the feed."), "{home}");
        assert!(
            home.contains("## Related merge requests\n- camp: https://g/camp/-/merge_requests/4"),
            "{home}"
        );
        let camp = mr_description(&st, "camp", "g/web", "Reads the feed.");
        assert!(
            camp.starts_with("Related to g/web#7\n\nReads the feed."),
            "{camp}"
        );
        assert!(!camp.contains("Closes"), "{camp}");
        assert!(!camp.contains("- camp:"), "{camp}");
    }

    #[test]
    fn opening_stops_at_the_first_failure_and_a_rerun_opens_only_the_rest() {
        let d = tempfile::tempdir().unwrap();
        let mut st = opened(LinkState::new(
            "web",
            "7",
            "feature#7-feed",
            &["camp".into(), "api".into()],
        ));
        let order = vec!["api".to_string(), "camp".to_string(), "web".to_string()];
        let mut asked = Vec::new();
        let failure = open_merge_requests(&mut st, d.path(), &order, &mut |r| {
            asked.push(r.alias.clone());
            if r.alias == "camp" {
                Err("push rejected".into())
            } else {
                Ok(format!("https://g/{}/-/merge_requests/1", r.alias))
            }
        })
        .unwrap_err();
        assert_eq!(asked, ["api", "camp"]);
        assert_eq!(failure.alias, "camp");
        assert_eq!(failure.detail, "push rejected");
        assert_eq!(failure.opened, ["https://g/api/-/merge_requests/1"]);
        let saved = crate::link_state::load(d.path(), "web", "7")
            .unwrap()
            .unwrap();
        assert_eq!(saved.repo("api").unwrap().status, RepoStatus::MrOpened);
        assert_eq!(saved.repo("camp").unwrap().status, RepoStatus::Verified);

        let mut asked = Vec::new();
        open_merge_requests(&mut st, d.path(), &order, &mut |r| {
            asked.push(r.alias.clone());
            Ok(format!("https://g/{}/-/merge_requests/2", r.alias))
        })
        .unwrap();
        assert_eq!(asked, ["api", "camp", "web"], "an open one is pushed again");
        assert!(st.repos.iter().all(|r| r.status == RepoStatus::MrOpened));
        assert_eq!(
            st.repo("api").unwrap().mr_url.as_deref(),
            Some("https://g/api/-/merge_requests/1"),
            "and keeps its merge request"
        );
    }

    #[test]
    fn the_issue_comment_lists_every_merge_request() {
        let mut st = opened(LinkState::new(
            "web",
            "7",
            "feature#7-feed",
            &["camp".into(), "api".into()],
        ));
        st.repo_mut("web").unwrap().mr_url = Some("https://g/web/-/merge_requests/1".into());
        st.repo_mut("camp").unwrap().mr_url = Some("https://g/camp/-/merge_requests/2".into());
        let api = st.repo_mut("api").unwrap();
        api.status = RepoStatus::Skipped;
        api.reason = Some("already returns the field".into());
        let summaries: BTreeMap<String, String> = [
            ("web".to_string(), "Adds GET /feed.".to_string()),
            ("camp".to_string(), "Scrapes it.".to_string()),
        ]
        .into();
        let c = issue_comment(&st, &summaries);
        assert!(c.starts_with("Done: one merge request per project."), "{c}");
        assert!(
            c.contains("- **web**: https://g/web/-/merge_requests/1 - Adds GET /feed."),
            "{c}"
        );
        assert!(
            c.contains("- **camp**: https://g/camp/-/merge_requests/2 - Scrapes it."),
            "{c}"
        );
        assert!(
            c.contains("- **api**: no change needed - already returns the field"),
            "{c}"
        );
    }

    #[test]
    fn merged_and_closed_merge_requests_update_the_state() {
        let mut st = opened(LinkState::new(
            "web",
            "7",
            "feature#7-feed",
            &["camp".into(), "api".into()],
        ));
        for r in &mut st.repos {
            r.status = RepoStatus::MrOpened;
            r.mr_url = Some(format!("https://g/{}/-/merge_requests/3", r.alias));
        }
        let changed = sync_mr_states(&mut st, &mut |r| match r.alias.as_str() {
            "web" => Ok(Some(RepoStatus::Merged)),
            "camp" => Err("timeout".into()),
            _ => Ok(None),
        });
        assert!(changed);
        assert_eq!(st.repo("web").unwrap().status, RepoStatus::Merged);
        assert_eq!(st.repo("camp").unwrap().status, RepoStatus::MrOpened);
        assert_eq!(st.repo("api").unwrap().status, RepoStatus::MrOpened);
        assert!(!sync_mr_states(&mut st, &mut |_| Ok(None)));
    }

    #[test]
    fn the_home_branch_is_held_until_every_merge_request_is_done() {
        let d = tempfile::tempdir().unwrap();
        assert!(!holds_home_branch(d.path(), "web", "7"));
        let mut st = state();
        for r in &mut st.repos {
            r.status = RepoStatus::MrOpened;
            r.mr_url = Some("u".into());
        }
        crate::link_state::save(d.path(), &st).unwrap();
        assert!(holds_home_branch(d.path(), "web", "7"));
        assert!(!holds_home_branch(d.path(), "web", "8"));
        st.repo_mut("web").unwrap().status = RepoStatus::Merged;
        crate::link_state::save(d.path(), &st).unwrap();
        assert!(
            holds_home_branch(d.path(), "web", "7"),
            "camp is still open"
        );
        st.repo_mut("camp").unwrap().status = RepoStatus::Closed;
        crate::link_state::save(d.path(), &st).unwrap();
        assert!(!holds_home_branch(d.path(), "web", "7"));
        std::fs::write(crate::link_state::path(d.path(), "web", "7"), "{bad").unwrap();
        assert!(
            holds_home_branch(d.path(), "web", "7"),
            "an unreadable state holds"
        );
    }

    #[test]
    fn a_merged_linked_merge_request_leaves_needs_you() {
        let d = tempfile::tempdir().unwrap();
        let camp = repo(d.path(), "camp", "main");
        let cfg = config(d.path(), &camp);
        let memory = d.path().join("memory");
        let mut st = prepare(
            &cfg,
            &memory,
            "web",
            "7",
            "feature#7-feed",
            &["camp".to_string()],
        )
        .unwrap();
        for r in &mut st.repos {
            r.status = RepoStatus::MrOpened;
            r.mr_url = Some(format!("https://g/{}/-/merge_requests/3", r.alias));
        }
        crate::link_state::save(&memory, &st).unwrap();
        let root = Some(memory.as_path());
        crate::mr_watch::Watch {
            stopped: Some("review_limit".into()),
            needs_you: Some(json!({"reason": "review_limit"})),
            ..Default::default()
        }
        .save_for("web", 7, Some("camp"), root)
        .unwrap();
        let mut threads = crate::mr_threads::IssueThreads::default();
        let t: crate::mr_threads::ThreadState = serde_json::from_value(json!({
            "discussion_id": "d1", "last_note_id": 4, "status": "needs_you", "plan_summary": "",
            "confidence": null, "attempts": 1, "updated_at": ""
        }))
        .unwrap();
        threads.threads.insert("d1".into(), t);
        threads.save_for("web", 7, Some("camp"), root).unwrap();

        sweep_linked_sets(
            &cfg,
            &memory,
            &mut |r| Ok((r.alias == "camp").then_some(RepoStatus::Merged)),
            &mut |_| {},
        );
        let w = crate::mr_watch::Watch::load_for("web", 7, Some("camp"), root);
        assert_eq!(w.finished.as_deref(), Some("merged"));
        assert!(w.needs_you.is_none());
        let threads = crate::mr_threads::IssueThreads::load_for("web", 7, Some("camp"), root);
        assert_eq!(
            threads.threads["d1"].status,
            crate::mr_threads::ThreadStatus::Resolved
        );
    }

    #[test]
    fn a_finished_set_releases_its_linked_branches_and_forgets_its_state() {
        let d = tempfile::tempdir().unwrap();
        let camp = repo(d.path(), "camp", "main");
        let cfg = config(d.path(), &camp);
        let memory = d.path().join("memory");
        let mut st = prepare(
            &cfg,
            &memory,
            "web",
            "7",
            "feature#7-feed",
            &["camp".to_string()],
        )
        .unwrap();
        sh(Path::new(&camp), &["branch", "feature#7-feed"]);
        for r in &mut st.repos {
            r.status = RepoStatus::MrOpened;
            r.mr_url = Some(format!("https://g/{}/-/merge_requests/3", r.alias));
        }
        crate::link_state::save(&memory, &st).unwrap();

        let mut log = Vec::new();
        sweep_linked_sets(
            &cfg,
            &memory,
            &mut |r| Ok((r.alias == "web").then_some(RepoStatus::Merged)),
            &mut |l| log.push(l.to_string()),
        );
        let kept = crate::link_state::load(&memory, "web", "7")
            .unwrap()
            .unwrap();
        assert_eq!(
            kept.repo("web").unwrap().status,
            RepoStatus::Merged,
            "progress is saved"
        );
        assert!(!sh(Path::new(&camp), &["branch", "--list", "feature#7-feed"]).is_empty());

        sweep_linked_sets(
            &cfg,
            &memory,
            &mut |_| Ok(Some(RepoStatus::Closed)),
            &mut |l| log.push(l.to_string()),
        );
        assert!(sh(Path::new(&camp), &["branch", "--list", "feature#7-feed"]).is_empty());
        assert!(crate::linked_branches::claims(&camp).unwrap().is_empty());
        assert_eq!(crate::link_state::load(&memory, "web", "7").unwrap(), None);
        assert!(
            log.iter()
                .any(|l| l.contains("deleted feature#7-feed (camp")),
            "{log:?}"
        );
    }

    #[test]
    fn a_kept_linked_branch_keeps_the_state_for_the_next_sweep() {
        let d = tempfile::tempdir().unwrap();
        let camp = repo(d.path(), "camp", "main");
        let cfg = config(d.path(), &camp);
        let memory = d.path().join("memory");
        prepare(
            &cfg,
            &memory,
            "web",
            "7",
            "feature#7-feed",
            &["camp".to_string()],
        )
        .unwrap();
        let root = d.path().join("wt").display().to_string();
        let (wt, _) =
            crate::worktree::new_linked_worktree(&camp, "main", "web", "7", &root).unwrap();
        std::fs::write(Path::new(&wt).join("wip.txt"), "x").unwrap();
        let mut st = crate::link_state::load(&memory, "web", "7")
            .unwrap()
            .unwrap();
        for r in &mut st.repos {
            r.status = RepoStatus::Closed;
        }
        crate::link_state::save(&memory, &st).unwrap();
        let mut log = Vec::new();
        sweep_linked_sets(&cfg, &memory, &mut |_| Ok(None), &mut |l| {
            log.push(l.to_string())
        });
        assert!(Path::new(&wt).is_dir());
        assert!(crate::link_state::load(&memory, "web", "7")
            .unwrap()
            .is_some());
        assert!(
            log.iter().any(|l| l.contains("kept feature#7-feed (camp)")),
            "{log:?}"
        );
    }

    struct CheckFixture {
        _d: tempfile::TempDir,
        home: PathBuf,
        camp: PathBuf,
        work: PathBuf,
    }

    fn check_fixture(camp_test: &str) -> CheckFixture {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().join("handoffs/web-7.json");
        std::fs::create_dir_all(home.parent().unwrap()).unwrap();
        let camp = d.path().join("handoffs/web-7.camp.json");
        let work = d.path().join("wt/camp-web-issue-7");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join("Makefile"), format!("test:\n\t@{camp_test}\n")).unwrap();
        std::fs::write(
            crate::issue_phases::plan_path(&home),
            json!({"repos": [{"alias": "camp", "steps": ["s"], "work_dir": work.display().to_string()},
                             {"alias": "api", "steps": [], "reason": "none"}]})
            .to_string(),
        )
        .unwrap();
        std::fs::write(&home, json!({"action": "fix"}).to_string()).unwrap();
        CheckFixture {
            _d: d,
            home,
            camp,
            work,
        }
    }

    fn linked_check(
        f: &CheckFixture,
        alias: &str,
        handoff: &Path,
    ) -> crate::loop_result::VerificationResult {
        let project = json!({"local_path": "/c/x"});
        LinkedRepoCheck::new(alias, "7", &f.home, handoff, 30.0)
            .with_project(project)
            .check()
    }

    fn camp_fix(f: &CheckFixture) {
        std::fs::write(
            &f.camp,
            json!({"action": "fix", "verification": {"cwd": f.work.display().to_string(), "test": "make test"}})
                .to_string(),
        )
        .unwrap();
    }

    #[test]
    fn linked_checks_run_in_each_worktree_and_fail_the_set() {
        let f = check_fixture("false");
        camp_fix(&f);
        let r = linked_check(&f, "camp", &f.camp);
        assert_eq!(r.name, "project_commands:camp");
        assert!(!r.passed, "{}", r.output);
        std::fs::write(f.work.join("Makefile"), "test:\n\t@true\n").unwrap();
        assert!(linked_check(&f, "camp", &f.camp).passed);
    }

    #[test]
    fn a_planned_repo_without_a_fix_fails_only_when_the_home_has_one() {
        let f = check_fixture("true");
        let r = linked_check(&f, "camp", &f.camp);
        assert!(!r.passed && r.output.contains("no fix"), "{}", r.output);
        std::fs::write(&f.home, json!({"action": "escalate"}).to_string()).unwrap();
        assert!(linked_check(&f, "camp", &f.camp).passed);
    }

    #[test]
    fn a_skipped_or_unplanned_repo_has_nothing_to_check() {
        let f = check_fixture("false");
        let api = f.camp.with_file_name("web-7.api.json");
        let r = linked_check(&f, "api", &api);
        assert!(
            r.passed && r.evidence["vacuous"] == json!(true),
            "{}",
            r.output
        );
        std::fs::remove_file(crate::issue_phases::plan_path(&f.home)).unwrap();
        assert!(linked_check(&f, "camp", &f.camp).passed);
    }

    #[test]
    fn failing_repos_names_the_linked_repo_and_the_home_for_any_other_check() {
        let r = |name: &str, passed: bool| crate::loop_result::VerificationResult {
            name: name.into(),
            passed,
            exit_code: None,
            duration_ms: 0,
            output: String::new(),
            evidence: json!({}),
        };
        assert_eq!(
            failing_repos(
                &[
                    r("project_commands", true),
                    r("project_commands:camp", false)
                ],
                "web"
            ),
            ["camp"]
        );
        assert_eq!(
            failing_repos(
                &[
                    r("agent_review", false),
                    r("project_commands:camp", false),
                    r("project_commands:api", true)
                ],
                "web"
            ),
            ["web", "camp"]
        );
        assert_eq!(
            failing_repos(&[r("agent_review:camp", false)], "web"),
            ["camp"]
        );
        assert!(failing_repos(&[r("x", true)], "web").is_empty());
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

    #[test]
    fn an_open_merge_request_is_pushed_again_and_keeps_its_url() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = LinkState::new(
            "web",
            "7",
            "feature#7-x",
            &["web".to_string(), "camp".to_string()],
        );
        state.repo_mut("camp").unwrap().status = RepoStatus::MrOpened;
        state.repo_mut("camp").unwrap().mr_url = Some("https://gl/camp/1".into());
        let mut pushed = Vec::new();
        open_merge_requests(&mut state, dir.path(), &["camp".to_string()], &mut |r| {
            pushed.push(r.alias.clone());
            Ok(String::new())
        })
        .unwrap();
        assert_eq!(pushed, ["camp"]);
        assert_eq!(
            state.repo("camp").unwrap().mr_url.as_deref(),
            Some("https://gl/camp/1")
        );
    }

    #[test]
    fn a_linked_security_check_scans_the_linked_worktree() {
        let check = security_check(
            "camp",
            "7",
            Path::new("/h/camp.json"),
            Path::new("/wt/camp"),
            None,
        );
        assert_eq!(
            crate::loop_verifiers::Verifier::name(&check),
            "security_scan:camp"
        );
    }

    #[test]
    fn feedback_rounds_go_to_open_linked_merge_requests_whose_watch_runs() {
        let d = tempfile::tempdir().unwrap();
        let mut st = LinkState::new(
            "web",
            "7",
            "feature#7-x",
            &["camp".into(), "api".into(), "ops".into()],
        );
        for (alias, status, url) in [
            (
                "web",
                RepoStatus::MrOpened,
                Some("https://g/web/-/merge_requests/1"),
            ),
            (
                "camp",
                RepoStatus::MrOpened,
                Some("https://g/camp/-/merge_requests/5"),
            ),
            (
                "api",
                RepoStatus::Merged,
                Some("https://g/api/-/merge_requests/2"),
            ),
            (
                "ops",
                RepoStatus::MrOpened,
                Some("https://g/ops/-/merge_requests/3"),
            ),
        ] {
            let r = st.repo_mut(alias).unwrap();
            r.status = status;
            r.mr_url = url.map(str::to_owned);
        }
        let stopped = crate::mr_watch::Watch {
            stopped: Some("review_limit".into()),
            ..Default::default()
        };
        stopped
            .save_for("web", 7, Some("ops"), Some(d.path()))
            .unwrap();
        let targets: Vec<String> = feedback_targets(&st, Some(d.path()))
            .into_iter()
            .map(|r| r.alias)
            .collect();
        assert_eq!(targets, ["camp"]);
    }

    #[test]
    fn waves_run_a_repo_only_after_the_repos_it_depends_on() {
        let plan = json!({"repos": [
            {"alias": "web", "steps": ["s"]},
            {"alias": "camp", "steps": ["s"], "depends_on": ["web"]},
            {"alias": "api", "steps": ["s"]},
            {"alias": "ops", "steps": ["s"], "depends_on": ["camp", "api"]},
        ]});
        let all: Vec<String> = coder_order(&plan, "web");
        assert_eq!(
            waves(&plan, &all),
            [vec!["web", "api"], vec!["camp"], vec!["ops"]]
        );
        // A dependency outside the repos left to code (a retry) is already done.
        let retry = vec!["camp".to_string(), "ops".to_string()];
        assert_eq!(waves(&plan, &retry), [vec!["camp"], vec!["ops"]]);
    }
}
