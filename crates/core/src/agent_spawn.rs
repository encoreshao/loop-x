//! Launching a background agent job (Fix now, Release MR, the workers of an orchestration):
//! the detached process, and Claude's command line fenced to a fixed tool set. Codex jobs run
//! in LoopX's job sandbox instead (`agents::codex::job_command`).

use std::path::{Path, PathBuf};

/// Runs the agent (`"$@"`, never re-parsed) and then appends its exit status, on a
/// line of its own even when the agent's output did not end with a newline, to the
/// log named by `$LOOPX_JOB_LOG`, which the job records read to tell done from failed. A
/// SIGTERM from Stop is held until the agent exits (a trap with a handler, unlike
/// an ignored signal, is not inherited), so the group leader outlives the agent and
/// the stop escalates to SIGKILL for the whole group if the agent ignores SIGTERM.
const EXIT_WRAPPER: &str =
    r#"trap : TERM; "$@"; printf '\nloopx-exit=%s\n' "$?" >> "$LOOPX_JOB_LOG""#;

/// Start `argv` detached in `cwd` under [`EXIT_WRAPPER`], in its own session /
/// process group (so its pid is its pgid and a Stop can kill the whole tree),
/// stdin null, stdout and stderr appended to `log` (created 0600), and a final
/// `loopx-exit=<status>` line. Returns the wrapper's pid.
#[cfg(unix)]
pub fn spawn_agent(argv: &[String], cwd: &Path, log: &Path) -> Result<i64, String> {
    let current = std::env::var("PATH").unwrap_or_default();
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
    let home = std::env::var_os("HOME").map(PathBuf::from);
    spawn_agent_in(argv, cwd, log, &job_path(&shell, &current), home.as_deref())
}

/// How long (milliseconds) the agent's shell may run one command: half an hour.
const SHELL_TIMEOUT_MS: &str = "1800000";

/// The `PATH` a job runs with: the user's login-shell `PATH` (pyenv shims, nvm,
/// Homebrew, ~/.local/bin: where language runtimes and project tools live, none of
/// which a dashboard started by the Mac app or launchd has), then the server's own.
fn job_path(shell: &str, current: &str) -> String {
    crate::ai_cli_health::login_shell_path(shell, current)
}

fn launch_path(path: &str, home: Option<&Path>) -> String {
    crate::runner_util::with_installer_dirs(path, home)
}

/// A bare `name` found only outside `path` becomes its absolute path; anything
/// else (already on `path`, an explicit path, not found) is returned unchanged.
fn resolve_program(name: &str, path: &str, home: Option<&Path>) -> String {
    crate::runner_util::locate_off_path(name, path, &String::new, home)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| name.to_string())
}

#[cfg(unix)]
fn spawn_agent_in(
    argv: &[String],
    cwd: &Path,
    log: &Path,
    path: &str,
    home: Option<&Path>,
) -> Result<i64, String> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let program = argv
        .first()
        .ok_or_else(|| "no command to run".to_string())?;
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(log)
        .map_err(|e| format!("cannot open {}: {e}", log.display()))?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", EXIT_WRAPPER, "sh"])
        .arg(resolve_program(program, path, home))
        .args(&argv[1..])
        .env("PATH", launch_path(path, home))
        .env("LOOPX_JOB_LOG", log)
        // A test suite can take ten minutes or more, and the agent's shell tool kills a command after two
        // by default: let one command run for up to half an hour.
        .env("BASH_DEFAULT_TIMEOUT_MS", SHELL_TIMEOUT_MS)
        .env("BASH_MAX_TIMEOUT_MS", SHELL_TIMEOUT_MS)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err));
    crate::account_switch::apply_start_account(&mut command);
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let child = command
        .spawn()
        .map_err(|e| format!("could not start {program}: {e}"))?;
    Ok(i64::from(child.id()))
}

#[cfg(not(unix))]
pub fn spawn_agent(_argv: &[String], _cwd: &Path, _log: &Path) -> Result<i64, String> {
    Err("Agent jobs are only supported on Unix".to_string())
}

