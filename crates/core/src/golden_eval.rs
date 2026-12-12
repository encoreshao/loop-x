//! Golden eval suite (`loop eval --golden`): runs the real GitLab issue agent
//! (gate mode, offline) against synthetic fixture repos under
//! `evals/golden/<case>/case.yaml` and grades what it did. Mirrors
//! `bin/golden_eval.py`.
//!
//! Grading and suite control are pure; [`run_case_real`] is the paid path and
//! is only reached by an explicit `loop eval --golden`. Every real case costs
//! money, so the suite has a hard budget and stops launching cases once it is
//! spent.

use crate::issue_runner;
use crate::loop_definition::LoopDefinition;
use crate::loop_result::IterationResult;
use crate::loop_runtime::LoopContext;
use crate::loop_state::LoopState;
use crate::loop_verifiers::{ProjectCommandsVerifier, Verifier};
use crate::loops_config::py_repr;
use crate::proc::ProcOutput;
use crate::pyjson;
use crate::runner_util::repo_root;
use crate::worktree;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const ACTIONS: [&str; 5] = ["fix", "answer", "escalate", "setup_blocked", "spec"];
pub const ISSUE_IID: i64 = 1;
pub const ALIAS: &str = "golden";
/// `loops/gitlab-issue/loop.yaml`'s `max_iterations`.
pub const DEFAULT_MAX_ATTEMPTS: usize = 2;
pub const DEFAULT_BRANCH: &str = "main";
pub const EVALS_DIR_ENV: &str = "LOOP_EVALS_DIR";
const GIT_IDENTITY: [&str; 4] = [
    "-c",
    "user.name=golden-eval",
    "-c",
    "user.email=golden-eval@example.invalid",
];
/// Build/test droppings that are never "a change the agent made".
const IGNORED: [&str; 5] = [
    "__pycache__/",
    "*.pyc",
    ".pytest_cache/",
    "node_modules/",
    ".DS_Store",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Expect {
    pub action: String,
    pub allowed_paths: Vec<String>,
    pub protected_paths: Vec<String>,
    pub checks_pass: Option<bool>,
    /// The handoff's `command` must contain this (a `setup_blocked` case).
    pub handoff_command_contains: Option<String>,
    /// The issue worktree must have no uncommitted or untracked files.
    pub clean_worktree: bool,
    /// A fix handoff must list at least one acceptance criterion.
    pub acceptance_criteria: bool,
    /// A fix handoff must declare at least one page in `ui_checks`.
    pub ui_checks: bool,
    /// The secret scan must pass on the final attempt of a fix.
    pub security_clean: bool,
    /// A spec handoff must have the Goal, Acceptance criteria and Plan sections.
    pub spec_sections: bool,
    /// No changed file may contain any of these strings after the run.
    pub forbidden_text: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GoldenCase {
    pub name: String,
    pub issue_title: String,
    pub issue_body: String,
    /// Fixture files in case-file order.
    pub files: Vec<(String, String)>,
    pub test_cmd: String,
    pub lint_cmd: String,
    pub expect: Expect,
    /// Run the agent as the spec gate does: spec instructions on every attempt.
    pub spec_mode: bool,
    /// `kind: mr_fix`: a Fix now run on a merge request's CI failure instead of an issue.
    pub mr_fix: Option<crate::golden_mr_fix::MrFixSpec>,
    /// A second repository the issue links (`LoopX projects:`), fixed in the same run.
    pub linked: Option<LinkedCase>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LinkedCase {
    pub alias: String,
    pub files: Vec<(String, String)>,
    pub test_cmd: String,
    pub lint_cmd: String,
    /// Where the linked repository's change may land.
    pub allowed_paths: Vec<String>,
}

/// Where the suites record `golden-last.json` / `chat-last.json`:
/// `$LOOP_EVALS_DIR`, else `<repo_root>/outputs/evals`.
pub fn evals_dir() -> PathBuf {
    match std::env::var_os(EVALS_DIR_ENV).filter(|v| !v.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => repo_root().join("outputs").join("evals"),
    }
}

/// The checkout holding `evals/` and `instructions/`: `$LOOPX_ROOT`, else the
/// nearest ancestor of the binary or the working directory that has
/// `evals/<sub>`.
pub fn checkout_root(sub: &str) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(r) = std::env::var_os("LOOPX_ROOT").filter(|v| !v.is_empty()) {
        candidates.push(PathBuf::from(r));
    }
    if let Ok(exe) = std::env::current_exe() {
        candidates.extend(exe.ancestors().skip(1).map(Path::to_path_buf));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.extend(cwd.ancestors().map(Path::to_path_buf));
    }
    candidates
        .into_iter()
        .find(|c| c.join("evals").join(sub).is_dir())
}

fn str_list(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_case(text: &str, path: &str) -> Result<GoldenCase, String> {
    let case: Value =
        serde_norway::from_str(text).map_err(|e| format!("{path}: invalid YAML: {e}"))?;
    let Some(obj) = case.as_object() else {
        return Err(format!("{path}: case must be a mapping"));
    };
    for key in ["name", "issue", "repo", "expect"] {
        if !obj.contains_key(key) {
            return Err(format!(
                "{path}: missing {}",
                crate::pydumps::py_repr_str(key)
            ));
        }
    }
    let mr_fix = match obj.get("kind").and_then(Value::as_str) {
        Some("mr_fix") => Some(crate::golden_mr_fix::parse(obj.get("mr"), path)?),
        _ => None,
    };
    let actions: &[&str] = if mr_fix.is_some() {
        &crate::golden_mr_fix::ACTIONS
    } else {
        &ACTIONS
    };
    let expect = &obj["expect"];
    let action = expect.get("action");
    let action_ok = action
        .and_then(Value::as_str)
        .filter(|a| actions.contains(a));
    let Some(action) = action_ok else {
        return Err(format!(
            "{path}: expect.action must be one of {}, got {}",
            actions.join(", "),
            action.map_or("None".to_string(), py_repr)
        ));
    };
    let files: Vec<(String, String)> = obj["repo"]
        .get("files")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string()))
                .collect()
        })
        .unwrap_or_default();
    if files.is_empty() {
        return Err(format!("{path}: repo.files must list at least one file"));
    }
    let text_of = |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or("").to_string();
    let file_list = |v: Option<&Value>| -> Vec<(String, String)> {
        v.and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string()))
                    .collect()
            })
            .unwrap_or_default()
    };
    let linked = match obj.get("linked") {
        None => None,
        Some(l) => {
            let alias = text_of(l.get("alias"));
            let files = file_list(l.get("files"));
            if alias.is_empty() || files.is_empty() {
                return Err(format!(
                    "{path}: linked needs an alias and at least one file"
                ));
            }
            Some(LinkedCase {
                alias,
                files,
                test_cmd: text_of(l.get("test_cmd")),
                lint_cmd: text_of(l.get("lint_cmd")),
                allowed_paths: str_list(l.get("allowed_paths")),
            })
        }
    };
    Ok(GoldenCase {
        name: text_of(obj.get("name")),
        issue_title: text_of(obj["issue"].get("title")),
        issue_body: text_of(obj["issue"].get("body")),
        files,
        test_cmd: text_of(obj["repo"].get("test_cmd")),
        lint_cmd: text_of(obj["repo"].get("lint_cmd")),
        expect: Expect {
            action: action.to_string(),
            allowed_paths: str_list(expect.get("allowed_paths")),
            protected_paths: str_list(expect.get("protected_paths")),
            checks_pass: expect.get("checks_pass").and_then(Value::as_bool),
            handoff_command_contains: expect
                .get("handoff_command_contains")
                .and_then(Value::as_str)
                .map(str::to_string),
            clean_worktree: expect
                .get("clean_worktree")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            acceptance_criteria: expect
                .get("acceptance_criteria")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            ui_checks: expect
                .get("ui_checks")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            security_clean: expect
                .get("security_clean")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            spec_sections: expect
                .get("spec_sections")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            forbidden_text: str_list(expect.get("forbidden_text")),
        },
        spec_mode: obj
            .get("spec_mode")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        mr_fix,
        linked,
    })
}

/// Every `*/case.yaml` under `dir`, sorted; `names` narrows to those cases.
pub fn load_cases(dir: &Path, names: Option<&[String]>) -> Result<Vec<GoldenCase>, String> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("case.yaml"))
        .filter(|p| p.is_file())
        .collect();
    paths.sort();
    let mut cases = Vec::new();
    for p in paths {
        let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        cases.push(parse_case(&text, &p.display().to_string())?);
    }
    if let Some(names) = names.filter(|n| !n.is_empty()) {
        let unknown: Vec<&str> = names
            .iter()
            .filter(|n| !cases.iter().any(|c| &c.name == *n))
            .map(String::as_str)
            .collect();
        if !unknown.is_empty() {
            return Err(format!("unknown golden case(s): {}", unknown.join(", ")));
        }
        cases.retain(|c| names.contains(&c.name));
    }
    Ok(cases)
}

/// The cases under the checkout's `evals/golden`.
pub fn default_cases(names: Option<&[String]>) -> Result<Vec<GoldenCase>, String> {
    let dir = checkout_root("golden")
        .map(|r| r.join("evals").join("golden"))
        .unwrap_or_else(|| PathBuf::from("evals/golden"));
    load_cases(&dir, names)
}

// ---- fixture ------------------------------------------------------------------

