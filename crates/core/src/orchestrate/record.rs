//! One orchestration run on disk: `<home>/orchestrations/<id>.json` (0600) plus `<id>/`
//! for logs. Every write is a locked read-modify-write, since the coordinator, the CLI
//! and the chat may all touch the same record.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Planning,
    AwaitingApproval,
    Working,
    Integrating,
    Delivered,
    NeedsYou,
    Failed,
    Stopped,
    /// The coordinator died without finishing; `resume` restarts it.
    Interrupted,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Planning => "planning",
            Phase::AwaitingApproval => "awaiting_approval",
            Phase::Working => "working",
            Phase::Integrating => "integrating",
            Phase::Delivered => "delivered",
            Phase::NeedsYou => "needs_you",
            Phase::Failed => "failed",
            Phase::Stopped => "stopped",
            Phase::Interrupted => "interrupted",
        }
    }

    /// The coordinator process is (or should be) running in this phase.
    pub fn is_active(self) -> bool {
        matches!(self, Phase::Planning | Phase::Working | Phase::Integrating)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    NeedsHuman,
    Skipped,
    Conflict,
}

impl SubStatus {
    pub fn is_settled(self) -> bool {
        !matches!(self, SubStatus::Queued | SubStatus::Running)
    }
}

/// One subtask of the plan, as the planner wrote it and [`super::plan`] validated it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Subtask {
    pub id: String,
    pub title: String,
    pub prompt: String,
    #[serde(default)]
    pub may_edit: Vec<String>,
    pub done_when: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubState {
    pub status: SubStatus,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub pid: Option<i64>,
    pub branch: String,
    #[serde(default)]
    pub worktree: Option<String>,
    #[serde(default)]
    pub cost_usd: f64,
    #[serde(default)]
    pub report: Option<Value>,
    #[serde(default)]
    pub session: Option<Value>,
    /// Files changed outside the subtask's `may_edit` (a warning, never a refusal).
    #[serde(default)]
    pub out_of_scope: Vec<String>,
    /// Why it failed, was skipped or conflicted.
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub task: String,
    pub project: String,
    pub repo_path: String,
    pub default_branch: String,
    pub cli: String,
    pub phase: Phase,
    /// Ask before working whatever the plan's size (`--ask`).
    #[serde(default)]
    pub ask: bool,
    /// Never ask (`--yes`, or the user approved the plan).
    #[serde(default)]
    pub approved: bool,
    #[serde(default)]
    pub pid: Option<i64>,
    #[serde(default)]
    pub base: Option<String>,
    pub integration_branch: String,
    #[serde(default)]
    pub integration_worktree: Option<String>,
    #[serde(default)]
    pub plan: Vec<Subtask>,
    #[serde(default)]
    pub subtasks: BTreeMap<String, SubState>,
    #[serde(default)]
    pub verify: Option<Value>,
    #[serde(default)]
    pub mr_url: Option<String>,
    #[serde(default)]
    pub cost_usd: f64,
    #[serde(default)]
    pub error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug)]
pub enum RecordError {
    BadId(String),
    NotFound(String),
    Io(String),
    Corrupt(String),
}

impl std::fmt::Display for RecordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecordError::BadId(id) => write!(f, "not an orchestration id: {id:?}"),
            RecordError::NotFound(id) => write!(f, "no orchestration {id}"),
            RecordError::Io(e) => write!(f, "{e}"),
            RecordError::Corrupt(e) => write!(f, "unreadable orchestration record: {e}"),
        }
    }
}

pub fn runs_dir(home: &Path) -> PathBuf {
    home.join("orchestrations")
}

pub fn integration_branch(id: &str) -> String {
    format!("loopx/orch-{id}")
}

pub fn sub_branch(id: &str, sub: &str) -> String {
    format!("loopx/orch-{id}-{sub}")
}

/// `YYYYMMDD-HHMMSS-xxxx`, from the local clock and four random hex digits.
pub fn new_id(now: chrono::DateTime<chrono::Local>) -> String {
    let hex = uuid::Uuid::new_v4().simple().to_string();
    format!("{}-{}", now.format("%Y%m%d-%H%M%S"), &hex[..4])
}

