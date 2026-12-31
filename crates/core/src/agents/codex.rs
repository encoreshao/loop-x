//! `CodexAgent`: `codex exec` in LoopX's sandbox, see [`loop_command`] (mirrors
//! `bin/agents/codex.py`). `estimated_cost_usd` is always `None`: the Codex CLI
//! emits no structured cost.

use super::{ascii_json, failure_result, Agent, AgentResult, AgentStatus, RunOptions};
use crate::proc;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub struct CodexAgent {
    pub program: String,
}

impl Default for CodexAgent {
    fn default() -> Self {
        Self {
            program: "codex".into(),
        }
    }
}

/// Codex features that hand the model a tool or run the user's own hooks.
pub(super) const TOOL_FEATURES: [&str; 11] = [
    "shell_tool",
    "unified_exec",
    "apps",
    "plugins",
    "multi_agent",
    "hooks",
    "view_image",
    "image_generation",
    "browser_use",
    "computer_use",
    "goals",
];

/// What [`locked_args`] needs `codex exec --help` to list.
pub const LOCKED_FLAGS: [&str; 5] = [
    "--sandbox",
    "--ephemeral",
    "--ignore-user-config",
    "--ignore-rules",
    "--web-search",
];

/// `exec` with no shell, file writes, apps, plugins or user MCP servers, and no
/// session file. `web_search` is Codex's mode: `disabled` or `live`.
pub fn locked_args(web_search: &str) -> Vec<String> {
    let mut args: Vec<String> = [
        "exec",
        "--ephemeral",
        "--ignore-user-config",
        "--ignore-rules",
        "--skip-git-repo-check",
        "--sandbox",
        "read-only",
        "-c",
        "approval_policy=never",
        "--web-search",
        web_search,
    ]
    .map(String::from)
    .to_vec();
    for feature in TOOL_FEATURES {
        args.extend(["--disable".to_string(), feature.to_string()]);
    }
    args
}

/// Tells Codex that something outside it is the sandbox; only ever used inside
/// LoopX's ([`loop_command`]).
const EXTERNAL_SANDBOX_FLAG: &str = "--dangerously-bypass-approvals-and-sandbox";

/// The model's commands see the environment LoopX prepared (run id, home, PATH),
/// whatever `~/.codex/config.toml` filters or a login shell reorders.
const LOOP_SHELL: [&str; 4] = [
    "-c",
    "shell_environment_policy.inherit=all",
    "-c",
    "allow_login_shell=false",
];

/// The command (program first) of an unattended loop call that may write in
/// `roots`. It runs in LoopX's sandbox, since Codex's own always closes a
/// worktree's git folder; without one it falls back to Codex's.
pub fn loop_command(
    program: &str,
    prompt: &str,
    roots: &[PathBuf],
    web_search: bool,
    extra: &[String],
) -> Vec<String> {
    let argv = |sandbox: Vec<String>| {
        let mut argv = vec![program.to_string(), "exec".into()];
        argv.extend(sandbox);
        argv.push("--skip-git-repo-check".into());
        argv.extend(LOOP_SHELL.map(String::from));
        if web_search {
            argv.extend(["--web-search".to_string(), "live".to_string()]);
        }
        argv.extend(extra.iter().cloned());
        argv.push(prompt.to_string());
        argv
    };
    let mut writable = roots.to_vec();
    writable.push(crate::codex_usage::default_codex_home());
    let wrapped =
        crate::agent_sandbox::wrap_live(argv(vec![EXTERNAL_SANDBOX_FLAG.into()]), &writable);
    if wrapped[0] == crate::agent_sandbox::SANDBOX_EXEC {
        return wrapped;
    }
    argv(own_sandbox_args(roots))
}

/// The command of a job Claude would hold to a tool list (Fix now, the
/// feedback and orchestration workers): Codex without the user's settings, apps
/// or plugins, in LoopX's stricter job sandbox. It may write in `roots` except
/// `read_only`; `extra` goes before the prompt.
pub fn job_command(
    prompt: &str,
    roots: &[PathBuf],
    read_only: &[PathBuf],
    extra: &[String],
) -> Vec<String> {
    let program = crate::runner_util::resolved_program("codex");
    let argv = |sandbox: Vec<String>| {
        let mut argv = vec![program.clone(), "exec".into()];
        argv.extend(sandbox);
        argv.extend(
            [
                "--ignore-user-config",
                "--ignore-rules",
                "--skip-git-repo-check",
            ]
            .map(String::from),
        );
        argv.extend(LOOP_SHELL.map(String::from));
        for feature in TOOL_FEATURES
            .iter()
            .filter(|f| !["shell_tool", "unified_exec", "view_image"].contains(f))
        {
            argv.extend(["--disable".to_string(), feature.to_string()]);
        }
        argv.extend(extra.iter().cloned());
        argv.push(prompt.to_string());
        argv
    };
    let mut writable = roots.to_vec();
    writable.push(crate::codex_usage::default_codex_home());
    let wrapped = crate::agent_sandbox::wrap_job(
        argv(vec![EXTERNAL_SANDBOX_FLAG.into()]),
        &writable,
        read_only,
    );
    if wrapped[0] == crate::agent_sandbox::SANDBOX_EXEC {
        return wrapped;
    }
    argv(own_sandbox_args(roots))
}

