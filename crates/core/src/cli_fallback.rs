//! The note a run carries when it moves to the fallback CLI after the selected
//! one hit its usage limit: where the previous attempt stopped, the handoffs it
//! wrote, and the files it changed. The task itself is the run's own prompt,
//! which is never shortened; the note is capped at about 16,000 tokens, its
//! oldest log lines going first.

use std::path::{Path, PathBuf};

/// About 16,000 tokens.
pub const NOTE_MAX_CHARS: usize = 64_000;
const HANDOFF_MAX_CHARS: usize = 6_000;
pub const NOTE_FILE: &str = "cli-fallback.md";

pub struct Handoff<'a> {
    pub loop_name: &'a str,
    pub run_id: &'a str,
    pub from_cli: &'a str,
    pub to_cli: &'a str,
    /// This run's log so far.
    pub log_tail: &'a str,
    pub log_path: &'a Path,
    /// `outputs/handoffs/<run_id>`.
    pub handoffs_dir: &'a Path,
    /// The checkout of each project alias, for the files the run changed.
    pub checkout: &'a dyn Fn(&str) -> Option<PathBuf>,
}

fn cap(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max).collect();
    format!("{kept}\n... (cut)")
}

/// The JSON handoffs the previous attempt wrote, oldest name first.
fn handoffs(dir: &Path) -> Vec<(String, String)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(String, String)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            if !name.ends_with(".json") {
                return None;
            }
            let text = std::fs::read_to_string(e.path()).ok()?;
            Some((name, cap(text.trim(), HANDOFF_MAX_CHARS)))
        })
        .collect();
    files.sort();
    files
}

/// `<alias>-<iid>.json` names an issue handoff.
fn issue_of(name: &str) -> Option<(&str, &str)> {
    let stem = name.strip_suffix(".json")?;
    if stem.starts_with("mr-feedback-") {
        return None;
    }
    let (alias, iid) = stem.rsplit_once('-')?;
    (!alias.is_empty() && !iid.is_empty() && iid.bytes().all(|b| b.is_ascii_digit()))
        .then_some((alias, iid))
}

