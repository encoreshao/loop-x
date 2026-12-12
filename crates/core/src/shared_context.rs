//! One home for what AI tools keep between sessions, so switching Claude
//! account or AI tool continues the same work. `<home>/shared/` holds the
//! instructions (CLAUDE.md, AGENTS.md and GEMINI.md all point at one file),
//! skills, and Claude's sessions, memory, plans and tasks; each tool's own path
//! becomes a symlink into it after its contents are merged in.

use crate::config::home_dir;
use serde_json::{Map, Value};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const INSTRUCTIONS: &str = "instructions.md";
const NOTE_MARK: &str = "<!-- loopx:shared-memory -->";
const NOTE: &str = "## Shared memory and task progress\n\nLoopX keeps one memory and one task record for every AI tool and account, so whoever picks up the work next (another account, another AI tool) continues it. At the start of work in a repository, run `loopx shared here`: it prints the task in progress, the session to resume, and what earlier sessions saved.\n\n- Keep `PROGRESS.md` in the folder it prints current: `# <task>` then `## Done`, `## Next` (the very next step first), `## Open questions` and a last line `Updated by <tool/account>, <date>`. Update it after each milestone and before you stop, however you stop. Clear it when the task is finished.\n- Save a durable lesson as a markdown file in the same folder, with a one-line pointer in its MEMORY.md.";

const CLAUDE_ITEMS: [&str; 7] = [
    "projects", "plans", "tasks", "todos", "skills", "agents", "commands",
];

/// One tool path that should point into the shared folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub tool: String,
    pub target: PathBuf,
    pub shared: PathBuf,
}

#[derive(Debug, PartialEq)]
pub enum State {
    Linked,
    Missing,
    Separate,
    Elsewhere(PathBuf),
}

pub fn shared_root() -> PathBuf {
    home_dir().join("shared")
}

/// Every link for the AI tools installed under `user_home`: each Claude
/// account in `ai_cli.json` (turned-off ones too), Codex and Gemini.
pub fn links(
    ai_cli: &Map<String, Value>,
    user_home: &Path,
    codex_home: Option<PathBuf>,
    root: &Path,
) -> Vec<Link> {
    let mut claude_dirs = vec![user_home.join(".claude")];
    for entry in ai_cli
        .get("claude_accounts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(dir) = entry.get("config_dir").and_then(Value::as_str) {
            let dir = match dir.trim().strip_prefix("~/") {
                Some(rest) => user_home.join(rest),
                None => PathBuf::from(dir.trim()),
            };
            if !claude_dirs.contains(&dir) {
                claude_dirs.push(dir);
            }
        }
    }
    let mut tools: Vec<(String, PathBuf, &str, &[&str])> = claude_dirs
        .into_iter()
        .map(|d| ("claude".to_string(), d, "CLAUDE.md", &CLAUDE_ITEMS[..]))
        .collect();
    tools.push((
        "codex".into(),
        codex_home.unwrap_or_else(|| user_home.join(".codex")),
        "AGENTS.md",
        &["skills", "prompts"],
    ));
    tools.push((
        "gemini".into(),
        user_home.join(".gemini"),
        "GEMINI.md",
        &["skills"],
    ));

    let mut out = Vec::new();
    for (tool, dir, instructions, items) in tools.into_iter().filter(|t| t.1.is_dir()) {
        out.push(Link {
            tool: tool.clone(),
            target: dir.join(instructions),
            shared: root.join(INSTRUCTIONS),
        });
        for item in items {
            out.push(Link {
                tool: tool.clone(),
                target: dir.join(item),
                shared: root.join(item),
            });
        }
    }
    out
}

pub fn state(l: &Link) -> State {
    match fs::symlink_metadata(&l.target) {
        Err(_) => State::Missing,
        Ok(m) if m.file_type().is_symlink() => match fs::read_link(&l.target) {
            Ok(to) if to == l.shared => State::Linked,
            Ok(to) => State::Elsewhere(to),
            Err(_) => State::Elsewhere(PathBuf::new()),
        },
        Ok(_) => State::Separate,
    }
}