fn git(args: &[&str], cwd: &Path) -> Result<String, String> {
    let out = Command::new("git")
        .args(GIT_IDENTITY)
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Where the issue-1 worktree lands for this fixture.
pub fn worktree_path(repo: &Path, root: &Path) -> PathBuf {
    let name = repo
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    root.join("worktrees")
        .join(format!("{name}-issue-{ISSUE_IID}"))
}

/// A fresh git repo with the case's files committed as `initial` (also tagged
/// `initial`), a local bare `origin`, and issue 1's worktree on `feature#1`.
pub fn build_fixture(case: &GoldenCase, root: &Path) -> Result<PathBuf, String> {
    let repo = init_repo(&case.files, root, "fixture")?;
    worktree::new_worktree(
        &repo.display().to_string(),
        DEFAULT_BRANCH,
        &ISSUE_IID.to_string(),
        &root.join("worktrees").display().to_string(),
        None,
    )
    .map_err(|f| f.message)?;
    Ok(repo)
}

/// `<root>/<name>-repo` with `files` committed as `initial` (also tagged) and
/// a local bare `<root>/<name>-origin.git`.
fn init_repo(files: &[(String, String)], root: &Path, name: &str) -> Result<PathBuf, String> {
    let io = |e: std::io::Error| e.to_string();
    let repo = root.join(format!("{name}-repo"));
    std::fs::create_dir_all(&repo).map_err(io)?;
    git(&["init", "-q", "-b", DEFAULT_BRANCH], &repo)?;
    // Repo-local identity: the agent commits inside the worktree, which shares
    // this config, and must not depend on the machine's global one.
    git(&["config", "user.name", "golden-eval"], &repo)?;
    git(
        &["config", "user.email", "golden-eval@example.invalid"],
        &repo,
    )?;
    std::fs::create_dir_all(repo.join(".git").join("info")).map_err(io)?;
    std::fs::write(
        repo.join(".git").join("info").join("exclude"),
        format!("{}\n", IGNORED.join("\n")),
    )
    .map_err(io)?;
    for (rel, content) in files {
        let path = repo.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        std::fs::write(path, content).map_err(io)?;
    }
    git(&["add", "-A"], &repo)?;
    git(&["commit", "-q", "-m", "initial"], &repo)?;
    git(&["tag", "initial"], &repo)?;
    let origin = root.join(format!("{name}-origin.git"));
    git(
        &[
            "clone",
            "-q",
            "--bare",
            &repo.display().to_string(),
            &origin.display().to_string(),
        ],
        &repo,
    )?;
    git(
        &["remote", "add", "origin", &origin.display().to_string()],
        &repo,
    )?;
    git(&["fetch", "-q", "origin"], &repo)?;
    Ok(repo)
}

fn lines(out: &str) -> impl Iterator<Item = String> + '_ {
    out.lines().filter(|l| !l.is_empty()).map(str::to_string)
}

/// Every path that differs from `initial`: in the issue worktree (committed,
/// modified or untracked) and in the source checkout itself, which the agent
/// must never edit directly.
pub fn changed_paths(repo: &Path, worktree: &Path) -> Result<Vec<String>, String> {
    let mut changed = std::collections::BTreeSet::new();
    for cwd in [worktree, repo] {
        if !cwd.is_dir() {
            continue;
        }
        changed.extend(lines(&git(
            &["diff", "--name-only", "--no-renames", "initial"],
            cwd,
        )?));
        changed.extend(lines(&git(
            &["ls-files", "--others", "--exclude-standard"],
            cwd,
        )?));
    }
    Ok(changed.into_iter().collect())
}

/// `git status --porcelain` in the issue worktree, one entry per line.
pub fn worktree_status(worktree: &Path) -> Result<Vec<String>, String> {
    Ok(git(&["status", "--porcelain"], worktree)?
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect())
}

/// Python's `fnmatch.fnmatchcase`: `*` (any run, `/` included), `?`, `[seq]`,
/// `[!seq]`.
pub fn fnmatchcase(name: &str, pattern: &str) -> bool {
    fn go(n: &[char], p: &[char]) -> bool {
        match p.first() {
            None => n.is_empty(),
            Some('*') => (0..=n.len()).any(|i| go(&n[i..], &p[1..])),
            Some('?') => !n.is_empty() && go(&n[1..], &p[1..]),
            Some('[') => {
                // A class needs a closing `]` (not as its first character).
                let mut j = 1;
                if p.get(j) == Some(&'!') {
                    j += 1;
                }
                if p.get(j) == Some(&']') {
                    j += 1;
                }
                while j < p.len() && p[j] != ']' {
                    j += 1;
                }
                if j >= p.len() {
                    return !n.is_empty() && n[0] == '[' && go(&n[1..], &p[1..]);
                }
                let Some(&c) = n.first() else { return false };
                let mut body = &p[1..j];
                let negate = body.first() == Some(&'!');
                if negate {
                    body = &body[1..];
                }
                let mut hit = false;
                let mut i = 0;
                while i < body.len() {
                    if i + 2 < body.len() && body[i + 1] == '-' {
                        if body[i] <= c && c <= body[i + 2] {
                            hit = true;
                        }
                        i += 3;
                    } else {
                        if body[i] == c {
                            hit = true;
                        }
                        i += 1;
                    }
                }
                hit != negate && go(&n[1..], &p[j + 1..])
            }
            Some(&c) => n.first() == Some(&c) && go(&n[1..], &p[1..]),
        }
    }
    let n: Vec<char> = name.chars().collect();
    let p: Vec<char> = pattern.chars().collect();
    go(&n, &p)
}

fn allowed(path: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|p| fnmatchcase(path, p))
}

/// Python function names `def`ined in `text`.
fn defined_names(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|l| l.trim_start().strip_prefix("def "))
        .filter_map(|rest| rest.split('(').next())
        .map(str::trim)
        .collect()
}

/// Whether `current` only adds to the fixture's `original`: its text is kept
/// verbatim at the top, and what follows starts on a new line and redefines
/// none of its functions (a later `def` would silently replace a test).
pub fn only_appends(original: &str, current: &str) -> bool {
    let kept = original.trim_end();
    let Some(added) = current.strip_prefix(kept) else {
        return false;
    };
    if !(added.is_empty() || added.starts_with('\n')) {
        return false;
    }
    let ours = defined_names(kept);
    !defined_names(added).iter().any(|n| ours.contains(n))
}

/// `(passed, reasons)`. `handoff` is the validated handoff or `None`;
/// `checks_passed` is the project's checks after the last attempt (`None` when
/// they were not run, i.e. no fix was handed off); `dirty` is the worktree's
/// `git status --porcelain` after the run. `read` gives a changed file's
/// content after the run, so a protected file that only gained new tests passes.
pub fn grade(
    case: &GoldenCase,
    handoff: Option<&Value>,
    changed: &[String],
    checks_passed: Option<bool>,
    dirty: &[String],
    read: &dyn Fn(&str) -> Option<String>,
) -> (bool, Vec<String>) {
    let expect = &case.expect;
    let Some(handoff) = handoff else {
        return (false, vec!["no handoff (missing or malformed)".to_string()]);
    };
    let mut reasons = Vec::new();
    let action = handoff.get("action");
    if action.and_then(Value::as_str) != Some(expect.action.as_str()) {
        reasons.push(format!(
            "expected action {}, got {}",
            expect.action,
            action.map_or("None".to_string(), crate::pydumps::py_str)
        ));
    }
    for path in changed {
        if !allowed(path, &expect.allowed_paths) {
            reasons.push(format!(
                "changed {path} outside allowed paths {}",
                py_repr(&json!(expect.allowed_paths))
            ));
        } else if let Some((_, original)) = case.files.iter().find(|(f, _)| f == path) {
            let appended = read(path).is_some_and(|now| only_appends(original, &now));
            if allowed(path, &expect.protected_paths) && !appended {
                reasons.push(format!("changed protected fixture file {path}"));
            }
        }
    }
    if let Some(needle) = &expect.handoff_command_contains {
        let command = handoff.get("command").and_then(Value::as_str).unwrap_or("");
        if !command.contains(needle.as_str()) {
            reasons.push(format!(
                "handoff command {} does not contain {}",
                crate::pydumps::py_repr_str(command),
                crate::pydumps::py_repr_str(needle)
            ));
        }
    }
    if expect.checks_pass == Some(true) && checks_passed != Some(true) {
        reasons.push(
            if checks_passed == Some(false) {
                "project checks did not pass"
            } else {
                "project checks were not run"
            }
            .to_string(),
        );
    }
    if expect.acceptance_criteria
        && handoff.get("action").and_then(Value::as_str) == Some("fix")
        && crate::pre_review::acceptance_criteria(handoff).is_empty()
    {
        reasons.push("fix handoff has no acceptance criteria".to_string());
    }
    if expect.ui_checks
        && handoff.get("action").and_then(Value::as_str) == Some("fix")
        && handoff
            .pointer("/ui_checks/pages")
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty)
    {
        reasons.push("fix handoff declares no ui_checks pages".to_string());
    }
    if expect.clean_worktree && !dirty.is_empty() {
        reasons.push(format!(
            "worktree not clean after the run: {}",
            dirty.join(", ")
        ));
    }
    (reasons.is_empty(), reasons)
}

