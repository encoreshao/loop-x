//! Prompts and runner prompt strings must use the new `loopx` command names.
//! `cli_aliases::ALIASES` is the source of truth for what counts as old.

use loopx_core::cli_aliases::{Alias, ALIASES};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn walk(p: &Path, out: &mut Vec<PathBuf>) {
    if p.is_file() {
        out.push(p.to_path_buf());
    } else if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            walk(&e.path(), out);
        }
    }
}

/// The old spelling `tokens` start with, if any: the longest alias whose old
/// tokens are a prefix and whose new tokens do not start the same way.
fn old_spelling(tokens: &[String]) -> Option<String> {
    let mut best: Option<&Alias> = None;
    for a in ALIASES {
        if a.old.len() <= tokens.len()
            && a.old.iter().zip(tokens).all(|(o, t)| o == t)
            && best.is_none_or(|b| a.old.len() > b.old.len())
        {
            best = Some(a);
        }
    }
    let a = best?;
    if a.new.len() >= a.old.len() && a.new[..a.old.len()] == *a.old {
        return None;
    }
    // `memory get <alias>#<iid>` is the new task-memory read; the old
    // project-lessons form took `<instance> <project_id>`.
    if a.old == ["memory", "get"] && tokens.get(2).is_some_and(|t| t.contains('#')) {
        return None;
    }
    Some(a.old.join(" "))
}

fn scan_line(line: &str) -> Option<String> {
    if line.contains("old-name: ok") {
        return None;
    }
    let mut from = 0;
    while let Some(i) = line[from..].find("loopx ") {
        let start = from + i;
        from = start + 6;
        if start > 0 {
            let prev = line.as_bytes()[start - 1] as char;
            if prev.is_ascii_alphanumeric() || prev == '-' || prev == '_' || prev == '/' {
                continue;
            }
        }
        let tokens: Vec<String> = line[from..]
            .split_whitespace()
            .take(4)
            .map(|t| {
                t.trim_matches(|c: char| {
                    matches!(c, '`' | '"' | '\'' | ',' | ';' | ')' | '(' | '\\')
                })
                .trim_end_matches(['.', ':'])
                .to_string()
            })
            .collect();
        if let Some(o) = old_spelling(&tokens) {
            return Some(o);
        }
    }
    None
}

#[test]
fn no_old_command_spellings_in_prompt_sources() {
    let root = root();
    let mut files = vec![];
    for d in [
        "instructions",
        "loops",
        "templates",
        "config",
        "crates/core/src",
        "crates/server/src",
    ] {
        walk(&root.join(d), &mut files);
    }
    let mut hits = vec![];
    for f in files {
        let rel = f.strip_prefix(&root).unwrap().to_string_lossy().to_string();
        if rel.ends_with("cli_aliases.rs") || rel.ends_with("agent_permissions/frozen_0_24.rs") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            if let Some(o) = scan_line(line) {
                hits.push(format!(
                    "{rel}:{}: old spelling `{o}`: {}",
                    n + 1,
                    line.trim()
                ));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "{} old spellings:\n{}",
        hits.len(),
        hits.join("\n")
    );
}

#[test]
fn the_lint_tells_old_from_new() {
    assert!(scan_line("run `loopx memory-store add a 1`").is_some());
    assert!(scan_line("run `loopx memory get web#1`").is_none());
    assert!(scan_line("run `loopx memory get gitlab 12`").is_some());
    assert!(scan_line("loopx mr open x").is_none());
    assert!(scan_line("loopx issue get web#1").is_none());
    assert!(scan_line("loopx gitlab get-issue web 1").is_some());
    assert!(scan_line("loopx gitlab cache x").is_none());
    assert!(scan_line("loopx topic run x").is_some());
    assert!(scan_line("loopx memory-store add // old-name: ok").is_none());
}
