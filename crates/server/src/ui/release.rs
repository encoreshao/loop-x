//! What `/update` knows about this copy of LoopX and about the newest release: the version and how
//! it was installed, the release notes, and the check that reads the newest GitHub release into
//! `<update_dir>/release.json`. The check sends nothing about the user or their projects.

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use loopx_core::pyjson;
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const RELEASES_URL: &str = "https://github.com/encoreshao/loop-x/releases";
const LATEST_URL: &str = "https://api.github.com/repos/encoreshao/loop-x/releases/latest";
/// Where to look instead; empty turns the check off (sandboxes, forks).
const URL_ENV: &str = "LOOPX_RELEASE_URL";
const FILE: &str = "release.json";
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const MAX_REPLY: u64 = 2 * 1024 * 1024;
const STALE_HOURS: i64 = 6;

/// This copy of LoopX. Tests and the golden harness pin every field.
#[derive(Clone, Debug)]
pub struct About {
    pub version: String,
    pub exe: PathBuf,
    /// `CHANGELOG.md` as it was at build time.
    pub changelog: String,
    /// `None`: releases are never looked up.
    pub release_url: Option<String>,
}

impl About {
    pub fn from_env() -> Self {
        let exe = std::env::current_exe().unwrap_or_default();
        Self {
            version: loopx_core::VERSION.to_string(),
            exe: exe.canonicalize().unwrap_or(exe),
            changelog: include_str!("../../../../CHANGELOG.md").to_string(),
            release_url: match std::env::var(URL_ENV) {
                Ok(url) => Some(url.trim().to_string()).filter(|u| !u.is_empty()),
                Err(_) => Some(LATEST_URL.to_string()),
            },
        }
    }

