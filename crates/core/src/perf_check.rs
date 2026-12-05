//! The opt-in performance check (`"verifiers": ["perf"]` on a project): the
//! project's own measuring command (a bundle size, a benchmark) runs on the
//! branch and on the target branch's merge-base, and the fix fails when the
//! number grew past the project's limit. Measured, never estimated.

use crate::loop_result::VerificationResult;
use crate::loop_runtime::LoopContext;
use crate::loop_verifiers::{CommandVerifier, IssueWork, Verifier, WorkDir};
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

pub const DEFAULT_MAX_INCREASE_PCT: f64 = 10.0;
pub const DEFAULT_TIMEOUT_SECONDS: f64 = 600.0;

/// Runs the measuring command in a directory and returns its output.
pub type Runner = Arc<dyn Fn(&Path, &str, f64) -> Result<String, String> + Send + Sync>;

#[derive(Debug, Clone)]
pub struct Settings {
    pub command: String,
    /// One capture group around the number; the output's last number when unset.
    pub pattern: Option<Regex>,
    pub max_increase_pct: f64,
    pub timeout_seconds: f64,
}

/// The project's perf settings: `None` when it has not opted in, `Err` when
/// it opted in without a usable `perf` block.
pub fn settings(project: &Value) -> Result<Option<Settings>, String> {
    let opted_in = project
        .get("verifiers")
        .and_then(Value::as_array)
        .is_some_and(|v| v.iter().any(|x| x.as_str() == Some("perf")));
    if !opted_in {
        return Ok(None);
    }
    let perf = project.get("perf");
    let command = perf
        .and_then(|p| p.get("command"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .ok_or("\"perf\" is on but perf.command is not set")?;
    crate::verify_commands::refuse_shell_operators(command)?;
    let pattern = match perf.and_then(|p| p.get("pattern")).and_then(Value::as_str) {
        Some(p) => {
            let re = Regex::new(p).map_err(|e| format!("perf.pattern: {e}"))?;
            if re.captures_len() < 2 {
                return Err("perf.pattern needs one capture group around the number".into());
            }
            Some(re)
        }
        None => None,
    };
    let number = |k: &str, default: f64| {
        perf.and_then(|p| p.get(k))
            .and_then(Value::as_f64)
            .filter(|n| *n >= 0.0)
            .unwrap_or(default)
    };
    Ok(Some(Settings {
        command: command.to_string(),
        pattern,
        max_increase_pct: number("max_increase_pct", DEFAULT_MAX_INCREASE_PCT),
        timeout_seconds: number("timeout_seconds", DEFAULT_TIMEOUT_SECONDS),
    }))
}

/// The measured number in `output`.
pub fn measure(output: &str, pattern: Option<&Regex>) -> Option<f64> {
    static LAST_NUMBER: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"-?\d+(?:\.\d+)?").expect("static pattern"));
    let found = match pattern {
        Some(re) => re
            .captures_iter(output)
            .last()?
            .get(1)?
            .as_str()
            .to_string(),
        None => LAST_NUMBER.find_iter(output).last()?.as_str().to_string(),
    };
    found.parse().ok()
}

/// How much `branch` grew over `base`, in percent. A zero base grows by
/// 100% for any positive branch value.
pub fn increase_pct(base: f64, branch: f64) -> f64 {
    if base == 0.0 {
        return if branch > 0.0 { 100.0 } else { 0.0 };
    }
    (branch - base) / base.abs() * 100.0
}

/// The command through the loop's own runner: no shell, its own timeout.
pub fn command_runner() -> Runner {
    Arc::new(|dir: &Path, command: &str, timeout: f64| {
        let r = CommandVerifier::new("perf_check", command)
            .with_cwd(dir)
            .with_timeout(timeout)
            .run_once();
        if r.passed {
            Ok(r.output)
        } else {
            Err(format!(
                "`{command}` failed: {}",
                crate::runner_util::tail(r.output.trim(), 400)
            ))
        }
    })
}

pub struct PerfVerifier {
    pub name: String,
    pub work: IssueWork,
    pub runner: Runner,
}

impl PerfVerifier {
    pub fn new(name: &str, work: IssueWork, runner: Runner) -> Self {
        Self {
            name: name.into(),
            work,
            runner,
        }
    }

    fn result(
        &self,
        passed: bool,
        output: String,
        evidence: Value,
        start: Instant,
    ) -> VerificationResult {
        VerificationResult {
            name: self.name.clone(),
            passed,
            exit_code: None,
            duration_ms: i64::try_from(start.elapsed().as_millis()).unwrap_or(i64::MAX),
            output,
            evidence,
        }
    }

