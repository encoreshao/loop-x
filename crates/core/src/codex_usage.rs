//! Codex's subscription usage, read from the rate-limit records Codex writes into
//! its own session files (`<CODEX_HOME>/sessions/YYYY/MM/DD/rollout-*.jsonl`).

use crate::quota::Window;
use chrono::{DateTime, Utc};
use std::path::{Path, PathBuf};

pub const NO_USAGE: &str = "No Codex usage recorded yet";

#[derive(Debug, Clone, PartialEq)]
pub struct CodexReading {
    pub windows: Vec<Window>,
    pub observed_at: Option<DateTime<Utc>>,
}

pub type CodexUsageProbe = fn(&Path) -> Result<Vec<Window>, String>;

pub fn read_codex_usage(codex_home: &Path, now: DateTime<Utc>) -> Result<CodexReading, String> {
    rollout_files(&codex_home.join("sessions"))
        .iter()
        .filter_map(|f| newest_reading(f))
        .max_by_key(|r| r.observed_at)
        .map(|mut r| {
            r.windows.retain(|w| w.resets_at.is_some_and(|at| at > now));
            r
        })
        .filter(|r| !r.windows.is_empty())
        .ok_or_else(|| NO_USAGE.to_string())
}

/// `$CODEX_HOME`, else `~/.codex`.
pub fn default_codex_home() -> PathBuf {
    match std::env::var_os("CODEX_HOME").filter(|v| !v.is_empty()) {
        Some(h) => PathBuf::from(h),
        None => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".codex"),
    }
}

pub fn live_codex_usage(codex_home: &Path) -> Result<Vec<Window>, String> {
    read_codex_usage(codex_home, Utc::now()).map(|r| r.windows)
}

fn window_label(minutes: i64) -> &'static str {
    match minutes {
        300 => "5-hour",
        1440 => "daily",
        10080 => "weekly",
        43200 => "monthly",
        _ => "rolling",
    }
}

const MAX_FILES: usize = 20;
const TAIL_BYTES: u64 = 256 * 1024;

/// The most recently written `rollout-*.jsonl` files under `sessions/YYYY/MM/DD/`:
/// a session stays in the folder of the day it started, however long it runs.
fn rollout_files(sessions: &Path) -> Vec<PathBuf> {
    fn entries(dir: &Path) -> impl Iterator<Item = PathBuf> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
    }
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries(sessions)
        .filter(|p| p.is_dir())
        .flat_map(|y| entries(&y).filter(|p| p.is_dir()).collect::<Vec<_>>())
        .flat_map(|m| entries(&m).filter(|p| p.is_dir()).collect::<Vec<_>>())
        .flat_map(|d| entries(&d).collect::<Vec<_>>())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("rollout-") && n.ends_with(".jsonl"))
        })
        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
        .collect();
    files.sort_unstable_by(|a, b| b.cmp(a));
    files.into_iter().take(MAX_FILES).map(|(_, p)| p).collect()
}

fn newest_reading(file: &Path) -> Option<CodexReading> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(file).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(TAIL_BYTES)))
        .ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    String::from_utf8_lossy(&buf)
        .lines()
        .rev()
        .find_map(reading_of_line)
}