pub fn check_run_id(id: &str) -> Result<(), RecordError> {
    let b = id.as_bytes();
    let ok = b.len() == 20
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 15 => *c == b'-',
            0..=14 => c.is_ascii_digit(),
            _ => c.is_ascii_digit() || (b'a'..=b'f').contains(c),
        });
    ok.then_some(())
        .ok_or_else(|| RecordError::BadId(id.into()))
}

pub fn check_sub_id(id: &str) -> Result<(), RecordError> {
    let b = id.as_bytes();
    let ok = !b.is_empty()
        && b.len() <= 24
        && b[0].is_ascii_alphanumeric()
        && b.iter()
            .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase() || *c == b'-');
    ok.then_some(())
        .ok_or_else(|| RecordError::BadId(id.into()))
}

pub fn record_path(dir: &Path, id: &str) -> Result<PathBuf, RecordError> {
    check_run_id(id)?;
    Ok(dir.join(format!("{id}.json")))
}

/// Where a run's agent logs and prompts go.
pub fn logs_dir(dir: &Path, id: &str) -> Result<PathBuf, RecordError> {
    check_run_id(id)?;
    Ok(dir.join(id))
}

pub fn now_stamp() -> String {
    crate::events::fmt_timestamp(chrono::Utc::now())
}

fn write(path: &Path, r: &Record) -> Result<(), RecordError> {
    let text = serde_json::to_string_pretty(r).map_err(|e| RecordError::Io(e.to_string()))?;
    crate::file_lock::write_atomic(path, text.as_bytes())
        .map_err(|e| RecordError::Io(e.to_string()))?;
    restrict(path);
    Ok(())
}

#[cfg(unix)]
fn restrict(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn restrict(_path: &Path) {}

fn parse(id: &str, text: &str) -> Result<Record, RecordError> {
    if text.is_empty() {
        return Err(RecordError::NotFound(id.into()));
    }
    serde_json::from_str(text).map_err(|e| RecordError::Corrupt(e.to_string()))
}

/// Writes a new record; refuses an id that already exists.
pub fn create(dir: &Path, r: &Record) -> Result<(), RecordError> {
    let path = record_path(dir, &r.id)?;
    crate::file_lock::with_lock(&path, || {
        if path.exists() {
            return Err(RecordError::Io(format!("{} already exists", r.id)));
        }
        write(&path, r)
    })
    .map_err(|e| RecordError::Io(e.to_string()))?
}

pub fn load(dir: &Path, id: &str) -> Result<Record, RecordError> {
    let path = record_path(dir, id)?;
    parse(id, &std::fs::read_to_string(&path).unwrap_or_default())
}

/// Locked read-modify-write; returns the record as written.
pub fn update(dir: &Path, id: &str, f: impl FnOnce(&mut Record)) -> Result<Record, RecordError> {
    let path = record_path(dir, id)?;
    crate::file_lock::with_lock(&path, || {
        let mut r = parse(id, &std::fs::read_to_string(&path).unwrap_or_default())?;
        f(&mut r);
        r.updated_at = now_stamp();
        write(&path, &r)?;
        Ok(r)
    })
    .map_err(|e| RecordError::Io(e.to_string()))?
}

/// Every readable record, newest first.
pub fn list(dir: &Path) -> Vec<Record> {
    let mut out: Vec<Record> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(".json")?.to_string();
            load(dir, &id).ok()
        })
        .collect();
    out.sort_by(|a, b| b.id.cmp(&a.id));
    out
}

/// Appends `orchestrate.<kind>` to the events feed. Best effort: a failed event never
/// fails the run.
pub fn emit(kind: &str, r: &Record, data: Value, events_dir: Option<&Path>) {
    let mut data = data;
    if let Value::Object(m) = &mut data {
        m.insert("phase".into(), json!(r.phase.as_str()));
        m.insert("orchestration".into(), json!(r.id));
    }
    let fields = crate::events::EventFields {
        project: Some(r.project.clone()),
        data: Some(data),
        ..Default::default()
    };
    let _ = crate::events::emit(&format!("orchestrate.{kind}"), &r.id, fields, events_dir);
}