    fn run(&self, dir: &Path, s: &Settings) -> Result<f64, String> {
        let out = (self.runner)(dir, &s.command, s.timeout_seconds)?;
        measure(&out, s.pattern.as_ref())
            .ok_or_else(|| format!("no number in the output of `{}`", s.command))
    }
}

impl Verifier for PerfVerifier {
    fn verify(&self, _context: &LoopContext<'_>) -> VerificationResult {
        let start = Instant::now();
        let error = |why: String| {
            self.result(
                false,
                format!("perf: could not run ({why})"),
                json!({"gate": "perf", "error": true, "reason": why}),
                start,
            )
        };
        let vacuous = |why: &str| {
            self.result(
                true,
                why.into(),
                json!({"gate": "perf", "vacuous": true}),
                start,
            )
        };
        let (dir, project, handoff) = match self.work.resolve() {
            Ok(WorkDir::Vacuous(why)) => return vacuous(why),
            Ok(WorkDir::Ready {
                dir,
                project,
                handoff,
            }) => (dir, project, handoff.unwrap_or(Value::Null)),
            Err(e) => return error(e),
        };
        let s = match settings(&project) {
            Ok(Some(s)) => s,
            Ok(None) => return vacuous("perf is not enabled for this project"),
            Err(e) => return error(e),
        };
        let target = handoff
            .get("target_branch")
            .and_then(Value::as_str)
            .unwrap_or("main");
        let branch = match self.run(&dir, &s) {
            Ok(n) => n,
            Err(e) => return error(e),
        };
        let checkout = match crate::ui_check::BaseCheckout::switch(
            &dir,
            target,
            crate::config::use_worktree(&project),
        ) {
            Ok(c) => c,
            Err(e) => return error(format!("baseline: {e}")),
        };
        let base = self.run(&dir, &s);
        if let Err(e) = checkout.restored() {
            return self.result(
                false,
                format!("perf: could not put the worktree back ({e})"),
                json!({"gate": "perf", "error": true, "restore_failed": true, "reason": e}),
                start,
            );
        }
        let base = match base {
            Ok(n) => n,
            Err(e) => return error(format!("baseline: {e}")),
        };
        let pct = increase_pct(base, branch);
        let passed = pct <= s.max_increase_pct;
        let verdict = if passed {
            format!("limit +{}%", s.max_increase_pct)
        } else {
            format!("over the +{}% limit", s.max_increase_pct)
        };
        self.result(
            passed,
            format!("perf: base {base}, branch {branch} ({pct:+.1}%, {verdict})"),
            json!({"gate": "perf", "command": s.command, "base": base, "branch": branch,
                   "increase_pct": (pct * 10.0).round() / 10.0, "max_increase_pct": s.max_increase_pct}),
            start,
        )
    }

