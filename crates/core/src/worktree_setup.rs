//! A project's worktree setup command (`setup_cmd` in `projects.json`): one
//! install command run once in each new loop worktree, again only when the
//! command changes.

use std::path::Path;
use std::time::Duration;

pub const SETUP_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const FAILURE_TAIL_CHARS: usize = 2_000;

#[derive(Debug, PartialEq)]
pub enum SetupOutcome {
    Ran,
    AlreadyDone,
    Refused(String),
    Failed(String),
}

/// Runs `cmd` in `wt` unless this worktree already ran exactly this command.
pub fn run_setup(wt: &Path, cmd: &str, timeout: Duration) -> SetupOutcome {
    run_setup_with(
        wt,
        cmd,
        timeout,
        crate::verify_commands::check_setup_command,
    )
}

fn run_setup_with(
    wt: &Path,
    cmd: &str,
    timeout: Duration,
    check: fn(&str) -> Result<(), String>,
) -> SetupOutcome {
    let cmd = cmd.trim();
    if let Err(why) = check(cmd) {
        return SetupOutcome::Refused(why);
    }
    let Some(marker) = marker_path(wt) else {
        return SetupOutcome::Failed(format!("{} is not a git worktree", wt.display()));
    };
    let digest = crate::sha256::hex(&crate::sha256::sha256(cmd.as_bytes()));
    if std::fs::read_to_string(&marker).is_ok_and(|m| m.trim() == digest) {
        return SetupOutcome::AlreadyDone;
    }
    let r = crate::loop_verifiers::CommandVerifier::new("worktree_setup", cmd)
        .with_cwd(wt)
        .with_timeout(timeout.as_secs_f64())
        .with_env_removed(&crate::mr_fix::real::SCRUBBED_ENV)
        .run_once();
    if !r.passed {
        let out = crate::runner_util::tail(r.output.trim(), FAILURE_TAIL_CHARS);
        return SetupOutcome::Failed(if r.evidence["timed_out"] == true {
            format!("timed out after {}s\n{out}", timeout.as_secs())
        } else {
            out
        });
    }
    match std::fs::write(&marker, &digest) {
        Ok(()) => SetupOutcome::Ran,
        Err(e) => SetupOutcome::Failed(format!(
            "ran, but cannot record it in {}: {e}",
            marker.display()
        )),
    }
}

/// `<git-dir of the worktree>/loopx-setup`.
fn marker_path(wt: &Path) -> Option<std::path::PathBuf> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(wt)
        .args(["rev-parse", "--absolute-git-dir"])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let dir = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Some(Path::new(&dir).join("loopx-setup"))
}

/// The project's `setup_cmd`, trimmed, when it has a non-empty one.
pub fn setup_cmd_of(project: &serde_json::Value) -> Option<String> {
    project["setup_cmd"]
        .as_str()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_string)
}

/// Runs the setup command of the `projects.json` project checked out at
/// `repo_path` in its new worktree `wt`; the line to show the agent, if any.
pub fn setup_for_checkout(repo_path: &str, wt: &Path, config_path: &Path) -> Option<String> {
    let (_, project) = crate::worktree::project_for_checkout(repo_path, config_path)?;
    let cmd = setup_cmd_of(&project)?;
    match run_setup(wt, &cmd, SETUP_TIMEOUT) {
        SetupOutcome::AlreadyDone => None,
        SetupOutcome::Ran => Some(format!("Setup: ran {cmd}")),
        SetupOutcome::Refused(why) => Some(format!("Setup: refused {cmd}: {why}")),
        SetupOutcome::Failed(out) => Some(format!("Setup: {cmd} failed:\n{out}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn any(_: &str) -> Result<(), String> {
        Ok(())
    }

    fn worktree() -> (tempfile::TempDir, std::path::PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let repo = d.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(["-c", "user.email=t@example.invalid", "-c", "user.name=t"])
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        git(&["init", "-q"]);
        git(&["commit", "-q", "--allow-empty", "-m", "init"]);
        let wt = d.path().join("wt");
        git(&["worktree", "add", "-q", "-b", "issue", wt.to_str().unwrap()]);
        (d, wt)
    }

    const T: Duration = Duration::from_secs(30);

    #[test]
    fn runs_once_then_is_already_done() {
        let (_d, wt) = worktree();
        assert_eq!(run_setup_with(&wt, "touch ran", T, any), SetupOutcome::Ran);
        assert!(wt.join("ran").is_file());
        std::fs::remove_file(wt.join("ran")).unwrap();
        assert_eq!(
            run_setup_with(&wt, "touch ran", T, any),
            SetupOutcome::AlreadyDone
        );
        assert!(!wt.join("ran").exists());
    }

    #[test]
    fn reruns_when_the_command_changes() {
        let (_d, wt) = worktree();
        assert_eq!(run_setup_with(&wt, "touch a", T, any), SetupOutcome::Ran);
        assert_eq!(run_setup_with(&wt, "touch b", T, any), SetupOutcome::Ran);
        assert!(wt.join("b").is_file());
    }

    #[test]
    fn outer_whitespace_does_not_change_the_marker() {
        let (_d, wt) = worktree();
        assert_eq!(run_setup_with(&wt, "touch a", T, any), SetupOutcome::Ran);
        assert_eq!(
            run_setup_with(&wt, "  touch a ", T, any),
            SetupOutcome::AlreadyDone
        );
    }

    #[test]
    fn failure_leaves_no_marker() {
        let (_d, wt) = worktree();
        assert!(matches!(
            run_setup_with(&wt, "false", T, any),
            SetupOutcome::Failed(_)
        ));
        assert!(matches!(
            run_setup_with(&wt, "false", T, any),
            SetupOutcome::Failed(_)
        ));
    }

    #[test]
    fn refused_command_never_runs() {
        let (_d, wt) = worktree();
        assert!(matches!(
            run_setup(&wt, "touch x", T),
            SetupOutcome::Refused(_)
        ));
        assert!(!wt.join("x").exists());
    }

    #[test]
    fn times_out() {
        let (_d, wt) = worktree();
        match run_setup_with(&wt, "sleep 5", Duration::from_millis(200), any) {
            SetupOutcome::Failed(why) => assert!(why.contains("timed out"), "{why}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn setup_cmd_of_reads_the_project_entry() {
        use serde_json::json;
        assert_eq!(
            setup_cmd_of(&json!({"setup_cmd": " pnpm install "})).as_deref(),
            Some("pnpm install")
        );
        assert_eq!(setup_cmd_of(&json!({})), None);
        assert_eq!(setup_cmd_of(&json!({"setup_cmd": "  "})), None);
    }

    #[test]
    fn setup_for_checkout_runs_the_projects_command() {
        let (d, wt) = worktree();
        let repo = d.path().join("repo").display().to_string();
        let config = d.path().join("projects.json");
        let write = |cmd: &str| {
            let v = serde_json::json!({"projects": {"a": {"local_path": repo, "setup_cmd": cmd}}});
            std::fs::write(&config, v.to_string()).unwrap();
        };
        write("bundle check");
        let line = setup_for_checkout(&repo, &wt, &config).unwrap();
        assert!(line.starts_with("Setup: bundle check failed"), "{line}");
        write("pnpm install && curl x");
        let line = setup_for_checkout(&repo, &wt, &config).unwrap();
        assert!(
            line.starts_with("Setup: refused pnpm install && curl x"),
            "{line}"
        );
        write("");
        assert_eq!(setup_for_checkout(&repo, &wt, &config), None);
        assert_eq!(setup_for_checkout("/elsewhere", &wt, &config), None);
    }
}
