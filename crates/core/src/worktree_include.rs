//! `.worktreeinclude`: the gitignored files and directories a project wants in
//! every loop worktree, one literal path per line at the root of its checkout
//! (the same format Orca reads).

pub const INCLUDE_FILE: &str = ".worktreeinclude";
pub const MAX_INCLUDE_FILE_BYTES: u64 = 64 * 1024;
pub const MAX_INCLUDE_ENTRIES: usize = 200;

/// An entry that was not copied, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Skip {
    pub path: String,
    pub reason: String,
}

/// The normalized, deduplicated paths of a `.worktreeinclude`, in file order,
/// and the lines it refuses.
pub fn parse_include(text: &str) -> (Vec<String>, Vec<Skip>) {
    let mut paths: Vec<String> = Vec::new();
    let mut skips = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let path = normalize(line);
        if let Err(reason) = check_entry(line, path) {
            skips.push(Skip {
                path: line.to_string(),
                reason: reason.to_string(),
            });
            continue;
        }
        if !seen.insert(path.to_string()) {
            continue;
        }
        if paths.len() == MAX_INCLUDE_ENTRIES {
            skips.push(Skip {
                path: line.to_string(),
                reason: format!("only the first {MAX_INCLUDE_ENTRIES} entries are read"),
            });
            break;
        }
        paths.push(path.to_string());
    }
    (paths, skips)
}

fn normalize(line: &str) -> &str {
    let path = line.strip_prefix("./").unwrap_or(line);
    path.strip_suffix('/').unwrap_or(path)
}

fn check_entry(line: &str, path: &str) -> Result<(), &'static str> {
    if line.starts_with('!') || path.contains(['*', '?', '[']) {
        return Err("patterns are not supported; list literal paths");
    }
    if path.starts_with('/') {
        return Err("absolute paths are not allowed");
    }
    if path
        .split('/')
        .any(|s| s.is_empty() || s == "." || s == ".." || s == ".git")
    {
        return Err("the path must stay inside the repository and outside .git");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_literal_paths_and_ignores_comments() {
        let (paths, skips) = parse_include("# c\n\n.env\n./config/storage.yml\nlog/\n.env\n");
        assert_eq!(paths, strs(&[".env", "config/storage.yml", "log"]));
        assert!(skips.is_empty(), "{skips:?}");
    }

    #[test]
    fn parses_crlf_lines() {
        let (paths, skips) = parse_include(".env\r\n.env.test\r\n");
        assert_eq!(paths, strs(&[".env", ".env.test"]));
        assert!(skips.is_empty());
    }

    #[test]
    fn refuses_unsafe_entries() {
        for line in [
            "/etc/hosts",
            "../secret",
            "a/../b",
            "a//b",
            "a/./b",
            ".git/config",
            "sub/.git",
            "*.env",
            "a?",
            "[ab]",
            "!keep",
        ] {
            let (paths, skips) = parse_include(&format!("{line}\n"));
            assert!(paths.is_empty(), "{line} was accepted");
            assert_eq!(skips.len(), 1, "{line}");
            assert_eq!(skips[0].path, line);
        }
    }

    #[test]
    fn reads_at_most_200_entries() {
        let text: String = (0..205).map(|i| format!("f{i}\n")).collect();
        let (paths, skips) = parse_include(&text);
        assert_eq!(paths.len(), MAX_INCLUDE_ENTRIES);
        assert_eq!(paths[199], "f199");
        assert_eq!(skips.len(), 1);
        assert!(skips[0].reason.contains("200"), "{:?}", skips[0]);
    }
}