    pub fn pinned() -> Self {
        Self {
            version: "1.2.0".into(),
            exe: PathBuf::new(),
            changelog: "## [Unreleased]\n\n## [1.2.0] - 2026-01-10\n\n### Added\n\n- **Example** note with `code`.\n".into(),
            release_url: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Install {
    MacApp,
    Homebrew,
    Checkout,
    Binary,
}

pub fn install(exe: &Path, checkout: bool) -> Install {
    let path = exe.to_string_lossy();
    if path.contains(".app/Contents/") {
        Install::MacApp
    } else if path.contains("/Cellar/") {
        Install::Homebrew
    } else if checkout {
        Install::Checkout
    } else {
        Install::Binary
    }
}

/// What `build_loopx_app.sh` wrote into the bundle around the binary; empty outside one.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Bundle {
    pub build: Option<String>,
    pub commit: Option<String>,
    /// Commits after the release this version is named for: 0 in a release, more in a local build.
    pub changes: u64,
}

pub fn bundle(exe: &Path) -> Bundle {
    let Some(plist) = exe
        .parent()
        .and_then(Path::parent)
        .and_then(|contents| std::fs::read_to_string(contents.join("Info.plist")).ok())
    else {
        return Bundle::default();
    };
    let value = |key: &str| {
        let rest = plist
            .split_once(&format!("<key>{key}</key>"))?
            .1
            .trim_start();
        let text = rest
            .strip_prefix("<string>")?
            .split_once("</string>")?
            .0
            .trim();
        (!text.is_empty()).then(|| text.to_string())
    };
    Bundle {
        build: value("CFBundleVersion").and_then(|v| v.rsplit('.').next().map(str::to_string)),
        commit: value("LoopXCommit"),
        changes: value("LoopXChangesSinceRelease")
            .and_then(|n| n.parse().ok())
            .unwrap_or(0),
    }
}

/// Is version `a` later than `b`? A pre-release comes before its release. Unreadable versions are not.
pub fn newer(a: &str, b: &str) -> bool {
    fn key(v: &str) -> Option<([u64; 3], bool)> {
        let v = v.trim().trim_start_matches('v');
        let (core, pre) = v
            .split_once('-')
            .map_or((v, false), |(core, _)| (core, true));
        let mut parts = core.split('.').map(|n| n.parse::<u64>().ok());
        let nums = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some((nums, !pre))
    }
    matches!((key(a), key(b)), (Some(a), Some(b)) if a > b)
}

/// The body of `## [name]` in a changelog.
pub fn section(changelog: &str, name: &str) -> String {
    let heading = format!("## [{name}]");
    changelog
        .lines()
        .skip_while(|l| !l.starts_with(&heading))
        .skip(1)
        .take_while(|l| !l.starts_with("## ["))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Release notes as `(group, items)`, each item one line of Markdown. Text that is not in a list is dropped.
pub fn groups(notes: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    let mut open = false;
    for line in notes.lines() {
        let text = line.trim();
        if let Some(name) = text.strip_prefix("### ") {
            out.push((name.trim().to_string(), Vec::new()));
            open = false;
        } else if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            if out.is_empty() {
                out.push((String::new(), Vec::new()));
            }
            out.last_mut()
                .expect("a group")
                .1
                .push(item.trim().to_string());
            open = true;
        } else if text.is_empty() {
            open = false;
        } else if open {
            let item = out
                .last_mut()
                .and_then(|g| g.1.last_mut())
                .expect("an item");
            item.push(' ');
            item.push_str(text);
        }
    }
    out.retain(|(_, items)| !items.is_empty());
    out
}

/// `release.json` as last written, or `{}`.
pub fn read(dir: &Path) -> Value {
    std::fs::read_to_string(dir.join(FILE))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

pub fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

pub fn time(v: &Value, key: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text(v, key))
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// Was the last try, successful or not, over six hours ago?
pub fn stale(saved: &Value, now: DateTime<Utc>) -> bool {
    time(saved, "tried_at").is_none_or(|t| now - t > Duration::hours(STALE_HOURS) || t > now)
}

/// Look up the newest release and record it. A failure keeps what the last success found and adds `error`.
pub fn check(url: &str, dir: &Path, now: DateTime<Utc>) -> Value {
    let at = now.to_rfc3339_opts(SecondsFormat::Secs, false);
    let saved = match fetch(url) {
        Ok(found) => json!({
            "tried_at": at,
            "checked_at": at,
            "version": found.0,
            "published_at": found.1,
            "notes": found.2,
            "error": null,
        }),
        Err(e) => {
            let mut last = read(dir);
            last["tried_at"] = json!(at);
            last["error"] = json!(e);
            last
        }
    };
    let tmp = dir.join(format!(".{FILE}.tmp"));
    let _ = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&tmp, pyjson::to_string_pretty(&saved)))
        .and_then(|()| std::fs::rename(&tmp, dir.join(FILE)));
    saved
}

/// `(version, published_at, notes)`.
fn fetch(url: &str) -> Result<(String, String, String), String> {
    let reply = ureq::AgentBuilder::new()
        .timeout(TIMEOUT)
        .build()
        .get(url)
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", "loopx")
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("HTTP {code}"),
            ureq::Error::Transport(t) => t.kind().to_string(),
        })?;
    let mut raw = Vec::new();
    reply
        .into_reader()
        .take(MAX_REPLY)
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    let release: Value =
        serde_json::from_slice(&raw).map_err(|_| "the reply is not JSON".to_string())?;
    let version = text(&release, "tag_name")
        .trim_start_matches('v')
        .to_string();
    if !newer(&version, "0.0.0") {
        return Err("the reply names no version".into());
    }
    Ok((
        version,
        text(&release, "published_at").into(),
        text(&release, "body").into(),
    ))
}