#[cfg(test)]
pub(crate) fn sample(id: &str) -> Record {
    Record {
        id: id.into(),
        task: "Add a CSV export".into(),
        project: "demo".into(),
        repo_path: "/repo".into(),
        default_branch: "main".into(),
        cli: "claude".into(),
        phase: Phase::Planning,
        ask: false,
        approved: false,
        pid: None,
        base: None,
        integration_branch: integration_branch(id),
        integration_worktree: None,
        plan: vec![],
        subtasks: BTreeMap::new(),
        verify: None,
        mr_url: None,
        cost_usd: 0.0,
        error: None,
        created_at: now_stamp(),
        updated_at: now_stamp(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "20261220-141503-a3f9";

    #[test]
    fn ids_are_checked_before_any_path_is_built() {
        let id = new_id(chrono::Local::now());
        assert!(check_run_id(&id).is_ok(), "{id}");
        assert!(check_run_id(ID).is_ok());
        for bad in [
            "",
            "../etc",
            "20261220-141503-A3F9",
            "20261220_141503-a3f9",
            "20261220-141503-a3f9x",
        ] {
            assert!(check_run_id(bad).is_err(), "{bad}");
            assert!(record_path(Path::new("/d"), bad).is_err());
        }
        for good in ["api", "ui-2", "0db"] {
            assert!(check_sub_id(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "-x",
            "Api",
            "a/b",
            "a b",
            "x;rm",
            "abcdefghijklmnopqrstuvwxy",
        ] {
            assert!(check_sub_id(bad).is_err(), "{bad}");
        }
        assert_eq!(integration_branch(ID), "loopx/orch-20261220-141503-a3f9");
        assert_eq!(sub_branch(ID, "api"), "loopx/orch-20261220-141503-a3f9-api");
    }

    #[test]
    fn a_record_round_trips_and_updates_under_lock() {
        let d = tempfile::tempdir().unwrap();
        let r = sample(ID);
        create(d.path(), &r).unwrap();
        assert!(create(d.path(), &r).is_err(), "an id is never reused");
        assert_eq!(load(d.path(), ID).unwrap(), r);
        let got = update(d.path(), ID, |r| {
            r.phase = Phase::AwaitingApproval;
            r.cost_usd = 0.4;
        })
        .unwrap();
        assert_eq!(got.phase, Phase::AwaitingApproval);
        let text = std::fs::read_to_string(d.path().join(format!("{ID}.json"))).unwrap();
        assert!(text.contains("\"awaiting_approval\""), "{text}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(d.path().join(format!("{ID}.json")))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert!(matches!(
            load(d.path(), "20261220-141503-0000"),
            Err(RecordError::NotFound(_))
        ));
    }

    #[test]
    fn list_is_newest_first_and_skips_junk() {
        let d = tempfile::tempdir().unwrap();
        create(d.path(), &sample("20261220-141503-a3f9")).unwrap();
        create(d.path(), &sample("20261221-090000-0001")).unwrap();
        std::fs::write(d.path().join("notes.json"), "{}").unwrap();
        std::fs::write(d.path().join("20261222-090000-0002.json"), "{broken").unwrap();
        let ids: Vec<_> = list(d.path()).into_iter().map(|r| r.id).collect();
        assert_eq!(ids, ["20261221-090000-0001", "20261220-141503-a3f9"]);
    }

    #[test]
    fn events_carry_the_phase_and_project() {
        let d = tempfile::tempdir().unwrap();
        emit(
            "planned",
            &sample(ID),
            json!({"subtasks": 3}),
            Some(d.path()),
        );
        let file = crate::events::jsonl_files(d.path()).pop().unwrap();
        let ev = crate::events::read_events_file(&file).pop().unwrap();
        assert_eq!(ev["event_type"], "orchestrate.planned");
        assert_eq!(ev["project"], "demo");
        assert_eq!(ev["data"]["subtasks"], 3);
        assert_eq!(ev["data"]["phase"], "planning");
    }
}