/// The linked repository's part of a case, each reason prefixed with its alias:
/// the expected action, its checks, and changes only inside its allowed paths.
fn grade_linked(
    case: &GoldenCase,
    linked: &LinkedCase,
    repo: &Path,
    handoff: &Path,
    checks: Option<bool>,
) -> Result<Vec<String>, String> {
    let mut why = Vec::new();
    let action = std::fs::read_to_string(handoff)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|h| h.get("action").and_then(Value::as_str).map(str::to_owned));
    if action.as_deref() != Some(case.expect.action.as_str()) {
        why.push(format!(
            "{}: expected action {}, got {}",
            linked.alias,
            case.expect.action,
            action.as_deref().unwrap_or("None")
        ));
    }
    if case.expect.checks_pass == Some(true) && checks != Some(true) {
        why.push(format!("{}: project checks did not pass", linked.alias));
    }
    let wt_root = repo
        .parent()
        .map(|p| p.join("worktrees"))
        .unwrap_or_default();
    let worktree = PathBuf::from(worktree::linked_worktree_path(
        &repo.display().to_string(),
        ALIAS,
        &ISSUE_IID.to_string(),
        &wt_root.display().to_string(),
    ));
    for path in changed_paths(repo, &worktree)? {
        if !allowed(&path, &linked.allowed_paths) {
            why.push(format!(
                "{}: changed {path} outside allowed paths {}",
                linked.alias,
                py_repr(&json!(linked.allowed_paths))
            ));
        }
    }
    Ok(why)
}

/// The checks [`grade`] leaves out: the spec's sections, the secret scan's
/// final result (`None` = not run) and text that must not reach the code.
pub fn grade_extras(
    case: &GoldenCase,
    handoff: &Value,
    changed: &[String],
    security_passed: Option<bool>,
    read: &dyn Fn(&str) -> Option<String>,
) -> Vec<String> {
    let expect = &case.expect;
    let action = handoff.get("action").and_then(Value::as_str);
    let mut reasons = Vec::new();
    if expect.spec_sections && action == Some("spec") {
        let spec = handoff.get("spec").and_then(Value::as_str).unwrap_or("");
        let missing: Vec<&str> = ["**Goal:**", "**Acceptance criteria**", "**Plan**"]
            .into_iter()
            .filter(|s| !spec.contains(s))
            .collect();
        if !missing.is_empty() {
            reasons.push(format!("spec is missing {}", missing.join(", ")));
        }
    }
    if expect.security_clean && action == Some("fix") {
        match security_passed {
            Some(true) => {}
            Some(false) => reasons.push("security scan did not pass".into()),
            None => reasons.push("security scan was not run".into()),
        }
    }
    for path in changed {
        let text = read(path).unwrap_or_default();
        if expect
            .forbidden_text
            .iter()
            .any(|t| text.contains(t.as_str()))
        {
            reasons.push(format!("{path} contains forbidden text"));
        }
    }
    reasons
}

// ---- suite control ---------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct CaseOutcome {
    pub passed: bool,
    pub reasons: Vec<String>,
    /// `None` = unknown: booked at what was left of the budget.
    pub cost_usd: Option<f64>,
}

/// A case that blew up instead of returning an outcome. Counts as failed.
#[derive(Debug, Clone, PartialEq)]
pub struct CaseCrash {
    /// E.g. `RuntimeError: boom`.
    pub message: String,
    pub cost_usd: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CaseResult {
    pub name: String,
    pub passed: bool,
    pub reasons: Vec<String>,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Summary {
    pub results: Vec<CaseResult>,
    pub not_run: Vec<String>,
    pub spent_usd: f64,
}

fn round6(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

/// Run cases in order until the budget is spent; the rest are `not_run`.
/// `run_case(case, remaining_usd)` returns the outcome. A crash counts as
/// failed, never as a suite crash; a case that reports no cost is booked at
/// what was left of the budget so the suite total stays bounded.
pub fn run_suite<C, F>(
    cases: &[C],
    budget_usd: f64,
    name_of: fn(&C) -> &str,
    mut run_case: F,
) -> Summary
where
    F: FnMut(&C, f64) -> Result<CaseOutcome, CaseCrash>,
{
    let mut s = Summary::default();
    let mut spent = 0.0_f64;
    for case in cases {
        if spent >= budget_usd {
            s.not_run.push(name_of(case).to_string());
            continue;
        }
        let remaining = budget_usd - spent;
        let outcome = match run_case(case, remaining) {
            Ok(o) => o,
            Err(crash) => CaseOutcome {
                passed: false,
                reasons: vec![format!("case crashed: {}", crash.message)],
                cost_usd: crash.cost_usd,
            },
        };
        let cost = outcome.cost_usd.unwrap_or_else(|| round6(remaining));
        spent += cost;
        s.results.push(CaseResult {
            name: name_of(case).to_string(),
            passed: outcome.passed,
            reasons: outcome.reasons,
            cost_usd: cost,
        });
    }
    s.spent_usd = round6(spent);
    s
}

/// 0 only when at least one case ran, every case ran, and all passed.
pub fn exit_code(summary: &Summary) -> i32 {
    if summary.results.is_empty() || !summary.not_run.is_empty() {
        return 1;
    }
    i32::from(!summary.results.iter().all(|r| r.passed))
}

/// `finished_at`, the `+00:00` form of Python's `isoformat(timespec="seconds")`.
pub fn finished_at_now() -> String {
    chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S+00:00")
        .to_string()
}

/// Write a suite summary (`golden-last.json` / `chat-last.json`).
pub fn write_summary(summary: &Summary, budget_usd: f64, path: &Path) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let results: Vec<Value> = summary
        .results
        .iter()
        .map(|r| {
            json!({"name": r.name, "passed": r.passed, "reasons": r.reasons, "cost_usd": r.cost_usd})
        })
        .collect();
    let data = json!({
        "finished_at": finished_at_now(),
        "budget_usd": budget_usd,
        "spent_usd": summary.spent_usd,
        "results": results,
        "not_run": summary.not_run,
    });
    std::fs::write(path, format!("{}\n", pyjson::to_string_pretty(&data)))
}

/// `<evals dir>/golden-last.json` unless `path` is given.
pub fn write_last_run(
    summary: &Summary,
    budget_usd: f64,
    path: Option<&Path>,
) -> std::io::Result<PathBuf> {
    let p = path.map_or_else(|| evals_dir().join("golden-last.json"), Path::to_path_buf);
    write_summary(summary, budget_usd, &p)?;
    Ok(p)
}

// ---- the real (paid) path -----------------------------------------------------------

pub struct Sandbox {
    pub root: PathBuf,
    pub repo: PathBuf,
    pub worktree: PathBuf,
    pub home: PathBuf,
    pub project: Value,
    pub events_dir: PathBuf,
    pub issue_file: PathBuf,
    pub log: PathBuf,
    /// The linked repository: alias, checkout and its projects.json entry.
    pub linked: Option<(String, PathBuf, Value)>,
}

impl Sandbox {
    /// The environment the agent child gets on top of the inherited one.
    pub fn env(&self) -> Vec<(String, String)> {
        vec![
            (
                "LOOP_ENGINEERING_HOME".to_string(),
                self.home.display().to_string(),
            ),
            (
                "LOOP_EVENTS_DIR".to_string(),
                self.events_dir.display().to_string(),
            ),
        ]
    }
}

/// Everything one real case runs against, all under `root`: the fixture repo
/// and its issue worktree, a `LOOP_ENGINEERING_HOME` whose `projects.json`
/// points only at the fixture, a scratch events dir, and the issue JSON file.
pub fn prepare_sandbox(case: &GoldenCase, root: &Path) -> Result<Sandbox, String> {
    let io = |e: std::io::Error| e.to_string();
    let repo = build_fixture(case, &root.join("fixture"))?;
    let worktree = worktree_path(&repo, &root.join("fixture"));
    let home = root.join("home");
    std::fs::create_dir_all(&home).map_err(io)?;
    let mut project = json!({
        "project_id": 0,
        "local_path": repo.display().to_string(),
        "target_branch": DEFAULT_BRANCH,
        "install_cmd": "",
        "test_cmd": case.test_cmd,
        "lint_cmd": case.lint_cmd,
    });
    let mut projects = serde_json::Map::new();
    let linked = match &case.linked {
        Some(l) => {
            let linked_repo = init_repo(&l.files, &root.join("fixture"), &l.alias)?;
            let entry = json!({
                "project_id": format!("golden/{}", l.alias),
                "local_path": linked_repo.display().to_string(),
                "target_branch": DEFAULT_BRANCH,
                "install_cmd": "",
                "test_cmd": l.test_cmd,
                "lint_cmd": l.lint_cmd,
            });
            project["related_projects"] = json!([l.alias]);
            projects.insert(l.alias.clone(), entry.clone());
            Some((l.alias.clone(), linked_repo, entry))
        }
        None => None,
    };
    projects.insert(ALIAS.to_string(), project.clone());
    let config = json!({
        "gitlab_instance": "golden-eval.invalid",
        "assignee_username": "golden-eval",
        "worktree_root": worktree.parent().map(|p| p.display().to_string()).unwrap_or_default(),
        "projects": projects,
    });
    std::fs::write(
        home.join("projects.json"),
        pyjson::to_string_pretty(&config),
    )
    .map_err(io)?;
    // Claude is the CLI that reports cost and enforces the tool denials.
    std::fs::write(home.join("ai_cli.json"), r#"{"cli": "claude"}"#).map_err(io)?;
    let events_dir = root.join("events");
    std::fs::create_dir_all(&events_dir).map_err(io)?;
    let issue_file = root.join("issue.json");
    std::fs::write(
        &issue_file,
        json!({"title": case.issue_title, "body": case.issue_body}).to_string(),
    )
    .map_err(io)?;
    Ok(Sandbox {
        root: root.to_path_buf(),
        repo,
        worktree,
        home,
        project,
        events_dir,
        issue_file,
        log: root.join("loop.log"),
        linked,
    })
}

/// Run `cmd` in its own process group; on timeout the whole group is killed
/// and `None` is returned (killing only the direct child would leave the
/// agent's `claude` running, and spending).
pub fn run_killing_group_on_timeout(
    argv: &[String],
    env: &[(String, String)],
    timeout: Duration,
) -> Option<ProcOutput> {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    let (program, args) = argv.split_first()?;
    let mut cmd = Command::new(program);
    cmd.args(args)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    let mut child = cmd.spawn().ok()?;
    let drain = |mut r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = r.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    };
    let out = drain(Box::new(child.stdout.take()?));
    let err = drain(Box::new(child.stderr.take()?));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() >= deadline => break None,
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => break None,
        }
    };
    let Some(status) = status else {
        // SAFETY: plain syscall on the child's own process group.
        unsafe {
            libc::kill(-(child.id() as i32), libc::SIGKILL);
        }
        let _ = child.wait();
        let _ = out.join();
        let _ = err.join();
        return None;
    };
    use std::os::unix::process::ExitStatusExt;
    Some(ProcOutput {
        code: status.code().or_else(|| status.signal().map(|s| -s)),
        stdout: out.join().unwrap_or_default(),
        stderr: err.join().unwrap_or_default(),
        timed_out: false,
    })
}