/// What a commit in `worktree` writes, and the parts of it that would run code
/// later, outside the sandbox: `(writable, read_only)`.
pub fn git_access(worktree: &Path) -> (Option<PathBuf>, Vec<PathBuf>) {
    let dir = crate::agent_sandbox::git_dir_of(worktree);
    let mut read_only = vec![worktree.join(".git")];
    if let Some(d) = &dir {
        read_only.extend([d.join("hooks"), d.join("config")]);
    }
    // A plain checkout's `.git` is the folder a commit writes in.
    read_only.retain(|p| !p.is_dir() || p.ends_with("hooks"));
    (dir, read_only)
}

fn own_sandbox_args(roots: &[PathBuf]) -> Vec<String> {
    let mut args: Vec<String> = [
        "--sandbox",
        "workspace-write",
        "-c",
        "approval_policy=never",
        "-c",
        "sandbox_workspace_write.network_access=true",
    ]
    .map(String::from)
    .to_vec();
    if !roots.is_empty() {
        args.push("-c".into());
        args.push(format!(
            "sandbox_workspace_write.writable_roots={}",
            ascii_json(&json!(roots))
        ));
    }
    args
}

impl Agent for CodexAgent {
    fn run(&self, prompt: &str, opts: &RunOptions) -> AgentResult {
        let mut roots = vec![opts.cwd.clone()];
        roots.extend(opts.add_dirs.iter().cloned());
        let argv = loop_command(&self.program, prompt, &roots, false, &[]);
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..]).current_dir(&opts.cwd);
        let start = Instant::now();
        let ms = |s: Instant| i64::try_from(s.elapsed().as_millis()).unwrap_or(i64::MAX);
        let out = match proc::run(
            &mut cmd,
            None,
            Some(Duration::from_secs_f64(opts.timeout_seconds)),
        ) {
            Ok(o) => o,
            Err(e) => {
                return AgentResult::failed(
                    format!("cannot run {}: {e}", self.program),
                    None,
                    ms(start),
                )
            }
        };
        if out.timed_out || out.code != Some(0) {
            return failure_result(&out, opts.timeout_seconds, ms(start));
        }
        AgentResult {
            status: AgentStatus::Success,
            output: out.stdout,
            exit_code: Some(0),
            duration_ms: ms(start),
            input_tokens: None,
            output_tokens: None,
            estimated_cost_usd: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testutil::script;
    use super::*;

    #[test]
    fn a_loop_call_is_always_in_exactly_one_sandbox() {
        let roots = [PathBuf::from("/r"), PathBuf::from("/w")];
        // `/bin/echo` is installed everywhere, `no-such-codex` nowhere.
        for program in ["/bin/echo", "no-such-codex"] {
            let argv = loop_command(program, "go", &roots, true, &[]);
            let fenced = argv[0] == crate::agent_sandbox::SANDBOX_EXEC;
            let has = |a: &str| argv.iter().any(|x| x == a);
            assert_eq!(has(EXTERNAL_SANDBOX_FLAG), fenced, "{argv:?}");
            assert_eq!(has("workspace-write"), !fenced, "{argv:?}");
            assert!(has("live"));
            assert!(has("shell_environment_policy.inherit=all"), "{argv:?}");
            assert_eq!(argv.last().unwrap(), "go");
        }
        assert!(own_sandbox_args(&roots)
            .contains(&r#"sandbox_workspace_write.writable_roots=["/r","/w"]"#.to_string()));
    }

    #[test]
    fn a_job_ignores_the_users_codex_settings_and_keeps_its_shell() {
        let argv = job_command("go", &["/r".into()], &[], &["--json".into()]);
        let has = |a: &str| argv.iter().any(|x| x == a);
        for flag in [
            "--ignore-user-config",
            "--ignore-rules",
            "--json",
            "apps",
            "plugins",
        ] {
            assert!(has(flag), "{flag}: {argv:?}");
        }
        assert!(!has("shell_tool") && !has("unified_exec"), "{argv:?}");
        assert_eq!(argv.last().unwrap(), "go");
    }

    #[test]
    fn success_returns_stdout_and_no_cost() {
        let d = tempfile::tempdir().unwrap();
        let a = CodexAgent {
            program: script(d.path(), "codex", "echo done").display().to_string(),
        };
        let r = a.run("p", &RunOptions::new(d.path(), 30.0));
        assert_eq!(
            (r.status, r.output.as_str(), r.estimated_cost_usd),
            (AgentStatus::Success, "done\n", None)
        );
    }

    #[test]
    fn failure_and_timeout() {
        let d = tempfile::tempdir().unwrap();
        let a = CodexAgent {
            program: script(d.path(), "codex", "echo nope >&2; exit 3")
                .display()
                .to_string(),
        };
        let r = a.run("p", &RunOptions::new(d.path(), 30.0));
        assert_eq!((r.status, r.exit_code), (AgentStatus::Failed, Some(3)));
        assert!(r.output.contains("nope"));
        let a = CodexAgent {
            program: script(d.path(), "codex2", "exec sleep 5")
                .display()
                .to_string(),
        };
        assert_eq!(
            a.run("p", &RunOptions::new(d.path(), 0.3)).status,
            AgentStatus::Timeout
        );
    }
}