/// Files this run's checkpoints of the issue changed, from before its first
/// one to its last.
fn changed_files(repo: &Path, iid: &str, run_id: &str) -> Vec<String> {
    let Ok(points) = crate::checkpoints::list(repo, iid) else {
        return Vec::new();
    };
    let ours: Vec<_> = points.iter().filter(|c| c.run_id == run_id).collect();
    let (Some(first), Some(last)) = (ours.first(), ours.last()) else {
        return Vec::new();
    };
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args([
            "diff",
            "--name-only",
            &format!("{}^", first.commit),
            &last.commit,
        ])
        .output();
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

pub fn handoff_note(h: &Handoff) -> String {
    let head = format!(
        "# AI CLI fallback handoff\n\n\
         Loop `{loop_name}`, run `{run_id}`. The run was on the AI CLI `{from}`, which reached \
         its usage limit and stopped. You are the same run continuing on `{to}`.\n\n\
         This is a fresh session with no memory of what happened. Before doing anything, check the \
         current state (the worktree and branch, open merge requests, comments already posted, \
         events already emitted) and continue from there. Do not redo work that is already \
         visible in that state, and do not repeat a comment or merge request that already exists. \
         The worktrees were kept as the previous attempt left them.\n",
        loop_name = h.loop_name,
        run_id = h.run_id,
        from = h.from_cli,
        to = h.to_cli,
    );
    let written = handoffs(h.handoffs_dir);
    let mut files = String::new();
    for (name, _) in &written {
        let Some((alias, iid)) = issue_of(name) else {
            continue;
        };
        let Some(repo) = (h.checkout)(alias) else {
            continue;
        };
        let changed = changed_files(&repo, iid, h.run_id);
        if !changed.is_empty() {
            files.push_str(&format!("\n{alias} #{iid}:\n"));
            for f in changed {
                files.push_str(&format!("- {f}\n"));
            }
        }
    }
    let files = if files.is_empty() {
        String::new()
    } else {
        format!("\n## Files the previous attempt changed\n{files}")
    };
    let mut handoff_text = String::new();
    for (name, text) in &written {
        handoff_text.push_str(&format!("\n`{name}`:\n\n```json\n{text}\n```\n"));
    }
    let handoff_text = if handoff_text.is_empty() {
        String::new()
    } else {
        format!("\n## Handoffs the previous attempt wrote\n{handoff_text}")
    };

    let log_intro = format!(
        "\n## Where the previous attempt stopped\n\nThe end of its output (the full log is `{}`):\n\n```\n",
        h.log_path.display()
    );
    let fixed = head.chars().count() + files.chars().count() + log_intro.chars().count() + 5;
    let handoff_text = cap(
        &handoff_text,
        NOTE_MAX_CHARS.saturating_sub(fixed).saturating_sub(4_000),
    );
    let room = NOTE_MAX_CHARS.saturating_sub(fixed + handoff_text.chars().count());
    // The newest lines matter most: drop from the start.
    let mut tail: Vec<&str> = Vec::new();
    let mut used = 0;
    for line in h.log_tail.lines().rev() {
        let n = line.chars().count() + 1;
        if used + n > room {
            break;
        }
        used += n;
        tail.push(line);
    }
    tail.reverse();
    format!(
        "{head}{files}{handoff_text}{log_intro}{}\n```\n",
        tail.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(dir: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@e",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn note(dir: &Path, log: &str, checkout: &dyn Fn(&str) -> Option<PathBuf>) -> String {
        handoff_note(&Handoff {
            loop_name: "issue-loop",
            run_id: "run_1",
            from_cli: "claude",
            to_cli: "codex",
            log_tail: log,
            log_path: Path::new("/logs/day.log"),
            handoffs_dir: &dir.join("handoffs"),
            checkout,
        })
    }

    #[test]
    fn the_note_names_both_clis_the_handoffs_and_the_last_output() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("handoffs");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("web-7.json"),
            r#"{"action": "fix", "summary": "s"}"#,
        )
        .unwrap();
        std::fs::write(dir.join("account-switch.md"), "not a handoff").unwrap();
        let n = note(d.path(), "step 1\nClaude AI usage limit reached", &|_| None);
        assert!(n.contains("on the AI CLI `claude`"), "{n}");
        assert!(n.contains("continuing on `codex`"), "{n}");
        assert!(
            n.contains("`web-7.json`") && n.contains(r#""action": "fix""#),
            "{n}"
        );
        assert!(!n.contains("not a handoff"), "{n}");
        assert!(n.contains("usage limit reached"), "{n}");
        assert!(!n.contains("Files the previous attempt changed"), "{n}");
    }

    #[test]
    fn a_long_log_loses_its_oldest_lines_and_the_note_stays_capped() {
        let d = tempfile::tempdir().unwrap();
        let log: String = (0..20_000).map(|i| format!("line {i}\n")).collect();
        let n = note(d.path(), &log, &|_| None);
        assert!(n.chars().count() <= NOTE_MAX_CHARS, "{}", n.len());
        assert!(n.contains("line 19999"));
        assert!(!n.contains("line 0\n"));
    }

    #[test]
    fn files_come_from_this_runs_checkpoints() {
        let d = tempfile::tempdir().unwrap();
        let repo = d.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        sh(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "1").unwrap();
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-qm", "base"]);
        std::fs::write(repo.join("b.rs"), "fn b() {}").unwrap();
        crate::checkpoints::capture(&repo, "7", "run_1", 1).unwrap();
        std::fs::write(repo.join("c.rs"), "fn c() {}").unwrap();
        crate::checkpoints::capture(&repo, "7", "run_1", 2).unwrap();
        let dir = d.path().join("handoffs");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("web-7.json"), "{}").unwrap();
        let repo_for = repo.clone();
        let n = note(d.path(), "", &move |alias| {
            (alias == "web").then(|| repo_for.clone())
        });
        assert!(n.contains("web #7:\n- b.rs\n- c.rs\n"), "{n}");
    }

    #[test]
    fn issue_handoff_names_are_alias_dash_iid() {
        assert_eq!(issue_of("web-app-12.json"), Some(("web-app", "12")));
        assert_eq!(issue_of("mr-feedback-web-12-abc.json"), None);
        assert_eq!(issue_of("web-x.json"), None);
    }
}