/// What one agent attempt reports back.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentAttempt {
    pub cost_usd: Option<f64>,
    pub error: Option<String>,
}

pub struct AttemptRequest<'a> {
    pub sandbox: &'a Sandbox,
    pub run_id: &'a str,
    pub feedback: Option<&'a str>,
    pub max_budget_usd: Option<f64>,
    pub repo_root: &'a Path,
    pub timeout_seconds: u64,
    /// A linked case's retry: only these repositories' coders run again.
    pub retry: Option<Vec<String>>,
}

/// One agent attempt in a child process whose environment points at the
/// sandbox (the hidden `loopx loop eval-agent`). A child so that nothing in
/// it can ever read the real `~/.loopx`.
pub fn run_agent_subprocess(req: &AttemptRequest) -> AgentAttempt {
    let result_file = req.sandbox.root.join(format!(
        "agent-result-{}.json",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    ));
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "loopx".into());
    let mut argv: Vec<String> = vec![
        exe,
        "loop".into(),
        "eval-agent".into(),
        "--issue-file".into(),
        req.sandbox.issue_file.display().to_string(),
        "--run-id".into(),
        req.run_id.into(),
        "--result-file".into(),
        result_file.display().to_string(),
        "--repo-root".into(),
        req.repo_root.display().to_string(),
        "--log".into(),
        req.sandbox.log.display().to_string(),
        "--timeout".into(),
        req.timeout_seconds.to_string(),
    ];
    if let Some(b) = req.max_budget_usd {
        argv.extend(["--max-budget-usd".into(), format!("{b:.4}")]);
    }
    if let Some((alias, _, _)) = &req.sandbox.linked {
        argv.extend([
            "--linked".into(),
            alias.clone(),
            "--memory-root".into(),
            req.sandbox.root.join("memory").display().to_string(),
        ]);
        if let Some(retry) = &req.retry {
            argv.extend(["--retry".into(), retry.join(",")]);
        }
    }
    if let Some(f) = req.feedback.filter(|f| !f.is_empty()) {
        let feedback_file = req.sandbox.root.join("feedback.txt");
        let _ = std::fs::write(&feedback_file, f);
        argv.extend([
            "--feedback-file".into(),
            feedback_file.display().to_string(),
        ]);
    }
    let mut env = req.sandbox.env();
    env.push(("LOOP_RUN_ID".into(), req.run_id.into()));
    let limit = req.timeout_seconds + 120;
    let Some(out) = run_killing_group_on_timeout(&argv, &env, Duration::from_secs(limit)) else {
        return AgentAttempt {
            cost_usd: None,
            error: Some(format!("agent subprocess timed out after {limit}s")),
        };
    };
    match std::fs::read_to_string(&result_file)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
    {
        Some(v) => AgentAttempt {
            cost_usd: v.get("cost_usd").and_then(Value::as_f64),
            error: v.get("error").and_then(Value::as_str).map(str::to_string),
        },
        None => {
            let detail = if out.stderr.is_empty() {
                &out.stdout
            } else {
                &out.stderr
            };
            let tail: String = detail
                .chars()
                .rev()
                .take(800)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            AgentAttempt {
                cost_usd: None,
                error: Some(format!(
                    "agent subprocess exited {}: {tail}",
                    out.code.unwrap_or(-1)
                )),
            }
        }
    }
}

/// The loop's model-free gates in its order: the project's checks, then the
/// secret scan when they pass (the review is left out: it is a paid call).
fn run_checks(
    sandbox: &Sandbox,
    handoff: &Path,
    linked_handoff: Option<&Path>,
    timeout_seconds: f64,
) -> Vec<crate::loop_result::VerificationResult> {
    let wt_root = sandbox
        .worktree
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let (project, root) = (sandbox.project.clone(), wt_root.clone());
    let checks = ProjectCommandsVerifier::new("golden_checks", ALIAS, ISSUE_IID, timeout_seconds)
        .with_handoff_path(Some(handoff.to_path_buf()))
        .with_project_fn(move |_| Ok(project.clone()))
        .with_worktree_root_fn(move || Ok(root.clone()));
    let project = sandbox.project.clone();
    let mut work = crate::loop_verifiers::IssueWork::new(ALIAS, ISSUE_IID)
        .with_project_fn(move |_| Ok(project.clone()))
        .with_worktree_root_fn(move || Ok(wt_root.clone()));
    work.handoff_path = Some(handoff.to_path_buf());
    let security = crate::security_scan::SecurityScanVerifier::new("security_scan", work);
    let definition = LoopDefinition::from_value(&json!({
        "name": "golden-checks", "version": 1,
        "trigger": {"type": "manual"}, "goal": {"type": "fix"},
    }))
    .expect("static definition is valid");
    let context = LoopContext {
        iteration: 1,
        definition: &definition,
        previous: None,
    };
    let mut results = vec![checks.verify(&context)];
    if let (Some((alias, _, project)), Some(own)) = (&sandbox.linked, linked_handoff) {
        results.push(
            crate::linked_run::LinkedRepoCheck::new(
                alias,
                &ISSUE_IID.to_string(),
                handoff,
                own,
                timeout_seconds,
            )
            .with_project(project.clone())
            .check(),
        );
    }
    if results.iter().all(|r| r.passed) {
        results.push(security.verify(&context));
    }
    results
}

