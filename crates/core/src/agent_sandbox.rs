//! A macOS sandbox (`sandbox-exec`) around the AI CLIs that run with every tool
//! call approved (Codex, Gemini, Kimi, Grok, Cursor). Inside it the agent may write only
//! to its work folders, temp folders, LoopX's own state and the CLIs' own state,
//! and may not read or write credential files (SSH keys, cloud and package
//! registry tokens, gh and git credentials). Network and everything else stay
//! open: the agent still needs its model API, git and `loopx`. Paths reach the
//! profile as `-D` parameters, so no path is ever spliced into its text.

use std::path::{Path, PathBuf};

pub const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";
/// `off` runs the CLIs without the sandbox.
pub const SWITCH_ENV: &str = "LOOPX_AGENT_SANDBOX";

/// Files and folders under `$HOME` that hold credentials.
pub const SECRET_PATHS: &[&str] = &[
    ".ssh",
    ".aws",
    ".azure",
    ".gnupg",
    ".kube",
    ".docker",
    ".password-store",
    ".terraform.d",
    ".config/gcloud",
    ".config/gh",
    ".config/hub",
    ".git-credentials",
    ".netrc",
    ".npmrc",
    ".pypirc",
    ".vault-token",
    ".gem/credentials",
    ".cargo/credentials",
    ".cargo/credentials.toml",
    "Library/Keychains",
];

/// Folders under `$HOME` the CLIs keep their own state, caches and logs in, and
/// the toolchains a coding agent installs dependencies into.
pub const CLI_STATE_PATHS: &[&str] = &[
    ".gemini",
    ".kimi",
    ".cursor",
    ".grok",
    ".config",
    ".cache",
    ".local",
    "Library/Caches",
    "Library/Application Support",
    "Library/Logs",
    ".npm",
    ".bun",
    ".yarn",
    ".pnpm-store",
    "Library/pnpm",
    ".nvm",
    ".volta",
    ".deno",
    ".gem",
    ".bundle",
    ".rbenv",
    ".rvm",
    ".asdf",
    ".pyenv",
    ".rustup",
    ".cargo",
    "go",
    ".m2",
    ".gradle",
    ".sdkman",
];

/// Homebrew's prefixes, so an agent can install a missing tool.
pub const SYSTEM_TOOL_PATHS: &[&str] = &["/opt/homebrew", "/usr/local"];

/// What the sandbox lets through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fence {
    pub writable: Vec<PathBuf>,
    pub secret: Vec<PathBuf>,
    /// Inside `writable`, but not to be changed: Codex's own settings, which
    /// its next run outside the sandbox would obey.
    pub read_only: Vec<PathBuf>,
    /// Inside `secret`, but readable: what `git` over SSH needs besides the agent.
    pub public: Vec<PathBuf>,
    /// For a job that may not push, post or act as the user: the ssh-agent, the
    /// dashboard and the programs that hand out credentials are closed too.
    pub job: bool,
}

/// Files and folders under `$HOME`, besides [`SECRET_PATHS`], a job may not read.
const JOB_SECRET_PATHS: &[&str] = &[
    ".gitlab",
    ".slack",
    ".loop-engineering",
    ".gitlab-daily-digest.json",
    ".claude.json",
    ".config/glab-cli",
    ".config/git/credentials",
    ".pgpass",
    "Library/Cookies",
];

/// Where the dashboard listens: it acts as the user.
const DASHBOARD_PORT: u16 = 8420;

/// The programs a job may not start, by the end of their path.
const JOB_DENIED_PROGRAMS: &str =
    "/(git-credential-[^/]*|gh|glab|security|osascript|launchctl|open)$";

/// Everything in `dir` except what `keep` needs.
fn all_but(dir: &Path, keep: &[PathBuf]) -> Vec<PathBuf> {
    let mut closed = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if keep.iter().any(|k| p.starts_with(k)) {
            continue;
        }
        if keep.iter().any(|k| k.starts_with(&p)) {
            closed.extend(all_but(&p, keep));
        } else {
            closed.push(p);
        }
    }
    closed
}

fn codex_settings() -> Vec<PathBuf> {
    let codex = real(&crate::codex_usage::default_codex_home());
    ["config.toml", "hooks.json", "rules", "AGENTS.md"]
        .iter()
        .map(|p| real(&codex.join(p)))
        .collect()
}

