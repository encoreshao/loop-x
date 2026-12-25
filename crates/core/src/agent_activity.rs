//! What a running Claude agent is doing right now. Each GitLab-loop `claude -p`
//! call gets `--settings` with hooks that run `loopx _agent-hook <file>
//! <label>`; the hook overwrites `outputs/agent-activity.json` with the latest
//! event. The dashboard reads it to say "running Bash: cargo test", and the
//! runner stops a call whose file has not changed for [`STALL_AFTER`].

use crate::settings_store::atomic_write;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// No hook event for this long means the agent is wedged. Twice Claude Code's
/// own 10-minute cap on a single Bash command, so a slow test suite never trips it.
pub const STALL_AFTER: Duration = Duration::from_secs(20 * 60);

const FILE_NAME: &str = "agent-activity.json";
const DETAIL_CHARS: usize = 120;
const HOOK_EVENTS: [&str; 4] = ["PreToolUse", "PostToolUse", "Notification", "Stop"];

/// The activity file, next to the GitLab loop's `status.json`.
pub fn path(base_dir: Option<&Path>) -> PathBuf {
    beside(&crate::loop_scheduler::status_path_for_loop(
        "issue-loop",
        base_dir,
    ))
}

/// The activity file next to the GitLab loop's status file `status_path`.
pub fn beside(status_path: &Path) -> PathBuf {
    status_path.with_file_name(FILE_NAME)
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The `--settings` JSON that reports every hook event to `file`.
pub fn hook_settings(exe: &str, file: &Path, label: &str) -> String {
    let command = format!(
        "{} _agent-hook {} {}",
        sh_quote(exe),
        sh_quote(&file.display().to_string()),
        sh_quote(label)
    );
    let hook = json!([{"type": "command", "command": command, "timeout": 10}]);
    let hooks: serde_json::Map<String, Value> = HOOK_EVENTS
        .iter()
        .map(|event| {
            let entry = if event.ends_with("ToolUse") {
                json!([{"matcher": "*", "hooks": hook}])
            } else {
                json!([{"hooks": hook}])
            };
            (event.to_string(), entry)
        })
        .collect();
    json!({ "hooks": hooks }).to_string()
}

fn clip(s: &str) -> String {
    let line = s.lines().next().unwrap_or("").trim();
    if line.chars().count() > DETAIL_CHARS {
        let cut: String = line.chars().take(DETAIL_CHARS).collect();
        format!("{cut}…")
    } else {
        line.to_string()
    }
}

/// The one-line gist of a tool call: the command, file or pattern it works on.
fn tool_detail(input: &Value) -> Option<String> {
    ["command", "file_path", "pattern", "url", "description"]
        .iter()
        .find_map(|k| input.get(k).and_then(Value::as_str))
        .map(clip)
        .filter(|d| !d.is_empty())
}

/// The activity record for one hook's stdin, or `None` when it isn't a hook payload.
pub fn from_hook_input(stdin: &str, label: &str, at: &str) -> Option<Value> {
    let input: Value = serde_json::from_str(stdin.trim()).ok()?;
    let event = input.get("hook_event_name")?.as_str()?;
    let detail = match event {
        "Notification" => input.get("message").and_then(Value::as_str).map(clip),
        _ => input.get("tool_input").and_then(tool_detail),
    };
    Some(json!({
        "at": at,
        "label": label,
        "event": event,
        "tool": input.get("tool_name"),
        "detail": detail,
    }))
}

/// Overwrite `file` with the record for one hook's stdin. Malformed input is
/// ignored: a hook must never get in the agent's way.
pub fn record(file: &Path, stdin: &str, label: &str, at: &str) -> std::io::Result<()> {
    match from_hook_input(stdin, label, at) {
        Some(v) => {
            let _ = append_trace(file, &v);
            atomic_write(file, v.to_string().as_bytes(), None)
        }
        None => Ok(()),
    }
}

/// Every step of every agent, appended in order (the activity file only keeps the
/// latest one): `outputs/agent-trace.jsonl`, beside the status file whichever
/// activity file (shared or per-task) a hook wrote.
pub fn trace_path(activity_file: &Path) -> PathBuf {
    let dir = activity_file.parent().unwrap_or_else(|| Path::new("."));
    let outputs = if dir.file_name().is_some_and(|n| n == "agent-activity") {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    };
    outputs.join("agent-trace.jsonl")
}

/// The trace stops growing at this size: the old file moves to `.old` and a new one starts.
const TRACE_MAX_BYTES: u64 = 2 * 1024 * 1024;

pub(crate) fn append_trace(activity_file: &Path, record: &Value) -> std::io::Result<()> {
    let path = trace_path(activity_file);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > TRACE_MAX_BYTES) {
        let _ = std::fs::rename(&path, path.with_extension("jsonl.old"));
    }
    crate::events::append_line(&path, &format!("{record}\n"))
}

