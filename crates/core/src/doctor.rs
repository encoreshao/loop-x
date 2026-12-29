//! `loopx doctor`: first-launch checks for a fresh machine.
//!
//! Detects the AI CLIs (`claude`, `codex`, `gemini`, `kimi`, `cursor`) on `PATH`, the `gitlab-config` skill,
//! the GitLab/Slack credential files, the three loop config files, and whether a
//! `loopx serve` backend is alive, and whether the scheduler is ticking. Pure data in, pure data out: the caller picks
//! the environment ([`Env`]) so tests can point it at scratch dirs and a fake
//! `PATH`. Token values are never read into the report: a credential file is only
//! checked for existing and parsing.

use crate::ai_cli_config;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// How long `<cli> --version` may take before we give up on the version string.
const VERSION_TIMEOUT: Duration = Duration::from_secs(3);

/// Where to look. Built from the process environment, or by hand in tests.
#[derive(Debug, Clone)]
pub struct Env {
    /// The user's home (`$HOME`): `~/.gitlab`, `~/.slack`, `~/.encore-skills`.
    pub home: PathBuf,
    /// `$LOOP_ENGINEERING_HOME`, else `<home>/.loopx`.
    pub loop_home: PathBuf,
    /// A `PATH`-style, colon-separated list of directories.
    pub path: String,
    /// `keychain::locked_to_this_app()`.
    pub keychain_locked: bool,
}

impl Env {
    pub fn from_process() -> Self {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let loop_home = std::env::var_os("LOOP_ENGINEERING_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                crate::config::migrate_legacy_home(&home);
                crate::config::default_home_under(&home)
            });
        let path = std::env::var("PATH").unwrap_or_default();
        Self {
            home,
            loop_home,
            path,
            keychain_locked: crate::keychain::locked_to_this_app(),
        }
    }
}

/// First executable called `name` in `path`.
pub fn find_on_path(name: &str, path: &str) -> Option<PathBuf> {
    path.split(':')
        .filter(|d| !d.is_empty())
        .map(|d| Path::new(d).join(name))
        .find(|p| is_executable(p))
}

#[cfg(unix)]
fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(p: &Path) -> bool {
    p.is_file()
}

/// The first non-empty line of `<exe> --version`, or `None` on failure/timeout.
fn cli_version(exe: &Path) -> Option<String> {
    let out = crate::proc::run(
        Command::new(exe).arg("--version"),
        None,
        Some(VERSION_TIMEOUT),
    )
    .ok()?;
    if !out.success() {
        return None;
    }
    out.stdout
        .lines()
        .chain(out.stderr.lines())
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_string)
}

fn cli_report(cli: &str, env: &Env) -> Value {
    let found = ai_cli_config::resolve_binary(cli, &|n| find_on_path(n, &env.path).is_some())
        .and_then(|n| find_on_path(&n, &env.path));
    match found {
        Some(p) => json!({
            "found": true,
            "path": p.display().to_string(),
            "version": cli_version(&p),
        }),
        None => json!({ "found": false, "path": null, "version": null }),
    }
}

/// `{path, exists, valid}`: `valid` is whether the file parses as JSON.
fn json_file_report(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).ok();
    let valid = text
        .as_deref()
        .is_some_and(|t| serde_json::from_str::<Value>(t).is_ok());
    json!({
        "path": path.display().to_string(),
        "exists": path.is_file(),
        "valid": valid,
    })
}

/// Secrets still in plain text, by file and field, and the plain-text copies older
/// versions left when they moved secrets. Never a value, and nothing is changed.
fn secrets_report(env: &Env) -> Value {
    use crate::secrets::{plan, Kind, Status};
    let (mut plain, mut backups) = (vec![], vec![]);
    for (kind, path) in [
        (Kind::Gitlab, env.home.join(".gitlab").join("config.json")),
        (Kind::Slack, env.home.join(".slack").join("config.json")),
        (Kind::OauthClients, env.loop_home.join("mail_oauth.json")),
    ] {
        let config = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .unwrap_or(Value::Null);
        for item in plan(kind, &config) {
            if item.status == Status::Plain {
                plain.push(
                    json!({"file": path.display().to_string(), "field": item.display_path()}),
                );
            }
        }
        let Some(dir) = path.parent() else { continue };
        let prefix = format!(
            "{}.bak-",
            path.file_name().unwrap_or_default().to_string_lossy()
        );
        let mut found: Vec<String> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
            .map(|e| e.path().display().to_string())
            .collect();
        found.sort();
        backups.extend(found);
    }
    json!({"plain": plain, "backups": backups})
}