/// The files under `~/.ssh` that hold no secret.
fn public_ssh_files(home: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(home.join(".ssh"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            matches!(&*name, "known_hosts" | "known_hosts2" | "config") || name.ends_with(".pub")
        })
        .collect()
}

/// The git folder of every configured project: an issue worktree's commits,
/// refs and index live there, outside the worktree itself.
pub fn project_git_dirs() -> Vec<PathBuf> {
    if cfg!(test) {
        return Vec::new();
    }
    git_dirs(&crate::config::default_config_path())
}

fn git_dirs(config_path: &Path) -> Vec<PathBuf> {
    let paths = crate::config::Config::load(config_path)
        .and_then(|c| c.local_paths())
        .unwrap_or_default();
    paths
        .iter()
        .filter_map(|p| git_dir_of(Path::new(p)))
        .collect()
}

impl Fence {
    /// The fence for a run whose work folders are `roots`: those, `shared`
    /// (temp folders, LoopX's home and outputs) and the CLIs' state under
    /// `home` are writable; [`SECRET_PATHS`] under `home` are closed.
    pub fn for_run(roots: &[PathBuf], home: &Path, shared: &[PathBuf]) -> Self {
        let mut writable: Vec<PathBuf> = roots.to_vec();
        writable.extend(shared.iter().cloned());
        writable.extend(CLI_STATE_PATHS.iter().map(|p| home.join(p)));
        Self {
            writable: dedup(writable.iter().map(|p| real(p)).collect()),
            secret: dedup(SECRET_PATHS.iter().map(|p| real(&home.join(p))).collect()),
            read_only: Vec::new(),
            public: dedup(public_ssh_files(home).iter().map(|p| real(p)).collect()),
            job: false,
        }
    }

    /// The fence for a job Claude would hold to a tool list: only `roots`, the
    /// temp folders and the tools' own state are writable, and LoopX's homes
    /// (`loopx`) are closed but for `roots` and the Node shims.
    pub fn for_job(roots: &[PathBuf], home: &Path, loopx: &[PathBuf], temp: &[PathBuf]) -> Self {
        let mut fence = Self::for_run(roots, home, temp);
        let mut keep: Vec<PathBuf> = roots.iter().map(|p| real(p)).collect();
        for dir in loopx {
            keep.extend(["outputs/node-shims", "bin"].map(|p| real(&dir.join(p))));
        }
        for dir in loopx {
            fence.secret.extend(all_but(&real(dir), &keep));
        }
        fence
            .secret
            .extend(JOB_SECRET_PATHS.iter().map(|p| real(&home.join(p))));
        fence.secret = dedup(fence.secret);
        fence.public = Vec::new();
        fence.job = true;
        fence
    }

    /// The production fence: LoopX's home and the outputs checkout as well.
    pub fn live(roots: &[PathBuf]) -> Self {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let mut fence = Self::for_run(
            roots,
            &home,
            &[
                std::env::temp_dir(),
                PathBuf::from("/private/tmp"),
                PathBuf::from("/private/var/folders"),
                PathBuf::from(SYSTEM_TOOL_PATHS[0]),
                PathBuf::from(SYSTEM_TOOL_PATHS[1]),
                crate::config::home_dir(),
                crate::runner_util::repo_root(),
            ],
        );
        fence.read_only = codex_settings();
        fence
    }

    /// [`Self::for_job`] on this machine; `read_only` stays unchanged inside `roots`.
    pub fn live_job(roots: &[PathBuf], read_only: &[PathBuf]) -> Self {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let mut fence = Self::for_job(
            roots,
            &home,
            &[crate::config::home_dir(), crate::runner_util::repo_root()],
            &[
                std::env::temp_dir(),
                PathBuf::from("/private/tmp"),
                PathBuf::from("/private/var/folders"),
            ],
        );
        fence.read_only = codex_settings();
        fence.read_only.extend(read_only.iter().map(|p| real(p)));
        fence
    }