fn reading_of_line(line: &str) -> Option<CodexReading> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    if v["type"] != "event_msg" || v["payload"]["type"] != "token_count" {
        return None;
    }
    let limits = v["payload"].get("rate_limits").filter(|l| !l.is_null())?;
    let observed_at = v["timestamp"]
        .as_str()
        .and_then(|t| t.parse::<DateTime<Utc>>().ok());
    let windows = ["primary", "secondary"]
        .iter()
        .filter_map(|k| {
            let w = limits.get(*k).filter(|w| !w.is_null())?;
            let resets_at = w
                .get("resets_at")
                .and_then(crate::quota::parse_reset)
                .or_else(|| {
                    let secs = w.get("resets_in_seconds")?.as_i64()?;
                    Some(observed_at? + chrono::Duration::seconds(secs))
                });
            Some(Window {
                label: window_label(w["window_minutes"].as_i64().unwrap_or(0)),
                used_percent: w["used_percent"].as_f64()?,
                resets_at,
            })
        })
        .collect();
    Some(CodexReading {
        windows,
        observed_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use serde_json::json;

    fn now() -> DateTime<Utc> {
        "2026-12-03T12:00:00Z".parse().unwrap()
    }

    fn record(ts: &str, primary: serde_json::Value, secondary: serde_json::Value) -> String {
        json!({
            "timestamp": ts,
            "type": "event_msg",
            "payload": {"type": "token_count", "info": null,
                "rate_limits": {"primary": primary, "secondary": secondary}}
        })
        .to_string()
    }

    fn window(used: f64, minutes: i64, resets: DateTime<Utc>) -> serde_json::Value {
        json!({"used_percent": used, "window_minutes": minutes, "resets_at": resets.timestamp()})
    }

    fn write_rollout(home: &Path, day: &str, name: &str, lines: &[String]) {
        let dir = home.join("sessions").join(day);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(name), lines.join("\n") + "\n").unwrap();
    }

    #[test]
    fn reads_the_newest_token_count() {
        let d = tempfile::tempdir().unwrap();
        let reset = now() + Duration::days(2);
        write_rollout(
            d.path(),
            "2026/12/03",
            "rollout-2026-12-03T10-00-00-a.jsonl",
            &[
                record("2026-12-03T10:00:00Z", window(40.0, 10080, reset), json!(null)),
                json!({"timestamp": "2026-12-03T10:30:00Z", "type": "response_item", "payload": {}})
                    .to_string(),
                record("2026-12-03T11:00:00Z", window(92.0, 10080, reset), json!(null)),
            ],
        );
        let r = read_codex_usage(d.path(), now()).unwrap();
        assert_eq!(
            r.windows,
            vec![Window {
                label: "weekly",
                used_percent: 92.0,
                resets_at: Some(reset)
            }]
        );
        assert_eq!(r.observed_at, Some("2026-12-03T11:00:00Z".parse().unwrap()));
    }

    #[test]
    fn reads_primary_and_secondary() {
        let d = tempfile::tempdir().unwrap();
        let reset = now() + Duration::hours(3);
        write_rollout(
            d.path(),
            "2026/12/03",
            "rollout-a.jsonl",
            &[record(
                "2026-12-03T11:00:00Z",
                window(10.0, 300, reset),
                window(55.0, 10080, reset + Duration::days(3)),
            )],
        );
        let labels: Vec<_> = read_codex_usage(d.path(), now())
            .unwrap()
            .windows
            .iter()
            .map(|w| w.label)
            .collect();
        assert_eq!(labels, vec!["5-hour", "weekly"]);
    }

    #[test]
    fn drops_windows_that_already_reset() {
        let d = tempfile::tempdir().unwrap();
        write_rollout(
            d.path(),
            "2026/12/03",
            "rollout-a.jsonl",
            &[record(
                "2026-12-03T01:00:00Z",
                window(99.0, 300, now() - Duration::hours(1)),
                json!(null),
            )],
        );
        let err = read_codex_usage(d.path(), now()).unwrap_err();
        assert!(err.contains(NO_USAGE), "{err}");
    }

    #[test]
    fn labels_windows() {
        assert_eq!(window_label(300), "5-hour");
        assert_eq!(window_label(1440), "daily");
        assert_eq!(window_label(10080), "weekly");
        assert_eq!(window_label(43200), "monthly");
        assert_eq!(window_label(90), "rolling");
    }

    #[test]
    fn newest_file_wins() {
        let d = tempfile::tempdir().unwrap();
        let reset = now() + Duration::days(1);
        write_rollout(
            d.path(),
            "2026/12/02",
            "rollout-old.jsonl",
            &[record(
                "2026-12-02T23:00:00Z",
                window(70.0, 10080, reset),
                json!(null),
            )],
        );
        write_rollout(
            d.path(),
            "2026/12/03",
            "rollout-new.jsonl",
            &[record(
                "2026-12-03T08:00:00Z",
                window(20.0, 10080, reset),
                json!(null),
            )],
        );
        assert_eq!(
            read_codex_usage(d.path(), now()).unwrap().windows[0].used_percent,
            20.0
        );
    }

    #[test]
    fn a_long_session_in_an_older_folder_wins_when_its_record_is_newer() {
        let d = tempfile::tempdir().unwrap();
        let reset = now() + Duration::days(3);
        write_rollout(
            d.path(),
            "2026/12/01",
            "rollout-2026-12-01T09-00-00-long.jsonl",
            &[record(
                "2026-12-03T11:00:00Z",
                window(95.0, 10080, reset),
                json!(null),
            )],
        );
        write_rollout(
            d.path(),
            "2026/12/03",
            "rollout-2026-12-03T08-00-00-loop.jsonl",
            &[record(
                "2026-12-03T08:05:00Z",
                window(60.0, 10080, reset),
                json!(null),
            )],
        );
        let r = read_codex_usage(d.path(), now()).unwrap();
        assert_eq!(r.windows[0].used_percent, 95.0);
        assert_eq!(r.observed_at, Some("2026-12-03T11:00:00Z".parse().unwrap()));
    }

    #[test]
    fn ignores_a_partial_last_line() {
        let d = tempfile::tempdir().unwrap();
        let reset = now() + Duration::days(1);
        let full = record(
            "2026-12-03T08:00:00Z",
            window(33.0, 10080, reset),
            json!(null),
        );
        let partial = record(
            "2026-12-03T09:00:00Z",
            window(99.0, 10080, reset),
            json!(null),
        );
        let dir = d.path().join("sessions/2026/12/03");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("rollout-a.jsonl"),
            format!("{full}\n{}", &partial[..partial.len() / 2]),
        )
        .unwrap();
        assert_eq!(
            read_codex_usage(d.path(), now()).unwrap().windows[0].used_percent,
            33.0
        );
    }

    #[test]
    fn older_resets_in_seconds() {
        let d = tempfile::tempdir().unwrap();
        write_rollout(
            d.path(),
            "2026/12/03",
            "rollout-a.jsonl",
            &[record(
                "2026-12-03T11:00:00Z",
                json!({"used_percent": 50.0, "window_minutes": 300, "resets_in_seconds": 7200}),
                json!(null),
            )],
        );
        let w = &read_codex_usage(d.path(), now()).unwrap().windows[0];
        assert_eq!(w.resets_at, Some("2026-12-03T13:00:00Z".parse().unwrap()));
    }

    #[test]
    fn no_sessions_dir() {
        let d = tempfile::tempdir().unwrap();
        let err = read_codex_usage(d.path(), now()).unwrap_err();
        assert!(err.contains(NO_USAGE), "{err}");
    }
}