/// Serves one canned HTTP reply; returns its address.
#[cfg(test)]
pub(crate) fn serve_once(status: &'static str, body: String) -> String {
    use std::io::Write;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/latest", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut seen = Vec::new();
        let mut buf = [0u8; 1024];
        while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = s.read(&mut buf).unwrap();
            seen.extend_from_slice(&buf[..n]);
        }
        write!(
            s,
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(t).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn versions_compare_by_number_and_a_prerelease_comes_first() {
        assert!(
            newer("0.26.10", "0.26.9") && newer("v1.0.0", "0.99.0") && newer("1.0.0", "1.0.0-rc1")
        );
        assert!(
            !newer("0.26.0", "0.26.0") && !newer("1.0.0-rc1", "1.0.0") && !newer("latest", "0.1.0")
        );
    }

    #[test]
    fn a_failed_check_keeps_the_last_release_and_says_why() {
        let d = tempfile::tempdir().unwrap();
        let body = json!({"tag_name": "v1.3.0", "published_at": "2026-01-14T00:00:00Z", "body": "### Added\n- One"});
        let ok = check(
            &serve_once("200 OK", body.to_string()),
            d.path(),
            at("2026-01-15T00:00:00Z"),
        );
        assert_eq!(
            (text(&ok, "version"), &ok["error"]),
            ("1.3.0", &Value::Null)
        );
        let failed = check(
            &serve_once("403 Forbidden", "{}".into()),
            d.path(),
            at("2026-01-15T07:00:00Z"),
        );
        assert_eq!(failed["error"], "HTTP 403");
        assert_eq!(failed, read(d.path()));
        assert_eq!(text(&failed, "version"), "1.3.0");
        assert_eq!(
            time(&failed, "checked_at"),
            Some(at("2026-01-15T00:00:00Z"))
        );
        assert!(
            !stale(&failed, at("2026-01-15T12:00:00Z"))
                && stale(&failed, at("2026-01-15T14:00:00Z"))
        );
        assert!(stale(&json!({}), at("2026-01-15T12:00:00Z")));
    }

    #[test]
    fn a_reply_without_a_version_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        let s = check(&serve_once("200 OK", "{}".into()), d.path(), Utc::now());
        assert_eq!(s["error"], "the reply names no version");
        assert_eq!(text(&s, "checked_at"), "");
    }

    #[test]
    fn notes_are_grouped_and_wrapped_items_joined() {
        let log = "## [Unreleased]\n\n### Fixed\n- Not yet\n\n## [1.2.0] - 2026-01-10\n\nIntro.\n\n### Added\n\n- One\n  more\n- Two\n\n### Empty\n\n## [1.1.0]\n### Added\n- Old\n";
        assert_eq!(
            groups(&section(log, "1.2.0")),
            vec![(
                "Added".to_string(),
                vec!["One more".to_string(), "Two".to_string()]
            )]
        );
        assert_eq!(groups(&section(log, "Unreleased"))[0].1, vec!["Not yet"]);
        assert!(groups(&section(log, "9.9.9")).is_empty());
    }

    #[test]
    fn the_built_in_changelog_has_notes_for_this_version() {
        let about = About::from_env();
        assert!(!groups(&section(&about.changelog, &about.version)).is_empty());
    }

    #[test]
    fn the_bundle_around_the_binary_gives_its_build() {
        let d = tempfile::tempdir().unwrap();
        let helpers = d.path().join("LoopX.app/Contents/Helpers");
        std::fs::create_dir_all(&helpers).unwrap();
        let exe = helpers.join("loopx");
        assert_eq!(bundle(&exe), Bundle::default());
        std::fs::write(
            d.path().join("LoopX.app/Contents/Info.plist"),
            "<dict>\n  <key>CFBundleVersion</key><string>0.26.0.765</string>\n  <key>LoopXCommit</key><string>abc1234</string>\n  <key>LoopXChangesSinceRelease</key><string>17</string>\n</dict>",
        )
        .unwrap();
        assert_eq!(
            bundle(&exe),
            Bundle {
                build: Some("765".into()),
                commit: Some("abc1234".into()),
                changes: 17
            }
        );
        assert_eq!(install(&exe, true), Install::MacApp);
        assert_eq!(
            install(Path::new("/opt/homebrew/Cellar/loopx/1/bin/loopx"), false),
            Install::Homebrew
        );
        assert_eq!(
            install(Path::new("/x/target/debug/loopx"), true),
            Install::Checkout
        );
        assert_eq!(
            install(Path::new("/usr/local/bin/loopx"), false),
            Install::Binary
        );
    }
}