#[cfg(unix)]
fn pid_alive(pid: u32) -> bool {
    let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
    rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(not(unix))]
fn pid_alive(_pid: u32) -> bool {
    true
}

/// `loopx.lock` state. The token in the lock file is deliberately not reported.
fn backend_report(lock_path: &Path) -> Value {
    let lock: Option<Value> = std::fs::read_to_string(lock_path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    let pid = lock
        .as_ref()
        .and_then(|v| v.get("pid")?.as_u64())
        .and_then(|p| u32::try_from(p).ok());
    let running = pid.is_some_and(pid_alive);
    json!({
        "lock_path": lock_path.display().to_string(),
        "running": running,
        "stale_lock": lock.is_some() && !running,
        "pid": if running { json!(pid) } else { Value::Null },
        "port": if running { lock.as_ref().and_then(|v| v.get("port").cloned()).unwrap_or(Value::Null) } else { Value::Null },
        "version": if running { lock.as_ref().and_then(|v| v.get("version").cloned()).unwrap_or(Value::Null) } else { Value::Null },
    })
}

fn flag(v: &Value, pointer: &str) -> bool {
    v.pointer(pointer).and_then(Value::as_bool).unwrap_or(false)
}

/// Run every check. `ready` is true when the loops could actually run: the
/// selected AI CLI is installed. Everything else only produces `next_steps`.
pub fn check(env: &Env) -> Value {
    let mut ai_clis = serde_json::Map::new();
    for cli in ai_cli_config::VALID_CLIS {
        ai_clis.insert(cli.to_string(), cli_report(cli, env));
    }
    let ai_clis = Value::Object(ai_clis);
    let selected = ai_cli_config::get_selected_cli(&env.loop_home.join("ai_cli.json"));
    let installed: Vec<&str> = ai_cli_config::VALID_CLIS
        .into_iter()
        .filter(|c| flag(&ai_clis, &format!("/{c}/found")))
        .collect();
    let selected_found = installed.contains(&selected.as_str());

    let skill_dir = env
        .home
        .join(".encore-skills")
        .join("skills")
        .join("gitlab-config");
    let skill = json!({
        "path": skill_dir.display().to_string(),
        "installed": skill_dir.is_dir(),
    });

    let gitlab = json_file_report(&env.home.join(".gitlab").join("config.json"));
    let slack = json_file_report(&env.home.join(".slack").join("config.json"));
    let projects = json_file_report(&env.loop_home.join("projects.json"));
    let loops = json_file_report(&env.loop_home.join("loops.json"));
    let topics = json_file_report(&env.loop_home.join("topics.json"));
    let secrets = secrets_report(env);
    let backend = backend_report(&env.loop_home.join("loopx.lock"));
    let scheduler =
        crate::scheduler_health::tick_status(&env.loop_home, chrono::Local::now().naive_local());

    let mut steps: Vec<String> = Vec::new();
    if installed.is_empty() {
        steps.push(format!(
            "Install an AI CLI ({}) and make sure it is on your PATH.",
            ai_cli_config::VALID_CLIS.join(", ")
        ));
    } else if !selected_found {
        steps.push(format!(
            "The selected AI CLI ({selected}) is not installed; install it, or switch with `loopx config set ai-cli <cli>` to an installed one ({}).",
            installed.join(", ")
        ));
    }
    if !flag(&gitlab, "/exists") {
        steps.push(
            "Add your GitLab instance and token on the dashboard, under Automations > GitLab Issues; the token goes to the Keychain.".into(),
        );
    } else if !flag(&gitlab, "/valid") {
        steps.push("~/.gitlab/config.json is not valid JSON; fix it.".into());
    }
    if !flag(&slack, "/exists") {
        steps.push(
            "Optional: add a Slack webhook on the dashboard, under Settings > Notifications."
                .into(),
        );
    } else if !flag(&slack, "/valid") {
        steps.push("~/.slack/config.json is not valid JSON; fix it.".into());
    }
    if secrets["plain"].as_array().is_some_and(|a| !a.is_empty()) {
        steps.push(
            "Some secrets are still in plain text: run `loopx secret migrate --yes` to move them to the Keychain.".into(),
        );
    }
    if secrets["backups"].as_array().is_some_and(|a| !a.is_empty()) {
        steps.push(
            "An old copy of a config file may hold secrets in plain text: delete it once you have checked it.".into(),
        );
    }
    for (name, f) in [
        ("projects.json", &projects),
        ("loops.json", &loops),
        ("topics.json", &topics),
    ] {
        let path = f["path"].as_str().unwrap_or(name);
        if !flag(f, "/exists") {
            steps.push(format!(
                "Create {path}: re-run the installer, or copy config/{name}.template there."
            ));
        } else if !flag(f, "/valid") {
            steps.push(format!("{path} is not valid JSON; fix it."));
        }
    }
    if !flag(&skill, "/installed") {
        steps.push(
            "Optional: the gitlab-config skill is not installed (~/.encore-skills); `loopx gitlab` does not need it, but the Claude skills that call it do.".into(),
        );
    }
    if !flag(&backend, "/running") {
        steps.push("Start the dashboard backend: `loopx serve` (or open the Mac app).".into());
    }
    if scheduler["state"] != "ok" {
        steps.push(
            "The scheduler is not ticking, so no loop runs on its schedule: open the LoopX app and turn on \"Run scheduled automations while LoopX is open\". `loopx scheduler status` shows the details.".into(),
        );
    }

    json!({
        "version": crate::VERSION,
        "home": env.home.display().to_string(),
        "loop_home": env.loop_home.display().to_string(),
        "ready": selected_found,
        "ai_clis": ai_clis,
        "selected_cli": selected,
        "selected_cli_found": selected_found,
        "gitlab_skill": skill,
        "gitlab_config": gitlab,
        "slack_config": slack,
        "config": { "projects": projects, "loops": loops, "topics": topics },
        "backend": backend,
        "scheduler": scheduler,
        "secrets": secrets,
        "keychain": {"locked": env.keychain_locked},
        "next_steps": steps,
    })
}

fn mark(ok: bool) -> &'static str {
    if ok {
        "ok     "
    } else {
        "MISSING"
    }
}

