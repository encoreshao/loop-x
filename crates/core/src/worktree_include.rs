//! `.worktreeinclude`: the gitignored files and directories a project wants in
//! every loop worktree, one literal path per line at the root of its checkout
//! (the same format Orca reads).

use std::path::Path;

pub const INCLUDE_FILE: &str = ".worktreeinclude";
pub const MAX_INCLUDE_FILE_BYTES: u64 = 64 * 1024;
pub const MAX_INCLUDE_ENTRIES: usize = 200;
pub const MAX_COPY_BYTES: u64 = 200 * 1024 * 1024;
pub const MAX_COPY_ENTRIES: u64 = 10_000;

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

/// How much one prepare may still copy.
#[derive(Debug, Clone, Copy)]
struct Budget {
    bytes: u64,
    entries: u64,
}

/// Copies every `.worktreeinclude` entry of `repo` that qualifies into `wt`,
/// and returns every entry it skipped. With `skip_tracked`, a path the
/// worktree's HEAD tracks is skipped.
pub fn apply_include(repo: &Path, wt: &Path, skip_tracked: bool) -> Vec<Skip> {
    apply_include_with(
        repo,
        wt,
        skip_tracked,
        Budget {
            bytes: MAX_COPY_BYTES,
            entries: MAX_COPY_ENTRIES,
        },
    )
}

fn apply_include_with(repo: &Path, wt: &Path, skip_tracked: bool, budget: Budget) -> Vec<Skip> {
    let file = repo.join(INCLUDE_FILE);
    let Ok(meta) = file.symlink_metadata() else {
        return Vec::new();
    };
    let skip = |path: &str, reason: String| Skip {
        path: path.to_string(),
        reason,
    };
    if !meta.is_file() || meta.len() > MAX_INCLUDE_FILE_BYTES {
        return vec![skip(
            INCLUDE_FILE,
            format!(
                "must be a regular file of at most {} KiB",
                MAX_INCLUDE_FILE_BYTES / 1024
            ),
        )];
    }
    let Ok(text) = std::fs::read_to_string(&file) else {
        return vec![skip(INCLUDE_FILE, "is not readable UTF-8 text".into())];
    };
    let Ok(root) = repo.canonicalize() else {
        return Vec::new();
    };
    let (paths, mut skips) = parse_include(&text);
    let mut left = budget;
    for path in paths {
        if let Err(reason) = include_one(&root, wt, &path, skip_tracked, &mut left) {
            skips.push(skip(&path, reason));
        }
    }
    skips
}

/// Copies one entry, or says why it was skipped.
fn include_one(
    root: &Path,
    wt: &Path,
    path: &str,
    skip_tracked: bool,
    left: &mut Budget,
) -> Result<(), String> {
    let src = root.join(path);
    if src.symlink_metadata().is_err() {
        return Err("not found in the checkout".into());
    }
    if !inside(root, &src) {
        return Err("points outside the checkout".into());
    }
    let is_dir = src.is_dir();
    // A dir-only pattern (`secrets/`) matches a path not yet in the worktree
    // only when the path says it is a directory.
    let probe = if is_dir {
        format!("{path}/")
    } else {
        path.to_string()
    };
    if !git_succeeds(wt, &["check-ignore", "-q", "--", &probe]) {
        return Err("not gitignored, so it is not copied".into());
    }
    if skip_tracked && git_succeeds(wt, &["cat-file", "-e", &format!("HEAD:{path}")]) {
        return Err("tracked by the branch".into());
    }
    let dst = wt.join(path);
    if dst
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_symlink())
    {
        return Err("is a symlink in the worktree, so nothing is written through it".into());
    }
    if is_dir && dst.symlink_metadata().is_ok() {
        return Ok(());
    }
    if !is_dir && up_to_date(&src, &dst) {
        return Ok(());
    }
    let need = measure(root, &src)?;
    if need.bytes > left.bytes || need.entries > left.entries {
        return Err(format!(
            "over the copy limit ({} MiB, {} entries per worktree)",
            MAX_COPY_BYTES / (1024 * 1024),
            MAX_COPY_ENTRIES
        ));
    }
    left.bytes -= need.bytes;
    left.entries -= need.entries;
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let copied = if is_dir {
        copy_dir(&src, &dst)
    } else {
        std::fs::copy(&src, &dst).map(|_| ())
    };
    copied.map_err(|e| format!("cannot copy: {e}"))
}

fn inside(root: &Path, p: &Path) -> bool {
    p.canonicalize().is_ok_and(|c| c.starts_with(root))
}

