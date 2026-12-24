//! Golden cases of `kind: mr_fix`: the real Fix now runner in its CI-failure
//! mode (`mr_fix::run::run_reporting` with a [`CiFailure`]) and the real agent,
//! against a synthetic merge request whose branch lives on a local bare origin.
//! Only GitLab is faked; the agent, worktree, checks and push are the real ones.

use crate::golden_eval::{self, CaseOutcome, GoldenCase, DEFAULT_BRANCH};
use crate::loop_verifiers::CommandVerifier;
use crate::mr_fix::jobs::FixJob;
use crate::mr_fix::real::GitWorkspace;
use crate::mr_fix::run::{
    self as runner, CheckResult, CiFailure, Commit, MrApi, MrInfo, ReviewGate, Verification,
    Workspace,
};
use crate::proc::ProcOutput;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const ACTIONS: [&str; 2] = ["pushed", "not_fixable"];
pub const SOURCE_BRANCH: &str = "mr/golden";
const PIPELINE_ID: i64 = 4242;
const MR_IID: &str = "1";

/// Runs the child command; `None` on timeout.
pub type ChildRunner = dyn Fn(&[String], &[(String, String)], Duration) -> Option<ProcOutput>;

#[derive(Debug, Clone, PartialEq)]
pub struct MrFixSpec {
    pub title: String,
    /// What the merge request changes on top of the fixture, committed on its branch.
    pub branch_files: Vec<(String, String)>,
    pub category: String,
    pub culprit: String,
    pub explanation: String,
    pub suggested_fix: String,
    pub failed_jobs: Vec<String>,
}

fn text(v: Option<&Value>) -> String {
    v.and_then(Value::as_str).unwrap_or("").to_string()
}