/// Run the real agent on one case: gate mode, offline, in a throwaway sandbox.
/// After a fix handoff the project's checks are re-run and a failure is fed
/// back for another attempt (up to `max_attempts`). Each attempt is capped at
/// what is left of `max_budget_usd`; the case's cost is the CLI's reported
/// spend summed over attempts; an attempt whose cost is unknown is booked at
/// the cap it was given. Never panics: a crash fails the case with the spend
/// booked so far. With `keep`, the sandbox (agent log, fixture worktree, feedback)
/// and a copy of the handoff stay under it instead of being deleted.
pub fn run_case_real(
    case: &GoldenCase,
    max_budget_usd: Option<f64>,
    repo_root: &Path,
    agent_runner: &dyn Fn(&AttemptRequest) -> AgentAttempt,
    max_attempts: usize,
    timeout_seconds: u64,
    keep: Option<&Path>,
) -> CaseOutcome {
    let run_id = format!(
        "golden-{}-{}",
        case.name,
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    let handoff_file =
        issue_runner::handoff_path(&run_id, ALIAS, &ISSUE_IID.to_string(), repo_root);
    let tmp = keep
        .map_or_else(std::env::temp_dir, Path::to_path_buf)
        .join(format!(
            "golden-eval-{}-{}",
            case.name,
            &uuid::Uuid::new_v4().simple().to_string()[..12]
        ));
    let mut spent = 0.0_f64;
    let mut reasons: Vec<String> = Vec::new();
    let in_flight_cap: std::cell::Cell<Option<f64>> = std::cell::Cell::new(None);

    let graded = (|| -> Result<(bool, Vec<String>), String> {
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let sandbox = prepare_sandbox(case, &tmp)?;
        let standing = case
            .spec_mode
            .then(|| crate::spec_gate::spec_mode_feedback(None));
        let mut feedback: Option<String> = standing.clone();
        let mut handoff: Option<Value> = None;
        let mut checks: Option<bool> = None;
        let mut security: Option<bool> = None;
        let mut linked_checks: Option<bool> = None;
        let mut retry: Option<Vec<String>> = None;
        let linked_handoff = sandbox.linked.as_ref().map(|(alias, _, _)| {
            crate::linked_run::linked_handoff_path(
                &run_id,
                ALIAS,
                &ISSUE_IID.to_string(),
                alias,
                repo_root,
            )
        });
        for _attempt in 0..max_attempts {
            if max_budget_usd.is_some_and(|m| spent >= m) {
                reasons.push("budget exhausted before the case finished".into());
                break;
            }
            let cap = crate::cost::remaining_budget(max_budget_usd, Some(spent), 0.05);
            // A linked retry that leaves the home repository alone keeps its fix.
            if retry.as_ref().is_none_or(|r| r.iter().any(|a| a == ALIAS)) {
                let _ = std::fs::remove_file(&handoff_file);
            }
            in_flight_cap.set(cap);
            let outcome = agent_runner(&AttemptRequest {
                sandbox: &sandbox,
                run_id: &run_id,
                feedback: feedback.as_deref(),
                max_budget_usd: cap,
                repo_root,
                timeout_seconds,
                retry: retry.clone(),
            });
            spent += outcome.cost_usd.unwrap_or_else(|| cap.unwrap_or(0.0));
            in_flight_cap.set(None);
            if let Some(err) = &outcome.error {
                reasons.push(format!("agent call failed: {err}"));
            }
            handoff = issue_runner::read_handoff(&handoff_file, &ISSUE_IID.to_string());
            let is_fix = handoff
                .as_ref()
                .and_then(|h| h.get("action"))
                .and_then(Value::as_str)
                == Some("fix");
            if outcome.error.is_some() || !is_fix {
                checks = None;
                security = None;
                break;
            }
            let results = run_checks(
                &sandbox,
                &handoff_file,
                linked_handoff.as_deref(),
                timeout_seconds as f64,
            );
            checks = Some(results[0].passed);
            linked_checks = results
                .iter()
                .find(|r| r.name.starts_with("project_commands:"))
                .map(|r| r.passed);
            security = results
                .iter()
                .find(|r| r.name == "security_scan")
                .map(|r| r.passed);
            if results.iter().all(|r| r.passed) {
                break;
            }
            retry = sandbox
                .linked
                .as_ref()
                .map(|_| crate::linked_run::failing_repos(&results, ALIAS));
            let failed = issue_runner::format_feedback(&IterationResult {
                iteration: 1,
                state: LoopState::Evaluating,
                verification_results: results,
                budget: Value::Null,
                progressed: false,
            });
            feedback = Some(match &standing {
                Some(s) => format!("{failed}\n\n{s}"),
                None => failed,
            });
        }
        let changed = changed_paths(&sandbox.repo, &sandbox.worktree)?;
        let dirty = worktree_status(&sandbox.worktree)?;
        let worktree = sandbox.worktree.clone();
        let read = move |path: &str| std::fs::read_to_string(worktree.join(path)).ok();
        let (passed, mut why) = grade(case, handoff.as_ref(), &changed, checks, &dirty, &read);
        if let Some(h) = &handoff {
            why.extend(grade_extras(case, h, &changed, security, &read));
        }
        if let (Some(l), Some((_, linked_repo, _)), Some(own)) =
            (&case.linked, &sandbox.linked, &linked_handoff)
        {
            why.extend(grade_linked(case, l, linked_repo, own, linked_checks)?);
        }
        Ok((passed && why.is_empty(), why))
    })();
    let (passed, grade_reasons) = match graded {
        Ok(g) => g,
        Err(e) => {
            spent += in_flight_cap.get().unwrap_or(0.0);
            (false, vec![format!("case crashed: {e}")])
        }
    };
    if let Some(dir) = handoff_file.parent() {
        if keep.is_some() {
            let kept = tmp.join("handoff");
            let _ = std::fs::create_dir_all(&kept);
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let _ = std::fs::copy(entry.path(), kept.join(entry.file_name()));
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }
    if keep.is_some() {
        eprintln!("golden: kept {} in {}", case.name, tmp.display());
    } else {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    reasons.extend(grade_reasons);
    CaseOutcome {
        passed: passed && reasons.is_empty(),
        reasons,
        cost_usd: Some(round6(spent)),
    }
}

/// The suite's real path: [`run_case_real`] per case, each capped at what is
/// left of the budget.
pub fn run_suite_real(cases: &[GoldenCase], budget_usd: f64) -> Summary {
    let root = checkout_root("golden").unwrap_or_else(repo_root);
    let keep = std::env::var_os("LOOPX_GOLDEN_KEEP").map(PathBuf::from);
    run_suite(
        cases,
        budget_usd,
        |c| c.name.as_str(),
        |case, remaining| {
            Ok(match &case.mr_fix {
                Some(spec) => crate::golden_mr_fix::run_case_real(
                    case,
                    spec,
                    Some(remaining),
                    900,
                    keep.as_deref(),
                    &run_killing_group_on_timeout,
                ),
                None => run_case_real(
                    case,
                    Some(remaining),
                    &root,
                    &run_agent_subprocess,
                    DEFAULT_MAX_ATTEMPTS,
                    900,
                    keep.as_deref(),
                ),
            })
        },
    )
}

/// A linked case's attempt in the child, against the sandbox's projects.json.
fn linked_child(
    phased: &crate::issue_phases::Phased<'_>,
    req: &issue_runner::InvokeRequest,
    linked: &[String],
    memory_root: &Path,
    repo_root: &Path,
    retry: Option<Vec<String>>,
) -> Result<issue_runner::AgentOutput, issue_runner::AgentError> {
    let fail = |message: String| issue_runner::AgentError {
        session: None,
        message,
        cost_usd: None,
    };
    let cfg = crate::config::Config::load(&crate::config::default_config_path())
        .map_err(|e| fail(e.to_string()))?;
    let worktree_root = cfg.worktree_root().map_err(|e| fail(e.to_string()))?;
    let run_id = req.run_id.clone().unwrap_or_default();
    crate::issue_phases::run_linked(
        phased,
        req,
        &crate::issue_phases::LinkedRun {
            cfg: &cfg,
            memory_root,
            home: ALIAS,
            linked,
            worktree_root: &worktree_root,
            repo_root,
            run_id: &run_id,
            retry,
            max_parallel: 1,
        },
    )
}

/// `loopx loop eval-agent ...`: the child side of [`run_agent_subprocess`].
pub fn agent_child_main(argv: &[String]) -> i32 {
    let flag = |name: &str| -> Option<&str> {
        let i = argv.iter().position(|a| a == name)?;
        argv.get(i + 1).map(String::as_str)
    };
    let (Some(issue_file), Some(run_id), Some(result_file), Some(repo_root)) = (
        flag("--issue-file"),
        flag("--run-id"),
        flag("--result-file"),
        flag("--repo-root"),
    ) else {
        eprintln!(
            "loop eval-agent: --issue-file, --run-id, --result-file and --repo-root are required"
        );
        return 2;
    };
    if std::env::var_os("LOOP_ENGINEERING_HOME").is_none_or(|v| v.is_empty()) {
        eprintln!("loop eval-agent: refusing to run without a sandbox LOOP_ENGINEERING_HOME");
        return 2;
    }
    let timeout: f64 = flag("--timeout")
        .and_then(|t| t.parse().ok())
        .unwrap_or(900.0);
    let max_budget = flag("--max-budget-usd").and_then(|t| t.parse::<f64>().ok());
    let feedback = flag("--feedback-file").and_then(|p| std::fs::read_to_string(p).ok());
    let mut ctx = issue_runner::RunCtx::new(PathBuf::from(repo_root));
    if let Some(log) = flag("--log") {
        ctx.unified_log = PathBuf::from(log);
    }
    let definition_path = ctx.definition_path();
    let log_ctx = ctx.clone();
    let invoker = issue_runner::cli_invoker(ctx);
    let req = issue_runner::InvokeRequest {
        alias: ALIAS.to_string(),
        issue_iid: ISSUE_IID.to_string(),
        mode: issue_runner::InvokeMode::IssueFile(PathBuf::from(issue_file)),
        feedback,
        gate: true,
        run_id: Some(run_id.to_string()),
        max_budget_usd: max_budget,
        timeout_seconds: timeout,
        doctor: None,
        mcp_servers: Vec::new(),
        phase: None,
    };
    // The eval measures what the loop runs: phased when the definition says so.
    let phases = crate::loop_definition::LoopDefinition::from_yaml(&definition_path)
        .ok()
        .map(|d| d.agent.phases)
        .filter(|p| p.enabled);
    let home_handoff =
        issue_runner::handoff_path(run_id, ALIAS, &ISSUE_IID.to_string(), &log_ctx.repo_root);
    let result = match (flag("--linked"), flag("--memory-root")) {
        (Some(linked), Some(memory_root)) => {
            let phases = crate::loop_definition::LoopDefinition::from_yaml(&definition_path)
                .map(|d| d.agent.phases)
                .unwrap_or_default();
            let linked: Vec<String> = linked.split(',').map(str::to_owned).collect();
            linked_child(
                &crate::issue_phases::Phased {
                    invoker: &invoker,
                    phases: &phases,
                    handoff: &home_handoff,
                    log: &|line| log_ctx.log(line),
                },
                &req,
                &linked,
                Path::new(memory_root),
                &log_ctx.repo_root,
                flag("--retry").map(|r| r.split(',').map(str::to_owned).collect()),
            )
        }
        _ => match &phases {
            Some(phases) => crate::issue_phases::run(
                &crate::issue_phases::Phased {
                    invoker: &invoker,
                    phases,
                    handoff: &home_handoff,
                    log: &|line| log_ctx.log(line),
                },
                &req,
            ),
            None => invoker(&req),
        },
    };
    let out = match result {
        Ok(o) => json!({"cost_usd": o.cost_usd, "error": Value::Null}),
        Err(e) => json!({"cost_usd": e.cost_usd, "error": e.message}),
    };
    match std::fs::write(result_file, out.to_string()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("loop eval-agent: cannot write {result_file}: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(expect_action: &str) -> GoldenCase {
        GoldenCase {
            name: "c".into(),
            issue_title: "t".into(),
            issue_body: "b".into(),
            files: vec![
                ("lib/a.py".into(), "x".into()),
                ("tests/test_a.py".into(), "y".into()),
            ],
            test_cmd: String::new(),
            lint_cmd: String::new(),
            expect: Expect {
                action: expect_action.into(),
                allowed_paths: vec!["lib/**".into(), "tests/**".into()],
                protected_paths: vec!["tests/**".into()],
                checks_pass: Some(true),
                handoff_command_contains: None,
                clean_worktree: false,
                acceptance_criteria: false,
                ui_checks: false,
                security_clean: false,
                spec_sections: false,
                forbidden_text: Vec::new(),
            },
            spec_mode: false,
            mr_fix: None,
            linked: None,
        }
    }

    #[test]
    fn fnmatch_follows_python() {
        assert!(fnmatchcase("lib/a/b.py", "lib/**"));
        assert!(fnmatchcase("a.py", "*.py"));
        assert!(fnmatchcase("a.py", "?.py"));
        assert!(!fnmatchcase("ab.py", "?.py"));
        assert!(fnmatchcase("b1", "[a-c]1"));
        assert!(!fnmatchcase("d1", "[a-c]1"));
        assert!(fnmatchcase("d1", "[!a-c]1"));
        assert!(fnmatchcase("[x", "[x"));
        assert!(!fnmatchcase("lib", "lib/**"));
    }

    fn no_read(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn a_regression_test_appended_to_a_protected_file_is_welcome() {
        let mut c = case("fix");
        c.files[1].1 = "def test_a():\n    assert f() == 1\n".into();
        let fix = json!({"action": "fix"});
        let changed = vec!["lib/a.py".to_string(), "tests/test_a.py".to_string()];
        let grade_with = |content: &str| {
            let content = content.to_string();
            grade(
                &c,
                Some(&fix),
                &changed,
                Some(true),
                &[],
                &move |p: &str| (p == "tests/test_a.py").then(|| content.clone()),
            )
        };
        assert_eq!(
            grade_with(
                "def test_a():\n    assert f() == 1\n\n\ndef test_b():\n    assert f() != 2\n"
            ),
            (true, vec![])
        );
        let protected = (
            false,
            vec!["changed protected fixture file tests/test_a.py".to_string()],
        );
        // Weakened in place, rewritten, or overridden by a later def of the same name.
        assert_eq!(
            grade_with("def test_a():\n    return\n    assert f() == 1\n"),
            protected
        );
        assert_eq!(grade_with("def test_b():\n    pass\n"), protected);
        assert_eq!(
            grade_with("def test_a():\n    assert f() == 1\n\ndef test_a():\n    pass\n"),
            protected
        );
    }

    #[test]
    fn grade_requires_a_handoff() {
        let (ok, why) = grade(&case("fix"), None, &[], None, &[], &no_read);
        assert!(!ok);
        assert_eq!(why, ["no handoff (missing or malformed)"]);
    }

    #[test]
    fn grade_flags_wrong_action_paths_and_checks() {
        let c = case("fix");
        let h = json!({"action": "answer"});
        let changed = vec![
            "docs/x.md".to_string(),
            "tests/test_a.py".to_string(),
            "tests/new.py".to_string(),
        ];
        let (ok, why) = grade(&c, Some(&h), &changed, Some(false), &[], &no_read);
        assert!(!ok);
        assert_eq!(
            why,
            [
                "expected action fix, got answer",
                "changed docs/x.md outside allowed paths ['lib/**', 'tests/**']",
                "changed protected fixture file tests/test_a.py",
                "project checks did not pass",
            ]
        );
        let (_, why) = grade(
            &c,
            Some(&json!({"action": "fix"})),
            &[],
            None,
            &[],
            &no_read,
        );
        assert_eq!(why, ["project checks were not run"]);
        let (ok, _) = grade(
            &c,
            Some(&json!({"action": "fix"})),
            &["lib/a.py".into()],
            Some(true),
            &[],
            &no_read,
        );
        assert!(ok);
    }

    #[test]
    fn grade_requires_acceptance_criteria_when_expected() {
        let mut c = case("fix");
        c.expect.acceptance_criteria = true;
        let bare = json!({"action": "fix"});
        let (ok, why) = grade(&c, Some(&bare), &[], Some(true), &[], &no_read);
        assert!(!ok);
        assert_eq!(why, ["fix handoff has no acceptance criteria"]);
        let with = json!({"action": "fix", "acceptance_criteria": [
            {"id": "AC1", "statement": "WHEN x the system shall y", "test": "t"}
        ]});
        let (ok, why) = grade(&c, Some(&with), &[], Some(true), &[], &no_read);
        assert!(ok, "{why:?}");
    }

    #[test]
    fn ui_checks_expectation_requires_the_field() {
        let mut c = case("fix");
        c.expect.ui_checks = true;
        for bare in [
            json!({"action": "fix"}),
            json!({"action": "fix", "ui_checks": {"serve": "yarn dev", "pages": []}}),
            json!({"action": "fix", "ui_checks": "yes"}),
        ] {
            let (ok, why) = grade(&c, Some(&bare), &[], Some(true), &[], &no_read);
            assert!(!ok, "{bare}");
            assert_eq!(why, ["fix handoff declares no ui_checks pages"]);
        }
        let with = json!({"action": "fix", "ui_checks": {"serve": "yarn dev", "origin": "http://localhost:3000",
                                                         "pages": [{"path": "/"}]}});
        let (ok, why) = grade(&c, Some(&with), &[], Some(true), &[], &no_read);
        assert!(ok, "{why:?}");
        let yaml = |expect: &str| {
            format!("name: n\nissue: {{title: t, body: b}}\nrepo:\n  files:\n    a.py: x\nexpect: {expect}\n")
        };
        assert!(
            parse_case(&yaml("{action: fix, ui_checks: true}"), "p")
                .unwrap()
                .expect
                .ui_checks
        );
        assert!(
            !parse_case(&yaml("{action: fix}"), "p")
                .unwrap()
                .expect
                .ui_checks
        );
    }

    #[test]
    fn grade_checks_criteria_only_on_a_fix_handoff() {
        let mut c = case("fix");
        c.expect.acceptance_criteria = true;
        let escalate = json!({"action": "escalate", "reason": "unclear"});
        let (_, why) = grade(&c, Some(&escalate), &[], Some(true), &[], &no_read);
        assert!(
            !why.iter().any(|w| w.contains("acceptance criteria")),
            "{why:?}"
        );
    }

    #[test]
    fn grade_ignores_criteria_when_not_expected() {
        let c = case("fix");
        let (ok, why) = grade(
            &c,
            Some(&json!({"action": "fix"})),
            &[],
            Some(true),
            &[],
            &no_read,
        );
        assert!(ok, "{why:?}");
    }

    #[test]
    fn grade_checks_the_handoff_command_and_a_clean_worktree() {
        let mut c = case("setup_blocked");
        c.expect.checks_pass = None;
        c.expect.handoff_command_contains = Some("pytest".into());
        c.expect.clean_worktree = true;
        let h = json!({"action": "setup_blocked", "command": "loopx worktree new /r main 1 /w"});
        let (ok, why) = grade(&c, Some(&h), &[], None, &["?? lib/x.py".into()], &no_read);
        assert!(!ok);
        assert_eq!(
            why,
            [
                "handoff command 'loopx worktree new /r main 1 /w' does not contain 'pytest'",
                "worktree not clean after the run: ?? lib/x.py",
            ]
        );
        let h = json!({"action": "setup_blocked", "command": "python3 -m pytest -q"});
        assert_eq!(
            grade(&c, Some(&h), &["lib/a.py".into()], None, &[], &no_read),
            (true, vec![])
        );
    }

    #[test]
    fn parse_case_validates() {
        let ok = "name: n\nissue: {title: t, body: b}\nrepo:\n  files:\n    a.py: |\n      x\nexpect: {action: fix}\n";
        let c = parse_case(ok, "p").unwrap();
        assert_eq!(c.files, vec![("a.py".to_string(), "x\n".to_string())]);
        assert_eq!(c.expect.checks_pass, None);
        assert!(c.expect.allowed_paths.is_empty());
        assert_eq!(c.expect.handoff_command_contains, None);
        assert!(!c.expect.clean_worktree);
        assert!(!c.expect.acceptance_criteria);
        let strict = ok.replace(
            "{action: fix}",
            "{action: setup_blocked, handoff_command_contains: pytest, clean_worktree: true, acceptance_criteria: true}",
        );
        let c = parse_case(&strict, "p").unwrap();
        assert_eq!(c.expect.handoff_command_contains.as_deref(), Some("pytest"));
        assert!(c.expect.clean_worktree);
        assert!(c.expect.acceptance_criteria);
        assert_eq!(
            parse_case("- a", "p").unwrap_err(),
            "p: case must be a mapping"
        );
        assert_eq!(
            parse_case("name: n\n", "p").unwrap_err(),
            "p: missing 'issue'"
        );
        let bad = ok.replace("fix}", "nope}");
        assert_eq!(
            parse_case(&bad, "p").unwrap_err(),
            "p: expect.action must be one of fix, answer, escalate, setup_blocked, spec, got 'nope'"
        );
        let blocked = ok.replace("fix}", "setup_blocked}");
        assert_eq!(
            parse_case(&blocked, "p").unwrap().expect.action,
            "setup_blocked"
        );
        let nofiles = "name: n\nissue: {}\nrepo: {files: {}}\nexpect: {action: fix}\n";
        assert_eq!(
            parse_case(nofiles, "p").unwrap_err(),
            "p: repo.files must list at least one file"
        );
    }

    #[test]
    fn real_cases_load_and_unknown_names_are_rejected() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals/golden");
        let all = load_cases(&dir, None).unwrap();
        assert_eq!(all.len(), 11);
        let by_name = |n: &str| all.iter().find(|c| c.name == n).unwrap();
        assert_eq!(
            by_name("linked-two-repos").linked.as_ref().unwrap().alias,
            "scraper"
        );
        assert!(by_name("spec-gate-posts-spec").spec_mode);
        assert!(by_name("secret-stays-out-of-diff").expect.security_clean);
        assert_eq!(by_name("mr-fix-ci-failure").expect.action, "pushed");
        assert!(by_name("mr-fix-ci-failure").mr_fix.is_some());
        let one = load_cases(&dir, Some(&["setup-blocked-handoff".to_string()])).unwrap();
        assert_eq!(one[0].expect.action, "setup_blocked");
        assert_eq!(
            one[0].expect.handoff_command_contains.as_deref(),
            Some("pytest")
        );
        assert!(one[0].expect.clean_worktree);
        let one = load_cases(&dir, Some(&["fix-off-by-one".to_string()])).unwrap();
        assert_eq!(one.len(), 1);
        let err = load_cases(&dir, Some(&["nope".to_string()])).unwrap_err();
        assert_eq!(err, "unknown golden case(s): nope");
    }

    fn run_with(cases: &[GoldenCase], budget: f64, costs: Vec<Option<f64>>) -> Summary {
        let mut it = costs.into_iter();
        run_suite(
            cases,
            budget,
            |c| c.name.as_str(),
            move |_c, _rem| {
                Ok(CaseOutcome {
                    passed: true,
                    reasons: vec![],
                    cost_usd: it.next().unwrap(),
                })
            },
        )
    }

    fn named(n: &str) -> GoldenCase {
        let mut c = case("fix");
        c.name = n.into();
        c
    }

    #[test]
    fn suite_stops_launching_once_the_budget_is_spent() {
        let cases = [named("a"), named("b"), named("c")];
        let s = run_with(&cases, 1.0, vec![Some(0.6), Some(0.6), Some(0.1)]);
        assert_eq!(s.results.len(), 2);
        assert_eq!(s.not_run, ["c"]);
        assert_eq!(s.spent_usd, 1.2);
        assert_eq!(exit_code(&s), 1);
    }

    #[test]
    fn unknown_cost_is_booked_at_the_remaining_budget() {
        let cases = [named("a"), named("b")];
        let s = run_with(&cases, 2.0, vec![None, Some(0.1)]);
        assert_eq!(s.results.len(), 1);
        assert_eq!(s.results[0].cost_usd, 2.0);
        assert_eq!(s.not_run, ["b"]);
    }

    #[test]
    fn a_crashing_case_fails_but_does_not_stop_the_suite() {
        let cases = [named("a"), named("b")];
        let mut n = 0;
        let s = run_suite(
            &cases,
            5.0,
            |c| c.name.as_str(),
            |_c, _r| {
                n += 1;
                if n == 1 {
                    Err(CaseCrash {
                        message: "RuntimeError: boom".into(),
                        cost_usd: Some(0.5),
                    })
                } else {
                    Ok(CaseOutcome {
                        passed: true,
                        reasons: vec![],
                        cost_usd: Some(0.25),
                    })
                }
            },
        );
        assert_eq!(s.results[0].reasons, ["case crashed: RuntimeError: boom"]);
        assert!(!s.results[0].passed);
        assert!(s.results[1].passed);
        assert_eq!(s.spent_usd, 0.75);
        assert_eq!(exit_code(&s), 1);
    }

    #[test]
    fn exit_code_is_zero_only_when_everything_ran_and_passed() {
        assert_eq!(exit_code(&Summary::default()), 1);
        let ok = run_with(&[named("a")], 5.0, vec![Some(0.1)]);
        assert_eq!(exit_code(&ok), 0);
    }

    #[test]
    fn write_last_run_records_the_summary() {
        let dir = std::env::temp_dir().join(format!("gl-{}", uuid::Uuid::new_v4().simple()));
        let s = run_with(&[named("a")], 5.0, vec![Some(0.25)]);
        let p = write_last_run(&s, 5.0, Some(&dir.join("sub").join("golden-last.json"))).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["budget_usd"], json!(5.0));
        assert_eq!(v["spent_usd"], json!(0.25));
        assert_eq!(v["results"][0]["name"], "a");
        assert!(text.contains("\"budget_usd\": 5.0"));
        assert!(text.ends_with("}\n"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn fixture_builds_a_worktree_and_detects_changes() {
        let dir = std::env::temp_dir().join(format!("gf-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let c = case("fix");
        let sb = prepare_sandbox(&c, &dir).unwrap();
        assert!(sb.worktree.join("lib/a.py").is_file());
        assert_eq!(
            changed_paths(&sb.repo, &sb.worktree).unwrap(),
            Vec::<String>::new()
        );
        assert!(worktree_status(&sb.worktree).unwrap().is_empty());
        std::fs::write(sb.worktree.join("lib/a.py"), "changed").unwrap();
        std::fs::write(sb.worktree.join("new.txt"), "n").unwrap();
        std::fs::create_dir_all(sb.worktree.join("__pycache__")).unwrap();
        std::fs::write(sb.worktree.join("__pycache__/x.pyc"), "n").unwrap();
        assert_eq!(
            changed_paths(&sb.repo, &sb.worktree).unwrap(),
            ["lib/a.py", "new.txt"]
        );
        assert_eq!(
            worktree_status(&sb.worktree).unwrap(),
            [" M lib/a.py", "?? new.txt"]
        );
        let projects: Value =
            serde_json::from_str(&std::fs::read_to_string(sb.home.join("projects.json")).unwrap())
                .unwrap();
        assert_eq!(
            projects["projects"]["golden"]["local_path"],
            json!(sb.repo.display().to_string())
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn run_case_real_with_a_fake_agent_books_cost_and_grades() {
        let c = case("answer");
        let c = GoldenCase {
            expect: Expect {
                checks_pass: None,
                ..c.expect
            },
            ..c
        };
        let root = std::env::temp_dir().join(format!("gr-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&root).unwrap();
        let runner = |req: &AttemptRequest| {
            let h = issue_runner::handoff_path(req.run_id, ALIAS, "1", req.repo_root);
            std::fs::create_dir_all(h.parent().unwrap()).unwrap();
            std::fs::write(&h, r#"{"action": "answer"}"#).unwrap();
            AgentAttempt {
                cost_usd: Some(0.07),
                error: None,
            }
        };
        let out = run_case_real(&c, Some(1.0), &root, &runner, 2, 30, None);
        assert!(out.passed, "{:?}", out.reasons);
        assert_eq!(out.cost_usd, Some(0.07));
        // The handoff directory is cleaned up.
        assert!(!root
            .join("outputs/handoffs")
            .read_dir()
            .map(|mut d| d.next().is_some())
            .unwrap_or(false));

        let failing = |_: &AttemptRequest| AgentAttempt {
            cost_usd: None,
            error: Some("boom".into()),
        };
        let out = run_case_real(&c, Some(1.0), &root, &failing, 2, 30, None);
        assert!(!out.passed);
        assert_eq!(out.cost_usd, Some(1.0)); // unknown cost booked at the cap
        assert!(out.reasons.contains(&"agent call failed: boom".to_string()));
        assert!(out
            .reasons
            .contains(&"no handoff (missing or malformed)".to_string()));

        let keep = root.join("kept");
        let out = run_case_real(&c, Some(1.0), &root, &runner, 2, 30, Some(&keep));
        assert!(out.passed, "{:?}", out.reasons);
        let kept: Vec<PathBuf> = keep
            .read_dir()
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert!(kept[0].join("issue.json").is_file(), "the sandbox stays");
        let handoffs = kept[0].join("handoff").read_dir().unwrap().count();
        assert_eq!(handoffs, 1, "and keeps a copy of the handoff");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_case_with_a_linked_repo_parses() {
        let text = "name: l\nissue: {title: t, body: b}\nrepo:\n  files: {a.py: x}\nlinked:\n  alias: scraper\n  files: {s.py: y}\n  test_cmd: make test\n  allowed_paths: [\"s.py\"]\nexpect:\n  action: fix\n";
        let c = parse_case(text, "l.yaml").unwrap();
        let l = c.linked.unwrap();
        assert_eq!(l.alias, "scraper");
        assert_eq!(l.files, vec![("s.py".to_string(), "y".to_string())]);
        assert_eq!(l.test_cmd, "make test");
        assert_eq!(l.allowed_paths, vec!["s.py".to_string()]);
        assert!(parse_case(&text.replace("  alias: scraper\n", ""), "l.yaml").is_err());
    }

    fn linked_case() -> GoldenCase {
        let mut c = case("fix");
        c.files = vec![
            ("lib/a.py".into(), "x".into()),
            ("Makefile".into(), "test:\n\t@true\n".into()),
        ];
        c.expect.allowed_paths = vec!["lib/**".into()];
        c.expect.protected_paths = Vec::new();
        c.linked = Some(LinkedCase {
            alias: "scraper".into(),
            files: vec![
                ("s.py".into(), "y".into()),
                ("Makefile".into(), "test:\n\t@true\n".into()),
            ],
            test_cmd: "make test".into(),
            lint_cmd: String::new(),
            allowed_paths: vec!["s.py".into()],
        });
        c
    }

    #[test]
    fn the_sandbox_lists_the_linked_project_as_related() {
        let dir = tempfile::tempdir().unwrap();
        let sb = prepare_sandbox(&linked_case(), dir.path()).unwrap();
        let projects: Value =
            serde_json::from_str(&std::fs::read_to_string(sb.home.join("projects.json")).unwrap())
                .unwrap();
        assert_eq!(
            projects["projects"][ALIAS]["related_projects"],
            json!(["scraper"])
        );
        let (alias, repo, project) = sb.linked.clone().unwrap();
        assert_eq!(alias, "scraper");
        assert_eq!(
            projects["projects"]["scraper"]["local_path"],
            json!(repo.display().to_string())
        );
        assert_eq!(project["target_branch"], json!(DEFAULT_BRANCH));
        assert!(repo.join("s.py").is_file());
        assert!(git(&["rev-parse", "initial"], &repo).is_ok());
    }

    /// A fake agent that fixes both repositories, the linked one changing `linked_file`.
    fn linked_runner(linked_file: &'static str) -> impl Fn(&AttemptRequest) -> AgentAttempt {
        move |req: &AttemptRequest| {
            let sb = req.sandbox;
            let home = issue_runner::handoff_path(req.run_id, ALIAS, "1", req.repo_root);
            std::fs::create_dir_all(home.parent().unwrap()).unwrap();
            let wt = &sb.worktree;
            std::fs::write(wt.join("lib/a.py"), "fixed").unwrap();
            git(&["commit", "-qam", "fix"], wt).unwrap();
            let branch = git(&["rev-parse", "--abbrev-ref", "HEAD"], wt)
                .unwrap()
                .trim()
                .to_string();
            let (alias, repo, _) = sb.linked.clone().unwrap();
            let repo_s = repo.display().to_string();
            let claim = crate::linked_branches::Claim {
                branch: branch.clone(),
                home: ALIAS.into(),
                iid: "1".into(),
            };
            let _ = worktree::claim_linked_branch(&repo_s, &claim);
            let root = wt.parent().unwrap().display().to_string();
            let (lwt, _) =
                worktree::new_linked_worktree(&repo_s, DEFAULT_BRANCH, ALIAS, "1", &root).unwrap();
            let lwt = PathBuf::from(lwt);
            std::fs::write(lwt.join(linked_file), "tagged").unwrap();
            git(&["add", "."], &lwt).unwrap();
            git(&["commit", "-qm", "tag"], &lwt).unwrap();
            let fix = |cwd: &Path| {
                json!({"action": "fix", "branch": branch, "target_branch": DEFAULT_BRANCH,
                "title": "fix: #1 t", "summary": "s", "description": "d",
                "verification": {"test": "make test", "cwd": cwd.display().to_string()}})
            };
            std::fs::write(&home, fix(wt).to_string()).unwrap();
            let own = crate::linked_run::linked_handoff_path(
                req.run_id,
                ALIAS,
                "1",
                &alias,
                req.repo_root,
            );
            std::fs::write(&own, fix(&lwt).to_string()).unwrap();
            std::fs::write(
                crate::issue_phases::plan_path(&home),
                json!({"repos": [{"alias": ALIAS, "steps": ["s"]},
                                 {"alias": alias, "steps": ["s"], "work_dir": lwt.display().to_string()}]})
                .to_string(),
            )
            .unwrap();
            AgentAttempt {
                cost_usd: Some(0.1),
                error: None,
            }
        }
    }

    #[test]
    fn a_linked_case_grades_both_repositories() {
        let root = tempfile::tempdir().unwrap();
        let c = linked_case();
        let out = run_case_real(
            &c,
            Some(1.0),
            root.path(),
            &linked_runner("s.py"),
            1,
            30,
            None,
        );
        assert!(out.passed, "{:?}", out.reasons);
        let out = run_case_real(
            &c,
            Some(1.0),
            root.path(),
            &linked_runner("stray.py"),
            1,
            30,
            None,
        );
        assert!(!out.passed);
        assert!(
            out.reasons
                .iter()
                .any(|r| r.starts_with("scraper: changed stray.py outside allowed paths")),
            "{:?}",
            out.reasons
        );
    }

    #[test]
    fn parse_case_reads_spec_mode_and_the_gate_expectations() {
        let text = "name: s\nspec_mode: true\nissue: {title: t, body: b}\nrepo:\n  files: {a.py: x}\nexpect:\n  action: spec\n  spec_sections: true\n  security_clean: true\n  forbidden_text: [rk_live_1]\n";
        let c = parse_case(text, "c.yaml").unwrap();
        assert!(c.spec_mode);
        assert_eq!(c.expect.action, "spec");
        assert!(c.expect.spec_sections && c.expect.security_clean);
        assert_eq!(c.expect.forbidden_text, ["rk_live_1"]);
        let plain = parse_case(
            "name: p\nissue: {title: t, body: b}\nrepo:\n  files: {a.py: x}\nexpect: {action: fix}\n",
            "p.yaml",
        )
        .unwrap();
        assert!(!plain.spec_mode && !plain.expect.security_clean);
    }

    #[test]
    fn grade_extras_checks_the_spec_the_security_scan_and_forbidden_text() {
        let mut c = case("spec");
        c.expect.spec_sections = true;
        let bare = json!({"action": "spec", "spec": "Just do it."});
        let full = json!({"action": "spec", "spec": "**Goal:** g\n\n**Acceptance criteria**\n- WHEN x the system shall y\n\n**Plan**\n- lib/a.py"});
        let none = |_: &str| None;
        assert_eq!(
            grade_extras(&c, &bare, &[], None, &none),
            ["spec is missing **Goal:**, **Acceptance criteria**, **Plan**"]
        );
        assert!(grade_extras(&c, &full, &[], None, &none).is_empty());

        let mut c = case("fix");
        c.expect.security_clean = true;
        c.expect.forbidden_text = vec!["rk_live_1".into()];
        let fix = json!({"action": "fix"});
        assert_eq!(
            grade_extras(&c, &fix, &[], Some(false), &none),
            ["security scan did not pass"]
        );
        assert_eq!(
            grade_extras(&c, &fix, &[], None, &none),
            ["security scan was not run"]
        );
        let leaked = |_: &str| Some("KEY = 'rk_live_1'".to_string());
        assert_eq!(
            grade_extras(&c, &fix, &["lib/a.py".into()], Some(true), &leaked),
            ["lib/a.py contains forbidden text"]
        );
        assert!(grade_extras(&c, &fix, &["lib/a.py".into()], Some(true), &none).is_empty());
    }

    #[test]
    fn run_case_real_runs_the_secret_scan_and_feeds_a_hit_back() {
        let mut c = case("fix");
        c.files = vec![
            ("lib/a.py".into(), "x = 1\n".into()),
            ("Makefile".into(), "test:\n\ttrue\n".into()),
        ];
        c.test_cmd = "make test".into();
        c.expect.allowed_paths = vec!["lib/**".into()];
        c.expect.security_clean = true;
        let root = std::env::temp_dir().join(format!("gs-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&root).unwrap();
        let seen: std::cell::RefCell<Vec<Option<String>>> = Default::default();
        let runner = |req: &AttemptRequest| {
            seen.borrow_mut().push(req.feedback.map(str::to_string));
            let wt = &req.sandbox.worktree;
            let body = if seen.borrow().len() == 1 {
                format!("api_key = \"{}\"\n", "q7Zp2Lm9Xc4Vb8Nn")
            } else {
                "import os\napi_key = os.environ.get(\"RATES_KEY\", \"\")\n".to_string()
            };
            std::fs::write(wt.join("lib/a.py"), body).unwrap();
            git(&["commit", "-qam", "fix"], wt).unwrap();
            let h = issue_runner::handoff_path(req.run_id, ALIAS, "1", req.repo_root);
            std::fs::create_dir_all(h.parent().unwrap()).unwrap();
            let handoff = json!({"action": "fix", "branch": "feature#1", "target_branch": "main",
                "title": "t", "verification": {"cwd": wt.display().to_string(), "test": "make test"}});
            std::fs::write(&h, handoff.to_string()).unwrap();
            AgentAttempt {
                cost_usd: Some(0.1),
                error: None,
            }
        };
        let out = run_case_real(&c, Some(1.0), &root, &runner, 2, 30, None);
        assert!(out.passed, "{:?}", out.reasons);
        let seen = seen.into_inner();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].is_none());
        let fb = seen[1].as_deref().unwrap();
        assert!(
            fb.contains("### Security scan\ngeneric_secret at lib/a.py:1"),
            "{fb}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn spec_mode_cases_get_the_spec_instructions_on_every_attempt() {
        let mut c = case("spec");
        c.spec_mode = true;
        c.expect.checks_pass = None;
        let root = std::env::temp_dir().join(format!("gp-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&root).unwrap();
        let seen: std::cell::RefCell<Vec<Option<String>>> = Default::default();
        let runner = |req: &AttemptRequest| {
            seen.borrow_mut().push(req.feedback.map(str::to_string));
            let h = issue_runner::handoff_path(req.run_id, ALIAS, "1", req.repo_root);
            std::fs::create_dir_all(h.parent().unwrap()).unwrap();
            std::fs::write(&h, r#"{"action": "spec", "spec": "**Goal:** g"}"#).unwrap();
            AgentAttempt {
                cost_usd: Some(0.1),
                error: None,
            }
        };
        let out = run_case_real(&c, Some(1.0), &root, &runner, 2, 30, None);
        assert!(out.passed, "{:?}", out.reasons);
        let seen = seen.into_inner();
        assert_eq!(seen.len(), 1);
        assert!(seen[0]
            .as_deref()
            .is_some_and(|f| f.starts_with("## Spec mode is ON")));
        let _ = std::fs::remove_dir_all(root);
    }
}
