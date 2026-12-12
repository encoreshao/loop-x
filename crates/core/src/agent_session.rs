use std::path::{Path, PathBuf};

use serde_json::{json, Value};

pub const EVENT_TYPE: &str = "issue.agent_session";

#[derive(Debug, Clone, PartialEq)]
pub struct AgentSession {
    pub cli: String,
    pub session_id: String,
    pub cwd: PathBuf,
    pub config_dir: Option<PathBuf>,
}

impl AgentSession {
    pub fn new(cli: &str, session_id: &str, cwd: &Path, config_dir: Option<&Path>) -> Option<Self> {
        crate::agents::capabilities(cli).resume?;
        let id_ok = (8..=64).contains(&session_id.len())
            && session_id.starts_with(|c: char| c.is_ascii_alphanumeric())
            && session_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-');
        if !id_ok || !safe_abs_path(cwd) || !config_dir.is_none_or(safe_abs_path) {
            return None;
        }
        Some(Self {
            cli: cli.to_string(),
            session_id: session_id.to_string(),
            cwd: cwd.to_path_buf(),
            config_dir: config_dir.map(Path::to_path_buf),
        })
    }

    pub fn from_claude_envelope(v: &Value, cwd: &Path, config_dir: Option<&Path>) -> Option<Self> {
        Self::new("claude", v.get("session_id")?.as_str()?, cwd, config_dir)
    }

    pub fn from_codex_stderr(stderr: &str, cwd: &Path, config_dir: Option<&Path>) -> Option<Self> {
        let id = stderr
            .lines()
            .find_map(|l| l.trim().strip_prefix("session id:"))?
            .trim();
        Self::new("codex", id, cwd, config_dir)
    }

    pub fn to_event_data(&self) -> Value {
        json!({
            "cli": self.cli,
            "session_id": self.session_id,
            "cwd": self.cwd.to_string_lossy(),
            "config_dir": self.config_dir.as_ref().map(|p| p.to_string_lossy().into_owned()),
        })
    }

    pub fn from_event_data(v: &Value) -> Option<Self> {
        let config_dir = match v.get("config_dir") {
            None | Some(Value::Null) => None,
            Some(d) => Some(PathBuf::from(d.as_str()?)),
        };
        Self::new(
            v.get("cli")?.as_str()?,
            v.get("session_id")?.as_str()?,
            Path::new(v.get("cwd")?.as_str()?),
            config_dir.as_deref(),
        )
    }

    pub fn resume_command(&self) -> String {
        let caps = crate::agents::capabilities(&self.cli);
        let (Some(env_var), Some(invocation)) = (caps.config_dir_env, caps.resume) else {
            unreachable!("AgentSession::new admits only resumable CLIs with a config dir")
        };
        let env = match &self.config_dir {
            Some(d) => format!("{env_var}='{}' ", d.display()),
            None => format!("env -u {env_var} "),
        };
        format!(
            "cd '{}' && {env}{invocation} {}",
            self.cwd.display(),
            self.session_id
        )
    }

    /// Claude's transcript of this session in `config_dir` (`None`: `~/.claude`).
    pub fn claude_transcript(&self, config_dir: Option<&Path>, home: &Path) -> PathBuf {
        config_dir
            .map_or_else(|| home.join(".claude"), Path::to_path_buf)
            .join("projects")
            .join(crate::shared_context::claude_slug(&self.cwd))
            .join(format!("{}.jsonl", self.session_id))
    }

    /// Copies the transcript into another account's folder, so `claude --resume`
    /// finds the whole conversation there. Accounts sharing one folder need no copy.
    pub fn carry_claude_transcript(&self, to: Option<&Path>, home: &Path) -> std::io::Result<()> {
        let from = self.claude_transcript(self.config_dir.as_deref(), home);
        let dest = self.claude_transcript(to, home);
        if std::fs::canonicalize(&dest).ok() == Some(std::fs::canonicalize(&from)?) {
            return Ok(());
        }
        std::fs::create_dir_all(dest.parent().unwrap_or(Path::new("/")))?;
        std::fs::copy(&from, &dest).map(|_| ())
    }

    pub fn write_command_file(&self, dir: &Path, name: &str) -> std::io::Result<PathBuf> {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(dir)?;
        let path = dir.join(name);
        let body = format!(
            "#!/bin/sh\n{}\nexec \"${{SHELL:-/bin/zsh}}\" -l\n",
            self.resume_command()
        );
        std::fs::write(&path, body)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
        Ok(path)
    }
}