/// Mark the start of a call, so the dashboard and the stall watch never read
/// the previous call's last event.
pub fn start(file: &Path, label: &str, at: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let v = json!({"at": at, "label": label, "event": "Start", "tool": null, "detail": null});
    let _ = append_trace(file, &v);
    atomic_write(file, v.to_string().as_bytes(), None)
}

/// The timestamp every record carries.
pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

/// `loopx _agent-hook <file> <label>`: record the hook payload on `stdin`, and
/// for a `PreToolUse` event print the [`crate::tool_guard`] refusal when the
/// call is one no loop may make. Never fails; prints nothing for an allowed call.
pub fn hook_main(args: &[String], mut stdin: impl std::io::Read) {
    let [file, label, ..] = args else {
        return;
    };
    let mut input = String::new();
    if stdin.read_to_string(&mut input).is_err() {
        return;
    }
    let _ = record(Path::new(file), &input, label, &now_iso());
    if let Some(answer) = guard_answer(&input, label) {
        println!("{answer}");
    }
}

/// The guard's refusal for a `PreToolUse` payload, recorded as a
/// `tool.denied` event (the rule only, never the command).
pub fn guard_answer(input: &str, label: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(input.trim()).ok()?;
    if v.get("hook_event_name")?.as_str()? != "PreToolUse" {
        return None;
    }
    let tool = v.get("tool_name")?.as_str()?;
    let verdict = crate::tool_guard::check(tool, v.get("tool_input").unwrap_or(&Value::Null));
    let answer = crate::tool_guard::hook_answer(&verdict)?;
    if let (crate::tool_guard::Verdict::Deny { rule, .. }, Ok(run_id)) =
        (&verdict, std::env::var("LOOP_RUN_ID"))
    {
        let _ = crate::events::emit(
            "tool.denied",
            &run_id,
            crate::events::EventFields {
                data: Some(json!({"tool": tool, "rule": rule, "label": label})),
                ..Default::default()
            },
            None,
        );
    }
    Some(answer)
}

/// One task's activity file: issues run in parallel, and each agent's hooks
/// must not overwrite another's record (or mask another's stall).
/// `<dir>/agent-activity/<alias>-<iid>.json`, beside the shared `base` file.
pub fn for_task(base: &Path, alias: &str, iid: &str) -> PathBuf {
    let safe = |s: &str| -> String {
        s.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    };
    base.with_file_name("agent-activity")
        .join(format!("{}-{}.json", safe(alias), safe(iid)))
}

/// A task's call is over: its record goes, so the dashboard only lists live work.
pub fn finish(file: &Path) {
    let _ = std::fs::remove_file(file);
}

/// The records of every task of `group` (an orchestration's workers), whose
/// processes were stopped or died before they could clear their own.
pub fn finish_group(base: &Path, group: &str) {
    let prefix = format!("{group}-");
    let Ok(rd) = std::fs::read_dir(base.with_file_name("agent-activity")) else {
        return;
    };
    for f in rd.filter_map(Result::ok).map(|e| e.path()) {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if name.starts_with(&prefix) && name.ends_with(".json") {
            finish(&f);
        }
    }
}

/// Every activity record: the shared `base` file and each task's, newest first.
pub fn read_all(base: &Path) -> Vec<Value> {
    let mut files = vec![base.to_path_buf()];
    if let Ok(rd) = std::fs::read_dir(base.with_file_name("agent-activity")) {
        files.extend(
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "json")),
        );
    }
    let mut all: Vec<Value> = files.iter().filter_map(|f| read(f)).collect();
    let at = |v: &Value| {
        v.get("at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    all.sort_by_key(|v| std::cmp::Reverse(at(v)));
    all
}

pub fn read(file: &Path) -> Option<Value> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    v.is_object().then_some(v)
}