    /// `sandbox-exec -D W0=… -D S0=… -p <profile> <argv…>`.
    pub fn wrap(&self, argv: Vec<String>) -> Vec<String> {
        let mut out = vec![SANDBOX_EXEC.to_string()];
        for (i, p) in self.writable.iter().enumerate() {
            out.extend(["-D".into(), format!("W{i}={}", p.display())]);
        }
        for (i, p) in self.secret.iter().enumerate() {
            out.extend(["-D".into(), format!("S{i}={}", p.display())]);
        }
        for (i, p) in self.read_only.iter().enumerate() {
            out.extend(["-D".into(), format!("R{i}={}", p.display())]);
        }
        for (i, p) in self.public.iter().enumerate() {
            out.extend(["-D".into(), format!("P{i}={}", p.display())]);
        }
        out.extend(["-p".into(), self.profile()]);
        out.extend(argv);
        out
    }

    /// Later rules win: everything is allowed, then every write is denied, then
    /// the writable folders are allowed again, and the credential paths are
    /// closed after them, all but the reading of `public`.
    pub fn profile(&self) -> String {
        let params = |prefix: &str, n: usize| -> String {
            (0..n)
                .map(|i| format!(" (subpath (param \"{prefix}{i}\"))"))
                .collect()
        };
        let mut p = String::from("(version 1)\n(allow default)\n(deny file-write*)\n");
        p.push_str(&format!(
            "(allow file-write*{} (literal \"/dev/null\") (literal \"/dev/zero\") (literal \"/dev/dtracehelper\") (regex #\"^/dev/(tty|fd/|ttys|pty)\"))\n",
            params("W", self.writable.len())
        ));
        if !self.read_only.is_empty() {
            p.push_str(&format!(
                "(deny file-write*{})\n",
                params("R", self.read_only.len())
            ));
        }
        if !self.secret.is_empty() {
            p.push_str(&format!(
                "(deny file-read* file-write*{})\n",
                params("S", self.secret.len())
            ));
        }
        if !self.public.is_empty() {
            p.push_str(&format!(
                "(allow file-read*{})\n",
                params("P", self.public.len())
            ));
        }
        if self.job {
            p.push_str(&format!(
                "(deny process-exec* (regex #\"{JOB_DENIED_PROGRAMS}\"))\n\
                 (deny network-outbound (remote tcp \"localhost:{DASHBOARD_PORT}\") \
                 (regex #\"/(Listeners|agent\\.[^/]*)$\"))\n"
            ));
        }
        p
    }
}

/// Whether this process already runs in a macOS sandbox, where Chrome cannot
/// start its own.
pub fn inside() -> bool {
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn sandbox_check(
                pid: libc::pid_t,
                operation: *const libc::c_char,
                filter: libc::c_int,
            ) -> libc::c_int;
        }
        // SAFETY: a null operation only asks whether the process is sandboxed.
        unsafe { sandbox_check(libc::getpid(), std::ptr::null(), 0) != 0 }
    }
    #[cfg(not(target_os = "macos"))]
    false
}

/// The shared git folder of the checkout or worktree at `path`.
pub fn git_dir_of(path: &Path) -> Option<PathBuf> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .output()
        .ok()?;
    let dir = String::from_utf8(out.stdout).ok()?;
    (out.status.success() && !dir.trim().is_empty()).then(|| PathBuf::from(dir.trim()))
}

/// Whether LoopX fences the unrestricted CLIs on this machine.
pub fn enabled() -> bool {
    std::env::var(SWITCH_ENV).map_or(true, |v| v != "off") && Path::new(SANDBOX_EXEC).exists()
}

/// `argv` wrapped in the live fence for `roots`, its program resolved on `PATH`;
/// unchanged when the sandbox is off or unavailable, or the program is not
/// installed (so the caller's own "could not start" message still applies).
pub fn wrap_live(argv: Vec<String>, roots: &[PathBuf]) -> Vec<String> {
    wrap_in(argv, || Fence::live(roots))
}

/// [`wrap_live`] in the stricter [`Fence::live_job`].
pub fn wrap_job(argv: Vec<String>, roots: &[PathBuf], read_only: &[PathBuf]) -> Vec<String> {
    wrap_in(argv, || Fence::live_job(roots, read_only))
}