/// Where a job's permission rules point: its working directory, the user's home
/// (credential files), the loopx home (`LOOP_ENGINEERING_HOME` may sit elsewhere)
/// and the running loopx binary (denied like the bare `loopx` name).
#[derive(Debug, Clone, Copy)]
pub struct Fence<'a> {
    pub cwd: &'a Path,
    pub user_home: &'a Path,
    pub loopx_home: &'a Path,
    pub exe: &'a str,
}

/// Denied to a job whatever it allows (a deny wins over any allow): network clients and
/// forge CLIs, AppleScript and the Keychain, the files holding connector tokens and loopx
/// state, and any write to Claude's own config, skills or hooks. A job that allows a few
/// named git and loopx commands must deny the rest of git and loopx itself. Absolute rules
/// are `/` + an absolute path, Claude's `//abs` form.
pub(crate) fn common_denied(f: &Fence<'_>) -> Vec<String> {
    let mut t = strs(&[
        "Bash(yt-dlp*)",
        "Bash(jq*)",
        "Bash(curl *)",
        "Bash(wget *)",
        "Bash(glab *)",
        "Bash(gh *)",
        "Bash(osascript *)",
        "Bash(security *)",
        "Bash(open *)",
        "Bash(launchctl *)",
        "Read(**/.env*)",
        "Read(**/*.key)",
        "Read(**/id_rsa*)",
    ]);
    let h = f.user_home.display();
    for p in [
        ".gitlab/**",
        ".slack/**",
        ".loopx/**",
        ".loop-engineering/**",
        ".ssh/**",
        ".aws/**",
        ".config/gh/**",
        ".gitlab-daily-digest.json",
        ".npmrc",
        ".claude.json",
        ".netrc",
        ".docker/**",
        "Library/Cookies/**",
    ] {
        t.push(format!("Read(/{h}/{p})"));
    }
    t.push(format!("Read(/{}/**)", f.loopx_home.display()));
    // Shell start-up files and ssh: a write there runs later, outside the job.
    for p in [".zshrc", ".zprofile", ".bashrc", ".bash_profile", ".ssh/**"] {
        t.push(format!("Edit(/{h}/{p})"));
    }
    // Project settings in the job's own folder would load on its next run.
    t.push(format!("Edit(/{}/.claude/**)", f.cwd.display()));
    // So would its project memory and MCP server config.
    for p in ["CLAUDE.md", "CLAUDE.local.md", ".mcp.json"] {
        t.push(format!("Edit(/{}/{p})", f.cwd.display()));
    }
    // Readable (a skill may live under ~/.claude), never writable.
    for p in [".claude/**", "Library/**"] {
        t.push(format!("Edit(/{h}/{p})"));
    }
    t
}

/// What one job may use: its built-in tool set, allow and deny rules, spend cap.
pub(crate) struct JobFence {
    pub tools: &'static str,
    pub allowed: Vec<String>,
    pub denied: Vec<String>,
    pub budget_usd: f64,
    pub model: &'static str,
    /// Directories besides the working directory the job's tools may reach.
    pub extra_dirs: Vec<PathBuf>,
    /// MCP servers attached for this job; `None` keeps the empty inline config.
    pub mcp: Option<McpArgs>,
}

/// The parts of an `mcp_run::McpAttach` a job's argv needs (it owns no file).
#[derive(Debug, Clone, PartialEq)]
pub struct McpArgs {
    pub config: PathBuf,
    pub allowed: Vec<String>,
    pub denied: Vec<String>,
}

impl From<&crate::mcp_run::McpAttach> for McpArgs {
    fn from(a: &crate::mcp_run::McpAttach) -> Self {
        McpArgs {
            config: a.config.clone(),
            allowed: a.allowed.clone(),
            denied: a.denied.clone(),
        }
    }
}