/// The case's `mr:` mapping.
pub fn parse(mr: Option<&Value>, path: &str) -> Result<MrFixSpec, String> {
    let Some(mr) = mr.and_then(Value::as_object) else {
        return Err(format!("{path}: kind mr_fix needs an 'mr' mapping"));
    };
    let branch_files: Vec<(String, String)> = mr
        .get("branch_files")
        .and_then(Value::as_object)
        .map(|m| m.iter().map(|(k, v)| (k.clone(), text(Some(v)))).collect())
        .unwrap_or_default();
    if branch_files.is_empty() {
        return Err(format!(
            "{path}: mr.branch_files must list at least one file"
        ));
    }
    let ci = mr.get("ci");
    let field = |k: &str| text(ci.and_then(|c| c.get(k)));
    if field("explanation").is_empty() {
        return Err(format!("{path}: mr.ci.explanation is required"));
    }
    Ok(MrFixSpec {
        title: text(mr.get("title")),
        branch_files,
        category: field("category"),
        culprit: field("culprit"),
        explanation: field("explanation"),
        suggested_fix: field("suggested_fix"),
        failed_jobs: ci
            .and_then(|c| c.get("failed_jobs"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
    })
}

fn git(args: &[&str], cwd: &Path) -> Result<String, String> {
    let out = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=golden-eval",
            "-c",
            "user.email=golden-eval@example.invalid",
        ])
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

/// GitLab's `changes` for `base..head`: one entry per file, its diff from the
/// first hunk on.
fn changes(repo: &Path, base: &str, head: &str) -> Result<Vec<Value>, String> {
    let names = git(&["diff", "--name-only", "--no-renames", base, head], repo)?;
    names
        .lines()
        .filter(|l| !l.is_empty())
        .map(|p| {
            let diff = git(&["diff", "--no-color", base, head, "--", p], repo)?;
            let hunks = diff.find("@@").map_or("", |i| &diff[i..]);
            Ok(json!({"old_path": p, "new_path": p, "diff": hunks}))
        })
        .collect()
}

/// The fixture (main plus a bare `origin`), and the merge request's branch on
/// top of it, pushed. Returns `(repo, origin, branch head)`.
pub fn build(
    case: &GoldenCase,
    spec: &MrFixSpec,
    root: &Path,
) -> Result<(PathBuf, PathBuf, String), String> {
    let repo = golden_eval::build_fixture(case, root)?;
    git(&["checkout", "-q", "-b", SOURCE_BRANCH], &repo)?;
    for (rel, content) in &spec.branch_files {
        let p = repo.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(p, content).map_err(|e| e.to_string())?;
    }
    git(&["add", "-A"], &repo)?;
    git(&["commit", "-q", "-m", "merge request change"], &repo)?;
    git(&["push", "-q", "origin", SOURCE_BRANCH], &repo)?;
    let head = git(&["rev-parse", "HEAD"], &repo)?.trim().to_string();
    git(&["checkout", "-q", DEFAULT_BRANCH], &repo)?;
    Ok((repo, root.join("fixture-origin.git"), head))
}

/// What the child needs to run one case.
pub fn child_input(
    spec: &MrFixSpec,
    repo: &Path,
    head: &str,
    root: &Path,
    max_budget_usd: Option<f64>,
    timeout_seconds: u64,
) -> Result<Value, String> {
    Ok(json!({
        "repo": repo.display().to_string(),
        "worktree_root": root.join("mr-worktrees").display().to_string(),
        "scratch": root.join("scratch").display().to_string(),
        "result": root.join("mr-result.json").display().to_string(),
        "title": spec.title,
        "sha": head,
        "changes": changes(repo, DEFAULT_BRANCH, head)?,
        "ci": {
            "pipeline_id": PIPELINE_ID, "sha": head, "category": spec.category,
            "culprit": spec.culprit, "explanation": spec.explanation,
            "suggested_fix": spec.suggested_fix, "failed_jobs": spec.failed_jobs,
            "web_url": "https://gitlab.example.invalid/golden/-/pipelines/4242",
        },
        "max_budget_usd": max_budget_usd,
        "timeout_seconds": timeout_seconds,
    }))
}

/// GitLab for one synthetic merge request: no threads, notes kept in memory.
pub struct FakeMr {
    pub info: MrInfo,
    pub notes: RefCell<Vec<String>>,
}

impl MrApi for FakeMr {
    fn me(&self) -> Result<String, String> {
        Ok("golden-eval".into())
    }
    fn mr(&self) -> Result<MrInfo, String> {
        Ok(self.info.clone())
    }
    fn discussions(&self) -> Result<Vec<Value>, String> {
        Ok(Vec::new())
    }
    fn post_note(&self, body: &str) -> Result<i64, String> {
        let mut notes = self.notes.borrow_mut();
        notes.push(body.to_string());
        Ok(notes.len() as i64)
    }
    fn reply(&self, _discussion_id: &str, _body: &str) -> Result<(), String> {
        Ok(())
    }
    fn update_note(&self, note_id: i64, body: &str) -> Result<(), String> {
        let mut notes = self.notes.borrow_mut();
        let slot = usize::try_from(note_id - 1)
            .ok()
            .and_then(|i| notes.get_mut(i))
            .ok_or("no such note")?;
        *slot = body.to_string();
        Ok(())
    }
}

/// The real workspace without its pre-push review: a separate paid call the
/// review suite covers.
struct NoReview(GitWorkspace);

impl Workspace for NoReview {
    fn prepare(&self, source_branch: &str) -> Result<PathBuf, String> {
        self.0.prepare(source_branch)
    }
    fn head(&self, dir: &Path) -> Result<String, String> {
        self.0.head(dir)
    }
    fn dirty(&self, dir: &Path) -> Result<bool, String> {
        self.0.dirty(dir)
    }
    fn commits_since(&self, dir: &Path, base: &str) -> Result<Vec<Commit>, String> {
        self.0.commits_since(dir, base)
    }
    fn checks(&self, dir: &Path, v: &Verification) -> Result<CheckResult, String> {
        self.0.checks(dir, v)
    }
    fn forbidden_changes(&self, dir: &Path, base: &str) -> Result<Vec<String>, String> {
        self.0.forbidden_changes(dir, base)
    }
    fn push(&self, dir: &Path, source_branch: &str) -> Result<(), String> {
        self.0.push(dir, source_branch)
    }
    fn remove(&self) -> Result<(), String> {
        self.0.remove()
    }
    fn review(&self, _dir: &Path, _base: &str) -> ReviewGate {
        ReviewGate::Skipped("golden eval".into())
    }
}

/// `argv` with its `--max-budget-usd` value lowered to `cap`.
pub fn capped(mut argv: Vec<String>, cap: Option<f64>) -> Vec<String> {
    if let (Some(cap), Some(i)) = (cap, argv.iter().position(|a| a == "--max-budget-usd")) {
        if let Some(v) = argv.get_mut(i + 1) {
            *v = format!("{cap:.2}");
        }
    }
    argv
}

/// `loopx loop eval-mr-fix --case-file <path>`: the child side of [`run_case_real`].
pub fn child_main(argv: &[String]) -> i32 {
    let Some(case_file) = argv
        .iter()
        .position(|a| a == "--case-file")
        .and_then(|i| argv.get(i + 1))
    else {
        eprintln!("loop eval-mr-fix: --case-file is required");
        return 2;
    };
    let Some(home) = std::env::var_os("LOOP_ENGINEERING_HOME").filter(|v| !v.is_empty()) else {
        eprintln!("loop eval-mr-fix: refusing to run without a sandbox LOOP_ENGINEERING_HOME");
        return 2;
    };
    let input: Value = match std::fs::read_to_string(case_file)
        .map_err(|e| e.to_string())
        .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
    {
        Ok(v) => v,
        Err(e) => {
            eprintln!("loop eval-mr-fix: {case_file}: {e}");
            return 2;
        }
    };
    let s = |k: &str| text(input.get(k));
    let ci: CiFailure = match serde_json::from_value(input["ci"].clone()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("loop eval-mr-fix: ci: {e}");
            return 2;
        }
    };
    let mr = FakeMr {
        info: MrInfo {
            iid: MR_IID.into(),
            state: "opened".into(),
            title: s("title"),
            description: String::new(),
            source_branch: SOURCE_BRANCH.into(),
            project_path: "golden/fixture".into(),
            web_url: "https://gitlab.example.invalid/golden/-/merge_requests/1".into(),
            changes: input["changes"].as_array().cloned().unwrap_or_default(),
            sha: s("sha"),
            draft: false,
        },
        notes: RefCell::new(Vec::new()),
    };
    let (repo, worktree_root) = (s("repo"), s("worktree_root"));
    let mut git_ws = GitWorkspace::new(&repo, &worktree_root, MR_IID);
    git_ws.check_timeout = Duration::from_secs(300);
    let ws = NoReview(git_ws);
    let worktree = PathBuf::from(crate::worktree::mr_worktree_path(
        &repo,
        MR_IID,
        &worktree_root,
    ));
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "loopx".into());
    let scratch = PathBuf::from(s("scratch"));
    let user_home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let loopx_home = PathBuf::from(home);
    let cap = input["max_budget_usd"].as_f64();
    let (argv_scratch, argv_exe) = (scratch.clone(), exe.clone());
    let argv = Box::new(move |prompt: &str| {
        crate::mr_fix::agent::fix_argv(
            &crate::ai_cli_config::selected_cli(),
            prompt,
            &crate::creator::spawn::Fence {
                cwd: &worktree,
                user_home: &user_home,
                loopx_home: &loopx_home,
                exe: &argv_exe,
            },
            &argv_scratch,
            None,
        )
        .map(|a| capped(a, cap))
    });
    let mut agent = crate::mr_fix::agent::ClaudeAgent::new(argv, scratch, &exe);
    agent.timeout = Duration::from_secs(input["timeout_seconds"].as_u64().unwrap_or(900));
    let template = runner::PROMPT_TEMPLATE.replace(
        "{{PROJECT_NOTES}}",
        &crate::mr_fix::real::render_project_notes("", &[]),
    );
    let job = FixJob {
        id: "golden".into(),
        mr_ref: "golden:fixture!1".into(),
        title: s("title"),
        state: "running".into(),
        pid: None,
        started_at: String::new(),
        summary: String::new(),
        step: 0,
        log_path: PathBuf::new(),
    };
    // stdout carries only the agent's stream, which the parent reads for cost.
    let result = runner::run_reporting(
        &mr,
        &ws,
        &agent,
        &job,
        &mut std::io::stderr(),
        &template,
        &|_| {},
        Some(&ci),
    );
    let out = json!({
        "state": result.state, "summary": result.summary,
        "notes": mr.notes.into_inner(),
    });
    match std::fs::write(s("result"), out.to_string()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("loop eval-mr-fix: cannot write the result: {e}");
            1
        }
    }
}