fn safe_abs_path(p: &Path) -> bool {
    let s = p.to_string_lossy();
    p.is_absolute() && !s.contains('\'') && !s.contains('\n')
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "3f1c9a2e-0b7d-4c1e-9a55-2b8f1d0c7e11";

    fn claude() -> AgentSession {
        AgentSession::new("claude", ID, Path::new("/Users/a/loopx"), None).unwrap()
    }

    #[test]
    fn a_transcript_is_carried_to_another_account_and_not_onto_itself() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path();
        let work = home.join(".claude-work");
        let s = AgentSession::new("claude", ID, Path::new("/w/my.repo"), None).unwrap();
        let from = s.claude_transcript(None, home);
        assert!(from.ends_with(format!(".claude/projects/-w-my-repo/{ID}.jsonl")));
        std::fs::create_dir_all(from.parent().unwrap()).unwrap();
        std::fs::write(&from, "{}\n").unwrap();
        s.carry_claude_transcript(Some(&work), home).unwrap();
        assert_eq!(
            std::fs::read_to_string(s.claude_transcript(Some(&work), home)).unwrap(),
            "{}\n"
        );
        s.carry_claude_transcript(None, home).unwrap();
        assert_eq!(std::fs::read_to_string(&from).unwrap(), "{}\n");
        let gone = AgentSession::new("claude", "deadbeef-1", Path::new("/w"), None).unwrap();
        assert!(gone.carry_claude_transcript(Some(&work), home).is_err());
    }

    #[test]
    fn claude_envelope_yields_a_session() {
        let v = json!({"type":"result","session_id":ID});
        let s = AgentSession::from_claude_envelope(&v, Path::new("/x"), None).unwrap();
        assert_eq!(s.cli, "claude");
        assert_eq!(s.session_id, ID);
    }

    #[test]
    fn codex_stderr_header_yields_a_session() {
        let err = "workdir: /x\nmodel: gpt-5\nsession id: 0199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b\n";
        let s = AgentSession::from_codex_stderr(err, Path::new("/x"), None).unwrap();
        assert_eq!(s.cli, "codex");
        assert_eq!(s.session_id, "0199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b");
    }

    #[test]
    fn codex_without_header_is_none() {
        assert!(AgentSession::from_codex_stderr("model: gpt-5\n", Path::new("/x"), None).is_none());
    }

    #[test]
    fn rejects_unsafe_values() {
        let ok = Path::new("/x");
        assert!(AgentSession::new("claude", "abc'; rm -rf ~", ok, None).is_none());
        assert!(AgentSession::new("claude", "short", ok, None).is_none());
        assert!(AgentSession::new("claude", ID, Path::new("relative/dir"), None).is_none());
        assert!(AgentSession::new("claude", ID, Path::new("/tmp/it's"), None).is_none());
        assert!(AgentSession::new("claude", ID, Path::new("/tmp/a\nb"), None).is_none());
        assert!(AgentSession::new("claude", ID, ok, Some(Path::new("rel"))).is_none());
        assert!(AgentSession::new("claude", ID, ok, Some(Path::new("/a'b"))).is_none());
        assert!(AgentSession::new("other", ID, ok, None).is_none());
        assert!(AgentSession::new("claude", "--dangerously-skip-permissions", ok, None).is_none());
        assert!(AgentSession::new("claude", "-abcdefgh", ok, None).is_none());
        assert!(AgentSession::new("claude", &"a".repeat(64), ok, None).is_some());
        assert!(AgentSession::new("claude", &"a".repeat(65), ok, None).is_none());
        assert!(AgentSession::new("claude", &"a".repeat(7), ok, None).is_none());
    }

    #[test]
    fn codex_stderr_cannot_yield_a_flag_like_id() {
        let err = "session id: --dangerously-bypass-approvals-and-sandbox\n";
        assert!(AgentSession::from_codex_stderr(err, Path::new("/x"), None).is_none());
    }

    #[test]
    fn resume_command_for_the_default_account() {
        assert_eq!(
            claude().resume_command(),
            format!("cd '/Users/a/loopx' && env -u CLAUDE_CONFIG_DIR claude --resume {ID}")
        );
    }

    #[test]
    fn resume_command_for_another_account() {
        let c = AgentSession::new(
            "claude",
            ID,
            Path::new("/Users/a/loopx"),
            Some(Path::new("/Users/a/.claude-2")),
        )
        .unwrap();
        assert_eq!(
            c.resume_command(),
            format!("cd '/Users/a/loopx' && CLAUDE_CONFIG_DIR='/Users/a/.claude-2' claude --resume {ID}")
        );
        let x = AgentSession::new(
            "codex",
            ID,
            Path::new("/Users/a/loopx"),
            Some(Path::new("/Users/a/.codex-2")),
        )
        .unwrap();
        assert_eq!(
            x.resume_command(),
            format!("cd '/Users/a/loopx' && CODEX_HOME='/Users/a/.codex-2' codex resume {ID}")
        );
    }

    #[test]
    fn resume_command_unsets_codex_home_for_the_default_codex_account() {
        let x = AgentSession::new("codex", ID, Path::new("/x"), None).unwrap();
        assert_eq!(
            x.resume_command(),
            format!("cd '/x' && env -u CODEX_HOME codex resume {ID}")
        );
    }

    #[test]
    fn quotes_a_cwd_with_spaces() {
        let s = AgentSession::new("claude", ID, Path::new("/Users/a b/loopx"), None).unwrap();
        assert_eq!(
            s.resume_command(),
            format!("cd '/Users/a b/loopx' && env -u CLAUDE_CONFIG_DIR claude --resume {ID}")
        );
    }

    #[test]
    fn event_data_round_trips() {
        let s = AgentSession::new("claude", ID, Path::new("/x"), Some(Path::new("/y"))).unwrap();
        assert_eq!(AgentSession::from_event_data(&s.to_event_data()), Some(s));
        let d = claude().to_event_data();
        assert!(d["config_dir"].is_null());
        assert_eq!(AgentSession::from_event_data(&d), Some(claude()));
    }

    #[test]
    fn forged_event_data_is_refused() {
        let v = json!({"cli":"claude","session_id":"abcdefgh;ls","cwd":"/x","config_dir":null});
        assert!(AgentSession::from_event_data(&v).is_none());
    }

    #[test]
    fn writes_an_executable_command_file() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("nested");
        let path = claude().write_command_file(&dir, "resume.command").unwrap();
        assert_eq!(path, dir.join("resume.command"));
        let body = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            body,
            format!(
                "#!/bin/sh\ncd '/Users/a/loopx' && env -u CLAUDE_CONFIG_DIR claude --resume {ID}\nexec \"${{SHELL:-/bin/zsh}}\" -l\n"
            )
        );
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
}