/// The steps `label`'s latest call took, oldest first and at most `limit`
/// (the last ones): "Read: src/app.rs", "needs input: ...", from the trace.
pub fn last_call_steps(activity_file: &Path, label: &str, limit: usize) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(trace_path(activity_file)) else {
        return Vec::new();
    };
    let mut steps: Vec<String> = Vec::new();
    for rec in text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
    {
        if rec.get("label").and_then(Value::as_str) != Some(label) {
            continue;
        }
        let field = |k: &str| rec.get(k).and_then(Value::as_str).unwrap_or("");
        match field("event") {
            "Start" => steps.clear(),
            "PreToolUse" if field("detail").is_empty() => steps.push(field("tool").to_string()),
            "PreToolUse" => steps.push(format!("{}: {}", field("tool"), field("detail"))),
            "Notification" => steps.push(format!("needs input: {}", field("detail"))),
            _ => {}
        }
    }
    let skip = steps.len().saturating_sub(limit);
    steps.split_off(skip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_calls_steps_are_read_back_from_the_trace() {
        let d = tempfile::tempdir().unwrap();
        let f = for_task(&d.path().join("agent-activity.json"), "web", "1");
        let at = "2026-10-31T10:00:00+00:00";
        let read = r#"{"hook_event_name":"PreToolUse","tool_name":"Read","tool_input":{"file_path":"/r/old.rs"}}"#;
        record(&f, read, "web #1", at).unwrap();
        start(&f, "web #1", at).unwrap();
        for stdin in [
            r#"{"hook_event_name":"PreToolUse","tool_name":"Read","tool_input":{"file_path":"/r/a.rs"}}"#,
            r#"{"hook_event_name":"PostToolUse","tool_name":"Read","tool_input":{"file_path":"/r/a.rs"}}"#,
            r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"cargo test"}}"#,
            r#"{"hook_event_name":"PreToolUse","tool_name":"TodoWrite","tool_input":{}}"#,
        ] {
            record(&f, stdin, "web #1", at).unwrap();
        }
        let other = r#"{"hook_event_name":"PreToolUse","tool_name":"Read","tool_input":{"file_path":"/r/b.rs"}}"#;
        record(
            &for_task(&d.path().join("agent-activity.json"), "web", "2"),
            other,
            "web #2",
            at,
        )
        .unwrap();
        assert_eq!(
            last_call_steps(&f, "web #1", 10),
            ["Read: /r/a.rs", "Bash: cargo test", "TodoWrite"]
        );
        assert_eq!(
            last_call_steps(&f, "web #1", 2),
            ["Bash: cargo test", "TodoWrite"]
        );
        assert!(last_call_steps(&f, "web #9", 10).is_empty());
    }

    #[test]
    fn settings_hook_every_event_into_the_file() {
        let s: Value = serde_json::from_str(&hook_settings(
            "/Apps/Loop X/loopx",
            Path::new("/o/agent-activity.json"),
            "web #1",
        ))
        .unwrap();
        for event in HOOK_EVENTS {
            let cmd = s["hooks"][event][0]["hooks"][0]["command"]
                .as_str()
                .unwrap();
            assert_eq!(
                cmd,
                "'/Apps/Loop X/loopx' _agent-hook '/o/agent-activity.json' 'web #1'"
            );
        }
        assert_eq!(s["hooks"]["PreToolUse"][0]["matcher"], "*");
        assert!(s["hooks"]["Stop"][0].get("matcher").is_none());
    }

    #[test]
    fn a_bash_call_is_recorded_with_its_command() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.json");
        let stdin = r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"cargo test --workspace\necho done","description":"Run tests"}}"#;
        record(&f, stdin, "web #1", "2026-10-31T10:00:00+00:00").unwrap();
        let v = read(&f).unwrap();
        assert_eq!(v["event"], "PreToolUse");
        assert_eq!(v["tool"], "Bash");
        assert_eq!(v["detail"], "cargo test --workspace");
        assert_eq!(v["label"], "web #1");
        assert_eq!(v["at"], "2026-10-31T10:00:00+00:00");
    }

    #[test]
    fn edits_name_the_file_and_notifications_keep_the_message() {
        let v = from_hook_input(
            r#"{"hook_event_name":"PostToolUse","tool_name":"Edit","tool_input":{"file_path":"/wt/src/a.rs","old_string":"x"}}"#,
            "l",
            "t",
        )
        .unwrap();
        assert_eq!(
            (v["tool"].as_str(), v["detail"].as_str()),
            (Some("Edit"), Some("/wt/src/a.rs"))
        );
        let v = from_hook_input(
            r#"{"hook_event_name":"Notification","message":"Claude needs your permission to use Bash"}"#,
            "l",
            "t",
        )
        .unwrap();
        assert_eq!(v["detail"], "Claude needs your permission to use Bash");
        assert!(v["tool"].is_null());
    }

    #[test]
    fn long_details_are_clipped() {
        let long = "x".repeat(300);
        let v = from_hook_input(
            &json!({"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command": long}}).to_string(),
            "l",
            "t",
        )
        .unwrap();
        assert_eq!(
            v["detail"].as_str().unwrap().chars().count(),
            DETAIL_CHARS + 1
        );
    }

    #[test]
    fn garbage_input_writes_nothing_and_does_not_fail() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.json");
        record(&f, "not json", "l", "t").unwrap();
        record(&f, r#"{"no_event": 1}"#, "l", "t").unwrap();
        assert!(!f.exists());
        assert!(read(&f).is_none());
    }

    #[test]
    fn the_hook_command_records_stdin_and_ignores_bad_args() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.json");
        let args = [f.display().to_string(), "web #4".to_string()];
        hook_main(&args[..1], r#"{"hook_event_name":"Stop"}"#.as_bytes());
        assert!(!f.exists());
        hook_main(&args, r#"{"hook_event_name":"Stop"}"#.as_bytes());
        let v = read(&f).unwrap();
        assert_eq!(
            (v["event"].as_str(), v["label"].as_str()),
            (Some("Stop"), Some("web #4"))
        );
    }

    #[test]
    fn every_hook_event_is_appended_to_the_trace_beside_the_status_file() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("agent-activity/web-7.json");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        let pre = r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"cargo test"}}"#;
        record(&f, pre, "web #7", "t1").unwrap();
        record(&f, pre, "web #7", "t2").unwrap();
        let trace = std::fs::read_to_string(d.path().join("agent-trace.jsonl")).unwrap();
        assert_eq!(trace.lines().count(), 2);
        assert!(trace.contains("cargo test"));
        assert_eq!(read(&f).unwrap()["at"], "t2");
    }

    #[test]
    fn start_resets_the_file() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("sub/a.json");
        start(&f, "web #2", "t0").unwrap();
        let v = read(&f).unwrap();
        assert_eq!(
            (v["event"].as_str(), v["label"].as_str()),
            (Some("Start"), Some("web #2"))
        );
    }

    #[test]
    fn the_file_sits_next_to_the_gitlab_status() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(
            path(Some(d.path())),
            d.path().join("outputs/agent-activity.json")
        );
    }

    #[test]
    fn each_task_gets_its_own_file_beside_the_shared_one() {
        let base = Path::new("/o/agent-activity.json");
        assert_eq!(
            for_task(base, "web", "7"),
            Path::new("/o/agent-activity/web-7.json")
        );
        assert_ne!(for_task(base, "web", "7"), for_task(base, "web", "8"));
        assert_eq!(
            for_task(base, "../x", "1"),
            Path::new("/o/agent-activity/.._x-1.json")
        );
    }

    #[test]
    fn read_all_lists_every_running_task_newest_first_and_finish_drops_one() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().join("agent-activity.json");
        start(
            &for_task(&base, "web", "7"),
            "web #7",
            "2026-10-31T10:00:00+00:00",
        )
        .unwrap();
        start(
            &for_task(&base, "api", "2"),
            "api #2",
            "2026-10-31T10:05:00+00:00",
        )
        .unwrap();
        start(&base, "end of run", "2026-10-31T09:00:00+00:00").unwrap();
        let labels: Vec<String> = read_all(&base)
            .iter()
            .map(|v| v["label"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(labels, ["api #2", "web #7", "end of run"]);
        finish(&for_task(&base, "api", "2"));
        assert_eq!(read_all(&base).len(), 2);
    }

    #[test]
    fn a_stopped_groups_records_go_and_the_others_stay() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().join("agent-activity.json");
        finish_group(&base, "20261225-110000-abcd");
        for (group, task) in [
            ("20261225-110000-abcd", "api"),
            ("20261225-110000-abcd", "ui"),
            ("20261225-110000-abce", "api"),
            ("web", "7"),
        ] {
            start(&for_task(&base, group, task), group, "2026-12-25T10:00:00Z").unwrap();
        }
        finish_group(&base, "20261225-110000-abcd");
        let left: Vec<String> = read_all(&base)
            .iter()
            .map(|v| v["label"].to_string())
            .collect();
        assert_eq!(left.len(), 2, "{left:?}");
        assert!(!left.concat().contains("abcd"), "{left:?}");
    }

    #[test]
    fn the_hook_refuses_a_protected_push_and_stays_silent_otherwise() {
        let push = r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"git push origin main"}}"#;
        let answer = guard_answer(push, "web #7").unwrap();
        assert_eq!(answer["hookSpecificOutput"]["permissionDecision"], "deny");
        let ok = r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"cargo test"}}"#;
        assert!(guard_answer(ok, "web #7").is_none());
        let after = r#"{"hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"git push origin main"}}"#;
        assert!(guard_answer(after, "web #7").is_none());
        assert!(guard_answer("not json", "x").is_none());
    }
}