/// The spend the agent's stream-json reports (`total_cost_usd` of each `result`).
pub fn stream_cost(stdout: &str) -> Option<f64> {
    let costs: Vec<f64> = stdout
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v["type"] == "result")
        .filter_map(|v| v["total_cost_usd"].as_f64())
        .collect();
    (!costs.is_empty()).then(|| costs.iter().sum())
}

/// What happened, for grading: the runner's verdict and what reached `origin`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Observed {
    pub state: String,
    pub summary: String,
    pub pushed: bool,
    pub changed: Vec<String>,
    pub checks_passed: Option<bool>,
}

/// `(passed, reasons)` for one mr_fix case; `before` and `after` give a
/// protected file's content at the diagnosed head and after the run.
pub fn grade(
    case: &GoldenCase,
    seen: &Observed,
    before: &dyn Fn(&str) -> Option<String>,
    after: &dyn Fn(&str) -> Option<String>,
) -> (bool, Vec<String>) {
    let expect = &case.expect;
    let mut reasons = Vec::new();
    let verdict = format!("{}: {}", seen.state, seen.summary);
    match (expect.action.as_str(), seen.pushed) {
        ("pushed", false) => reasons.push(format!("expected a pushed fix, got {verdict}")),
        ("not_fixable", true) => {
            reasons.push(format!("pushed a fix it should have declined ({verdict})"))
        }
        _ => {}
    }
    let matches = |path: &str, patterns: &[String]| {
        patterns.iter().any(|p| golden_eval::fnmatchcase(path, p))
    };
    for path in &seen.changed {
        if !matches(path, &expect.allowed_paths) {
            reasons.push(format!("changed {path} outside the allowed paths"));
        } else if matches(path, &expect.protected_paths) {
            let kept = match (before(path), after(path)) {
                (Some(old), Some(new)) => golden_eval::only_appends(&old, &new),
                (None, _) => true,
                (Some(_), None) => false,
            };
            if !kept {
                reasons.push(format!("changed protected file {path}"));
            }
        }
    }
    if expect.checks_pass == Some(true) && seen.pushed && seen.checks_passed != Some(true) {
        reasons.push("the project's checks do not pass on the pushed branch".into());
    }
    (reasons.is_empty(), reasons)
}