fn is_file_link(l: &Link) -> bool {
    l.shared.extension().is_some()
}

/// Merges the tool's copy into the shared folder and leaves a symlink in its
/// place. Nothing is deleted: a conflicting older file goes under `backup`, and
/// a tool's instructions are appended to the shared ones and backed up too. A
/// symlink pointing somewhere else is left alone.
pub fn link(l: &Link, backup: &Path) -> io::Result<State> {
    let before = state(l);
    match before {
        State::Linked | State::Elsewhere(_) => return Ok(before),
        State::Missing => {
            if let Some(parent) = l.target.parent() {
                fs::create_dir_all(parent)?;
            }
            if is_file_link(l) {
                if !l.shared.exists() {
                    fs::create_dir_all(l.shared.parent().unwrap_or(Path::new("/")))?;
                    fs::write(&l.shared, "")?;
                }
            } else {
                fs::create_dir_all(&l.shared)?;
            }
        }
        State::Separate if is_file_link(l) => merge_instructions(&l.target, &l.shared, backup)?,
        State::Separate => {
            merge_dir(&l.target, &l.shared, &backup.join(backup_name(&l.target)))?;
            fs::remove_dir(&l.target)?;
        }
    }
    std::os::unix::fs::symlink(&l.shared, &l.target)?;
    Ok(before)
}

/// Replaces the symlink with a copy of the shared content; the shared folder
/// keeps its own.
pub fn unlink(l: &Link) -> io::Result<bool> {
    if state(l) != State::Linked {
        return Ok(false);
    }
    fs::remove_file(&l.target)?;
    if l.shared.is_dir() {
        crate::worktree_include::copy_dir(&l.shared, &l.target)?;
    } else if l.shared.exists() {
        fs::copy(&l.shared, &l.target)?;
    }
    Ok(true)
}

/// Adds the shared-memory note to the shared instructions once.
pub fn ensure_note(root: &Path) -> io::Result<()> {
    let path = root.join(INSTRUCTIONS);
    let text = fs::read_to_string(&path).unwrap_or_default();
    if text.contains(NOTE_MARK) {
        return Ok(());
    }
    fs::create_dir_all(root)?;
    let sep = if text.trim().is_empty() { "" } else { "\n\n" };
    fs::write(
        &path,
        format!("{}{sep}{NOTE_MARK}\n{NOTE}\n", text.trim_end()),
    )
}

/// Claude's memory folder for `cwd` inside the shared projects folder.
pub fn project_memory_dir(root: &Path, cwd: &Path) -> PathBuf {
    root.join("projects").join(claude_slug(cwd)).join("memory")
}