/// `claude -p` sealed like `agents::sealed`'s command, but with tools:
/// - no MCP server (none of the user's claude.ai connectors or local servers load);
/// - `--setting-sources project,local`: never the user's `~/.claude/settings.json`,
///   whose own allow rules (a bare `Read` / `Write`) would reopen the fence;
/// - hooks off, no session persistence, a spend cap;
/// - only the job's built-in tools exist (`--tools`; no `Skill`, so no skill's
///   `allowed-tools` frontmatter can widen them), narrowed by the allow / deny rules;
/// - `default` permission mode (in -p mode whatever is not allowed is refused);
/// - the prompt last.
pub(crate) fn claude_argv(prompt: &str, cwd: &Path, mut fence: JobFence) -> Vec<String> {
    let s = |v: &str| v.to_string();
    let mcp_config = match fence.mcp.take() {
        Some(m) => {
            fence.allowed.extend(m.allowed);
            fence.denied.extend(m.denied);
            m.config.display().to_string()
        }
        None => s(r#"{"mcpServers": {}}"#),
    };
    let mut argv = vec![
        crate::runner_util::resolved_program("claude"),
        s("-p"),
        s("--strict-mcp-config"),
        s("--mcp-config"),
        mcp_config,
        s("--setting-sources"),
        s("project,local"),
        s("--settings"),
        s(r#"{"disableAllHooks": true}"#),
        s("--no-session-persistence"),
        s("--tools"),
        s(fence.tools),
        s("--add-dir"),
        cwd.display().to_string(),
    ];
    for d in &fence.extra_dirs {
        argv.extend([s("--add-dir"), d.display().to_string()]);
    }
    argv.extend([
        s("--permission-mode"),
        s("default"),
        s("--allowedTools"),
        fence.allowed.join(" "),
        s("--disallowedTools"),
        fence.denied.join(" "),
        // One JSON event per step as it happens (`--verbose` is required with -p);
        // the job's page reads its progress from them.
        s("--output-format"),
        s("stream-json"),
        s("--verbose"),
    ]);
    argv.extend(crate::models::args(fence.model));
    argv.extend(crate::cost::budget_args(Some(fence.budget_usd)));
    argv.push(s(prompt));
    argv
}

fn strs(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_is_sealed_with_only_its_own_tools_rules_and_budget() {
        let cwd = Path::new("/wt/job");
        let f = Fence {
            cwd,
            user_home: Path::new("/Users/u"),
            loopx_home: Path::new("/sandbox/lx"),
            exe: "/opt/loopx",
        };
        let argv = claude_argv(
            "THE PROMPT",
            cwd,
            JobFence {
                tools: "Read,Edit",
                allowed: strs(&["Read(//wt/job/**)"]),
                denied: common_denied(&f),
                budget_usd: 2.0,
                model: crate::models::GENERAL,
                extra_dirs: vec![PathBuf::from("/wt/extra")],
                mcp: None,
            },
        );
        let flag = |name: &str| {
            let i = argv.iter().position(|a| a == name).expect(name);
            argv[i + 1].as_str()
        };
        // The user's own settings (bare Read/Write allows, hooks) never load, nothing persists
        // the session, no MCP server is attached and anything not allowed is refused.
        assert_eq!(flag("--setting-sources"), "project,local");
        assert_eq!(flag("--settings"), r#"{"disableAllHooks": true}"#);
        assert_eq!(flag("--mcp-config"), r#"{"mcpServers": {}}"#);
        assert_eq!(flag("--permission-mode"), "default");
        for bare in ["-p", "--strict-mcp-config", "--no-session-persistence"] {
            assert!(argv.iter().any(|a| a == bare), "{bare}");
        }
        assert!(!argv.iter().any(|a| a == "--dangerously-skip-permissions"));
        assert_eq!(flag("--tools"), "Read,Edit");
        assert_eq!(flag("--allowedTools"), "Read(//wt/job/**)");
        assert_eq!(flag("--max-budget-usd"), "2.00");
        assert_eq!(flag("--output-format"), "stream-json");
        assert!(argv.iter().any(|a| a == "/wt/extra"));
        assert_eq!(argv.last().unwrap(), "THE PROMPT");
        let denied = flag("--disallowedTools");
        for rule in [
            "Bash(curl *)",
            "Bash(gh *)",
            "Bash(security *)",
            "Read(//Users/u/.gitlab/**)",
            "Read(//Users/u/.loopx/**)",
            "Read(//sandbox/lx/**)",
            "Read(//Users/u/.ssh/**)",
            "Edit(//Users/u/.zshrc)",
            "Edit(//Users/u/.claude/**)",
            "Edit(//wt/job/CLAUDE.md)",
            "Edit(//wt/job/.claude/**)",
        ] {
            assert!(denied.contains(rule), "{rule} missing from {denied}");
        }
    }

    fn wait_dead(pid: i64) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while crate::run_control::process_alive(pid) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_bare_program_is_found_in_the_user_bin_dirs_the_server_path_lacks() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let bin = home.path().join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("fakeagent");
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Not on the server's PATH, found through ~/.local/bin.
        assert_eq!(
            resolve_program("fakeagent", "/usr/bin:/bin", Some(home.path())),
            exe.display().to_string()
        );
        let lp = launch_path("/usr/bin:/bin", Some(home.path()));
        assert!(
            lp.starts_with(&format!("/usr/bin:/bin:{}", bin.display())),
            "{lp}"
        );
        // A name nowhere to be found, and an explicit path, are left alone.
        assert_eq!(
            resolve_program("nope-x", "/usr/bin", Some(home.path())),
            "nope-x"
        );
        assert_eq!(
            resolve_program("/abs/claude", "/usr/bin", Some(home.path())),
            "/abs/claude"
        );
        // On the PATH already: untouched.
        assert_eq!(
            resolve_program("sh", "/bin:/usr/bin", Some(home.path())),
            "sh"
        );
    }

    #[cfg(unix)]
    #[test]
    fn spawn_agent_runs_a_program_that_only_lives_in_a_user_bin_dir() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let bin = home.path().join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("loopx-fake-agent");
        std::fs::write(&exe, "#!/bin/sh\necho ran\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let log = home.path().join("j.log");
        let argv = vec!["loopx-fake-agent".to_string()];
        let pid =
            spawn_agent_in(&argv, home.path(), &log, "/usr/bin:/bin", Some(home.path())).unwrap();
        wait_dead(pid);
        let text = std::fs::read_to_string(&log).unwrap();
        assert_eq!(text, "ran\n\nloopx-exit=0\n");
    }

    #[cfg(unix)]
    #[test]
    fn the_job_sees_the_path_it_was_given_plus_the_user_bin_dirs() {
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("p.log");
        let argv: Vec<String> = ["sh", "-c", "printf %s \"$PATH\""]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let pid =
            spawn_agent_in(&argv, d.path(), &log, "/usr/bin:/bin:/pyenv/shims", None).unwrap();
        wait_dead(pid);
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.starts_with("/usr/bin:/bin:/pyenv/shims"), "{text}");
    }

    #[cfg(unix)]
    #[test]
    fn the_agents_shell_waits_long_enough_for_a_long_test_suite() {
        // Claude's shell tool kills a command after 2 minutes unless told otherwise.
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("t.log");
        let argv: Vec<String> = [
            "sh",
            "-c",
            "printf '%s %s' \"$BASH_DEFAULT_TIMEOUT_MS\" \"$BASH_MAX_TIMEOUT_MS\"",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let pid = spawn_agent_in(&argv, d.path(), &log, "/usr/bin:/bin", None).unwrap();
        wait_dead(pid);
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.starts_with("1800000 1800000"), "{text}");
    }

    #[test]
    fn a_shell_that_cannot_answer_leaves_the_server_path_alone() {
        // The login-shell lookup itself is tested in ai_cli_health.
        assert_eq!(
            job_path("/definitely/not/a/shell", "/usr/bin:/bin"),
            "/usr/bin:/bin"
        );
    }

    #[cfg(unix)]
    #[test]
    fn spawn_agent_appends_the_exit_status_to_the_log() {
        let d = tempfile::tempdir().unwrap();
        for (script, want) in [
            ("exit 0", "\nloopx-exit=0\n"),
            ("exit 3", "\nloopx-exit=3\n"),
        ] {
            let log = d.path().join(format!("{}.log", want.len()));
            let _ = std::fs::remove_file(&log);
            let argv: Vec<String> = ["sh", "-c", script].iter().map(|s| s.to_string()).collect();
            let pid = spawn_agent(&argv, d.path(), &log).unwrap();
            wait_dead(pid);
            let text = std::fs::read_to_string(&log).unwrap();
            assert!(text.ends_with(want), "{script}: {text:?}");
        }
        // Arguments are passed through as they are, never re-parsed by the shell.
        let log = d.path().join("args.log");
        let argv: Vec<String> = ["printf", "%s|", "a b", "$(echo no)", "c;d"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let pid = spawn_agent(&argv, d.path(), &log).unwrap();
        wait_dead(pid);
        let text = std::fs::read_to_string(&log).unwrap();
        assert_eq!(text, "a b|$(echo no)|c;d|\nloopx-exit=0\n");
    }

    #[cfg(unix)]
    #[test]
    fn stopping_a_wrapped_job_kills_its_child_too() {
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("job.log");
        let inner = d.path().join("inner.pid");
        let script = format!("echo $$ > '{}'; exec sleep 30", inner.display());
        let argv: Vec<String> = ["sh", "-c", &script]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let pid = spawn_agent(&argv, d.path(), &log).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !inner.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let child: i64 = std::fs::read_to_string(&inner)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert_ne!(child, pid, "the agent runs under the wrapper shell");
        assert!(crate::run_control::process_alive(child));
        crate::run_control::kill_process_group(
            pid,
            std::time::Duration::from_secs(2),
            std::time::Duration::from_millis(20),
        );
        assert!(!crate::run_control::process_alive(pid));
        wait_dead(child);
        assert!(!crate::run_control::process_alive(child));
    }

    #[cfg(unix)]
    #[test]
    fn spawn_agent_writes_log_and_returns_pid() {
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("job.log");
        std::fs::write(&log, "before\n").unwrap();
        let argv: Vec<String> = ["sh", "-c", "pwd; echo hi; echo err >&2"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let pid = spawn_agent(&argv, d.path(), &log).unwrap();
        assert!(pid > 1);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while crate::run_control::process_alive(pid) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.starts_with("before\n"), "{text}");
        assert!(text.contains("hi\n") && text.contains("err\n"), "{text}");
        let real = d.path().canonicalize().unwrap();
        assert!(text.contains(&*real.display().to_string()), "{text}");
    }

    #[cfg(unix)]
    #[test]
    fn spawn_agent_creates_the_log_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("new.log");
        let argv: Vec<String> = ["true"].iter().map(|s| s.to_string()).collect();
        spawn_agent(&argv, d.path(), &log).unwrap();
        let mode = std::fs::metadata(&log).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn spawn_agent_puts_the_child_in_its_own_process_group() {
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("job.log");
        let argv: Vec<String> = ["sleep", "30"].iter().map(|s| s.to_string()).collect();
        let pid = spawn_agent(&argv, d.path(), &log).unwrap();
        let pgid = unsafe { libc::getpgid(pid as i32) };
        assert_eq!(i64::from(pgid), pid);
        crate::run_control::kill_process_group(
            pid,
            std::time::Duration::from_secs(2),
            std::time::Duration::from_millis(20),
        );
        assert!(!crate::run_control::process_alive(pid));
    }

    #[test]
    fn empty_argv_is_error() {
        let d = tempfile::tempdir().unwrap();
        assert!(spawn_agent(&[], d.path(), &d.path().join("l.log")).is_err());
    }
}
