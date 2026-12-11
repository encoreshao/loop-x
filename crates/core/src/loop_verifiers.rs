//! Verifiers: run after each agent call to decide whether the iteration
//! passed. Mirrors `bin/loop_verifiers.py` (`CommandVerifier`, `DiffVerifier`,
//! `ProjectCommandsVerifier`, `ObserveOnly`, `build_verifiers`).
//!
//! Difference from Python: a verifier never panics or errors out of
//! [`Verifier::verify`]. Python's `CommandVerifier` lets a missing binary or a
//! bad `shlex.split` raise (crashing the runtime); here that becomes a failed
//! result whose `output` starts with the Python exception name and whose
//! `evidence` carries `"error": true`, which is what
//! `ProjectCommandsVerifier` already did.

use crate::config::{default_config_path, use_worktree, Config};
use crate::loop_result::VerificationResult;
use crate::loop_runtime::LoopContext;
use crate::loops_config::{py_repr, py_repr_str};
use crate::node_env::Toolchains;
use crate::proc;
use crate::verify_commands::check_verify_command;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How much of a command's output `ProjectCommandsVerifier` keeps in evidence.
pub const OUTPUT_TAIL_CHARS: usize = 4000;

pub trait Verifier: Send {
    fn verify(&self, context: &LoopContext<'_>) -> VerificationResult;
    fn skip_after_failure(&self) -> bool {
        false
    }
    /// Names the skipped result when `skip_after_failure` applies.
    fn name(&self) -> &str {
        ""
    }
}

fn same_dir(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(x), Ok(y)) if x == y
        )
}

fn elapsed_ms(start: Instant) -> i64 {
    i64::try_from(start.elapsed().as_millis()).unwrap_or(i64::MAX)
}

/// A Python-style exception that stopped a verifier from running.
#[derive(Debug, Clone, PartialEq)]
struct Raised {
    kind: &'static str,
    message: String,
}

impl Raised {
    fn text(&self) -> String {
        format!("{}: {}", self.kind, self.message)
    }
}

fn error_result(name: &str, raised: &Raised) -> VerificationResult {
    VerificationResult {
        name: name.to_string(),
        passed: false,
        exit_code: None,
        duration_ms: 0,
        output: raised.text(),
        evidence: json!({"error": true}),
    }
}

fn seconds_json(s: f64) -> Value {
    if s.fract() == 0.0 && s.abs() < 1e15 {
        json!(s as i64)
    } else {
        json!(s)
    }
}

/// Runs `command` (split like `shlex.split`, no shell) and passes on exit 0.
#[derive(Debug, Clone)]
pub struct CommandVerifier {
    pub name: String,
    pub command: String,
    pub cwd: Option<PathBuf>,
    pub timeout_seconds: Option<f64>,
    /// Where to look for installed Node versions (default: this user's).
    pub toolchains: Option<Toolchains>,
    /// Inherited environment variables the command must not see.
    pub env_remove: Vec<String>,
    /// Run in its own process group, so a timeout also stops the children
    /// (an install's build steps) that would otherwise keep the output open.
    pub process_group: bool,
}

impl CommandVerifier {
    pub fn new(name: &str, command: &str) -> Self {
        Self {
            name: name.into(),
            command: command.into(),
            cwd: None,
            timeout_seconds: None,
            toolchains: None,
            env_remove: Vec::new(),
            process_group: false,
        }
    }

    pub fn with_process_group(mut self) -> Self {
        self.process_group = true;
        self
    }

    pub fn with_toolchains(mut self, toolchains: Toolchains) -> Self {
        self.toolchains = Some(toolchains);
        self
    }

    pub fn with_env_removed(mut self, names: &[&str]) -> Self {
        self.env_remove = names.iter().map(|n| n.to_string()).collect();
        self
    }

    pub fn with_cwd(mut self, cwd: &Path) -> Self {
        self.cwd = Some(cwd.to_path_buf());
        self
    }

    pub fn with_timeout(mut self, seconds: f64) -> Self {
        self.timeout_seconds = Some(seconds);
        self
    }

    fn run(&self) -> Result<VerificationResult, Raised> {
        let start = Instant::now();
        let mut evidence = Map::new();
        evidence.insert("command".into(), json!(self.command));
        evidence.insert(
            "cwd".into(),
            self.cwd
                .as_ref()
                .map_or(Value::Null, |c| json!(c.display().to_string())),
        );
        if let Some(t) = self.timeout_seconds {
            evidence.insert("timeout_seconds".into(), seconds_json(t));
        }
        let argv = shlex::split(&self.command)
            .filter(|a| !a.is_empty())
            .ok_or_else(|| Raised {
                kind: "ValueError",
                message: format!("cannot parse command {}", py_repr_str(&self.command)),
            })?;
        // Leading `KEY=value` words set the environment, as a shell would.
        let is_assignment = |a: &String| {
            a.split_once('=').is_some_and(|(k, _)| {
                !k.is_empty()
                    && !k.starts_with(|c: char| c.is_ascii_digit())
                    && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            })
        };
        let n_env = argv.iter().take_while(|a| is_assignment(a)).count();
        let (env, argv) = argv.split_at(n_env);
        if argv.is_empty() {
            return Err(Raised {
                kind: "ValueError",
                message: format!(
                    "no command after the environment in {}",
                    py_repr_str(&self.command)
                ),
            });
        }
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..]);
        if let Some(cwd) = &self.cwd {
            cmd.current_dir(cwd);
            // The Node this project needs, not just whichever is first on PATH.
            let tc = self.toolchains.clone().unwrap_or_else(Toolchains::from_env);
            let path = std::env::var("PATH").unwrap_or_default();
            cmd.env("PATH", crate::node_env::path_for(cwd, &path, &tc));
        }
        for k in &self.env_remove {
            cmd.env_remove(k);
        }
        for (k, v) in env.iter().filter_map(|a| a.split_once('=')) {
            cmd.env(k, v);
        }
        let timeout = self.timeout_seconds.map(Duration::from_secs_f64);
        let run = if self.process_group {
            proc::run_group
        } else {
            proc::run
        };
        let out = run(&mut cmd, None, timeout).map_err(|e| Raised {
            kind: if e.kind() == std::io::ErrorKind::NotFound {
                "FileNotFoundError"
            } else {
                "OSError"
            },
            message: if e.kind() == std::io::ErrorKind::NotFound {
                format!(
                    "[Errno 2] No such file or directory: {}",
                    py_repr_str(&argv[0])
                )
            } else {
                e.to_string()
            },
        })?;
        if out.timed_out {
            evidence.insert("timed_out".into(), json!(true));
            return Ok(VerificationResult {
                name: self.name.clone(),
                passed: false,
                exit_code: None,
                duration_ms: elapsed_ms(start),
                output: format!("{}{}", out.stdout, out.stderr),
                evidence: Value::Object(evidence),
            });
        }
        Ok(VerificationResult {
            name: self.name.clone(),
            passed: out.code == Some(0),
            exit_code: out.code.map(i64::from),
            duration_ms: elapsed_ms(start),
            output: format!("{}{}", out.stdout, out.stderr),
            evidence: Value::Object(evidence),
        })
    }
}

impl CommandVerifier {
    /// Run once outside a loop (no `LoopContext`); an error becomes a failed result.
    pub(crate) fn run_once(&self) -> VerificationResult {
        self.run()
            .unwrap_or_else(|raised| error_result(&self.name, &raised))
    }
}

impl Verifier for CommandVerifier {
    fn verify(&self, _context: &LoopContext<'_>) -> VerificationResult {
        self.run()
            .unwrap_or_else(|raised| error_result(&self.name, &raised))
    }
}

fn is_allowed_path(path: &str, allowed_paths: &[String]) -> bool {
    allowed_paths.iter().any(|allowed| {
        let prefix = if allowed.ends_with('/') {
            allowed.clone()
        } else {
            format!("{allowed}/")
        };
        path == allowed || path.starts_with(&prefix)
    })
}