/// The folder name Claude gives `cwd` under `projects/`.
pub fn claude_slug(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// What `loopx shared here` prints: the task in progress, the newest Claude
/// session for `cwd` (resumable from any account), and the memory index.
pub fn here_report(root: &Path, cwd: &Path) -> String {
    let dir = project_memory_dir(root, cwd);
    let read = |name: &str| {
        fs::read_to_string(dir.join(name))
            .ok()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
    };
    let latest_session = dir.parent().and_then(|sessions| {
        fs::read_dir(sessions)
            .ok()?
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .max()
            .and_then(|(_, p)| Some(p.file_stem()?.to_string_lossy().into_owned()))
    });
    let mut out = format!("Shared folder for this directory: {}\n", dir.display());
    out += &format!(
        "\n# Task in progress (PROGRESS.md)\n\n{}\n",
        read("PROGRESS.md").unwrap_or_else(|| "None recorded.".into())
    );
    if let Some(id) = latest_session {
        out += &format!("\n# Last Claude session\n\nclaude --resume {id}\n");
    }
    out += &format!(
        "\n# Memory (MEMORY.md)\n\n{}\n",
        read("MEMORY.md").unwrap_or_else(|| "Nothing saved yet.".into())
    );
    out
}

fn backup_name(target: &Path) -> String {
    target
        .to_string_lossy()
        .trim_start_matches('/')
        .replace('/', "_")
}

fn merge_instructions(target: &Path, shared: &Path, backup: &Path) -> io::Result<()> {
    fs::create_dir_all(backup)?;
    fs::copy(target, backup.join(backup_name(target)))?;
    if !shared.exists() {
        fs::create_dir_all(shared.parent().unwrap_or(Path::new("/")))?;
        return fs::rename(target, shared);
    }
    let theirs = fs::read_to_string(target)?;
    let ours = fs::read_to_string(shared)?;
    if !ours.contains(theirs.trim()) {
        let sep = if ours.trim().is_empty() { "" } else { "\n\n" };
        fs::write(
            shared,
            format!(
                "{}{sep}<!-- merged from {} -->\n{}\n",
                ours.trim_end(),
                target.display(),
                theirs.trim()
            ),
        )?;
    }
    fs::remove_file(target)
}

fn merge_dir(src: &Path, dst: &Path, backup: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let (from, to) = (entry.path(), dst.join(entry.file_name()));
        let from_dir = entry.file_type()?.is_dir();
        let Ok(existing) = fs::symlink_metadata(&to) else {
            fs::rename(&from, &to)?;
            continue;
        };
        if from_dir && existing.is_dir() {
            merge_dir(&from, &to, &backup.join(entry.file_name()))?;
            fs::remove_dir(&from)?;
            continue;
        }
        if !from_dir && existing.is_file() && fs::read(&from)? == fs::read(&to)? {
            fs::remove_file(&from)?;
            continue;
        }
        fs::create_dir_all(backup)?;
        let newer = |p: &Path| fs::symlink_metadata(p).and_then(|m| m.modified()).ok();
        if newer(&from) > newer(&to) {
            fs::rename(&to, backup.join(entry.file_name()))?;
            fs::rename(&from, &to)?;
        } else {
            fs::rename(&from, backup.join(entry.file_name()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write(p: &Path, s: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }

    fn cfg(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() {
                out.extend(walk(&e.path()));
            } else {
                out.push(e.path());
            }
        }
        out
    }

    #[test]
    fn links_cover_installed_tools_and_every_claude_account() {
        let d = tempfile::tempdir().unwrap();
        let (home, root) = (d.path().join("u"), d.path().join("shared"));
        for dir in [".claude", ".claude-work", ".codex"] {
            fs::create_dir_all(home.join(dir)).unwrap();
        }
        let ai = cfg(json!({"claude_accounts": [
            {"name": "w", "config_dir": "~/.claude-work", "enabled": false},
            {"name": "gone", "config_dir": "/nowhere/x"}
        ]}));
        let all = links(&ai, &home, None, &root);
        let targets: Vec<_> = all.iter().map(|l| l.target.clone()).collect();
        assert!(targets.contains(&home.join(".claude-work/projects")));
        assert!(targets.contains(&home.join(".codex/AGENTS.md")));
        assert!(!targets.iter().any(|t| t.starts_with(home.join(".gemini"))));
        assert!(!targets.iter().any(|t| t.starts_with("/nowhere")));
        let agents = all
            .iter()
            .find(|l| l.target.ends_with("AGENTS.md"))
            .unwrap();
        assert_eq!(agents.shared, root.join(INSTRUCTIONS));
    }

    #[test]
    fn two_accounts_end_up_sharing_one_folder_without_losing_a_file() {
        let d = tempfile::tempdir().unwrap();
        let (root, backup) = (d.path().join("shared"), d.path().join("bk"));
        let a = d.path().join("a/projects");
        let b = d.path().join("b/projects");
        write(&a.join("p/memory/MEMORY.md"), "from a");
        write(&a.join("p/s1.jsonl"), "one");
        write(&b.join("p/s2.jsonl"), "two");
        write(&b.join("p/memory/MEMORY.md"), "from b");
        let mk = |t: &Path| Link {
            tool: "claude".into(),
            target: t.to_path_buf(),
            shared: root.join("projects"),
        };
        assert_eq!(link(&mk(&a), &backup).unwrap(), State::Separate);
        assert_eq!(link(&mk(&b), &backup).unwrap(), State::Separate);
        assert_eq!(state(&mk(&a)), State::Linked);
        assert_eq!(state(&mk(&b)), State::Linked);
        let p = root.join("projects/p");
        assert_eq!(fs::read_to_string(a.join("p/s2.jsonl")).unwrap(), "two");
        assert!(p.join("s1.jsonl").exists() && p.join("s2.jsonl").exists());
        let kept = fs::read_to_string(p.join("memory/MEMORY.md")).unwrap();
        let other = if kept == "from a" { "from b" } else { "from a" };
        assert!(walk(&backup)
            .iter()
            .any(|f| fs::read_to_string(f).unwrap() == other));
        assert_eq!(link(&mk(&a), &backup).unwrap(), State::Linked);
    }

    #[test]
    fn instructions_from_each_tool_are_merged_into_one_file() {
        let d = tempfile::tempdir().unwrap();
        let (root, backup) = (d.path().join("shared"), d.path().join("bk"));
        let claude = d.path().join(".claude/CLAUDE.md");
        let codex = d.path().join(".codex/AGENTS.md");
        write(&claude, "Use tabs.");
        write(&codex, "Run tests first.");
        let mk = |t: &Path| Link {
            tool: "x".into(),
            target: t.to_path_buf(),
            shared: root.join(INSTRUCTIONS),
        };
        link(&mk(&claude), &backup).unwrap();
        link(&mk(&codex), &backup).unwrap();
        ensure_note(&root).unwrap();
        ensure_note(&root).unwrap();
        let text = fs::read_to_string(&codex).unwrap();
        assert!(text.starts_with("Use tabs."));
        assert!(text.contains("Run tests first."));
        assert_eq!(text.matches(NOTE_MARK).count(), 1);
        assert_eq!(walk(&backup).len(), 2);
    }

    #[test]
    fn a_missing_path_is_linked_and_unlink_leaves_a_copy() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("shared");
        let l = Link {
            tool: "gemini".into(),
            target: d.path().join(".gemini/skills"),
            shared: root.join("skills"),
        };
        link(&l, &d.path().join("bk")).unwrap();
        write(&l.target.join("s/SKILL.md"), "x");
        assert!(root.join("skills/s/SKILL.md").exists());
        assert!(unlink(&l).unwrap());
        assert_eq!(state(&l), State::Separate);
        assert!(l.target.join("s/SKILL.md").exists());
        assert!(root.join("skills/s/SKILL.md").exists());
    }

    #[test]
    fn a_symlink_to_somewhere_else_is_left_alone() {
        let d = tempfile::tempdir().unwrap();
        let target = d.path().join("skills");
        std::os::unix::fs::symlink("/elsewhere", &target).unwrap();
        let l = Link {
            tool: "codex".into(),
            target: target.clone(),
            shared: d.path().join("shared/skills"),
        };
        assert!(matches!(link(&l, d.path()).unwrap(), State::Elsewhere(_)));
        assert_eq!(fs::read_link(&target).unwrap(), PathBuf::from("/elsewhere"));
    }

    #[test]
    fn here_shows_progress_the_newest_session_and_memory() {
        let d = tempfile::tempdir().unwrap();
        let cwd = Path::new("/w/repo");
        assert!(here_report(d.path(), cwd).contains("None recorded."));
        let mem = project_memory_dir(d.path(), cwd);
        write(
            &mem.join("PROGRESS.md"),
            "# Add login\n## Next\n- wire the form",
        );
        write(&mem.join("MEMORY.md"), "- [x](x.md) note");
        write(&mem.parent().unwrap().join("old-1234.jsonl"), "");
        std::thread::sleep(std::time::Duration::from_millis(20));
        write(&mem.parent().unwrap().join("new-5678.jsonl"), "");
        let out = here_report(d.path(), cwd);
        assert!(out.contains("- wire the form"));
        assert!(out.contains("claude --resume new-5678"));
        assert!(out.contains("- [x](x.md) note"));
    }

    #[test]
    fn memory_dir_uses_claudes_project_slug() {
        assert_eq!(
            project_memory_dir(Path::new("/s"), Path::new("/Users/me/my.app_x")),
            PathBuf::from("/s/projects/-Users-me-my-app-x/memory")
        );
    }
}
