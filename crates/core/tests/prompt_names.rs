//! Prompts, runner prompt strings, shell scripts and the Mac app must use the
//! new `loopx` command names. `cli_aliases::ALIASES` is the source of truth
//! for what counts as old.

use loopx_core::cli_aliases::{Alias, ALIASES};
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn walk(p: &Path, out: &mut Vec<PathBuf>) {
    if p.file_name().is_some_and(|n| n == ".build") {
        return;
    }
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

/// A shell call through a variable naming the binary (`"$LOOPX" verb`,
/// `${LOOPX_BIN} verb`) reads as `loopx verb`.
fn shell_vars_as_loopx(line: &str) -> String {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#""?\$\{?[A-Za-z_]*(?i:loopx)[A-Za-z_]*\}?"?"#).unwrap());
    RE.replace_all(line, "loopx").into_owned()
}

/// Swift argv arrays: the string literals of each `["a", "b", ...]`, which
/// the app hands to the binary (`runLoopx(["status", "set", ...])`).
fn swift_arrays(line: &str) -> Vec<Vec<String>> {
    static ARRAY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"\[\s*("(?:[^"\\]|\\.)*"(?:\s*,\s*"(?:[^"\\]|\\.)*")*)"#).unwrap()
    });
    static LIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""((?:[^"\\]|\\.)*)""#).unwrap());
    ARRAY
        .captures_iter(line)
        .map(|c| LIT.captures_iter(&c[1]).map(|l| l[1].to_string()).collect())
        .collect()
}

fn scan_swift_line(line: &str) -> Option<String> {
    if line.contains("old-name: ok") {
        return None;
    }
    swift_arrays(line)
        .iter()
        .find_map(|a| old_spelling(a))
        .or_else(|| scan_line(line))
}

fn scan_line(line: &str) -> Option<String> {
    if line.contains("old-name: ok") {
        return None;
    }
    let line = &shell_vars_as_loopx(line);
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
            // `backfill${C_RESET}"`: a shell expansion glued on is not the word.
            .map(|t| t.split("${").next().unwrap_or_default())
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
        "bin/scripts",
        "macos",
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
        let scan = if rel.ends_with(".swift") {
            scan_swift_line
        } else {
            scan_line
        };
        for (n, line) in text.lines().enumerate() {
            if let Some(o) = scan(line) {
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
    // Shell: the binary through a variable.
    assert!(scan_line(r#"  LOOP_ENGINEERING_HOME="$DIR" "$LOOPX" ledger backfill \"#).is_some());
    assert!(scan_line("retry with: $LOOPX ledger backfill").is_some());
    assert!(scan_line("retry with: $LOOPX ledger backfill${C_RESET}\"").is_some());
    assert!(scan_line(r#""${LOOPX_BIN}" event backfill"#).is_none());
    assert!(scan_line(r#"VERSION="$("$LOOPX_BIN" --version)""#).is_none());
    // Swift argv arrays.
    assert!(scan_swift_line(r#"try backend.run(["status", "write", "running"])"#).is_some());
    assert!(scan_swift_line(r#"try backend.run(["status", "set", "running"])"#).is_none());
    assert!(scan_swift_line(r#"runLoopx(["app", "launched"])"#).is_none());
    assert!(scan_swift_line(r#"p.arguments = ["serve", "--port", "0"]"#).is_none());
}