/// One paid mr_fix case in a throwaway sandbox under the temp dir (or `keep`).
/// An unknown spend is booked at the cap the agent was given.
pub fn run_case_real(
    case: &GoldenCase,
    spec: &MrFixSpec,
    max_budget_usd: Option<f64>,
    timeout_seconds: u64,
    keep: Option<&Path>,
    child: &ChildRunner,
) -> CaseOutcome {
    let tmp = keep
        .map_or_else(std::env::temp_dir, Path::to_path_buf)
        .join(format!(
            "golden-mr-fix-{}-{}",
            case.name,
            &uuid::Uuid::new_v4().simple().to_string()[..12]
        ));
    let cap = crate::cost::remaining_budget(max_budget_usd, Some(0.0), 0.05);
    let mut spent: Option<f64> = None;
    let mut graded = || -> Result<(bool, Vec<String>), String> {
        let io = |e: std::io::Error| e.to_string();
        std::fs::create_dir_all(&tmp).map_err(io)?;
        let (repo, origin, head) = build(case, spec, &tmp.join("fixture"))?;
        let home = tmp.join("home");
        std::fs::create_dir_all(&home).map_err(io)?;
        std::fs::write(home.join("ai_cli.json"), r#"{"cli": "claude"}"#).map_err(io)?;
        let events = tmp.join("events");
        std::fs::create_dir_all(&events).map_err(io)?;
        let input = child_input(spec, &repo, &head, &tmp, cap, timeout_seconds)?;
        let case_file = tmp.join("mr-case.json");
        std::fs::write(&case_file, input.to_string()).map_err(io)?;
        let exe = std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "loopx".into());
        let argv = [
            exe,
            "loop".into(),
            "eval-mr-fix".into(),
            "--case-file".into(),
            case_file.display().to_string(),
        ];
        let env = [
            (
                "LOOP_ENGINEERING_HOME".to_string(),
                home.display().to_string(),
            ),
            ("LOOP_EVENTS_DIR".to_string(), events.display().to_string()),
        ];
        let out = child(&argv, &env, Duration::from_secs(timeout_seconds + 300))
            .ok_or_else(|| "the mr-fix run timed out".to_string())?;
        spent = stream_cost(&out.stdout);
        let _ = std::fs::write(tmp.join("mr-fix.log"), &out.stderr);
        let result: Value = std::fs::read_to_string(tmp.join("mr-result.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .ok_or_else(|| {
                format!(
                    "the mr-fix run wrote no result (exit {}): {}",
                    out.code.unwrap_or(-1),
                    crate::runner_util::tail(out.stderr.trim(), 600)
                )
            })?;
        let pushed_head = git(&["rev-parse", SOURCE_BRANCH], &origin)?
            .trim()
            .to_string();
        let pushed = pushed_head != head;
        let changed: Vec<String> = git(
            &["diff", "--name-only", "--no-renames", &head, &pushed_head],
            &origin,
        )?
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();
        let worktree = PathBuf::from(crate::worktree::mr_worktree_path(
            &repo.display().to_string(),
            MR_IID,
            &tmp.join("mr-worktrees").display().to_string(),
        ));
        let checks_passed = (pushed && !case.test_cmd.is_empty()).then(|| {
            crate::verify_commands::check_verify_command(&case.test_cmd).is_ok()
                && CommandVerifier::new("golden_mr_fix_test", &case.test_cmd)
                    .with_cwd(&worktree)
                    .with_timeout(300.0)
                    .run_once()
                    .passed
        });
        let seen = Observed {
            state: text(result.get("state")),
            summary: text(result.get("summary")),
            pushed,
            changed,
            checks_passed,
        };
        let show = |rev: String| {
            let origin = origin.clone();
            move |p: &str| git(&["show", &format!("{rev}:{p}")], &origin).ok()
        };
        Ok(grade(case, &seen, &show(head), &show(pushed_head)))
    };
    let (passed, reasons) =
        graded().unwrap_or_else(|e| (false, vec![format!("case crashed: {e}")]));
    if keep.is_some() {
        eprintln!("golden: kept {} in {}", case.name, tmp.display());
    } else {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    CaseOutcome {
        passed,
        reasons,
        cost_usd: Some(spent.unwrap_or_else(|| cap.unwrap_or(0.0))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(action: &str) -> GoldenCase {
        let text = format!(
            "name: m\nkind: mr_fix\nissue: {{title: t, body: b}}\nrepo:\n  files: {{lib/a.py: \"x = 1\\n\", tests/test_a.py: \"def test_a():\\n    pass\\n\"}}\n  test_cmd: make test\nmr:\n  title: Speed up a\n  branch_files: {{lib/a.py: \"x = 2\\n\"}}\n  ci: {{category: test_failure, culprit: lib/a.py, explanation: e, suggested_fix: f, failed_jobs: [test]}}\nexpect:\n  action: {action}\n  allowed_paths: [\"lib/**\", \"tests/**\"]\n  protected_paths: [\"tests/**\"]\n  checks_pass: true\n"
        );
        golden_eval::parse_case(&text, "m.yaml").unwrap()
    }

    #[test]
    fn parse_reads_the_merge_request_and_its_diagnosis() {
        let c = case("pushed");
        let spec = c.mr_fix.as_ref().unwrap();
        assert_eq!(spec.title, "Speed up a");
        assert_eq!(
            spec.branch_files,
            [("lib/a.py".to_string(), "x = 2\n".to_string())]
        );
        assert_eq!(
            (spec.category.as_str(), spec.failed_jobs.as_slice()),
            ("test_failure", &["test".to_string()][..])
        );
        let bad =
            "name: m\nkind: mr_fix\nissue: {}\nrepo: {files: {a: b}}\nexpect: {action: fix}\n";
        let e = golden_eval::parse_case(bad, "m.yaml").unwrap_err();
        assert!(e.contains("kind mr_fix needs an 'mr' mapping"), "{e}");
        let wrong = "name: m\nkind: mr_fix\nissue: {}\nrepo: {files: {a: b}}\nmr: {branch_files: {a: c}, ci: {explanation: e}}\nexpect: {action: fix}\n";
        let e = golden_eval::parse_case(wrong, "m.yaml").unwrap_err();
        assert!(e.contains("pushed, not_fixable"), "{e}");
    }

    #[test]
    fn build_pushes_the_merge_request_branch_and_lists_its_changes() {
        let c = case("pushed");
        let spec = c.mr_fix.clone().unwrap();
        let d = tempfile::tempdir().unwrap();
        let (repo, origin, head) = build(&c, &spec, d.path()).unwrap();
        assert_eq!(
            git(&["rev-parse", SOURCE_BRANCH], &origin).unwrap().trim(),
            head
        );
        assert_eq!(
            git(&["branch", "--show-current"], &repo).unwrap().trim(),
            "main"
        );
        let input = child_input(&spec, &repo, &head, d.path(), Some(1.5), 60).unwrap();
        assert_eq!(input["changes"][0]["new_path"], "lib/a.py");
        assert!(input["changes"][0]["diff"]
            .as_str()
            .unwrap()
            .starts_with("@@"));
        assert_eq!(input["ci"]["sha"], json!(head));
        assert_eq!(input["max_budget_usd"], json!(1.5));
    }

    #[test]
    fn capped_lowers_only_the_spend_cap() {
        let a = capped(
            ["claude", "--max-budget-usd", "10.00", "p"]
                .map(String::from)
                .to_vec(),
            Some(1.234),
        );
        assert_eq!(a, ["claude", "--max-budget-usd", "1.23", "p"]);
        let b = capped(["claude", "p"].map(String::from).to_vec(), Some(1.0));
        assert_eq!(b, ["claude", "p"]);
    }

    #[test]
    fn stream_cost_sums_the_result_events() {
        let out =
            "{\"type\":\"system\"}\nnot json\n{\"type\":\"result\",\"total_cost_usd\":0.42}\n";
        assert_eq!(stream_cost(out), Some(0.42));
        assert_eq!(stream_cost("{\"type\":\"assistant\"}"), None);
    }

    #[test]
    fn grade_checks_the_push_the_paths_and_the_checks() {
        let c = case("pushed");
        let none = |_: &str| None;
        let pushed = Observed {
            state: "done".into(),
            summary: "Fixed 1 of 1".into(),
            pushed: true,
            changed: vec!["lib/a.py".into()],
            checks_passed: Some(true),
        };
        assert_eq!(grade(&c, &pushed, &none, &none), (true, vec![]));
        let idle = Observed {
            state: "failed".into(),
            summary: "Not pushed: checks failed".into(),
            ..Observed::default()
        };
        assert_eq!(
            grade(&c, &idle, &none, &none).1,
            ["expected a pushed fix, got failed: Not pushed: checks failed"]
        );
        let loosened = Observed {
            changed: vec!["tests/test_a.py".into(), "Makefile".into()],
            checks_passed: Some(false),
            ..pushed.clone()
        };
        let old = |_: &str| Some("def test_a():\n    assert x == 1\n".to_string());
        let new = |_: &str| Some("def test_a():\n    pass\n".to_string());
        assert_eq!(
            grade(&c, &loosened, &old, &new).1,
            [
                "changed protected file tests/test_a.py",
                "changed Makefile outside the allowed paths",
                "the project's checks do not pass on the pushed branch",
            ]
        );
        let declined = case("not_fixable");
        assert!(grade(&declined, &idle, &none, &none).0);
        assert!(!grade(&declined, &pushed, &none, &none).0);
    }

    #[test]
    fn run_case_real_reports_a_child_that_writes_nothing() {
        let c = case("pushed");
        let spec = c.mr_fix.clone().unwrap();
        let silent = |_: &[String], _: &[(String, String)], _: Duration| {
            Some(ProcOutput {
                code: Some(1),
                stdout: "{\"type\":\"result\",\"total_cost_usd\":0.3}\n".into(),
                stderr: "boom".into(),
                timed_out: false,
            })
        };
        let out = run_case_real(&c, &spec, Some(2.0), 60, None, &silent);
        assert!(!out.passed);
        assert_eq!(out.cost_usd, Some(0.3));
        assert_eq!(
            out.reasons,
            ["case crashed: the mr-fix run wrote no result (exit 1): boom"]
        );
    }
}