fn wrap_in(mut argv: Vec<String>, fence: impl FnOnce() -> Fence) -> Vec<String> {
    if !enabled() || argv.is_empty() {
        return argv;
    }
    if !argv[0].contains('/') {
        let path = std::env::var("PATH").unwrap_or_default();
        match crate::doctor::find_on_path(&argv[0], &path) {
            Some(found) => argv[0] = found.display().to_string(),
            None => return argv,
        }
    }
    fence().wrap(argv)
}

/// The command a wrapped `argv` runs (`argv` itself when it is not wrapped).
pub fn inner(argv: &[String]) -> &[String] {
    if argv.first().map(String::as_str) != Some(SANDBOX_EXEC) {
        return argv;
    }
    match argv.iter().position(|a| a == "-p") {
        Some(i) if i + 2 <= argv.len() => &argv[i + 2..],
        _ => argv,
    }
}

/// The sandbox matches resolved paths (`/tmp` is `/private/tmp`); a path that
/// does not exist yet keeps its resolved parent.
pub(crate) fn real(p: &Path) -> PathBuf {
    if let Ok(r) = std::fs::canonicalize(p) {
        return r;
    }
    match (p.parent(), p.file_name()) {
        (Some(parent), Some(name)) if parent != p => real(parent).join(name),
        _ => p.to_path_buf(),
    }
}