/// Fails if any changed file (tracked-modified or new untracked) falls outside
/// `allowed_paths`.
#[derive(Debug, Clone)]
pub struct DiffVerifier {
    pub name: String,
    pub allowed_paths: Vec<String>,
    pub cwd: Option<PathBuf>,
}

impl DiffVerifier {
    fn git_lines(&self, args: &[&str]) -> Vec<String> {
        let mut cmd = Command::new("git");
        cmd.args(args);
        if let Some(cwd) = &self.cwd {
            cmd.current_dir(cwd);
        }
        // A failing git (no HEAD, not a repo) prints nothing: no changes seen.
        proc::run(&mut cmd, None, None)
            .map(|o| {
                o.stdout
                    .lines()
                    .filter(|l| !l.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Verifier for DiffVerifier {
    fn verify(&self, _context: &LoopContext<'_>) -> VerificationResult {
        let start = Instant::now();
        let mut changed = self.git_lines(&["diff", "--name-only", "HEAD"]);
        changed.extend(self.git_lines(&["ls-files", "--others", "--exclude-standard"]));
        let duration_ms = elapsed_ms(start);
        changed.sort();
        changed.dedup();
        let disallowed: Vec<String> = changed
            .iter()
            .filter(|f| !is_allowed_path(f, &self.allowed_paths))
            .cloned()
            .collect();
        let passed = disallowed.is_empty();
        VerificationResult {
            name: self.name.clone(),
            passed,
            exit_code: Some(if passed { 0 } else { 1 }),
            duration_ms,
            output: disallowed.join("\n"),
            evidence: json!({
                "changed_files": changed,
                "disallowed_files": disallowed,
                "allowed_paths": self.allowed_paths,
            }),
        }
    }
}

type ProjectFn = Box<dyn Fn(&str) -> Result<Value, String> + Send>;
type WorktreeRootFn = Box<dyn Fn() -> Result<PathBuf, String> + Send>;

/// Where an issue's fix lives: its project entry, the work dir the agent used
/// and, in gate mode, the fix handoff. Shared by every verifier that looks at
/// the fix.
pub struct IssueWork {
    pub alias: String,
    pub issue_iid: String,
    pub handoff_path: Option<PathBuf>,
    /// projects.json to read when no `project_fn` is injected (default: the
    /// per-machine one, resolved at call time).
    pub config_path: Option<PathBuf>,
    project_fn: Option<ProjectFn>,
    worktree_root_fn: Option<WorktreeRootFn>,
    /// Overrides the expected work dir (a linked repository's worktree).
    work_dir: Option<PathBuf>,
}

pub enum WorkDir {
    Vacuous(&'static str),
    Ready {
        dir: PathBuf,
        project: Value,
        handoff: Option<Value>,
    },
}

impl IssueWork {
    pub fn new(alias: &str, issue_iid: impl ToString) -> Self {
        Self {
            alias: alias.into(),
            issue_iid: issue_iid.to_string(),
            handoff_path: None,
            config_path: None,
            project_fn: None,
            worktree_root_fn: None,
            work_dir: None,
        }
    }

    pub fn with_work_dir(mut self, dir: PathBuf) -> Self {
        self.work_dir = Some(dir);
        self
    }

    /// Replace the projects.json lookup (tests, or a caller with its own config).
    pub fn with_project_fn(
        mut self,
        f: impl Fn(&str) -> Result<Value, String> + Send + 'static,
    ) -> Self {
        self.project_fn = Some(Box::new(f));
        self
    }

    pub fn with_worktree_root_fn(
        mut self,
        f: impl Fn() -> Result<PathBuf, String> + Send + 'static,
    ) -> Self {
        self.worktree_root_fn = Some(Box::new(f));
        self
    }

    fn config(&self) -> Result<Config, String> {
        let path = self.config_path.clone().unwrap_or_else(default_config_path);
        Config::load(&path).map_err(|e| e.to_string())
    }

    pub fn resolve(&self) -> Result<WorkDir, String> {
        self.resolve_raised().map_err(|r| r.text())
    }

    fn resolve_raised(&self) -> Result<WorkDir, Raised> {
        let handoff = self.fix_handoff();
        if self.handoff_path.is_some() && handoff.is_none() {
            return Ok(WorkDir::Vacuous("no fix handoff - nothing to verify"));
        }
        let project = self.project()?;
        if !crate::config::changes_code(&project) {
            return Ok(WorkDir::Vacuous("issues-only project - no code to verify"));
        }
        let dir = match &self.work_dir {
            Some(dir) => dir.clone(),
            None => expected_work_dir(&project, &self.worktree_root()?, &self.issue_iid),
        };
        if use_worktree(&project) && !dir.is_dir() {
            return Ok(WorkDir::Vacuous("no worktree - nothing to verify"));
        }
        Ok(WorkDir::Ready {
            dir,
            project,
            handoff,
        })
    }

    /// The fix handoff, if there is one: `None` for any other action.
    pub fn fix_handoff(&self) -> Option<Value> {
        let path = self.handoff_path.as_ref()?;
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .filter(|v| v.get("action").and_then(Value::as_str) == Some("fix"))
    }

    fn project(&self) -> Result<Value, Raised> {
        let result = match &self.project_fn {
            Some(f) => f(&self.alias),
            None => self
                .config()
                .and_then(|c| c.project(&self.alias).map_err(|e| e.to_string())),
        };
        result.map_err(|message| Raised {
            kind: "KeyError",
            message: if message.starts_with("unknown project alias") {
                py_repr_str(&self.alias)
            } else {
                message
            },
        })
    }

    fn worktree_root(&self) -> Result<PathBuf, Raised> {
        let result = match &self.worktree_root_fn {
            Some(f) => f(),
            None => self
                .config()
                .and_then(|c| c.worktree_root().map_err(|e| e.to_string()))
                .map(PathBuf::from),
        };
        result.map_err(|message| Raised {
            kind: "KeyError",
            message,
        })
    }
}

/// Re-runs the project's own `test_cmd`/`lint_cmd` (from projects.json) in the
/// worktree the agent used for this issue, plus CI's bundle audit when the
/// bundle has one. No worktree means no code change, so
/// a vacuous pass; with `handoff_path` (gate mode) anything but
/// `{"action": "fix"}` is vacuous too.
pub struct ProjectCommandsVerifier {
    pub name: String,
    pub timeout_seconds: f64,
    pub work: IssueWork,
}

impl ProjectCommandsVerifier {
    pub fn new(name: &str, alias: &str, issue_iid: impl ToString, timeout_seconds: f64) -> Self {
        Self {
            name: name.into(),
            timeout_seconds,
            work: IssueWork::new(alias, issue_iid),
        }
    }

    pub fn with_handoff_path(mut self, path: Option<PathBuf>) -> Self {
        self.work.handoff_path = path;
        self
    }

    pub fn with_config_path(mut self, path: Option<PathBuf>) -> Self {
        self.work.config_path = path;
        self
    }

    pub fn with_work_dir(mut self, dir: PathBuf) -> Self {
        self.work = self.work.with_work_dir(dir);
        self
    }

    pub fn with_project_fn(
        mut self,
        f: impl Fn(&str) -> Result<Value, String> + Send + 'static,
    ) -> Self {
        self.work = self.work.with_project_fn(f);
        self
    }

    pub fn with_worktree_root_fn(
        mut self,
        f: impl Fn() -> Result<PathBuf, String> + Send + 'static,
    ) -> Self {
        self.work = self.work.with_worktree_root_fn(f);
        self
    }

    fn run(&self) -> Result<VerificationResult, Raised> {
        let start = Instant::now();
        let (worktree, project, handoff) = match self.work.resolve_raised()? {
            WorkDir::Vacuous(why) => {
                return Ok(VerificationResult {
                    name: self.name.clone(),
                    passed: true,
                    exit_code: None,
                    duration_ms: 0,
                    output: why.into(),
                    evidence: json!({"vacuous": true}),
                })
            }
            WorkDir::Ready {
                dir,
                project,
                handoff,
            } => (dir, project, handoff),
        };
        let fail = |output: String| VerificationResult {
            name: self.name.clone(),
            passed: false,
            exit_code: Some(1),
            duration_ms: elapsed_ms(start),
            output,
            evidence: json!({"commands": []}),
        };

        // Gated: the commands the agent logged in its handoff, else the
        // stored hint; test is required, lint may be skipped. Without a
        // handoff (observe mode): the stored commands, as before.
        let logged = handoff.as_ref().and_then(|h| h.get("verification"));
        if handoff.is_some() {
            let cwd = logged
                .and_then(|v| v.get("cwd"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if !same_dir(Path::new(cwd), &worktree) {
                return Ok(fail(format!(
                    "handoff cwd {cwd} is not the issue's work dir {}",
                    worktree.display()
                )));
            }
        }
        let mut chosen = Vec::new();
        for kind in ["test", "lint"] {
            let non_empty = |v: Option<&Value>| {
                v.and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|c| !c.is_empty())
                    .map(str::to_owned)
            };
            let from_handoff = non_empty(logged.and_then(|v| v.get(kind)));
            let hint = non_empty(project.get(format!("{kind}_cmd")));
            let (command, source) = match (handoff.is_some(), from_handoff, hint) {
                (true, Some(c), _) => (c, "handoff"),
                (_, _, Some(c)) => (c, "hint"),
                (true, None, None) if kind == "test" => {
                    return Ok(fail("no test command logged".into()))
                }
                _ => continue,
            };
            if handoff.is_some() {
                if let Err(reason) = check_verify_command(&command) {
                    return Ok(fail(format!("refused {kind} command: {reason}")));
                }
            }
            chosen.push((kind, command, source));
        }
        let ran = chosen.iter().map(|(_, c, _)| c.as_str());
        if let Some(audit) = crate::verify_commands::ci_audit_command(&worktree, ran) {
            chosen.push(("audit", audit.to_string(), "ci"));
        }

        let (mut commands, mut lines, mut passed) = (Vec::new(), Vec::new(), true);
        for (kind, command, source) in chosen {
            let command = command.as_str();
            let verifier = CommandVerifier::new(&format!("{}_{kind}", self.name), command)
                .with_cwd(&worktree)
                .with_timeout(self.timeout_seconds);
            let result = verifier.run()?;
            passed = passed && result.passed;
            commands.push(json!({
                "kind": kind,
                "command": command,
                "passed": result.passed,
                "exit_code": result.exit_code,
                "output": tail_chars(&result.output, OUTPUT_TAIL_CHARS),
                "source": source,
            }));
            // The tail lives only in evidence; output is one line per command.
            let status = if result.passed {
                "passed".to_string()
            } else if let Some(code) = result.exit_code {
                format!("failed (exit {code})")
            } else {
                "failed (timed out)".to_string()
            };
            lines.push(format!("$ {command}: {status}"));
        }
        Ok(VerificationResult {
            name: self.name.clone(),
            passed,
            exit_code: Some(if passed { 0 } else { 1 }),
            duration_ms: elapsed_ms(start),
            output: lines.join("\n"),
            evidence: json!({"commands": commands}),
        })
    }
}

/// Where an issue's work happens: `<root>/<repo>-issue-<iid>`, or the
/// checkout itself when the project has `use_worktree: false`.
pub fn expected_work_dir(project: &Value, worktree_root: &Path, issue_iid: &str) -> PathBuf {
    let local_path = project
        .get("local_path")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !use_worktree(project) {
        return PathBuf::from(local_path);
    }
    let repo = Path::new(local_path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    worktree_root.join(format!("{repo}-issue-{issue_iid}"))
}

pub(crate) fn git_in(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.args(args).current_dir(dir);
    let out =
        proc::run(&mut cmd, None, Some(Duration::from_secs(60))).map_err(|e| e.to_string())?;
    if out.code == Some(0) {
        Ok(out.stdout)
    } else {
        Err(out.stderr.trim().to_string())
    }
}

/// What the branch would push: commits since it left `origin/<target>`, or the
/// local `<target>` when there is no such remote branch.
pub(crate) fn diff_base(dir: &Path, target: &str) -> Result<String, String> {
    let remote = format!("origin/{target}");
    git_in(dir, &["merge-base", "HEAD", &remote])
        .or_else(|_| git_in(dir, &["merge-base", "HEAD", target]))
        .map(|s| s.trim().to_string())
        .map_err(|e| format!("cannot diff against {target}: {e}"))
}

pub fn branch_diff(dir: &Path, target: &str) -> Result<String, String> {
    let range = format!("{}..HEAD", diff_base(dir, target)?);
    diff_of(dir, target, &range)
}

pub fn added_files(dir: &Path, target: &str) -> Result<Vec<String>, String> {
    let range = format!("{}..HEAD", diff_base(dir, target)?);
    added_in(dir, target, &range)
}

/// [`branch_diff`] and [`added_files`] from one merge-base.
pub fn branch_changes(dir: &Path, target: &str) -> Result<(String, Vec<String>), String> {
    let range = format!("{}..HEAD", diff_base(dir, target)?);
    Ok((
        diff_of(dir, target, &range)?,
        added_in(dir, target, &range)?,
    ))
}

fn diff_of(dir: &Path, target: &str, range: &str) -> Result<String, String> {
    git_in(
        dir,
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            range,
        ],
    )
    .map_err(|e| format!("cannot diff against {target}: {e}"))
}

fn added_in(dir: &Path, target: &str, range: &str) -> Result<Vec<String>, String> {
    git_in(
        dir,
        &["diff", "--name-only", "--diff-filter=AR", "-z", range],
    )
    .map(|s| {
        s.split('\0')
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect()
    })
    .map_err(|e| format!("cannot diff against {target}: {e}"))
}

/// The last `n` characters (Python `s[-n:]`).
fn tail_chars(s: &str, n: usize) -> String {
    let count = s.chars().count();
    if count <= n {
        s.to_string()
    } else {
        s.chars().skip(count - n).collect()
    }
}

impl ProjectCommandsVerifier {
    /// Never fails out: a misconfigured project or missing binary must not
    /// crash a batch.
    pub fn check(&self) -> VerificationResult {
        self.run()
            .unwrap_or_else(|raised| error_result(&self.name, &raised))
    }
}

impl Verifier for ProjectCommandsVerifier {
    fn verify(&self, _context: &LoopContext<'_>) -> VerificationResult {
        self.check()
    }

    fn name(&self) -> &str {
        &self.name
    }
}

/// Records the inner verifier but never fails the loop; the real outcome is
/// kept in `evidence["observed_passed"]`.
pub struct ObserveOnly {
    pub inner: Box<dyn Verifier>,
}

impl Verifier for ObserveOnly {
    fn verify(&self, context: &LoopContext<'_>) -> VerificationResult {
        let mut result = self.inner.verify(context);
        let mut evidence = match std::mem::take(&mut result.evidence) {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        evidence.insert("observed_passed".into(), json!(result.passed));
        evidence.insert("mode".into(), json!("observe"));
        // A hard failure (the worktree left on the wrong commit) is not advisory.
        let hard = evidence
            .get("hard_failure")
            .is_some_and(crate::loop_serialize::truthy);
        result.passed = !hard || result.passed;
        result.evidence = Value::Object(evidence);
        result
    }

    fn skip_after_failure(&self) -> bool {
        self.inner.skip_after_failure()
    }
    fn name(&self) -> &str {
        self.inner.name()
    }
}

/// Per-issue context for the verifiers that look at an issue's fix.
#[derive(Clone)]
pub struct IssueContext {
    pub alias: String,
    pub issue_iid: String,
    pub timeout_seconds: f64,
    pub handoff_path: Option<PathBuf>,
    /// Override of the projects.json path (default: the per-machine one).
    pub config_path: Option<PathBuf>,
    pub review_invoker: Option<crate::pre_review::ReviewInvoker>,
    pub costs: Option<crate::pre_review::CostLedger>,
    pub issue_budget_usd: f64,
    pub cli: String,
    /// Runs `dependency_audit`'s tools (default: the installed ones).
    pub audit_runner: Option<Arc<dyn crate::dependency_audit::AuditRunner>>,
    /// Runs `ui_check`'s browser check (default: `loopx screenshot check`).
    pub ui_runner: Option<Arc<dyn crate::ui_check::UiCheckRunner>>,
    /// Runs the perf command (tests); the loop's own command runner when unset.
    pub perf_runner: Option<crate::perf_check::Runner>,
    /// The loop directory (`outputs/screens` lives under it).
    pub repo_root: Option<PathBuf>,
    /// Every repository of a linked issue, the home one included; empty otherwise.
    pub linked: Vec<LinkedWork>,
}

/// Where one repository of a linked issue is worked on.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkedWork {
    pub alias: String,
    pub work_dir: PathBuf,
    pub handoff: PathBuf,
    pub target: String,
}

impl std::fmt::Debug for IssueContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IssueContext")
            .field("alias", &self.alias)
            .field("issue_iid", &self.issue_iid)
            .field("timeout_seconds", &self.timeout_seconds)
            .field("handoff_path", &self.handoff_path)
            .field("config_path", &self.config_path)
            .field("review_invoker", &self.review_invoker.is_some())
            .field("issue_budget_usd", &self.issue_budget_usd)
            .field("cli", &self.cli)
            .field("audit_runner", &self.audit_runner.is_some())
            .field("ui_runner", &self.ui_runner.is_some())
            .field("repo_root", &self.repo_root)
            .finish()
    }
}

impl IssueContext {
    pub fn new(alias: &str, issue_iid: impl ToString, timeout_seconds: f64) -> Self {
        Self {
            alias: alias.into(),
            issue_iid: issue_iid.to_string(),
            timeout_seconds,
            handoff_path: None,
            config_path: None,
            review_invoker: None,
            costs: None,
            issue_budget_usd: f64::INFINITY,
            cli: "claude".into(),
            audit_runner: None,
            ui_runner: None,
            perf_runner: None,
            repo_root: None,
            linked: Vec::new(),
        }
    }

    fn work(&self) -> IssueWork {
        let mut work = IssueWork::new(&self.alias, &self.issue_iid);
        work.handoff_path = self.handoff_path.clone();
        work.config_path = self.config_path.clone();
        work
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
#[error("{0}")]
pub struct VerifierBuildError(pub String);

fn build_err<T>(msg: String) -> Result<T, VerifierBuildError> {
    Err(VerifierBuildError(msg))
}

/// Build real verifiers from the raw `LoopDefinition.verifiers` specs. Fails
/// loud on an unknown type or a spec missing its required key rather than
/// silently skipping a misconfigured verifier.
pub fn build_verifiers(
    specs: &[Value],
    cwd: Option<&Path>,
    issue: Option<&IssueContext>,
    mode: &str,
) -> Result<Vec<Box<dyn Verifier>>, VerifierBuildError> {
    let mut verifiers: Vec<Box<dyn Verifier>> = Vec::new();
    for (index, spec) in specs.iter().enumerate() {
        let name = spec.get("name").and_then(Value::as_str).ok_or_else(|| {
            VerifierBuildError(format!("verifier spec {} has no 'name'", py_repr(spec)))
        })?;
        let label = py_repr_str(name);
        let spec_type = spec.get("type");
        if spec_type.and_then(Value::as_str) == Some("security_scan") && index + 1 != specs.len() {
            return build_err(format!(
                "verifier {label}: security_scan must be the last verifier"
            ));
        }
        let observe = spec.get("observe").and_then(Value::as_bool) == Some(true);
        let before = verifiers.len();
        match spec_type.and_then(Value::as_str) {
            Some("command") => {
                let Some(command) = spec.get("command").and_then(Value::as_str) else {
                    return build_err(format!(
                        "verifier {label}: type 'command' requires a 'command' key"
                    ));
                };
                let mut v = CommandVerifier::new(name, command);
                v.cwd = cwd.map(Path::to_path_buf);
                verifiers.push(Box::new(v));
            }
            Some("git_diff") => {
                let Some(Value::Array(paths)) = spec.get("allowed_paths") else {
                    return build_err(format!(
                        "verifier {label}: type 'git_diff' requires an 'allowed_paths' key"
                    ));
                };
                verifiers.push(Box::new(DiffVerifier {
                    name: name.into(),
                    allowed_paths: paths
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect(),
                    cwd: cwd.map(Path::to_path_buf),
                }));
            }
            Some("project_commands") => {
                let Some(issue) = issue else {
                    return build_err(format!(
                        "verifier {label}: type 'project_commands' requires issue context"
                    ));
                };
                let verifier = ProjectCommandsVerifier::new(
                    name,
                    &issue.alias,
                    &issue.issue_iid,
                    issue.timeout_seconds,
                )
                .with_handoff_path(issue.handoff_path.clone())
                .with_config_path(issue.config_path.clone());
                if mode == "observe" && !observe {
                    verifiers.push(Box::new(ObserveOnly {
                        inner: Box::new(verifier),
                    }));
                } else {
                    verifiers.push(Box::new(verifier));
                }
            }
            Some("security_scan") => {
                let Some(issue) = issue else {
                    return build_err(format!(
                        "verifier {label}: type 'security_scan' requires issue context"
                    ));
                };
                verifiers.push(Box::new(crate::security_scan::SecurityScanVerifier::new(
                    name,
                    issue.work(),
                )));
            }
            Some("dependency_audit") => {
                let Some(issue) = issue else {
                    return build_err(format!(
                        "verifier {label}: type 'dependency_audit' requires issue context"
                    ));
                };
                let runner = issue
                    .audit_runner
                    .clone()
                    .unwrap_or_else(|| Arc::new(crate::dependency_audit::SystemRunner::default()));
                verifiers.push(Box::new(
                    crate::dependency_audit::DependencyAuditVerifier::new(
                        name,
                        issue.work(),
                        runner,
                    ),
                ));
            }
            Some("ui_check") => {
                let Some(issue) = issue else {
                    return build_err(format!(
                        "verifier {label}: type 'ui_check' requires issue context"
                    ));
                };
                let runner = issue
                    .ui_runner
                    .clone()
                    .unwrap_or_else(|| Arc::new(crate::ui_check::SubprocessRunner::default()));
                let root = issue
                    .repo_root
                    .clone()
                    .unwrap_or_else(crate::runner_util::repo_root);
                verifiers.push(Box::new(crate::ui_check::UiCheckVerifier::new(
                    name,
                    issue.work(),
                    runner,
                    root,
                )));
            }
            Some("perf_check") => {
                let Some(issue) = issue else {
                    return build_err(format!(
                        "verifier {label}: type 'perf_check' requires issue context"
                    ));
                };
                let runner = issue
                    .perf_runner
                    .clone()
                    .unwrap_or_else(crate::perf_check::command_runner);
                verifiers.push(Box::new(crate::perf_check::PerfVerifier::new(
                    name,
                    issue.work(),
                    runner,
                )));
            }
            Some("agent_review") => {
                let Some(issue) = issue else {
                    return build_err(format!(
                        "verifier {label}: type 'agent_review' requires issue context"
                    ));
                };
                let Some(invoker) = issue.review_invoker.clone() else {
                    return build_err(format!(
                        "verifier {label}: type 'agent_review' requires a review invoker"
                    ));
                };
                let model = match spec.get("model").and_then(Value::as_str) {
                    Some(m) => Some(m.to_string()),
                    None => Some("opus".to_string()),
                };
                let cap = spec
                    .get("max_cost_usd")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.5);
                let mut review = crate::pre_review::AgentReviewVerifier::new(
                    name,
                    issue.work(),
                    invoker,
                    issue.costs.clone().unwrap_or_default(),
                )
                .with_cli(&issue.cli)
                .with_model(model)
                .with_budget(cap, issue.issue_budget_usd)
                .with_errors_advisory(
                    spec.get("observe_errors").and_then(Value::as_bool) == Some(true),
                )
                .with_verify_model(
                    match spec.get("verify_model").and_then(Value::as_str) {
                        Some("off") => None,
                        Some(m) => Some(m.to_string()),
                        None => Some(crate::review::verify::DEFAULT_MODEL.to_string()),
                    },
                );
                if spec.get("tools").and_then(Value::as_bool) != Some(false) {
                    review =
                        review.with_tools(std::sync::Arc::new(crate::review::local::tool_report));
                }
                let others = |alias: &str| -> Vec<(String, PathBuf, String)> {
                    issue
                        .linked
                        .iter()
                        .filter(|w| w.alias != alias)
                        .map(|w| (w.alias.clone(), w.work_dir.clone(), w.target.clone()))
                        .collect()
                };
                let linked_reviews: Vec<_> = issue
                    .linked
                    .iter()
                    .filter(|w| w.alias != issue.alias)
                    .map(|w| {
                        let mut work = IssueWork::new(&w.alias, &issue.issue_iid)
                            .with_work_dir(w.work_dir.clone());
                        work.handoff_path = Some(w.handoff.clone());
                        work.config_path = issue.config_path.clone();
                        review
                            .for_repo(&format!("{name}:{}", w.alias), work)
                            .with_related(others(&w.alias))
                    })
                    .collect();
                verifiers.push(Box::new(review.with_related(others(&issue.alias))));
                for r in linked_reviews {
                    verifiers.push(Box::new(r));
                }
            }
            _ => {
                let shown = spec_type.map_or("None".to_string(), py_repr);
                return build_err(format!("verifier {label}: unknown verifier type {shown}"));
            }
        }
        if observe && verifiers.len() > before {
            let inner = verifiers.pop().expect("just pushed");
            verifiers.push(Box::new(ObserveOnly { inner }));
        }
    }
    Ok(verifiers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loop_definition::LoopDefinition;
    use std::fs;

    fn definition() -> LoopDefinition {
        LoopDefinition::from_value(&json!({
            "name": "t", "version": 1, "trigger": {"type": "manual"}, "goal": {"type": "g"}
        }))
        .unwrap()
    }

    fn with_ctx<R>(f: impl FnOnce(&LoopContext<'_>) -> R) -> R {
        let d = definition();
        f(&LoopContext {
            iteration: 1,
            definition: &d,
            previous: None,
        })
    }

    fn run(v: &dyn Verifier) -> VerificationResult {
        with_ctx(|c| v.verify(c))
    }

    #[test]
    fn passing_and_failing_commands() {
        let ok = run(&CommandVerifier::new("ok", "true"));
        assert!(ok.passed && ok.exit_code == Some(0) && ok.name == "ok");
        assert_eq!(ok.evidence, json!({"command": "true", "cwd": null}));
        let bad = run(&CommandVerifier::new("broken", "false"));
        assert!(!bad.passed && bad.exit_code == Some(1));
    }

    #[test]
    fn output_captures_both_streams() {
        let r = run(&CommandVerifier::new(
            "e",
            "sh -c 'echo hello; echo oops >&2'",
        ));
        assert!(r.output.contains("hello") && r.output.contains("oops"));
    }

    #[test]
    fn leading_env_assignments_are_set_not_run() {
        let r = run(&CommandVerifier::new("e", "FOO=bar BAZ=1 printenv FOO"));
        assert!(r.passed, "{}", r.output);
        assert!(r.output.contains("bar"), "{}", r.output);
    }

    #[test]
    fn cwd_is_used_and_recorded() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("marker.txt"), "x").unwrap();
        let r = run(&CommandVerifier::new("c", "test -f marker.txt").with_cwd(d.path()));
        assert!(r.passed);
        assert_eq!(r.evidence["cwd"], d.path().display().to_string());
    }

    #[test]
    fn commands_run_under_the_node_the_work_directory_needs() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let bin = home.path().join(".nvm/versions/node/v99.1.0/bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("node"), "#!/bin/sh\necho v99.1.0\n").unwrap();
        fs::set_permissions(bin.join("node"), fs::Permissions::from_mode(0o755)).unwrap();
        let d = tempfile::tempdir().unwrap();
        fs::write(
            d.path().join("package.json"),
            r#"{"engines":{"node":">=99"}}"#,
        )
        .unwrap();
        let tc = crate::node_env::Toolchains {
            home: home.path().to_path_buf(),
            nvm_dir: None,
        };
        let r = run(&CommandVerifier::new("n", "node -v")
            .with_cwd(d.path())
            .with_toolchains(tc));
        assert!(r.passed, "{}", r.output);
        assert_eq!(r.output.trim(), "v99.1.0");
    }

    #[test]
    fn timeout_fails_with_partial_output_and_evidence() {
        let r = run(&CommandVerifier::new(
            "slow",
            "bash -c 'echo out; echo err >&2; exec sleep 5'",
        )
        .with_timeout(0.3));
        assert!(!r.passed && r.exit_code.is_none());
        assert_eq!(r.evidence["timed_out"], true);
        assert!(r.output.contains("out") && r.output.contains("err"));
        assert_eq!(r.evidence["timeout_seconds"], 0.3);
        let ok = run(&CommandVerifier::new("ok", "true").with_timeout(5.0));
        assert_eq!(ok.evidence["timeout_seconds"], 5);
    }

    #[test]
    fn missing_binary_is_a_failed_result_not_a_panic() {
        let r = run(&CommandVerifier::new("x", "no-such-binary-xyz --flag"));
        assert!(!r.passed && r.exit_code.is_none());
        assert!(r.output.starts_with("FileNotFoundError:"));
        assert_eq!(r.evidence, json!({"error": true}));
        assert!(!run(&CommandVerifier::new("x", "echo 'unterminated")).passed);
        assert!(!run(&CommandVerifier::new("x", "")).passed);
    }

    fn git(dir: &Path, args: &[&str]) {
        let s = Command::new("git")
            .args([
                "-c",
                "user.email=t@t",
                "-c",
                "user.name=t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            s.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&s.stderr)
        );
    }

    fn repo() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        git(d.path(), &["init", "-q"]);
        fs::create_dir_all(d.path().join("src")).unwrap();
        fs::write(d.path().join("src/a.txt"), "1").unwrap();
        fs::write(d.path().join("README"), "r").unwrap();
        git(d.path(), &["add", "."]);
        git(d.path(), &["commit", "-qm", "init"]);
        d
    }

    fn diff(d: &Path, allowed: &[&str]) -> VerificationResult {
        run(&DiffVerifier {
            name: "diff".into(),
            allowed_paths: allowed.iter().map(|s| s.to_string()).collect(),
            cwd: Some(d.to_path_buf()),
        })
    }

    #[test]
    fn diff_passes_with_no_changes_or_allowed_edits() {
        let d = repo();
        let r = diff(d.path(), &["src/"]);
        assert!(r.passed && r.exit_code == Some(0) && r.output.is_empty());
        fs::write(d.path().join("src/a.txt"), "2").unwrap();
        fs::write(d.path().join("src/new.txt"), "n").unwrap();
        let r = diff(d.path(), &["src"]);
        assert!(r.passed);
        assert_eq!(
            r.evidence["changed_files"],
            json!(["src/a.txt", "src/new.txt"])
        );
    }

    #[test]
    fn diff_fails_on_tracked_or_untracked_changes_outside_allowed() {
        let d = repo();
        fs::write(d.path().join("README"), "changed").unwrap();
        let r = diff(d.path(), &["src/"]);
        assert!(!r.passed && r.exit_code == Some(1));
        assert_eq!(r.output, "README");
        fs::write(d.path().join("README"), "r").unwrap();
        fs::write(d.path().join("stray.txt"), "s").unwrap();
        let r = diff(d.path(), &["src/"]);
        assert_eq!(r.evidence["disallowed_files"], json!(["stray.txt"]));
        // empty allowed_paths fails closed on any change
        assert!(!diff(d.path(), &[]).passed);
    }

    #[test]
    fn diff_allowed_path_is_a_directory_prefix_not_a_string_prefix() {
        assert!(is_allowed_path("src/a", &["src".into()]));
        assert!(!is_allowed_path("srcx/a", &["src".into()]));
        assert!(is_allowed_path("a.txt", &["a.txt".into()]));
    }

    #[test]
    fn a_work_dir_override_runs_the_checks_there() {
        let d = tempfile::tempdir().unwrap();
        let linked = d.path().join("wt/camp-web-issue-7");
        fs::create_dir_all(&linked).unwrap();
        fs::write(linked.join("Makefile"), "test:\n\t@true\n").unwrap();
        let handoff = d.path().join("web-7.camp.json");
        fs::write(
            &handoff,
            json!({"action": "fix", "verification": {"cwd": linked.display().to_string(), "test": "make test"}})
                .to_string(),
        )
        .unwrap();
        let project = json!({"local_path": d.path().join("camp").display().to_string()});
        let root = d.path().join("wt");
        let v = ProjectCommandsVerifier::new("pc", "camp", 7, 30.0)
            .with_project_fn(move |_| Ok(project.clone()))
            .with_worktree_root_fn(move || Ok(root.clone()))
            .with_handoff_path(Some(handoff))
            .with_work_dir(linked.clone());
        let r = v.run().unwrap();
        assert!(r.passed, "{}", r.output);
        assert_eq!(r.evidence["commands"][0]["command"], "make test");
    }

    #[test]
    fn each_linked_repository_gets_its_own_review() {
        let mut issue = IssueContext::new("web", "7", 30.0);
        issue.review_invoker = Some(std::sync::Arc::new(
            |_: &str, _: Option<&str>, _: Option<f64>| Err(("unused".to_string(), None)),
        ));
        issue.linked = vec![
            LinkedWork {
                alias: "web".into(),
                work_dir: "/wt/web".into(),
                handoff: "/h/web-7.json".into(),
                target: "main".into(),
            },
            LinkedWork {
                alias: "camp".into(),
                work_dir: "/wt/camp".into(),
                handoff: "/h/web-7.camp.json".into(),
                target: "main".into(),
            },
        ];
        let specs = vec![json!({"name": "agent_review", "type": "agent_review"})];
        let names: Vec<String> = build_verifiers(&specs, None, Some(&issue), "gate")
            .unwrap()
            .iter()
            .map(|v| v.name().to_string())
            .collect();
        assert_eq!(names, ["agent_review", "agent_review:camp"]);
    }

    fn pc_fixture(test_cmd: &str, lint_cmd: &str) -> (tempfile::TempDir, ProjectCommandsVerifier) {
        let d = tempfile::tempdir().unwrap();
        let project = json!({"local_path": d.path().join("repo").display().to_string(), "test_cmd": test_cmd, "lint_cmd": lint_cmd});
        let root = d.path().join("wt");
        let v = ProjectCommandsVerifier::new("pc", "web", 7, 30.0)
            .with_project_fn(move |_| Ok(project.clone()))
            .with_worktree_root_fn(move || Ok(root.clone()));
        (d, v)
    }

    /// A gated verifier: `project` extras merged over a checkout at `<d>/repo`,
    /// and `handoff` written as the fix handoff (`cwd` defaults to the worktree).
    fn pc_gated(
        project: Value,
        verification: Value,
    ) -> (tempfile::TempDir, ProjectCommandsVerifier) {
        let d = tempfile::tempdir().unwrap();
        let repo = d.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        let mut p = json!({"local_path": repo.display().to_string()});
        for (k, v) in project.as_object().unwrap() {
            p[k] = v.clone();
        }
        let worktree = d.path().join("wt/repo-issue-7");
        fs::create_dir_all(&worktree).unwrap();
        for dir in [&repo, &worktree] {
            fs::write(
                dir.join("Makefile"),
                "test:\n\t@true\ncheck:\n\t@true\nlint:\n\t@false\n",
            )
            .unwrap();
        }
        let mut verification = verification;
        if verification.get("cwd").is_none() {
            let cwd = if p.get("use_worktree") == Some(&json!(false)) {
                &repo
            } else {
                &worktree
            };
            verification["cwd"] = json!(cwd.display().to_string());
        }
        let handoff = d.path().join("handoff.json");
        fs::write(
            &handoff,
            json!({"action": "fix", "branch": "loop/issue-7", "verification": verification})
                .to_string(),
        )
        .unwrap();
        let root = d.path().join("wt");
        let v = ProjectCommandsVerifier::new("pc", "web", 7, 30.0)
            .with_handoff_path(Some(handoff))
            .with_project_fn(move |_| Ok(p.clone()))
            .with_worktree_root_fn(move || Ok(root.clone()));
        (d, v)
    }

    #[test]
    fn handoff_commands_are_run_over_hints() {
        let (_d, v) = pc_gated(
            json!({"test_cmd": "make lint"}),
            json!({"test": "make test"}),
        );
        let r = run(&v);
        assert!(r.passed, "{}", r.output);
        assert_eq!(r.evidence["commands"][0]["command"], "make test");
        assert_eq!(r.evidence["commands"][0]["source"], "handoff");
    }

    #[test]
    fn missing_lint_falls_back_to_hint_then_skips() {
        let (_d, v) = pc_gated(
            json!({"lint_cmd": "make check"}),
            json!({"test": "make test"}),
        );
        let r = run(&v);
        assert_eq!(r.evidence["commands"][1]["kind"], "lint");
        assert_eq!(r.evidence["commands"][1]["source"], "hint");
        let (_d, v) = pc_gated(json!({}), json!({"test": "make test"}));
        let r = run(&v);
        assert!(r.passed);
        assert_eq!(r.evidence["commands"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_bundle_with_bundler_audit_also_runs_cis_audit() {
        let (d, v) = pc_gated(
            json!({}),
            json!({"test": "make test", "lint": "make check"}),
        );
        fs::write(
            d.path().join("wt/repo-issue-7/Gemfile.lock"),
            "GEM\n  specs:\n    bundler-audit (0.9.2)\n",
        )
        .unwrap();
        let r = run(&v);
        let audit = &r.evidence["commands"][2];
        assert_eq!(audit["kind"], "audit");
        assert_eq!(
            audit["command"],
            crate::verify_commands::BUNDLE_AUDIT_COMMAND
        );
        assert_eq!(audit["source"], "ci");
        assert_eq!(r.passed, audit["passed"] == json!(true));

        let (d, v) = pc_gated(
            json!({}),
            json!({"test": "make test", "lint": "bundle exec bundle audit"}),
        );
        fs::write(
            d.path().join("wt/repo-issue-7/Gemfile.lock"),
            "GEM\n  specs:\n    bundler-audit (0.9.2)\n",
        )
        .unwrap();
        assert_eq!(run(&v).evidence["commands"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn missing_test_fails() {
        let (_d, v) = pc_gated(json!({}), json!({"lint": "make check"}));
        let r = run(&v);
        assert!(!r.passed);
        assert!(r.output.contains("no test command logged"), "{}", r.output);
    }

    #[test]
    fn refused_command_is_not_run() {
        let (d, v) = pc_gated(json!({}), json!({"test": "make test; touch PWNED"}));
        let r = run(&v);
        assert!(!r.passed);
        assert!(r.output.contains("refused test command"), "{}", r.output);
        assert!(!d.path().join("wt/repo-issue-7/PWNED").exists());
        let (_d, v) = pc_gated(json!({}), json!({"test": "true"}));
        assert!(!run(&v).passed);
    }

    #[test]
    fn cwd_mismatch_fails() {
        let (_d, v) = pc_gated(json!({}), json!({"test": "make test", "cwd": "/tmp"}));
        let r = run(&v);
        assert!(!r.passed);
        assert!(
            r.output.contains("is not the issue's work dir"),
            "{}",
            r.output
        );
    }

    #[cfg(unix)]
    #[test]
    fn cwd_through_a_symlink_to_the_work_dir_passes() {
        let (d, v) = pc_gated(json!({}), json!({"test": "make test"}));
        let link = d.path().join("link");
        std::os::unix::fs::symlink(d.path().join("wt"), &link).unwrap();
        let cwd = link.join("repo-issue-7").display().to_string();
        fs::write(
            d.path().join("handoff.json"),
            json!({"action": "fix", "branch": "loop/issue-7",
                   "verification": {"test": "make test", "cwd": cwd}})
            .to_string(),
        )
        .unwrap();
        let r = run(&v);
        assert!(r.passed, "{}", r.output);
    }

    #[test]
    fn env_prefixed_handoff_command_runs() {
        let (_d, v) = pc_gated(json!({}), json!({"test": "CI=true make test"}));
        let r = run(&v);
        assert!(r.passed, "{}", r.output);
    }

    #[test]
    fn worktree_off_uses_local_path() {
        let (d, v) = pc_gated(json!({"use_worktree": false}), json!({"test": "make test"}));
        fs::remove_dir_all(d.path().join("wt/repo-issue-7")).unwrap();
        let r = run(&v);
        assert!(r.passed, "{}", r.output);
        assert_ne!(r.evidence["vacuous"], true);
        assert_eq!(r.evidence["commands"][0]["command"], "make test");
    }

    fn make_worktree(d: &tempfile::TempDir) {
        fs::create_dir_all(d.path().join("wt/repo-issue-7")).unwrap();
    }

    #[test]
    fn project_commands_no_worktree_is_vacuous() {
        let (_d, v) = pc_fixture("false", "");
        let r = run(&v);
        assert!(r.passed);
        assert_eq!(r.evidence["vacuous"], true);
        assert_eq!(r.output, "no worktree - nothing to verify");
    }

    #[test]
    fn project_commands_runs_test_and_lint_in_the_worktree() {
        let (d, v) = pc_fixture("pwd", "false");
        make_worktree(&d);
        let r = run(&v);
        assert!(!r.passed);
        let kinds: Vec<_> = r.evidence["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["kind"].clone())
            .collect();
        assert_eq!(kinds, [json!("test"), json!("lint")]);
        assert!(r.evidence["commands"][0]["output"]
            .as_str()
            .unwrap()
            .contains("repo-issue-7"));
        assert_eq!(r.output, "$ pwd: passed\n$ false: failed (exit 1)");
    }

    #[test]
    fn project_commands_skips_empty_commands_and_bounds_the_tail() {
        let (d, v) = pc_fixture("true", "");
        make_worktree(&d);
        let r = run(&v);
        assert!(r.passed);
        assert_eq!(r.evidence["commands"].as_array().unwrap().len(), 1);
        let (d, v) = pc_fixture("python3 -c \"print('x'*100000); raise SystemExit(1)\"", "");
        make_worktree(&d);
        let r = run(&v);
        assert!(r.output.chars().count() < 4200);
        assert_eq!(
            r.evidence["commands"][0]["output"]
                .as_str()
                .unwrap()
                .chars()
                .count(),
            4000
        );
    }

    #[test]
    fn project_commands_tails_are_stored_once() {
        let (d, v) = pc_fixture("python3 -c \"print('TAIL' * 500)\"", "");
        make_worktree(&d);
        let r = run(&v);
        assert!(r.evidence["commands"][0]["output"]
            .as_str()
            .unwrap()
            .contains("TAIL"));
        assert!(!r.output.contains("TAILTAIL") && r.output.len() < 300);
    }

    #[test]
    fn issues_only_project_has_nothing_to_verify() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("wt");
        let v = ProjectCommandsVerifier::new("pc", "web", 7, 30.0)
            .with_project_fn(|_| Ok(json!({"project_id": "g/web"})))
            .with_worktree_root_fn(move || Ok(root.clone()));
        let r = run(&v);
        assert!(r.passed, "{}", r.output);
        assert_eq!(r.evidence, json!({"vacuous": true}));
    }

    #[test]
    fn project_commands_never_raises() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("wt");
        let v = ProjectCommandsVerifier::new("pc", "web", 7, 30.0)
            .with_project_fn(|alias| Err(format!("unknown project alias {alias:?}")))
            .with_worktree_root_fn(move || Ok(root.clone()));
        let r = run(&v);
        assert!(!r.passed && r.exit_code.is_none());
        assert!(r.output.starts_with("KeyError:"));
        assert_eq!(r.evidence, json!({"error": true}));

        let (d, v) = pc_fixture("no-such-binary-xyz --flag", "");
        make_worktree(&d);
        let r = run(&v);
        assert!(!r.passed && r.output.starts_with("FileNotFoundError:"));
        assert_eq!(r.evidence, json!({"error": true}));
    }

    #[test]
    fn handoff_without_fix_is_vacuous_even_with_a_worktree() {
        for handoff in [
            None,
            Some(r#"{"action": "answer"}"#),
            Some(r#"{"action": "escalate"}"#),
            Some("not json"),
        ] {
            let (d, v) = pc_fixture("false", "");
            make_worktree(&d);
            let hp = d.path().join("h.json");
            if let Some(text) = handoff {
                fs::write(&hp, text).unwrap();
            }
            let r = run(&v.with_handoff_path(Some(hp)));
            assert!(r.passed, "{handoff:?}");
            assert_eq!(r.evidence["vacuous"], true);
        }
    }

    #[test]
    fn fix_handoff_runs_the_checks() {
        let (d, v) = pc_fixture("false", "");
        make_worktree(&d);
        let hp = d.path().join("h.json");
        fs::write(&hp, r#"{"action": "fix"}"#).unwrap();
        assert!(!run(&v.with_handoff_path(Some(hp))).passed);
    }

    #[test]
    fn observe_only_never_fails_but_records_the_truth() {
        struct Bad;
        impl Verifier for Bad {
            fn verify(&self, _: &LoopContext<'_>) -> VerificationResult {
                VerificationResult {
                    name: "x".into(),
                    passed: false,
                    exit_code: Some(1),
                    duration_ms: 5,
                    output: "boom".into(),
                    evidence: json!({}),
                }
            }
        }
        let r = run(&ObserveOnly {
            inner: Box::new(Bad),
        });
        assert!(r.passed && r.output == "boom");
        assert_eq!(
            r.evidence,
            json!({"observed_passed": false, "mode": "observe"})
        );
        assert_eq!(r.exit_code, Some(1));
    }

    #[test]
    fn build_verifiers_builds_each_type_in_order() {
        let d = tempfile::tempdir().unwrap();
        let specs = vec![
            json!({"name": "tests", "type": "command", "command": "true"}),
            json!({"name": "diff", "type": "git_diff", "allowed_paths": ["src/"]}),
        ];
        let vs = build_verifiers(&specs, Some(d.path()), None, "observe").unwrap();
        assert_eq!(vs.len(), 2);
        let r = run(vs[0].as_ref());
        assert_eq!((r.name.as_str(), r.passed), ("tests", true));
        assert_eq!(r.evidence["cwd"], d.path().display().to_string());
        assert_eq!(run(vs[1].as_ref()).name, "diff");
        assert!(build_verifiers(&[], None, None, "observe")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn build_verifiers_fails_loud() {
        let e = |spec: Value, issue: Option<&IssueContext>| {
            build_verifiers(&[spec], None, issue, "observe")
                .err()
                .unwrap()
                .0
        };
        assert_eq!(
            e(json!({"name": "x", "type": "bogus"}), None),
            "verifier 'x': unknown verifier type 'bogus'"
        );
        assert_eq!(
            e(json!({"name": "x"}), None),
            "verifier 'x': unknown verifier type None"
        );
        assert_eq!(
            e(json!({"name": "x", "type": "command"}), None),
            "verifier 'x': type 'command' requires a 'command' key"
        );
        assert_eq!(
            e(json!({"name": "x", "type": "git_diff"}), None),
            "verifier 'x': type 'git_diff' requires an 'allowed_paths' key"
        );
        assert_eq!(
            e(json!({"name": "x", "type": "project_commands"}), None),
            "verifier 'x': type 'project_commands' requires issue context"
        );
        assert!(e(json!({"type": "command"}), None).contains("no 'name'"));
    }

    #[test]
    fn build_verifiers_wraps_project_commands_only_in_observe_mode() {
        let d = tempfile::tempdir().unwrap();
        let mut issue = IssueContext::new("web", 7, 30.0);
        issue.config_path = Some(d.path().join("no-projects.json"));
        let spec = [json!({"name": "pc", "type": "project_commands"})];
        // observe: a vacuous-by-config failure is hidden behind ObserveOnly
        let observe = build_verifiers(&spec, None, Some(&issue), "observe").unwrap();
        let r = run(observe[0].as_ref());
        assert!(r.passed);
        assert!(r.evidence.get("observed_passed").is_some());
        assert_eq!(r.evidence["mode"], "observe");
        // gate: unwrapped, so the real (errored) outcome shows through
        let gate = build_verifiers(&spec, None, Some(&issue), "gate").unwrap();
        assert!(run(gate[0].as_ref()).evidence.get("mode").is_none());
    }

    #[test]
    fn issue_context_passes_the_handoff_path_through() {
        let d = tempfile::tempdir().unwrap();
        let mut issue = IssueContext::new("web", 7, 30.0);
        issue.config_path = Some(d.path().join("no-projects.json"));
        issue.handoff_path = Some(d.path().join("h.json"));
        // Build in gate mode with a handoff that doesn't claim a fix: vacuous.
        let spec = [json!({"name": "pc", "type": "project_commands"})];
        let vs = build_verifiers(&spec, None, Some(&issue), "gate").unwrap();
        let r = run(vs[0].as_ref());
        assert!(r.passed);
        assert_eq!(r.output, "no fix handoff - nothing to verify");
        // Without a handoff path the project lookup is attempted (and errors here).
        issue.handoff_path = None;
        let vs = build_verifiers(&spec, None, Some(&issue), "gate").unwrap();
        let r = run(vs[0].as_ref());
        assert!(!r.passed && r.evidence == json!({"error": true}));
    }

    fn origin_and_clone() -> (tempfile::TempDir, tempfile::TempDir) {
        let origin = tempfile::tempdir().unwrap();
        git(origin.path(), &["init", "-q", "--bare", "-b", "main"]);
        let work = tempfile::tempdir().unwrap();
        git(work.path(), &["init", "-q", "-b", "main"]);
        fs::write(work.path().join("a.txt"), "old line\n").unwrap();
        git(work.path(), &["add", "."]);
        git(work.path(), &["commit", "-qm", "init"]);
        git(
            work.path(),
            &["remote", "add", "origin", origin.path().to_str().unwrap()],
        );
        git(work.path(), &["push", "-q", "origin", "main"]);
        git(work.path(), &["checkout", "-qb", "feature#7-x"]);
        fs::write(work.path().join("a.txt"), "old line\nnew line\n").unwrap();
        fs::write(work.path().join("b.txt"), "b\n").unwrap();
        git(work.path(), &["add", "."]);
        git(work.path(), &["commit", "-qm", "change"]);
        (origin, work)
    }

    #[test]
    fn branch_diff_shows_commits_since_origin_target() {
        let (_origin, work) = origin_and_clone();
        // A local main that moved on must not leak into the diff.
        git(work.path(), &["branch", "-f", "main", "HEAD"]);
        let diff = branch_diff(work.path(), "main").unwrap();
        assert!(diff.contains("+new line"), "{diff}");
        assert!(diff.contains("b.txt"), "{diff}");
    }

    #[test]
    fn branch_diff_falls_back_to_local_target() {
        let (_origin, work) = origin_and_clone();
        git(work.path(), &["remote", "remove", "origin"]);
        let diff = branch_diff(work.path(), "main").unwrap();
        assert!(diff.contains("+new line"), "{diff}");
    }

    #[test]
    fn branch_diff_errors_name_the_branch() {
        let (_origin, work) = origin_and_clone();
        let err = branch_diff(work.path(), "nope").unwrap_err();
        assert!(err.contains("nope"), "{err}");
    }

    #[test]
    fn added_files_lists_only_new_paths() {
        let (_origin, work) = origin_and_clone();
        assert_eq!(added_files(work.path(), "main").unwrap(), ["b.txt"]);
    }

    #[test]
    fn branch_changes_matches_the_diff_and_added_files() {
        let (_origin, work) = origin_and_clone();
        let (diff, added) = branch_changes(work.path(), "main").unwrap();
        assert_eq!(diff, branch_diff(work.path(), "main").unwrap());
        assert_eq!(added, added_files(work.path(), "main").unwrap());
        let err = branch_changes(work.path(), "nope").unwrap_err();
        assert!(err.contains("nope"), "{err}");
    }

    #[test]
    fn observe_flag_wraps_in_gate_mode() {
        let spec = [json!({"name": "r", "type": "command", "command": "false", "observe": true})];
        let vs = build_verifiers(&spec, None, None, "gate").unwrap();
        let r = run(vs[0].as_ref());
        assert!(r.passed);
        assert_eq!(r.evidence["observed_passed"], json!(false));
    }

    #[test]
    fn security_scan_must_be_last() {
        let spec = [
            json!({"name": "sec", "type": "security_scan"}),
            json!({"name": "c", "type": "command", "command": "true"}),
        ];
        let err = build_verifiers(&spec, None, None, "gate").err().unwrap();
        assert_eq!(
            err.0,
            "verifier 'sec': security_scan must be the last verifier"
        );
    }

    #[test]
    fn build_verifiers_wraps_ui_check_in_observe_only() {
        let spec = [json!({"name": "ui", "type": "ui_check", "observe": true})];
        let err = build_verifiers(&spec, None, None, "gate").err().unwrap();
        assert_eq!(
            err.0,
            "verifier 'ui': type 'ui_check' requires issue context"
        );
        let issue = IssueContext::new("web", 7, 30.0);
        let vs = build_verifiers(&spec, None, Some(&issue), "gate").unwrap();
        assert_eq!(vs.len(), 1);
        assert_eq!(vs[0].name(), "ui");
        assert!(vs[0].skip_after_failure());
        with_ctx(|ctx| {
            let r = vs[0].verify(ctx);
            assert!(r.passed);
            assert_eq!(r.evidence["mode"], "observe");
            assert_eq!(r.evidence["gate"], "ui");
        });
    }

    #[test]
    fn dependency_audit_needs_issue_context_and_skips_after_failure() {
        let spec = [json!({"name": "deps", "type": "dependency_audit", "observe": true})];
        let err = build_verifiers(&spec, None, None, "gate").err().unwrap();
        assert_eq!(
            err.0,
            "verifier 'deps': type 'dependency_audit' requires issue context"
        );
        let issue = IssueContext::new("web", 7, 30.0);
        let vs = build_verifiers(&spec, None, Some(&issue), "gate").unwrap();
        assert_eq!(vs[0].name(), "deps");
        assert!(vs[0].skip_after_failure());
    }
}