fn file_line(label: &str, f: &Value) -> String {
    let state = if !flag(f, "/exists") {
        "MISSING"
    } else if !flag(f, "/valid") {
        "INVALID"
    } else {
        "ok     "
    };
    format!(
        "  [{state}] {label}: {}\n",
        f["path"].as_str().unwrap_or_default()
    )
}

/// The report as text for a terminal.
pub fn render(report: &Value) -> String {
    let mut s = format!(
        "loopx doctor (loopx {})\n\nAI CLIs\n",
        report["version"].as_str().unwrap_or_default()
    );
    let selected = report["selected_cli"].as_str().unwrap_or("claude");
    for name in ai_cli_config::VALID_CLIS {
        let c = &report["ai_clis"][name];
        let found = flag(c, "/found");
        let detail = if found {
            format!(
                "{} ({})",
                c["path"].as_str().unwrap_or_default(),
                c["version"].as_str().unwrap_or("version unknown")
            )
        } else {
            "not found on PATH".to_string()
        };
        let sel = if name == selected { " [selected]" } else { "" };
        s.push_str(&format!("  [{}] {name}: {detail}{sel}\n", mark(found)));
    }
    s.push_str("\nCredentials\n");
    s.push_str(&file_line("GitLab", &report["gitlab_config"]));
    s.push_str(&file_line("Slack ", &report["slack_config"]));
    s.push_str(&format!(
        "  [{}] gitlab-config skill: {}\n",
        mark(flag(report, "/gitlab_skill/installed")),
        report["gitlab_skill"]["path"].as_str().unwrap_or_default()
    ));
    if flag(report, "/keychain/locked") {
        s.push_str("  [ok     ] Keychain: only LoopX can read its secrets\n");
    } else {
        s.push_str("  [OPEN   ] Keychain: any program running as you can read LoopX's secrets (this build is not signed with an Apple-issued identity)\n");
    }
    for p in report["secrets"]["plain"].as_array().into_iter().flatten() {
        s.push_str(&format!(
            "  [PLAIN  ] {}: {}\n",
            p["file"].as_str().unwrap_or_default(),
            p["field"].as_str().unwrap_or_default()
        ));
    }
    for b in report["secrets"]["backups"]
        .as_array()
        .into_iter()
        .flatten()
    {
        s.push_str(&format!(
            "  [OLD    ] copy left by an older version: {}\n",
            b.as_str().unwrap_or_default()
        ));
    }
    s.push_str("\nLoop config\n");
    for (label, key) in [
        ("projects.json", "projects"),
        ("loops.json   ", "loops"),
        ("topics.json  ", "topics"),
    ] {
        s.push_str(&file_line(label, &report["config"][key]));
    }
    s.push_str("\nBackend\n");
    if flag(report, "/backend/running") {
        s.push_str(&format!(
            "  [ok     ] loopx serve running: pid {}, port {}, version {}\n",
            report["backend"]["pid"], report["backend"]["port"], report["backend"]["version"]
        ));
    } else if flag(report, "/backend/stale_lock") {
        s.push_str("  [MISSING] not running (stale loopx.lock, it will be replaced on start)\n");
    } else {
        s.push_str("  [MISSING] loopx serve is not running\n");
    }
    s.push_str("\nScheduler\n");
    let sched = &report["scheduler"];
    let last = sched["last_tick_at"]
        .as_str()
        .map(|t| t.get(..19).unwrap_or(t).replace('T', " "))
        .unwrap_or_default();
    match sched["state"].as_str() {
        Some("ok") => s.push_str(&format!(
            "  [ok     ] ticking: last tick {}s ago ({last})\n",
            sched["age_seconds"]
        )),
        Some("stale") => s.push_str(&format!(
            "  [STALE  ] last tick {} min ago ({last})\n",
            sched["age_seconds"].as_i64().unwrap_or(0) / 60
        )),
        _ => s.push_str("  [MISSING] no scheduler tick recorded yet\n"),
    }
    s.push('\n');
    let steps = report["next_steps"].as_array().cloned().unwrap_or_default();
    if flag(report, "/ready") && steps.is_empty() {
        s.push_str("All set.\n");
    } else {
        if !flag(report, "/ready") {
            s.push_str("Not ready: the selected AI CLI is missing.\n");
        }
        if !steps.is_empty() {
            s.push_str("Next steps:\n");
            for (i, st) in steps.iter().enumerate() {
                s.push_str(&format!(
                    "  {}. {}\n",
                    i + 1,
                    st.as_str().unwrap_or_default()
                ));
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn script(dir: &Path, name: &str, body: &str) {
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    struct Fx {
        _t: tempfile::TempDir,
        env: Env,
        bin: PathBuf,
    }

    fn fx() -> Fx {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        let bin = t.path().join("bin");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        let env = Env {
            loop_home: home.join(".loopx"),
            home,
            path: bin.display().to_string(),
            keychain_locked: false,
        };
        Fx { _t: t, env, bin }
    }

    #[test]
    fn says_whether_the_keychain_is_locked_to_loopx() {
        let mut f = fx();
        let open = render(&check(&f.env));
        assert!(
            open.contains(
                "[OPEN   ] Keychain: any program running as you can read LoopX's secrets"
            ),
            "{open}"
        );
        f.env.keychain_locked = true;
        let r = check(&f.env);
        assert_eq!(r["keychain"]["locked"], true);
        assert!(
            render(&r).contains("[ok     ] Keychain: only LoopX can read its secrets"),
            "{}",
            render(&r)
        );
    }

    #[test]
    fn doctor_reports_plain_text_and_old_backups_without_values() {
        let f = fx();
        let dir = f.env.home.join(".gitlab");
        std::fs::create_dir_all(&dir).unwrap();
        let text = r#"{"instances":{"work":{"url":"https://g","token":"glpat-plain"},"ok":{"token":"keychain:loop-engineering.config/x"}}}"#;
        let backup = dir.join("config.json.bak-20260101T000000");
        for p in [&dir.join("config.json"), &backup] {
            std::fs::write(p, text).unwrap();
        }
        std::fs::write(dir.join("config.json.example"), "{}").unwrap();
        let r = check(&f.env);
        assert_eq!(
            r["secrets"]["plain"],
            json!([{"file": dir.join("config.json").display().to_string(), "field": "instances.work.token"}])
        );
        assert_eq!(
            r["secrets"]["backups"],
            json!([backup.display().to_string()])
        );
        let shown = render(&r);
        assert!(shown.contains("instances.work.token"), "{shown}");
        assert!(shown.contains("config.json.bak-20260101T000000"));
        let steps = r["next_steps"].to_string();
        assert!(steps.contains("loopx secret migrate") && steps.contains("old copy"));
        assert!(!format!("{r}{shown}").contains("glpat-"));
        for p in [&dir.join("config.json"), &backup] {
            assert_eq!(std::fs::read_to_string(p).unwrap(), text);
        }
    }

    #[test]
    fn empty_machine_is_not_ready_and_says_what_to_do() {
        let f = fx();
        let r = check(&f.env);
        assert_eq!(r["ready"], false);
        assert_eq!(r["ai_clis"]["claude"]["found"], false);
        assert_eq!(r["gitlab_config"]["exists"], false);
        assert_eq!(r["backend"]["running"], false);
        let steps = r["next_steps"].to_string();
        assert!(steps.contains("Install an AI CLI"));
        assert!(steps.contains("projects.json"));
        assert!(render(&r).contains("Not ready"));
    }

    #[test]
    fn finds_clis_and_their_versions_on_the_given_path() {
        let f = fx();
        script(&f.bin, "claude", "echo '2.1.0 (Claude Code)'");
        script(&f.bin, "codex", "echo 'codex-cli 0.9.1'");
        let r = check(&f.env);
        assert_eq!(r["ai_clis"]["claude"]["version"], "2.1.0 (Claude Code)");
        assert_eq!(r["ai_clis"]["codex"]["version"], "codex-cli 0.9.1");
        assert_eq!(
            r["ai_clis"].as_object().unwrap().len(),
            ai_cli_config::VALID_CLIS.len()
        );
        assert_eq!(r["selected_cli"], "claude");
        assert_eq!(r["ready"], true);
    }

    #[test]
    fn reports_every_cli_including_cursor_under_either_binary_name() {
        let f = fx();
        script(&f.bin, "gemini", "echo 'gemini 1.0'");
        script(&f.bin, "kimi", "echo 'kimi 2.0'");
        script(&f.bin, "agent", "echo 'agent 3.0'");
        script(&f.bin, "grok", "echo 'grok 0.4.0'");
        let r = check(&f.env);
        for cli in ai_cli_config::VALID_CLIS {
            assert!(r["ai_clis"].get(cli).is_some(), "{cli}");
        }
        assert_eq!(r["ai_clis"]["gemini"]["version"], "gemini 1.0");
        assert_eq!(r["ai_clis"]["kimi"]["version"], "kimi 2.0");
        assert_eq!(r["ai_clis"]["cursor"]["version"], "agent 3.0");
        assert_eq!(r["ai_clis"]["grok"]["version"], "grok 0.4.0");
        assert_eq!(r["ai_clis"]["claude"]["found"], false);
        let text = render(&r);
        assert!(text.contains("cursor") && text.contains("kimi"));
    }

    #[test]
    fn ready_when_only_the_selected_cli_is_installed() {
        let f = fx();
        script(&f.bin, "kimi", "echo 1");
        std::fs::create_dir_all(&f.env.loop_home).unwrap();
        std::fs::write(f.env.loop_home.join("ai_cli.json"), r#"{"cli":"kimi"}"#).unwrap();
        let r = check(&f.env);
        assert_eq!(r["ready"], true);
        assert_eq!(r["ai_clis"]["codex"]["found"], false);
    }

    #[test]
    fn a_hanging_version_check_times_out_but_the_cli_still_counts_as_found() {
        let f = fx();
        script(&f.bin, "claude", "exec sleep 30");
        let start = std::time::Instant::now();
        let r = check(&f.env);
        assert!(start.elapsed() < Duration::from_secs(15));
        assert_eq!(r["ai_clis"]["claude"]["found"], true);
        assert!(r["ai_clis"]["claude"]["version"].is_null());
    }

    #[test]
    fn selected_cli_follows_ai_cli_json() {
        let f = fx();
        script(&f.bin, "claude", "echo 1");
        std::fs::create_dir_all(&f.env.loop_home).unwrap();
        std::fs::write(f.env.loop_home.join("ai_cli.json"), r#"{"cli":"codex"}"#).unwrap();
        let r = check(&f.env);
        assert_eq!(r["selected_cli"], "codex");
        assert_eq!(r["ready"], false);
        let steps = r["next_steps"].to_string();
        assert!(steps.contains("loopx config set ai-cli <cli>") && steps.contains("(claude)"));
    }

    #[test]
    fn credential_files_are_checked_but_never_echoed() {
        let f = fx();
        std::fs::create_dir_all(f.env.home.join(".gitlab")).unwrap();
        std::fs::write(
            f.env.home.join(".gitlab/config.json"),
            r#"{"token":"glpat-SECRET"}"#,
        )
        .unwrap();
        std::fs::create_dir_all(f.env.home.join(".slack")).unwrap();
        std::fs::write(f.env.home.join(".slack/config.json"), "{not json").unwrap();
        let r = check(&f.env);
        assert_eq!(r["gitlab_config"]["valid"], true);
        assert_eq!(r["slack_config"]["exists"], true);
        assert_eq!(r["slack_config"]["valid"], false);
        assert!(!r.to_string().contains("glpat-SECRET"));
        assert!(!render(&r).contains("glpat-SECRET"));
    }

    #[test]
    fn detects_the_skill_dir_and_config_files() {
        let f = fx();
        std::fs::create_dir_all(f.env.home.join(".encore-skills/skills/gitlab-config")).unwrap();
        std::fs::create_dir_all(&f.env.loop_home).unwrap();
        for n in ["projects.json", "loops.json", "topics.json"] {
            std::fs::write(f.env.loop_home.join(n), "{}").unwrap();
        }
        let r = check(&f.env);
        assert_eq!(r["gitlab_skill"]["installed"], true);
        assert_eq!(r["config"]["loops"]["valid"], true);
        assert!(!r["next_steps"].to_string().contains("gitlab-config skill"));
    }

    #[test]
    fn a_live_lock_means_running_and_a_dead_one_is_stale() {
        let f = fx();
        std::fs::create_dir_all(&f.env.loop_home).unwrap();
        let lock = f.env.loop_home.join("loopx.lock");
        let body = |pid: u32| {
            format!(
                r#"{{"pid":{pid},"port":48421,"version":"0.4.0","started_at":"x","token":"tok-SECRET"}}"#
            )
        };
        std::fs::write(&lock, body(std::process::id())).unwrap();
        let r = check(&f.env);
        assert_eq!(r["backend"]["running"], true);
        assert_eq!(r["backend"]["port"], 48421);
        assert!(!r.to_string().contains("tok-SECRET"));

        // A pid that cannot exist (above any real pid_max).
        std::fs::write(&lock, body(4_000_000_000)).unwrap();
        let r = check(&f.env);
        assert_eq!(r["backend"]["running"], false);
        assert_eq!(r["backend"]["stale_lock"], true);
    }

    #[test]
    fn fully_configured_machine_says_all_set() {
        let f = fx();
        script(&f.bin, "claude", "echo 1.0");
        std::fs::create_dir_all(f.env.home.join(".encore-skills/skills/gitlab-config")).unwrap();
        std::fs::create_dir_all(f.env.home.join(".gitlab")).unwrap();
        std::fs::write(f.env.home.join(".gitlab/config.json"), "{}").unwrap();
        std::fs::create_dir_all(f.env.home.join(".slack")).unwrap();
        std::fs::write(f.env.home.join(".slack/config.json"), "{}").unwrap();
        std::fs::create_dir_all(&f.env.loop_home).unwrap();
        for n in ["projects.json", "loops.json", "topics.json"] {
            std::fs::write(f.env.loop_home.join(n), "{}").unwrap();
        }
        std::fs::write(
            f.env.loop_home.join("loopx.lock"),
            format!(
                r#"{{"pid":{},"port":1,"version":"v","started_at":"x","token":"t"}}"#,
                std::process::id()
            ),
        )
        .unwrap();
        crate::scheduler_health::record_tick(
            &crate::scheduler_health::heartbeat_path(&f.env.loop_home),
            chrono::Local::now().naive_local(),
            &[],
        )
        .unwrap();
        let r = check(&f.env);
        assert_eq!(r["next_steps"].as_array().unwrap().len(), 0);
        assert_eq!(r["scheduler"]["state"], "ok");
        assert!(render(&r).contains("All set."));
    }

    #[test]
    fn a_scheduler_that_never_ticked_or_stopped_ticking_gets_a_next_step() {
        let f = fx();
        let r = check(&f.env);
        assert_eq!(r["scheduler"]["state"], "never");
        assert!(render(&r).contains("Scheduler"));
        assert!(r["next_steps"]
            .to_string()
            .contains("loopx scheduler status"));

        let old = chrono::Local::now().naive_local() - chrono::Duration::minutes(30);
        crate::scheduler_health::record_tick(
            &crate::scheduler_health::heartbeat_path(&f.env.loop_home),
            old,
            &[],
        )
        .unwrap();
        let r = check(&f.env);
        assert_eq!(r["scheduler"]["state"], "stale");
        assert!(render(&r).contains("[STALE  ]"));
    }
}