fn git_succeeds(dir: &Path, args: &[&str]) -> bool {
    std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .is_ok_and(|o| o.status.success())
}

fn up_to_date(src: &Path, dst: &Path) -> bool {
    let (Ok(s), Ok(d)) = (src.metadata(), dst.metadata()) else {
        return false;
    };
    let newer = match (s.modified(), d.modified()) {
        (Ok(sm), Ok(dm)) => sm > dm,
        _ => true,
    };
    d.is_file() && s.len() == d.len() && !newer
}

/// The bytes and entries copying `src` takes; an error when a symlink inside
/// it leads outside the checkout.
fn measure(root: &Path, src: &Path) -> Result<Budget, String> {
    let mut need = Budget {
        bytes: 0,
        entries: 0,
    };
    let mut stack = vec![src.to_path_buf()];
    while let Some(p) = stack.pop() {
        need.entries += 1;
        let meta = p
            .symlink_metadata()
            .map_err(|e| format!("cannot read {}: {e}", p.display()))?;
        if meta.file_type().is_symlink() && p != src {
            if !inside(root, &p) {
                return Err(format!(
                    "{} links outside the checkout",
                    p.strip_prefix(root).unwrap_or(&p).display()
                ));
            }
        } else if p.is_dir() {
            let entries =
                std::fs::read_dir(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
            stack.extend(entries.filter_map(|e| e.ok().map(|e| e.path())));
        } else {
            need.bytes += p.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    Ok(need)
}

/// Copies a directory tree; a symlink inside it is recreated as a symlink.
pub(crate) fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let (from, to) = (entry.path(), dst.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            std::os::unix::fs::symlink(std::fs::read_link(&from)?, &to)?;
        } else if kind.is_dir() {
            copy_dir(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.email=t@example.invalid", "-c", "user.name=t"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// A checkout with `gitignore` committed (and `README.md` tracked) and a
    /// worktree of it, both under one temp dir.
    fn repo_and_worktree(gitignore: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let repo = d.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-q"]);
        std::fs::write(repo.join(".gitignore"), gitignore).unwrap();
        std::fs::write(repo.join("README.md"), "hi\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "init"]);
        let wt = d.path().join("wt");
        git(
            &repo,
            &["worktree", "add", "-q", "-b", "issue", wt.to_str().unwrap()],
        );
        (d, repo, wt)
    }

    fn include(repo: &Path, text: &str) {
        std::fs::write(repo.join(INCLUDE_FILE), text).unwrap();
    }

    #[test]
    fn copies_an_ignored_file_and_refreshes_it() {
        let (_d, repo, wt) = repo_and_worktree(".env\n.worktreeinclude\n");
        include(&repo, ".env\n");
        std::fs::write(repo.join(".env"), "A=1\n").unwrap();
        assert_eq!(apply_include(&repo, &wt, false), vec![]);
        assert_eq!(std::fs::read_to_string(wt.join(".env")).unwrap(), "A=1\n");
        std::fs::write(repo.join(".env"), "A=1\nB=22\n").unwrap();
        assert_eq!(apply_include(&repo, &wt, false), vec![]);
        assert_eq!(
            std::fs::read_to_string(wt.join(".env")).unwrap(),
            "A=1\nB=22\n"
        );
    }

    #[test]
    fn copies_an_ignored_directory_once() {
        let (_d, repo, wt) = repo_and_worktree("secrets/\n");
        include(&repo, "secrets/\n");
        std::fs::create_dir_all(repo.join("secrets/nested")).unwrap();
        std::fs::write(repo.join("secrets/a.key"), "a").unwrap();
        std::fs::write(repo.join("secrets/nested/b.key"), "b").unwrap();
        assert_eq!(apply_include(&repo, &wt, false), vec![]);
        assert_eq!(
            std::fs::read_to_string(wt.join("secrets/nested/b.key")).unwrap(),
            "b"
        );
        std::fs::write(wt.join("secrets/local.key"), "mine").unwrap();
        assert_eq!(apply_include(&repo, &wt, false), vec![]);
        assert!(wt.join("secrets/local.key").is_file());
    }

    #[test]
    fn keeps_an_existing_directory() {
        let (_d, repo, wt) = repo_and_worktree("cache/\n");
        include(&repo, "cache\n");
        std::fs::create_dir(repo.join("cache")).unwrap();
        std::fs::write(repo.join("cache/x"), "from checkout").unwrap();
        std::fs::create_dir(wt.join("cache")).unwrap();
        std::fs::write(wt.join("cache/x"), "edited in worktree").unwrap();
        assert_eq!(apply_include(&repo, &wt, false), vec![]);
        assert_eq!(
            std::fs::read_to_string(wt.join("cache/x")).unwrap(),
            "edited in worktree"
        );
    }

    #[test]
    fn skips_tracked_and_unignored() {
        let (_d, repo, wt) = repo_and_worktree(".env\n");
        include(&repo, "README.md\nnotes.txt\n");
        std::fs::write(repo.join("notes.txt"), "n").unwrap();
        let skips = apply_include(&repo, &wt, false);
        let paths: Vec<&str> = skips.iter().map(|s| s.path.as_str()).collect();
        assert_eq!(paths, ["README.md", "notes.txt"]);
        assert!(!wt.join("notes.txt").exists());
    }

    #[test]
    fn skips_missing_source() {
        let (_d, repo, wt) = repo_and_worktree(".env.local\n");
        include(&repo, ".env.local\n");
        let skips = apply_include(&repo, &wt, false);
        assert_eq!(skips.len(), 1);
        assert_eq!(skips[0].path, ".env.local");
    }

    #[test]
    fn skips_symlink_escaping_the_checkout() {
        let (d, repo, wt) = repo_and_worktree("link\nkeys/\n");
        let outside = d.path().join("outside");
        std::fs::write(&outside, "secret").unwrap();
        std::os::unix::fs::symlink(&outside, repo.join("link")).unwrap();
        std::fs::create_dir(repo.join("keys")).unwrap();
        std::os::unix::fs::symlink(&outside, repo.join("keys/inner")).unwrap();
        include(&repo, "link\nkeys\n");
        let skips = apply_include(&repo, &wt, false);
        let paths: Vec<&str> = skips.iter().map(|s| s.path.as_str()).collect();
        assert_eq!(paths, ["link", "keys"]);
        assert!(!wt.join("link").exists());
        assert!(!wt.join("keys").exists());
    }

    #[test]
    fn never_writes_through_a_symlink_in_the_worktree() {
        let (d, repo, wt) = repo_and_worktree(".env\n");
        include(&repo, ".env\n");
        std::fs::write(repo.join(".env"), "A=1\n").unwrap();
        let victim = d.path().join("victim");
        std::fs::write(&victim, "keep me").unwrap();
        std::os::unix::fs::symlink(&victim, wt.join(".env")).unwrap();
        let skips = apply_include(&repo, &wt, false);
        assert_eq!(skips.len(), 1, "{skips:?}");
        assert!(skips[0].reason.contains("symlink"), "{:?}", skips[0]);
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep me");
    }

    #[test]
    fn copies_a_symlink_inside_the_checkout_as_a_link() {
        let (_d, repo, wt) = repo_and_worktree("conf/\n");
        std::fs::create_dir(repo.join("conf")).unwrap();
        std::fs::write(repo.join("conf/real.yml"), "x").unwrap();
        std::os::unix::fs::symlink("real.yml", repo.join("conf/alias.yml")).unwrap();
        include(&repo, "conf\n");
        assert_eq!(apply_include(&repo, &wt, false), vec![]);
        let link = wt.join("conf/alias.yml");
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_link(link).unwrap(), PathBuf::from("real.yml"));
    }

    #[test]
    fn skips_over_budget() {
        let (_d, repo, wt) = repo_and_worktree(".env\n");
        include(&repo, ".env\n");
        std::fs::write(repo.join(".env"), "12345678901").unwrap();
        let skips = apply_include_with(
            &repo,
            &wt,
            false,
            Budget {
                bytes: 10,
                entries: 10_000,
            },
        );
        assert_eq!(skips.len(), 1);
        assert!(skips[0].reason.contains("limit"), "{:?}", skips[0]);
        assert!(!wt.join(".env").exists());
    }

    #[test]
    fn no_include_file_changes_nothing() {
        let (_d, repo, wt) = repo_and_worktree(".env\n");
        std::fs::write(repo.join(".env"), "A=1").unwrap();
        assert_eq!(apply_include(&repo, &wt, false), vec![]);
        assert!(!wt.join(".env").exists());
    }

    #[test]
    fn oversized_include_file_is_ignored() {
        let (_d, repo, wt) = repo_and_worktree(".env\n");
        std::fs::write(repo.join(".env"), "A=1").unwrap();
        let mut text = String::from(".env\n");
        text.push_str(&"#".repeat(65 * 1024));
        include(&repo, &text);
        let skips = apply_include(&repo, &wt, false);
        assert_eq!(skips.len(), 1);
        assert_eq!(skips[0].path, INCLUDE_FILE);
        assert!(!wt.join(".env").exists());
    }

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