    fn skip_after_failure(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        &self.name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loop_definition::LoopDefinition;
    use std::process::Command;
    use std::sync::Mutex;

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// A repo with `size.txt` on main, an origin, and the issue worktree whose
    /// branch rewrites it to `branch_size`.
    fn setup(branch_size: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let repo = d.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("size.txt"), "1000\n").unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-qm", "init"]);
        let origin = d.path().join("origin.git");
        git(
            &repo,
            &["clone", "-q", "--bare", ".", origin.to_str().unwrap()],
        );
        git(
            &repo,
            &["remote", "add", "origin", origin.to_str().unwrap()],
        );
        git(&repo, &["fetch", "-q", "origin"]);
        let wt = d.path().join("wt").join("repo-issue-7");
        git(
            &repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "feature#7",
                wt.to_str().unwrap(),
                "main",
            ],
        );
        std::fs::write(wt.join("size.txt"), format!("{branch_size}\n")).unwrap();
        git(&wt, &["commit", "-qam", "grow"]);
        (d, repo)
    }

    fn verifier(d: &Path, repo: &Path, perf: Value, log: Arc<Mutex<Vec<String>>>) -> PerfVerifier {
        let project =
            json!({"local_path": repo.display().to_string(), "verifiers": ["perf"], "perf": perf});
        let root = d.join("wt");
        let handoff = d.join("handoff.json");
        std::fs::write(&handoff, r#"{"action": "fix", "target_branch": "main"}"#).unwrap();
        let mut work = IssueWork::new("web", 7)
            .with_project_fn(move |_| Ok(project.clone()))
            .with_worktree_root_fn(move || Ok(root.clone()));
        work.handoff_path = Some(handoff);
        let runner: Runner = Arc::new(move |dir: &Path, command: &str, _| {
            log.lock().unwrap().push(command.to_string());
            let size = std::fs::read_to_string(dir.join("size.txt")).unwrap();
            Ok(format!("bundle: {} bytes", size.trim()))
        });
        PerfVerifier::new("perf_check", work, runner)
    }

    fn verify(v: &PerfVerifier) -> VerificationResult {
        let d = LoopDefinition::from_value(&json!({
            "name": "t", "version": 1, "trigger": {"type": "manual"}, "goal": {"type": "g"}
        }))
        .unwrap();
        v.verify(&LoopContext {
            iteration: 1,
            definition: &d,
            previous: None,
        })
    }

    #[test]
    fn settings_need_the_opt_in_and_a_command() {
        assert!(settings(&json!({})).unwrap().is_none());
        assert!(settings(&json!({"verifiers": ["a11y"]})).unwrap().is_none());
        let e = settings(&json!({"verifiers": ["perf"]})).unwrap_err();
        assert!(e.contains("perf.command"), "{e}");
        let e =
            settings(&json!({"verifiers": ["perf"], "perf": {"command": "npm run size | tail"}}))
                .unwrap_err();
        assert!(e.contains('|'), "{e}");
        let e =
            settings(&json!({"verifiers": ["perf"], "perf": {"command": "x", "pattern": "\\d+"}}))
                .unwrap_err();
        assert!(e.contains("capture group"), "{e}");
        let s = settings(&json!({"verifiers": ["perf"], "perf": {"command": "npm run size"}}))
            .unwrap()
            .unwrap();
        assert_eq!((s.max_increase_pct, s.timeout_seconds), (10.0, 600.0));
    }

    #[test]
    fn measure_takes_the_pattern_group_or_the_last_number() {
        assert_eq!(measure("took 12 runs, 3.5 ms", None), Some(3.5));
        let re = Regex::new(r"gzip: (\d+)").unwrap();
        assert_eq!(measure("raw: 900\ngzip: 300\n", Some(&re)), Some(300.0));
        assert_eq!(measure("no numbers here", None), None);
        assert_eq!(increase_pct(1000.0, 1150.0), 15.0);
        assert_eq!(increase_pct(0.0, 5.0), 100.0);
        assert_eq!(increase_pct(0.0, 0.0), 0.0);
    }

    #[test]
    fn a_growth_past_the_limit_fails_and_the_branch_is_restored() {
        let (d, repo) = setup("1150");
        let log = Arc::new(Mutex::new(Vec::new()));
        let v = verifier(
            d.path(),
            &repo,
            json!({"command": "npm run size"}),
            log.clone(),
        );
        let r = verify(&v);
        assert!(!r.passed, "{}", r.output);
        assert_eq!(
            r.output,
            "perf: base 1000, branch 1150 (+15.0%, over the +10% limit)"
        );
        assert_eq!(r.evidence["increase_pct"], json!(15.0));
        assert_eq!(log.lock().unwrap().len(), 2);
        let wt = d.path().join("wt/repo-issue-7");
        assert_eq!(git(&wt, &["branch", "--show-current"]), "feature#7");
        assert_eq!(
            std::fs::read_to_string(wt.join("size.txt")).unwrap(),
            "1150\n"
        );
    }

    #[test]
    fn a_growth_within_the_limit_passes() {
        let (d, repo) = setup("1050");
        let log = Arc::new(Mutex::new(Vec::new()));
        let v = verifier(
            d.path(),
            &repo,
            json!({"command": "npm run size", "max_increase_pct": 5.0}),
            log,
        );
        let r = verify(&v);
        assert!(r.passed, "{}", r.output);
        assert_eq!(r.output, "perf: base 1000, branch 1050 (+5.0%, limit +5%)");
    }

    #[test]
    fn a_project_without_the_opt_in_is_vacuous_and_runs_nothing() {
        let (d, repo) = setup("2000");
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut v = verifier(d.path(), &repo, json!({"command": "x"}), log.clone());
        let project = json!({"local_path": repo.display().to_string()});
        let root = d.path().join("wt");
        v.work = IssueWork::new("web", 7)
            .with_project_fn(move |_| Ok(project.clone()))
            .with_worktree_root_fn(move || Ok(root.clone()));
        let r = verify(&v);
        assert!(r.passed);
        assert_eq!(r.evidence["vacuous"], json!(true));
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn output_without_a_number_is_an_error_not_a_pass() {
        let (d, repo) = setup("1001");
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut v = verifier(d.path(), &repo, json!({"command": "npm run size"}), log);
        v.runner = Arc::new(|_: &Path, _: &str, _| Ok("done".into()));
        let r = verify(&v);
        assert!(!r.passed);
        assert_eq!(r.evidence["error"], json!(true));
        assert!(r.output.contains("no number in the output"), "{}", r.output);
    }
}