fn dedup(mut v: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    v.retain(|p| !p.as_os_str().is_empty() && seen.insert(p.clone()));
    v
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::process::Command;

    struct Scene {
        _d: tempfile::TempDir,
        home: PathBuf,
        work: PathBuf,
        fence: Fence,
    }

    fn sandbox() -> Scene {
        let d = tempfile::tempdir().unwrap();
        let home = real(&d.path().join("home"));
        let work = real(&d.path().join("work"));
        for p in [".ssh", ".config/gh", ".gemini"] {
            std::fs::create_dir_all(home.join(p)).unwrap();
        }
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(home.join(".ssh/id_ed25519"), "PRIVATE KEY").unwrap();
        std::fs::write(home.join(".ssh/known_hosts"), "host key").unwrap();
        std::fs::write(home.join(".config/gh/hosts.yml"), "oauth_token: gho_x").unwrap();
        std::fs::write(home.join(".netrc"), "password p").unwrap();
        let fence = Fence::for_run(std::slice::from_ref(&work), &home, &[]);
        Scene {
            _d: d,
            home,
            work,
            fence,
        }
    }

    fn sh(b: &Scene, script: &str) -> (bool, String) {
        let argv = b
            .fence
            .wrap(vec!["/bin/sh".into(), "-c".into(), script.into()]);
        let out = Command::new(&argv[0]).args(&argv[1..]).output().unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    }

    #[test]
    fn an_agent_cannot_read_credentials_but_can_work_in_its_folders() {
        let b = sandbox();
        for secret in [".ssh/id_ed25519", ".config/gh/hosts.yml", ".netrc"] {
            let (ok, out) = sh(&b, &format!("cat '{}'", b.home.join(secret).display()));
            assert!(!ok && out.is_empty(), "{secret} was readable: {out}");
        }
        let f = b.work.join("main.rs");
        let (ok, out) = sh(&b, &format!("echo fn > '{0}' && cat '{0}'", f.display()));
        assert!(ok && out == "fn\n", "{out}");
        let state = b.home.join(".gemini/settings.json");
        assert!(sh(&b, &format!("echo {{}} > '{}'", state.display())).0);
        assert!(sh(&b, "echo x > /dev/null").0);
    }

    #[test]
    fn an_agent_cannot_plant_anything_outside_its_folders() {
        let b = sandbox();
        for target in [
            ".zshrc",
            "Library/LaunchAgents/evil.plist",
            ".ssh/authorized_keys",
        ] {
            let p = b.home.join(target);
            let (ok, _) = sh(
                &b,
                &format!(
                    "mkdir -p '{}' 2>/dev/null; echo x > '{}'",
                    p.parent().unwrap().display(),
                    p.display()
                ),
            );
            assert!(!ok && !p.exists(), "{target} was written");
        }
    }

    #[test]
    fn known_hosts_is_readable_for_git_over_ssh_but_never_writable() {
        let b = sandbox();
        let f = b.home.join(".ssh/known_hosts");
        assert_eq!(sh(&b, &format!("cat '{}'", f.display())).1, "host key");
        assert!(!sh(&b, &format!("echo x >> '{}'", f.display())).0);
    }

    #[test]
    fn a_read_only_path_inside_a_writable_folder_cannot_be_changed() {
        let mut b = sandbox();
        let f = b.work.join("config.toml");
        std::fs::write(&f, "a").unwrap();
        b.fence.read_only = vec![f.clone()];
        assert!(!sh(&b, &format!("echo x > '{}'", f.display())).0);
        assert!(sh(&b, &format!("cat '{}'", f.display())).0);
    }

    #[test]
    fn a_job_works_in_its_folders_but_cannot_read_loopx_or_reach_credentials() {
        let b = sandbox();
        let lx = b.home.join(".loopx");
        let wt = lx.join("worktrees/a");
        for p in ["worktrees/a", "worktrees/b", "outputs/node-shims", "memory"] {
            std::fs::create_dir_all(lx.join(p)).unwrap();
            std::fs::write(lx.join(p).join("f"), "text").unwrap();
        }
        std::fs::write(lx.join("projects.json"), "{}").unwrap();
        let job = Scene {
            fence: Fence::for_job(
                std::slice::from_ref(&wt),
                &b.home,
                std::slice::from_ref(&lx),
                &[],
            ),
            ..b
        };
        let can = |script: String| sh(&job, &script).0;
        let read = |p: &str| can(format!("cat '{}'", lx.join(p).display()));
        assert!(read("worktrees/a/f") && read("outputs/node-shims/f"));
        for closed in ["projects.json", "memory/f", "worktrees/b/f"] {
            assert!(!read(closed), "{closed}");
        }
        assert!(can(format!(
            "cd '{0}' && echo x > new && pwd",
            wt.display()
        )));
        assert!(!can(format!("echo x > '{}/new'", lx.display())));
        assert!(!can(format!(
            "cat '{}/.ssh/known_hosts'",
            job.home.display()
        )));
        assert!(!can("/usr/bin/security help".into()));
        assert!(can("/usr/bin/true".into()));
    }

    #[test]
    fn inside_tells_a_sandboxed_process() {
        assert_eq!(
            inside(),
            std::env::var_os("APP_SANDBOX_CONTAINER_ID").is_some()
        );
    }

    #[test]
    fn an_agent_can_add_a_worktree_and_commit_in_it() {
        let b = sandbox();
        let repo = b.home.join("src/web");
        let git = |args: &[&str]| {
            let ok = Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(["-c", "user.name=a", "-c", "user.email=a@b.c"])
                .args(args)
                .status()
                .unwrap();
            assert!(ok.success(), "{args:?}");
        };
        std::fs::create_dir_all(&repo).unwrap();
        git(&["init", "-q"]);
        git(&["commit", "-q", "--allow-empty", "-m", "i"]);
        let config = b.home.join("projects.json");
        std::fs::write(
            &config,
            serde_json::json!({"projects": {"web": {"local_path": repo}}}).to_string(),
        )
        .unwrap();
        let script = format!(
            "cd '{0}' && git worktree add -q -b fix '{1}/wt' && cd '{1}/wt' && echo a > a && git add a \
             && git -c user.name=a -c user.email=a@b.c commit -qm fix",
            repo.display(),
            b.work.display()
        );
        assert!(
            !sh(&b, &script).0,
            "the project's git folder is not open yet"
        );
        let mut roots = vec![b.work.clone()];
        roots.extend(git_dirs(&config));
        let open = Scene {
            fence: Fence::for_run(&roots, &b.home, &[]),
            ..b
        };
        assert!(sh(&open, &script).0);
        assert!(!sh(&open, &format!("echo x > '{}/f'", repo.display())).0);
    }

    #[test]
    fn paths_reach_the_profile_as_parameters_only() {
        let b = sandbox();
        let argv = b
            .fence
            .wrap(vec!["gemini".into(), "-p".into(), "hi".into()]);
        let profile = &argv[argv.iter().position(|a| a == "-p").unwrap() + 1];
        assert!(
            !profile.contains(&b.home.display().to_string()),
            "{profile}"
        );
        assert_eq!(argv[0], SANDBOX_EXEC);
        assert_eq!(&argv[argv.len() - 3..], ["gemini", "-p", "hi"]);
        assert!(argv.contains(&format!("W0={}", b.work.display())));
    }
}
