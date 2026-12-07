//! MR Review loop on LoopKit: pre-reviews open, non-draft GitLab merge requests
//! assigned to the user (as assignee or reviewer; their own only on "Review now") and leaves
//! the findings as *draft* review notes (mirrors
//! `bin/loop_plugins/mr_review.py`). The user publishes them from the MR
//! (Review -> Submit), unless they turned Auto-comment on: then the loop
//! publishes its own drafts one by one. It never calls bulk_publish, approve,
//! or the published `/notes` endpoint.
//!
//! The dashboard's Merge requests tab lists the user's MRs ([`list_my_mrs`])
//! and keeps per-MR choices in [`MrPrefs`]: MRs to skip, and MRs to review on
//! the next run even when already reviewed.
#![allow(
    clippy::type_complexity,
    clippy::field_reassign_with_default,
    clippy::let_unit_value
)]

use crate::connectors::{ApiOpts, Connector, ConnectorError, ConnectorSource};
use crate::dependency_audit::{AuditRunner, SystemRunner};
use crate::loopkit::{self, LoopContext, LoopPlugin, Outcome, PluginError, Status, WorkItem};
use crate::loops_config::{py_str, py_truthy};
use crate::mr_gates;
use crate::providers::binding::{Binding, Endpoint};
use crate::providers::{ChangeRequest, CrFilter, DiffPosition, DraftNote, ProviderError};
use crate::review;
pub use crate::review::diff::{build_diff_text, diff_line_map};
pub(crate) use crate::review::render::defuse;
use crate::review::render::flat_path;
pub use crate::review::render::{finding_note, summary_note};
use crate::review::taxonomy::verdict_label;
pub use crate::review::taxonomy::{
    DIFF_CAP_BYTES, MAX_BODY, MAX_NOTE, MAX_OVERVIEW, MAX_RISKS, MAX_SUMMARY, MAX_TITLE,
};
use crate::seen_store::SeenStore;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MAX_DESCRIPTION: usize = 4096;
const MAX_DIFF_PAGES: u32 = 20;
const MAX_DRAFT_PAGES: u32 = 20;
const SIGNATURE: &str = "\n\n_\u{2014} LoopX pre-review_";
const PREFS_FILE: &str = "mr-prefs.json";
pub const DENIED_MESSAGE: &str = "token needs the api scope to write draft notes";

/// What a poster can fail with.
#[derive(Debug, Clone, PartialEq)]
pub enum PostError {
    /// GitLab refused a draft-note write with 401/403 (read-only token).
    Denied(String),
    Other(ConnectorError),
}

impl PostError {
    fn into_plugin(self) -> PluginError {
        match self {
            PostError::Denied(m) => PluginError::new("DraftWriteDenied", m),
            PostError::Other(e) => e.into(),
        }
    }
}

/// `(connector, payload, cleaned answer)` -> `{drafts, fallback_general[, partial]}`.
pub type Poster =
    Box<dyn Fn(&dyn Connector, &Value, &Value) -> Result<Value, PostError> + Send + Sync>;
/// Has this item key been reviewed already? (read-only)
pub type SeenFn = Box<dyn Fn(&str) -> bool + Send + Sync>;
/// `(prompt, model, budget_usd, ctx)` -> `(reply, cost_usd)` for the verification pass.
pub type VerifyFn = Box<
    dyn Fn(&str, &str, f64, &LoopContext) -> Result<(String, Option<f64>), String> + Send + Sync,
>;

/// `(mr_ref, title)` -> job id: starts Fix now for a `loopx fix` command.
pub type FixStarter = Box<dyn Fn(&str, &str) -> Result<String, String> + Send + Sync>;

/// The production Fix now launcher (the runner re-checks eligibility itself).
pub fn live_fix_starter() -> FixStarter {
    Box::new(|mr_ref, title| {
        let exe = std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "loopx".to_string());
        let dir = crate::mr_fix::jobs::jobs_dir(&crate::config::home_dir());
        crate::mr_fix::jobs::start(&dir, mr_ref, title, &|log| {
            crate::mr_fix::jobs::spawn_runner(log, &exe, mr_ref, &[])
        })
        .map(|j| j.id)
    })
}

/// Commands nobody could apply are dropped after a day.
const COMMAND_TTL: Duration = Duration::from_secs(24 * 3600);
/// GitLab's Developer access level.
const DEVELOPER: i64 = 30;

/// Where semgrep rule packs are cached and how they are downloaded.
pub struct SemgrepCache {
    pub dir: PathBuf,
    pub fetch: Box<dyn Fn(&str) -> Result<String, String> + Send + Sync>,
    pub refreshed: Mutex<bool>,
}

impl SemgrepCache {
    pub fn live() -> Self {
        Self {
            dir: review::semgrep_rules::cache_dir(),
            fetch: Box::new(review::semgrep_rules::http_fetch),
            refreshed: Mutex::new(false),
        }
    }
}

/// The production verification call: sealed, tool-less, on `model`.
pub fn sealed_verifier() -> VerifyFn {
    Box::new(|prompt, model, budget, ctx| {
        let log = ctx.log.clone();
        let mut sink = move |m: &str| log(m);
        let hooks = crate::agents::sealed::SealedHooks {
            model: Some(model),
            ..Default::default()
        };
        crate::agents::sealed::sealed_call(prompt, 240.0, &mut sink, Some(budget), &hooks)
            .map(|r| (r.text, r.cost_usd))
            .map_err(|e| e.0)
    })
}

pub fn item_key(account_id: &str, project_id: &str, iid: &str, head_sha: &str) -> String {
    format!("mr:{account_id}:{project_id}!{iid}@{head_sha}")
}

pub const MAX_GATE_INLINE: usize = 5;
pub const AUDIT_RUN_BUDGET: Duration = Duration::from_secs(300);
const GATE_NOTE_BODY: &str = "LoopX's secret scan, the same check its own fixes pass before their merge request opens, matched this added line. The matched text is not repeated here. If it is a real credential, revoke it and remove it from the branch history; if it is a test value, move it under a test or fixture path.";

pub(crate) fn gate_findings(security: &Value) -> Vec<Value> {
    security
        .pointer("/evidence/blocking")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|h| {
            let path = h
                .get("path")
                .and_then(Value::as_str)
                .filter(|p| !p.is_empty())?;
            let rule = crate::pre_review::one_line(
                h.get("rule").and_then(Value::as_str).unwrap_or("secret"),
            )
            .replace('`', "'");
            let line = h
                .get("line")
                .and_then(Value::as_i64)
                .filter(|l| *l >= 1)
                .unwrap_or(1);
            let title = format!("Possible secret: `{rule}` (secret scan)");
            Some(
                json!({"id": review::findings::finding_id(path, "security", &title),
                        "path": path, "line": line, "severity": "blocker", "category": "security",
                        "title": title,
                        "body": GATE_NOTE_BODY, "suggestion": "", "source": "secret_scan"}),
            )
        })
        .take(MAX_GATE_INLINE)
        .collect()
}

pub(crate) fn security_result(security: &Value) -> crate::loop_result::VerificationResult {
    crate::loop_result::VerificationResult {
        name: "security_scan".into(),
        passed: security
            .get("passed")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        exit_code: None,
        duration_ms: 0,
        output: security.get("output").map_or(String::new(), py_str),
        evidence: security
            .get("evidence")
            .cloned()
            .unwrap_or_else(|| json!({})),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum DependencyCheck {
    Omitted,
    /// Not run, already worded as a checks line.
    Line(String),
    /// Could not run (a files API error), already worded as a checks line.
    Failed(String),
    Ran(crate::loop_result::VerificationResult),
}

impl DependencyCheck {
    fn blocks(&self) -> bool {
        matches!(self, DependencyCheck::Ran(r) if !r.passed
            && !r.evidence.get("error").is_some_and(crate::loop_serialize::truthy))
    }

    fn blocking(&self) -> usize {
        match self {
            DependencyCheck::Ran(r) => r
                .evidence
                .get("blocking")
                .and_then(Value::as_array)
                .map_or(0, Vec::len),
            _ => 0,
        }
    }
}

/// The MR reference (`group/app!7`) and its project, as events name them.
fn event_ref(item: &WorkItem) -> (String, String) {
    let payload = &item.payload;
    let reference = item
        .meta
        .get("ref")
        .and_then(Value::as_str)
        .filter(|r| !r.is_empty())
        .map_or_else(
            || {
                format!(
                    "{}!{}",
                    py_str(&payload["project_id"]),
                    py_str(&payload["iid"])
                )
            },
            str::to_string,
        );
    let project = reference
        .rsplit_once(['!', '#'])
        .map_or(reference.as_str(), |(p, _)| p)
        .to_string();
    (reference, project)
}

/// [`review::stats::REVIEWED_EVENT`]: severity and category per posted finding, no text.
fn emit_reviewed_event(item: &WorkItem, findings: &[Value], ctx: &LoopContext) {
    let findings: Vec<Value> = findings
        .iter()
        .map(|f| json!({"severity": f["severity"], "category": f["category"]}))
        .collect();
    crate::runner_util::emit_best_effort(
        review::stats::REVIEWED_EVENT,
        Some(&ctx.run_id),
        crate::events::EventFields {
            issue_run_id: None,
            project: Some(event_ref(item).1),
            issue_iid: None,
            data: Some(json!({"findings": findings})),
        },
        ctx.events_dir.as_deref(),
    );
}

/// `mr_review.gates_completed`: rule ids and advisory ids only, never a path,
/// matched text or advisory title.
fn emit_gates_event(
    item: &WorkItem,
    security: Option<&crate::loop_result::VerificationResult>,
    dependency: &DependencyCheck,
    posted: bool,
    ctx: &LoopContext,
) {
    let Some(security) = security else { return };
    let payload = &item.payload;
    let (reference, project) = event_ref(item);
    let list = |r: &crate::loop_result::VerificationResult, k: &str| {
        r.evidence
            .get(k)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let ids = |r: &crate::loop_result::VerificationResult, k: &str| {
        list(r, "blocking")
            .iter()
            .filter_map(|h| h.get(k).cloned())
            .collect::<Vec<_>>()
    };
    let dependency = match dependency {
        DependencyCheck::Ran(r) => json!({
            "ran": true, "observed_passed": r.passed,
            "error": r.evidence.get("error").is_some_and(crate::loop_serialize::truthy),
            "blocking_ids": ids(r, "id")}),
        DependencyCheck::Failed(_) => {
            json!({"ran": false, "observed_passed": null, "error": true, "blocking_ids": []})
        }
        _ => json!({"ran": false, "observed_passed": null, "error": false, "blocking_ids": []}),
    };
    let data = json!({
        "source": "human_mr", "mr": reference, "iid": payload["iid"],
        "head_sha": payload["diff_refs"]["head_sha"], "posted": posted,
        "security": {
            "observed_passed": security.passed,
            "blocking_rules": ids(security, "rule"),
            "advisory": list(security, "advisory").len(),
            "unscanned": security.evidence.get("unscanned").and_then(Value::as_u64).unwrap_or(0),
        },
        "dependency": dependency,
    });
    crate::runner_util::emit_best_effort(
        "mr_review.gates_completed",
        Some(&ctx.run_id),
        crate::events::EventFields {
            issue_run_id: None,
            project: Some(project),
            issue_iid: None,
            data: Some(data),
        },
        ctx.events_dir.as_deref(),
    );
}

/// What `after_item` needs from the review config (kept in meta, never in the prompt),
/// plus the lines the summary note shows under "Review scope".
fn review_meta(cfg: &review::config::ReviewConfig, filtered: usize, guidance: usize) -> Value {
    let mut notes = cfg.notes.clone();
    if guidance > 0 {
        notes.push(format!("{guidance} repository guidance source(s) used"));
    }
    if filtered > 0 {
        notes.push(format!("{filtered} file(s) not reviewed (path filters)"));
    }
    if cfg
        .provenance
        .get("profile")
        .is_some_and(|s| s != "default")
    {
        notes.push(format!("Profile: {}", cfg.profile));
    }
    let mut meta =
        json!({"min_severity": cfg.min_severity, "profile": cfg.profile, "notes": notes});
    if !cfg.tools.is_empty() {
        meta["tools"] = json!(cfg.tools);
    }
    meta
}

/// The "Automated checks" lines, rendered by the same functions as the
/// agent MR description's Pre-review section.
pub(crate) fn gate_checks(
    security: Option<&crate::loop_result::VerificationResult>,
    dependency: &DependencyCheck,
) -> Vec<String> {
    let mut would = Vec::new();
    if security.is_some_and(|s| !s.passed) {
        would.push("secret scan");
    }
    if dependency.blocks() {
        would.push("dependency audit");
    }
    let mut lines = Vec::new();
    if !would.is_empty() {
        lines.push(format!(
            "\u{26d4} Would block a LoopX fix: {}",
            would.join(", ")
        ));
    }
    if let Some(s) = security {
        let mut line = crate::pre_review::security_line(s);
        let unscanned = s
            .evidence
            .get("unscanned")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let mut coverage = Vec::new();
        if unscanned > 0 {
            coverage.push(format!(
                "{unscanned} file(s) without a text diff not scanned"
            ));
        }
        if s.evidence.get("truncated").and_then(Value::as_bool) == Some(true) {
            coverage.push("diff truncated".to_string());
        }
        if !coverage.is_empty() {
            line.push_str(&format!(" ({})", coverage.join("; ")));
        }
        lines.push(line);
    }
    match dependency {
        DependencyCheck::Omitted => {}
        DependencyCheck::Line(l) | DependencyCheck::Failed(l) => lines.push(l.clone()),
        DependencyCheck::Ran(r) => {
            let mut line = crate::pre_review::dependency_line(r);
            for n in r
                .evidence
                .get("notes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                line.push_str(&format!("; {n}"));
            }
            lines.push(line);
        }
    }
    lines
}

/// The changes from `last` to `head` when `last` is an ancestor of `head` (a plain
/// push); `None` after a force-push or rebase, so the MR gets a full review.
fn delta_changes(
    conn: &dyn Connector,
    pid: &str,
    last: &str,
    head: &str,
) -> Result<Option<Vec<Value>>, ConnectorError> {
    let base = conn.api(
        "GET",
        &format!("/projects/{pid}/repository/merge_base?refs[]={last}&refs[]={head}"),
        &ApiOpts::default(),
    );
    match base {
        Ok(b) if b["id"].as_str() == Some(last) => {}
        Ok(_) => return Ok(None),
        Err(e) if matches!(e.status(), Some(400 | 404)) => return Ok(None),
        Err(e) => return Err(e),
    }
    let cmp = conn.api(
        "GET",
        &format!("/projects/{pid}/repository/compare?from={last}&to={head}&straight=true"),
        &ApiOpts::default(),
    )?;
    Ok(Some(cmp["diffs"].as_array().cloned().unwrap_or_default()))
}

/// The repository's `.loopx/checks/*.md` at `sha`, with a note per ignored file.
fn repo_checks(
    conn: &dyn Connector,
    pid: &str,
    sha: &str,
) -> (Vec<review::checks::Check>, Vec<String>) {
    let Ok(tree) = conn.api(
        "GET",
        &format!("/projects/{pid}/repository/tree?path=.loopx%2Fchecks&ref={sha}&per_page=50"),
        &ApiOpts::default(),
    ) else {
        return (Vec::new(), Vec::new());
    };
    let (mut checks, mut notes) = (Vec::new(), Vec::new());
    let names: Vec<String> = tree
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["type"] == "blob")
        .filter_map(|e| {
            e["name"]
                .as_str()
                .filter(|n| n.ends_with(".md"))
                .map(str::to_string)
        })
        .take(review::checks::MAX_FILES)
        .collect();
    for name in names {
        let path = format!("{}/{name}", review::checks::DIR);
        let parsed =
            match mr_gates::fetch_text(conn, pid, &path, sha, review::checks::MAX_FILE_BYTES) {
                Ok(Some(Ok(text))) => review::checks::parse(&name, &text),
                Ok(Some(Err(e))) => Err(e),
                Ok(None) => continue,
                Err(e) => Err(format!("could not read it: {}", e.class_name())),
            };
        match parsed {
            Ok(c) => checks.push(c),
            Err(e) => notes.push(format!("`{path}` ignored: {e}")),
        }
    }
    (checks, notes)
}

/// The MR's discussions (at most 5 pages); empty on any error.
fn mr_discussions(conn: &dyn Connector, mr: &Value) -> Vec<Value> {
    let mut all = Vec::new();
    for page in 1..=5u32 {
        let Ok(rows) = conn.api(
            "GET",
            &format!(
                "/projects/{}/merge_requests/{}/discussions?per_page=100&page={page}",
                py_str(&mr["project_id"]),
                py_str(&mr["iid"])
            ),
            &ApiOpts::default(),
        ) else {
            break;
        };
        let rows = rows.as_array().cloned().unwrap_or_default();
        let full = rows.len() == 100;
        all.extend(rows);
        if !full {
            break;
        }
    }
    all
}

/// `(finding id, discussion id)` for published LoopX findings among `ids`.
fn finding_discussions(discussions: &[Value], ids: &[String]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for d in discussions {
        let first = d["notes"][0]["body"].as_str().unwrap_or("");
        if let (Some(f), Some(did)) = (
            review::render::parse_finding_marker(first),
            d["id"].as_str(),
        ) {
            if ids.contains(&f.id) && !out.iter().any(|(i, _)| *i == f.id) {
                out.push((f.id, did.to_string()));
            }
        }
    }
    out
}

/// Has anyone acted on LoopX's last review of this MR? Not while it is still
/// unpublished drafts; once published, only a push made after it counts. Any
/// lookup failure, or no LoopX note to go by, counts as answered.
fn last_review_answered(conn: &dyn Connector, pid: &str, iid: &str) -> bool {
    let get = |path: String| {
        conn.api("GET", &path, &ApiOpts::default())
            .ok()
            .and_then(|v| v.as_array().cloned())
    };
    let base = format!("/projects/{pid}/merge_requests/{iid}");
    let sig = SIGNATURE.trim();
    let signed = |v: &Value| v.as_str().is_some_and(|s| s.trim_end().ends_with(sig));
    let Some(drafts) = get(format!("{base}/draft_notes?per_page=100")) else {
        return true;
    };
    if drafts.iter().any(|d| signed(&d["note"])) {
        return false;
    }
    let time = |v: &Value| {
        v.as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
    };
    let mut reviewed_at = None;
    for page in 1..=5u32 {
        let Some(notes) = get(format!(
            "{base}/notes?sort=desc&order_by=created_at&per_page=100&page={page}"
        )) else {
            return true;
        };
        reviewed_at = notes
            .iter()
            .filter(|n| n["system"] != json!(true) && signed(&n["body"]))
            .filter_map(|n| time(&n["created_at"]))
            .max();
        if reviewed_at.is_some() || notes.len() < 100 {
            break;
        }
    }
    let Some(reviewed_at) = reviewed_at else {
        return true;
    };
    let Some(versions) = get(format!("{base}/versions?per_page=100")) else {
        return true;
    };
    versions
        .iter()
        .filter_map(|v| time(&v["created_at"]))
        .any(|pushed| pushed > reviewed_at)
}

fn drafts_path(mr: &Value) -> String {
    format!(
        "/projects/{}/merge_requests/{}/draft_notes",
        py_str(&mr["project_id"]),
        py_str(&mr["iid"])
    )
}

fn post_draft(
    conn: &dyn Connector,
    mr: &Value,
    note: &str,
    position: Option<&Value>,
) -> Result<Value, ConnectorError> {
    let mut body = Map::new();
    body.insert("note".into(), json!(note));
    if let Some(p) = position {
        body.insert("position".into(), p.clone());
    }
    // Non-idempotent: never auto-retry (a timeout after creation would duplicate it).
    conn.api(
        "POST",
        &drafts_path(mr),
        &ApiOpts::json(Value::Object(body)).once(),
    )
}

/// Delete this loop's own earlier drafts (partial runs, older SHAs), across
/// every page. Drafts without the LoopX signature are never touched. All pages
/// are listed before deleting, so a deletion never shifts a later page.
fn clear_old_drafts(
    conn: &dyn Connector,
    mr: &Value,
    keep: &BTreeSet<String>,
) -> Result<(), ConnectorError> {
    let ours: Vec<i64> = signed_drafts(conn, mr)?
        .into_iter()
        .filter(|(_, row)| {
            let note = py_str(&row["note"]);
            let reply = row.get("discussion_id").is_some_and(py_truthy);
            let kept =
                review::render::parse_finding_marker(&note).is_some_and(|f| keep.contains(&f.id));
            !reply && !kept
        })
        .map(|(id, _)| id)
        .collect();
    for id in ours {
        conn.api(
            "DELETE",
            &format!("{}/{id}", drafts_path(mr)),
            &ApiOpts::default().once(),
        )?;
    }
    Ok(())
}

/// Publish every draft this loop left on the MR (Auto-comment), one by one so
/// the user's own unsigned drafts stay unpublished.
fn publish_own_drafts(conn: &dyn Connector, mr: &Value) -> Result<u64, ConnectorError> {
    let ours = signed_drafts(conn, mr)?;
    for (id, _) in &ours {
        conn.api(
            "PUT",
            &format!("{}/{id}/publish", drafts_path(mr)),
            &ApiOpts::default().once(),
        )?;
    }
    Ok(ours.len() as u64)
}

/// `(id, row)` of every draft note on the MR carrying the LoopX signature.
fn signed_drafts(conn: &dyn Connector, mr: &Value) -> Result<Vec<(i64, Value)>, ConnectorError> {
    let mut ours = Vec::new();
    let sig = SIGNATURE.trim();
    for page in 1..=MAX_DRAFT_PAGES {
        let rows = conn.api(
            "GET",
            &format!("{}?per_page=100&page={page}", drafts_path(mr)),
            &ApiOpts::default(),
        )?;
        let rows = rows.as_array().cloned().unwrap_or_default();
        for row in &rows {
            let Some(obj) = row.as_object() else { continue };
            let Some(id) = obj.get("id").filter(|v| !v.is_null()) else {
                continue;
            };
            let note = obj
                .get("note")
                .filter(|v| py_truthy(v))
                .map(py_str)
                .unwrap_or_default();
            if note.trim_end().ends_with(sig) {
                if let Some(n) = id
                    .as_i64()
                    .or_else(|| id.as_str().and_then(|s| s.parse().ok()))
                {
                    ours.push((n, row.clone()));
                }
            }
        }
        if rows.len() < 100 {
            break;
        }
    }
    Ok(ours)
}

fn post_all(
    conn: &dyn Connector,
    mr: &Value,
    answer: &Value,
    drafts: &mut u64,
    fallback: &mut u64,
) -> Result<(), ConnectorError> {
    let refs = &mr["diff_refs"];
    let context_lines = diff_line_map(mr.get("diff").and_then(Value::as_str).unwrap_or(""));
    let old_paths = mr.get("old_paths").cloned().unwrap_or(Value::Null);
    let keep: BTreeSet<String> = answer
        .get("keep_draft_ids")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    clear_old_drafts(conn, mr, &keep)?;
    for r in answer
        .get("replies")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        let (Some(discussion), Some(body)) = (r["discussion_id"].as_str(), r["body"].as_str())
        else {
            continue;
        };
        conn.api(
            "POST",
            &drafts_path(mr),
            &ApiOpts::json(json!({"note": format!("{body}{SIGNATURE}"), "in_reply_to_discussion_id": discussion}))
                .once(),
        )?;
        *drafts += 1;
    }
    for f in answer
        .get("findings")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        let path = py_str(&f["path"]);
        let note = format!("{}{SIGNATURE}", finding_note(&f));
        let mut position = Map::new();
        position.insert("position_type".into(), json!("text"));
        for k in ["base_sha", "start_sha", "head_sha"] {
            position.insert(k.into(), refs[k].clone());
        }
        let old_path = old_paths.get(&path).cloned().unwrap_or_else(|| json!(path));
        position.insert("old_path".into(), old_path);
        position.insert("new_path".into(), json!(path));
        position.insert("new_line".into(), f["line"].clone());
        if let Some(old_line) = f["line"]
            .as_i64()
            .and_then(|l| context_lines.get(&path)?.get(&l))
        {
            position.insert("old_line".into(), json!(old_line));
        }
        match post_draft(conn, mr, &note, Some(&Value::Object(position))) {
            Ok(_) => {}
            Err(ConnectorError::Http(e)) if matches!(e.status, Some(400) | Some(422)) => {
                post_draft(
                    conn,
                    mr,
                    &format!("`{}:{}` {note}", flat_path(&path), py_str(&f["line"])),
                    None,
                )?;
                *fallback += 1;
            }
            Err(e) => return Err(e),
        }
        *drafts += 1;
    }
    if let Some(summary) = summary_note(answer) {
        post_draft(conn, mr, &format!("{summary}{SIGNATURE}"), None)?;
        *drafts += 1;
    }
    Ok(())
}

/// Returns `{"drafts", "fallback_general"}` (+ `"partial": ClassName` when a
/// failure hit after at least one draft was posted). `Denied` on 401/403, and
/// the original error when nothing was posted.
pub fn post_review(conn: &dyn Connector, mr: &Value, answer: &Value) -> Result<Value, PostError> {
    let (mut drafts, mut fallback) = (0u64, 0u64);
    match post_all(conn, mr, answer, &mut drafts, &mut fallback) {
        Ok(()) if answer["publish"] == true => match publish_own_drafts(conn, mr) {
            Ok(n) => Ok(json!({"drafts": drafts, "fallback_general": fallback, "published": n})),
            Err(e) => Ok(
                json!({"drafts": drafts, "fallback_general": fallback, "partial": e.class_name()}),
            ),
        },
        Ok(()) => Ok(json!({"drafts": drafts, "fallback_general": fallback})),
        Err(e) => {
            if drafts > 0 {
                return Ok(
                    json!({"drafts": drafts, "fallback_general": fallback, "partial": e.class_name()}),
                );
            }
            if matches!(e.status(), Some(401) | Some(403)) {
                return Err(PostError::Denied(DENIED_MESSAGE.into()));
            }
            Err(PostError::Other(e))
        }
    }
}

/// Is this MR a draft? GitLab's `draft` flag (`work_in_progress` before 13.x),
/// or a draft title prefix.
pub fn is_draft(mr: &Value) -> bool {
    let flag = |k: &str| mr.get(k).and_then(Value::as_bool) == Some(true);
    let title = mr
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim_start()
        .to_lowercase();
    flag("draft")
        || flag("work_in_progress")
        || ["draft:", "[draft]", "(draft)", "draft -", "wip:", "[wip]"]
            .iter()
            .any(|p| title.starts_with(p))
}

/// One MR regardless of its head SHA: `account:project_id!iid`.
pub fn mr_ref(account_id: &str, project_id: &str, iid: &str) -> String {
    format!("{account_id}:{project_id}!{iid}")
}

/// `(ref, project, iid)` of each "Review now" request for `account_id`.
fn requested_here<'a>(prefs: &'a MrPrefs, account_id: &str) -> Vec<(String, &'a str, &'a str)> {
    let prefix = format!("{account_id}:");
    prefs
        .requested
        .iter()
        .filter_map(|r| {
            let (project, iid) = r.strip_prefix(&prefix)?.split_once('!')?;
            Some((r.clone(), project, iid))
        })
        .collect()
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn row_ref(account_id: &str, row: &Value) -> String {
    mr_ref(
        account_id,
        &row.get("project_id").map_or("None".into(), py_str),
        &row.get("iid").map_or("None".into(), py_str),
    )
}

/// The user's per-MR choices, kept beside the loop's `seen.json`
/// (`<state root>/mr-review-loop/mr-prefs.json`): MRs never to review, MRs
/// to review on the next run even when already reviewed, and MRs whose review
/// failed (with why), left alone on every commit until "Review now". Plus two
/// loop-wide choices: Auto-comment (publish reviews instead of leaving them
/// pending) and an optional limit on findings per review (none: the model decides).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MrPrefs {
    pub skip: BTreeSet<String>,
    pub requested: BTreeSet<String>,
    pub failed: BTreeMap<String, String>,
    pub auto_comment: bool,
    pub max_findings: Option<usize>,
}

impl MrPrefs {
    pub fn path(state_root: &Path) -> PathBuf {
        state_root.join("mr-review-loop").join(PREFS_FILE)
    }

    /// Missing or malformed reads as empty.
    pub fn load(state_root: &Path) -> Self {
        let data: Value = std::fs::read_to_string(Self::path(state_root))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        let set = |k: &str| {
            data.get(k)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        };
        let failed = data
            .get("failed")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string()))
            .collect();
        Self {
            skip: set("skip"),
            requested: set("requested"),
            failed,
            auto_comment: data["auto_comment"] == true,
            max_findings: data["max_findings"]
                .as_u64()
                .filter(|n| *n > 0)
                .map(|n| n as usize),
        }
    }

    /// Load, change, and write back atomically.
    pub fn update(state_root: &Path, change: impl FnOnce(&mut Self)) -> std::io::Result<Self> {
        let mut prefs = Self::load(state_root);
        change(&mut prefs);
        let path = Self::path(state_root);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        let body = json!({"skip": prefs.skip, "requested": prefs.requested, "failed": prefs.failed,
                   "auto_comment": prefs.auto_comment, "max_findings": prefs.max_findings});
        std::fs::write(&tmp, serde_json::to_string_pretty(&body)? + "\n")?;
        std::fs::rename(&tmp, &path)?;
        Ok(prefs)
    }
}

/// One open MR the user authored or is assigned to (as assignee or reviewer).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MyMr {
    pub account: String,
    pub project_id: String,
    pub iid: String,
    pub title: String,
    pub web_url: String,
    /// `group/project!iid`.
    pub reference: String,
    pub author: String,
    pub author_username: String,
    pub created_at: String,
    pub sha: String,
    /// The branch the MR merges from (GitLab `source_branch`, GitHub head branch).
    pub source_branch: String,
    /// The project the source branch lives in; differs from `project_id` for a fork.
    pub source_project_id: String,
    pub draft: bool,
    pub authored: bool,
    pub assignee: bool,
    pub reviewer: bool,
}

impl MyMr {
    pub fn mr_ref(&self) -> String {
        mr_ref(&self.account, &self.project_id, &self.iid)
    }

    /// Is it assigned to the user (and not their own)? Only these are reviewed
    /// automatically; the user's own only on "Review now".
    pub fn reviewable(&self) -> bool {
        (self.assignee || self.reviewer) && !self.authored
    }
}

/// Where an MR stands with the review loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewState {
    /// The user's own MR: reviewed only on "Review now".
    Own,
    Draft,
    /// The user chose to skip it.
    Skipped,
    /// Its review failed; left alone until "Review now".
    Failed,
    /// "Review now" was pressed; the next run reviews it.
    Requested,
    /// Its current head SHA has been reviewed.
    Reviewed,
    /// New, or new commits since the last review: the next run reviews it.
    Pending,
}

pub fn review_state(mr: &MyMr, prefs: &MrPrefs, seen: impl Fn(&str) -> bool) -> ReviewState {
    let r = mr.mr_ref();
    let reviewed =
        || !mr.sha.is_empty() && seen(&item_key(&mr.account, &mr.project_id, &mr.iid, &mr.sha));
    if !mr.reviewable() {
        if mr.draft {
            ReviewState::Own
        } else if prefs.requested.contains(&r) {
            ReviewState::Requested
        } else if prefs.failed.contains_key(&r) {
            ReviewState::Failed
        } else if reviewed() {
            ReviewState::Reviewed
        } else {
            ReviewState::Own
        }
    } else if mr.draft {
        ReviewState::Draft
    } else if prefs.requested.contains(&r) {
        ReviewState::Requested
    } else if prefs.skip.contains(&r) {
        ReviewState::Skipped
    } else if prefs.failed.contains_key(&r) {
        ReviewState::Failed
    } else if reviewed() {
        ReviewState::Reviewed
    } else {
        ReviewState::Pending
    }
}

/// The MRs of one GitLab account; `error` is a safe class name only.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AccountMrs {
    pub account_id: String,
    pub account_label: String,
    pub mrs: Vec<MyMr>,
    pub error: Option<String>,
}

const MY_MR_ROLES: [&str; 3] = ["author_id", "assignee_id", "reviewer_id"];

/// Is the MR's project still active, i.e. neither archived nor scheduled for
/// deletion? `non_archived=true` already filters the lists on GitLab versions
/// that honour it; this catches the rest. Looked up once per project; a failed
/// lookup counts as active, so an MR is never hidden by a flaky request.
fn project_active(conn: &dyn Connector, cache: &mut BTreeMap<String, bool>, row: &Value) -> bool {
    let pid = row.get("project_id").map_or("None".into(), py_str);
    *cache.entry(pid).or_insert_with_key(|pid| {
        conn.api("GET", &format!("/projects/{pid}"), &ApiOpts::default())
            .map_or(true, |p| {
                let set = |k: &str| p.get(k).is_some_and(py_truthy);
                !set("archived") && !set("marked_for_deletion_at") && !set("marked_for_deletion_on")
            })
    })
}

fn my_mrs(conn: &dyn Connector, account_id: &str) -> Result<Vec<MyMr>, ConnectorError> {
    let me = conn.api("GET", "/user", &ApiOpts::default())?;
    let id = me
        .get("id")
        .map(py_str)
        .ok_or_else(|| ConnectorError::Other {
            class: "KeyError".into(),
            detail: "id".into(),
        })?;
    let mut out: Vec<MyMr> = Vec::new();
    let mut active = BTreeMap::new();
    for role in MY_MR_ROLES {
        let rows = conn.api(
            "GET",
            &format!(
                "/merge_requests?{role}={id}&state=opened&scope=all&non_archived=true&per_page=100"
            ),
            &ApiOpts::default(),
        )?;
        for row in rows.as_array().into_iter().flatten() {
            if !project_active(conn, &mut active, row) {
                continue;
            }
            let s = |k: &str| {
                row.get(k)
                    .filter(|v| py_truthy(v))
                    .map_or(String::new(), py_str)
            };
            let r = row_ref(account_id, row);
            let i = match out.iter().position(|m| m.mr_ref() == r) {
                Some(i) => i,
                None => {
                    let author = row.get("author").cloned().unwrap_or(Value::Null);
                    let iid = s("iid");
                    out.push(MyMr {
                        account: account_id.to_string(),
                        project_id: s("project_id"),
                        reference: row
                            .pointer("/references/full")
                            .filter(|v| py_truthy(v))
                            .map_or_else(|| format!("!{iid}"), py_str),
                        iid,
                        title: s("title"),
                        web_url: s("web_url"),
                        author: author.get("name").map_or(String::new(), py_str),
                        author_username: author.get("username").map_or(String::new(), py_str),
                        created_at: s("created_at"),
                        sha: s("sha"),
                        source_branch: s("source_branch"),
                        source_project_id: s("source_project_id"),
                        draft: is_draft(row),
                        ..MyMr::default()
                    });
                    out.len() - 1
                }
            };
            let mr = &mut out[i];
            match role {
                "author_id" => mr.authored = true,
                "assignee_id" => mr.assignee = true,
                _ => mr.reviewer = true,
            }
        }
    }
    // Newest first (ISO 8601 timestamps sort as text).
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(out)
}

// ---- GitHub (through the provider layer) --------------------------------------

/// Is this account's kind reviewed through `crate::providers` rather than
/// GitLab's own API (draft notes)? Every connected provider is.
fn via_provider(kind: &str) -> bool {
    crate::providers::Provider::from_kind(kind).is_some_and(|p| p.connected())
}

fn provider_err(e: ProviderError) -> ConnectorError {
    match e {
        ProviderError::Connector(c) => c,
        other => ConnectorError::Other {
            class: other.class_name(),
            detail: String::new(),
        },
    }
}

fn repo_binding(account: &str, repo: &str) -> Binding {
    let ep = Endpoint {
        account: account.to_string(),
        path: repo.to_string(),
    };
    Binding {
        code: ep.clone(),
        tracker: ep,
    }
}

/// `(changed new paths, {new_path: old_path} of renamed files)`.
fn changed_paths(changes: &[Value]) -> (BTreeSet<String>, Map<String, Value>) {
    let changed: BTreeSet<String> = changes
        .iter()
        .filter_map(|c| c.get("new_path").filter(|v| py_truthy(v)).map(py_str))
        .collect();
    let mut old_paths = Map::new();
    for c in changes {
        let (old, new) = (c.get("old_path"), c.get("new_path"));
        if let (Some(o), Some(n)) = (old.filter(|v| py_truthy(v)), new.filter(|v| py_truthy(v))) {
            if o != n {
                old_paths.insert(py_str(n), json!(py_str(o)));
            }
        }
    }
    (changed, old_paths)
}

/// The user's open pull requests on a GitHub account, in any repository.
fn hosted_my_mrs(
    source: &dyn ConnectorSource,
    account_id: &str,
) -> Result<Vec<MyMr>, ConnectorError> {
    let host = crate::providers::account_host(source, account_id).map_err(provider_err)?;
    let me = host.me().map_err(provider_err)?;
    let mut out: Vec<MyMr> = Vec::new();
    for filter in [
        CrFilter::Mine,
        CrFilter::Assigned,
        CrFilter::ReviewRequested,
    ] {
        for cr in host
            .change_requests_anywhere(filter, &me, None, 100)
            .map_err(provider_err)?
        {
            let iid = cr.number.to_string();
            let r = mr_ref(account_id, &cr.repo, &iid);
            let i = match out.iter().position(|m| m.mr_ref() == r) {
                Some(i) => i,
                None => {
                    out.push(MyMr {
                        account: account_id.to_string(),
                        project_id: cr.repo.clone(),
                        reference: format!("{}#{}", cr.repo, cr.number),
                        iid,
                        title: cr.title.clone(),
                        web_url: cr.web_url.clone(),
                        author: cr.author.clone(),
                        author_username: cr.author.clone(),
                        created_at: cr.raw.get("created_at").map_or(String::new(), py_str),
                        sha: cr.head_sha.clone(),
                        source_branch: cr.source_branch.clone(),
                        source_project_id: cr
                            .raw
                            .pointer("/head/repo/full_name")
                            .map_or(String::new(), py_str),
                        draft: cr.draft || is_draft(&json!({"title": cr.title})),
                        ..MyMr::default()
                    });
                    out.len() - 1
                }
            };
            let mr = &mut out[i];
            match filter {
                CrFilter::Mine => mr.authored = true,
                CrFilter::Assigned => mr.assignee = true,
                CrFilter::ReviewRequested => mr.reviewer = true,
            }
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(out)
}

/// The pending review for a provider-hosted pull request: the summary and
/// every finding the provider can place as a line comment, in one review
/// the user submits themselves. Never approves or submits.
pub fn post_review_hosted(
    src: &dyn ConnectorSource,
    mr: &Value,
    answer: &Value,
) -> Result<Value, PostError> {
    let other = |e: ProviderError| PostError::Other(provider_err(e));
    let n = mr["iid"]
        .as_u64()
        .or_else(|| py_str(&mr["iid"]).parse().ok())
        .ok_or_else(|| PostError::Other(ConnectorError::msg("no pull request number")))?;
    let r = crate::providers::resolve(
        src,
        &repo_binding(&py_str(&mr["account"]), &py_str(&mr["project_id"])),
    )
    .map_err(other)?;
    let cr = r.code.change_request(n).map_err(other)?;
    let old_paths = mr.get("old_paths").cloned().unwrap_or(Value::Null);
    let mut notes: Vec<DraftNote> = Vec::new();
    if let Some(summary) = summary_note(answer) {
        notes.push(DraftNote {
            position: None,
            body: summary,
        });
    }
    for f in answer
        .get("findings")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let path = py_str(&f["path"]);
        notes.push(DraftNote {
            position: Some(DiffPosition {
                old_path: old_paths.get(&path).map(py_str),
                line: f["line"].as_u64(),
                head_sha: Some(cr.head_sha.clone()),
                path,
                ..DiffPosition::default()
            }),
            body: finding_note(f),
        });
    }
    match r.code.draft_review(&cr, &notes, SIGNATURE) {
        Ok(o) if answer["publish"] == true && o.posted > 0 => {
            match r.code.submit_review(&cr, SIGNATURE) {
                Ok(()) => Ok(
                    json!({"drafts": o.posted, "fallback_general": o.fallback, "published": o.posted}),
                ),
                Err(e) => Ok(json!({"drafts": o.posted, "fallback_general": o.fallback,
                                    "partial": provider_err(e).class_name()})),
            }
        }
        Ok(o) => Ok(json!({"drafts": o.posted, "fallback_general": o.fallback})),
        Err(ProviderError::PendingReviewExists) => Err(PostError::Denied(
            "you already have a pending review on this pull request".into(),
        )),
        Err(e) => {
            let e = provider_err(e);
            if matches!(e.status(), Some(401) | Some(403)) {
                return Err(PostError::Denied(
                    "token needs write access to pull requests to leave a pending review".into(),
                ));
            }
            Err(PostError::Other(e))
        }
    }
}

/// Every GitLab and GitHub account's open MRs that the user authored or is
/// assigned to. An account that fails reports its error and does not stop
/// the others.
pub fn list_my_mrs(source: &dyn ConnectorSource) -> Vec<AccountMrs> {
    source
        .accounts_with_capability(crate::connectors::MERGE_REQUESTS)
        .into_iter()
        .filter(|a| a.kind == "gitlab" || via_provider(&a.kind))
        .map(|account| {
            let listed = if via_provider(&account.kind) {
                hosted_my_mrs(source, &account.id).map_err(|e| e.class_name())
            } else {
                source
                    .load(&account.id)
                    .map_err(|_| "KeyError".to_string())
                    .and_then(|c| my_mrs(c.as_ref(), &account.id).map_err(|e| e.class_name()))
            };
            let (mrs, error) = match listed {
                Ok(m) => (m, None),
                Err(e) => (Vec::new(), Some(e)),
            };
            AccountMrs {
                account_label: if account.label.is_empty() {
                    account.id.clone()
                } else {
                    account.label.clone()
                },
                account_id: account.id,
                mrs,
                error,
            }
        })
        .collect()
}

/// `account:project_id!iid` of an item key `mr:<that>@<sha>`.
fn ref_of_key(key: &str) -> Option<&str> {
    key.strip_prefix("mr:")?.rsplit_once('@').map(|(r, _)| r)
}

/// A failed review is left alone on later runs until "Review now"; one that
/// went through again is forgotten.
fn remember_failures(outcomes: &[Outcome], ctx: &LoopContext) {
    if outcomes.is_empty() {
        return;
    }
    let state_root = ctx
        .state_dir
        .clone()
        .unwrap_or_else(crate::seen_store::default_state_root);
    if let Err(e) = MrPrefs::update(&state_root, |p| {
        for o in outcomes {
            let Some(r) = ref_of_key(&o.item_key) else {
                continue;
            };
            if o.status == Status::Failed {
                p.failed.insert(r.to_string(), o.summary.clone());
            } else {
                p.failed.remove(r);
            }
        }
    }) {
        ctx.log(&format!("mr-review: could not save failed reviews: {e}"));
    }
}

pub struct MrReview {
    connectors: Arc<dyn ConnectorSource>,
    poster: Option<Poster>,
    seen_fn: Option<SeenFn>,
    seen: Mutex<Option<SeenStore>>,
    auditor: Option<Arc<dyn AuditRunner>>,
    audit_spent: Mutex<Duration>,
    projects_path: Option<PathBuf>,
    verifier: Option<VerifyFn>,
    linters: Option<Arc<dyn review::tools::LintRunner>>,
    fix_starter: Option<FixStarter>,
    you: Option<crate::user_memory::Paths>,
    semgrep: Option<SemgrepCache>,
    tool_budget: Mutex<Duration>,
    /// Tool results per item key, from `build_prompt` to `after_item`.
    tool_reports: Mutex<BTreeMap<String, review::tools::ToolReport>>,
    /// `.loopx/review.yaml` per `account:project@base_sha`, for one run.
    repo_cfg: Mutex<BTreeMap<String, Option<Result<review::config::ReviewLayer, String>>>>,
}

impl MrReview {
    pub fn new(connectors: Arc<dyn ConnectorSource>) -> Self {
        Self {
            connectors,
            poster: None,
            seen_fn: None,
            seen: Mutex::new(None),
            auditor: None,
            audit_spent: Mutex::new(Duration::ZERO),
            projects_path: None,
            verifier: None,
            linters: None,
            fix_starter: None,
            you: None,
            semgrep: None,
            tool_budget: Mutex::new(review::tools::RUN_BUDGET),
            tool_reports: Mutex::new(BTreeMap::new()),
            repo_cfg: Mutex::new(BTreeMap::new()),
        }
    }

    /// Run allow-listed linters on the changed files and give their hints to the model.
    pub fn with_linters(mut self, runner: Arc<dyn review::tools::LintRunner>) -> Self {
        self.linters = Some(runner);
        self
    }

    /// Give the review the preferences you accepted (`you.md`), learned partly from
    /// replies to its own findings.
    pub fn with_you(mut self, paths: crate::user_memory::Paths) -> Self {
        self.you = Some(paths);
        self
    }

    pub fn with_fix_starter(mut self, starter: FixStarter) -> Self {
        self.fix_starter = Some(starter);
        self
    }

    /// May `q.author` command this MR? You always; otherwise a project member with
    /// Developer access, unless the project's `review.command_authors` is `me`.
    fn command_allowed(
        &self,
        conn: &dyn Connector,
        q: &review::commands::Queued,
        me: &str,
        project_path: &str,
    ) -> bool {
        if !me.is_empty() && q.author == me {
            return true;
        }
        let only_me = self
            .personal_project(&q.project_id, project_path)
            .and_then(|p| p["review"]["command_authors"].as_str().map(str::to_string))
            .is_some_and(|c| c == "me");
        if only_me || q.author_id <= 0 {
            return false;
        }
        conn.api(
            "GET",
            &format!("/projects/{}/members/all/{}", q.project_id, q.author_id),
            &ApiOpts::default(),
        )
        .ok()
        .and_then(|m| m["access_level"].as_i64())
        .is_some_and(|l| l >= DEVELOPER)
    }

    /// Apply queued `loopx <verb>` commands for MRs this account can see. Returns
    /// whether the per-MR preferences changed.
    fn apply_commands(
        &self,
        conn: &dyn Connector,
        account_id: &str,
        me: &Value,
        state_root: &Path,
        ctx: &LoopContext,
    ) -> bool {
        use review::commands::Verb;
        let me_name = me["username"].as_str().unwrap_or("");
        let mut changed = false;
        for (path, q) in review::commands::pending(&review::commands::dir(state_root)) {
            let detail = conn.api(
                "GET",
                &format!("/projects/{}/merge_requests/{}", q.project_id, q.iid),
                &ApiOpts::default(),
            );
            let detail = match detail {
                Ok(d) => d,
                Err(_) => {
                    let old = std::fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .is_some_and(|age| age > COMMAND_TTL);
                    if old {
                        let _ = std::fs::remove_file(&path);
                    }
                    continue;
                }
            };
            let _ = std::fs::remove_file(&path);
            let project_path = detail
                .pointer("/references/full")
                .and_then(Value::as_str)
                .and_then(|r| r.rsplit_once('!'))
                .map_or(String::new(), |(p, _)| p.to_string());
            let r = mr_ref(account_id, &q.project_id, &q.iid);
            let allowed = self.command_allowed(conn, &q, me_name, &project_path);
            let outcome = if !allowed {
                "refused".to_string()
            } else {
                match q.verb {
                    Verb::Review | Verb::Pause | Verb::Resume => {
                        let saved = MrPrefs::update(state_root, |p| match q.verb {
                            Verb::Review => {
                                p.requested.insert(r.clone());
                                p.failed.remove(&r);
                            }
                            Verb::Pause => {
                                p.skip.insert(r.clone());
                            }
                            _ => {
                                p.skip.remove(&r);
                                p.failed.remove(&r);
                            }
                        });
                        changed |= saved.is_ok();
                        if saved.is_ok() {
                            "applied".into()
                        } else {
                            "not saved".into()
                        }
                    }
                    Verb::Fix => match &self.fix_starter {
                        None => "fix not available".into(),
                        Some(start) => {
                            let title = detail["title"].as_str().unwrap_or("");
                            match start(&r, title) {
                                Ok(_) => "fix started".into(),
                                Err(e) => format!(
                                    "fix not started: {}",
                                    e.chars().take(120).collect::<String>()
                                ),
                            }
                        }
                    },
                }
            };
            ctx.log(&format!(
                "mr-review: `loopx {}` on {r} by {}: {outcome}",
                q.verb.name(),
                q.author
            ));
            crate::runner_util::emit_best_effort(
                "mr_review.command",
                Some(&ctx.run_id),
                crate::events::EventFields {
                    issue_run_id: None,
                    project: Some(project_path),
                    issue_iid: None,
                    data: Some(
                        json!({"verb": q.verb.name(), "mr": r, "by_me": q.author == me_name,
                                      "outcome": outcome}),
                    ),
                },
                ctx.events_dir.as_deref(),
            );
        }
        changed
    }

    pub fn with_semgrep(mut self, cache: SemgrepCache) -> Self {
        self.semgrep = Some(cache);
        self
    }

    /// Semgrep `--config` files, refreshing stale packs once per run.
    fn semgrep_rules(
        &self,
        runner: &dyn review::tools::LintRunner,
        ctx: &LoopContext,
    ) -> Vec<PathBuf> {
        let Some(cache) = &self.semgrep else {
            return Vec::new();
        };
        if !runner.installed("semgrep") {
            return Vec::new();
        }
        let packs = review::semgrep_rules::DEFAULT_PACKS;
        let mut done = cache.refreshed.lock().unwrap_or_else(|e| e.into_inner());
        if !*done {
            *done = true;
            for note in review::semgrep_rules::refresh_stale(&cache.dir, packs, &*cache.fetch) {
                ctx.log(&format!("mr-review: {note}"));
            }
        }
        review::semgrep_rules::cached(&cache.dir, packs)
    }

    /// Fetch the changed files at the head commit into a temp dir and run the tools.
    fn tool_report(&self, item: &WorkItem, ctx: &LoopContext) -> Option<review::tools::ToolReport> {
        let runner = self.linters.as_ref()?;
        let payload = &item.payload;
        if payload.get("provider").is_some() {
            return None;
        }
        let added =
            review::tools::added_lines(payload.get("diff").and_then(Value::as_str).unwrap_or(""));
        if added.is_empty() {
            return None;
        }
        let enabled: BTreeMap<String, bool> = item
            .meta
            .pointer("/review/tools")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .map(|(k, v)| (k.clone(), v.as_bool().unwrap_or(true)))
                    .collect()
            })
            .unwrap_or_default();
        let conn = self.connectors.load(&py_str(&payload["account"])).ok()?;
        let (pid, head) = (
            py_str(&payload["project_id"]),
            py_str(&payload["diff_refs"]["head_sha"]),
        );
        let dir = tempfile::tempdir().ok()?;
        let mut files = Vec::new();
        for path in added.keys().take(review::tools::MAX_FILES) {
            if !mr_gates::safe_rel_path(path) {
                continue;
            }
            let Ok(Some(Ok(text))) = mr_gates::fetch_text(
                conn.as_ref(),
                &pid,
                path,
                &head,
                review::tools::MAX_FILE_BYTES,
            ) else {
                continue;
            };
            let target = dir.path().join(path);
            if target
                .parent()
                .is_some_and(|p| std::fs::create_dir_all(p).is_ok())
                && std::fs::write(&target, text).is_ok()
            {
                files.push(path.clone());
            }
        }
        if files.is_empty() {
            return None;
        }
        let rules = if enabled.get("semgrep").copied().unwrap_or(true) {
            self.semgrep_rules(runner.as_ref(), ctx)
        } else {
            Vec::new()
        };
        let mut budget = self.tool_budget.lock().unwrap_or_else(|e| e.into_inner());
        let report = review::tools::run_all(
            runner.as_ref(),
            dir.path(),
            &files,
            &added,
            &|t| enabled.get(t.name()).copied().unwrap_or(true),
            &rules,
            &mut budget,
        );
        ctx.log(&format!("mr-review: tools: {}", report.lines.join("; ")));
        Some(report)
    }

    /// Re-check findings with a second, cheaper call before drafting them.
    pub fn with_verifier(mut self, verifier: VerifyFn) -> Self {
        self.verifier = Some(verifier);
        self
    }

    /// Read each project's personal `review` block from this `projects.json`.
    pub fn with_projects_path(mut self, path: PathBuf) -> Self {
        self.projects_path = Some(path);
        self
    }

    /// The repo layer at `base_sha`, fetched once per run. A files API error other
    /// than 404 is a note, never a failed review.
    fn repo_layer(
        &self,
        conn: &dyn Connector,
        account_id: &str,
        pid: &str,
        base_sha: &str,
    ) -> Option<Result<review::config::ReviewLayer, String>> {
        let key = format!("{account_id}:{pid}@{base_sha}");
        let mut cache = self.repo_cfg.lock().unwrap_or_else(|e| e.into_inner());
        cache
            .entry(key)
            .or_insert_with(|| {
                match mr_gates::fetch_text(
                    conn,
                    pid,
                    review::config::REPO_FILE,
                    base_sha,
                    review::config::MAX_FILE_BYTES,
                ) {
                    Ok(None) => None,
                    Ok(Some(Ok(text))) => Some(review::config::parse_repo_file(&text)),
                    Ok(Some(Err(e))) => Some(Err(e)),
                    Err(e) => Some(Err(format!("could not read it: {}", e.class_name()))),
                }
            })
            .clone()
    }

    /// The `projects.json` project matching this MR.
    fn personal_project(&self, project_id: &str, project_path: &str) -> Option<Value> {
        let config = crate::config::Config::load(self.projects_path.as_deref()?).ok()?;
        let project = config.aliases().ok()?.into_iter().find_map(|alias| {
            let p = config.project(&alias).ok()?;
            let pid = p["project_id"]
                .as_str()
                .map(str::to_string)
                .or_else(|| p["project_id"].as_i64().map(|i| i.to_string()))?;
            (pid == project_id || (!project_path.is_empty() && pid == project_path)).then_some(p)
        })?;
        Some(project)
    }

    pub fn with_auditor(mut self, auditor: Arc<dyn AuditRunner>) -> Self {
        self.auditor = Some(auditor);
        self
    }

    pub fn with_poster(mut self, poster: Poster) -> Self {
        self.poster = Some(poster);
        self
    }

    pub fn with_seen(mut self, seen: SeenFn) -> Self {
        self.seen_fn = Some(seen);
        self
    }

    /// Read-only here: LoopKit itself marks items seen after acting.
    fn already_seen(&self, key: &str, ctx: &LoopContext) -> bool {
        if let Some(f) = &self.seen_fn {
            return f(key);
        }
        let mut guard = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            let now = ctx.now;
            *guard = SeenStore::open(
                "mr-review-loop",
                ctx.state_dir.as_deref(),
                Some(Box::new(move || now)),
            )
            .ok();
        }
        guard.as_ref().is_some_and(|s| s.has(key))
    }

    #[allow(clippy::too_many_arguments)]
    fn item(
        &self,
        conn: &dyn Connector,
        account_id: &str,
        me: &Value,
        row: &Value,
        wanted: bool,
        loop_min_severity: Option<&str>,
        state_root: &Path,
    ) -> Result<Option<WorkItem>, ConnectorError> {
        let author_id = row
            .get("author")
            .filter(|v| py_truthy(v))
            .and_then(|a| a.get("id"));
        if author_id == me.get("id") && !wanted {
            return Ok(None);
        }
        let key_err = || ConnectorError::Other {
            class: "KeyError".into(),
            detail: "project_id/iid".into(),
        };
        let pid = row.get("project_id").ok_or_else(key_err)?;
        let iid = row.get("iid").ok_or_else(key_err)?;
        let (pid_s, iid_s) = (py_str(pid), py_str(iid));
        let detail = conn.api(
            "GET",
            &format!("/projects/{pid_s}/merge_requests/{iid_s}"),
            &ApiOpts::default(),
        )?;
        if is_draft(&detail) {
            return Ok(None);
        }
        let empty = json!({});
        let refs = detail
            .get("diff_refs")
            .filter(|v| py_truthy(v))
            .unwrap_or(&empty);
        let head = detail
            .get("sha")
            .filter(|v| py_truthy(v))
            .or_else(|| refs.get("head_sha"))
            .filter(|v| py_truthy(v));
        let Some(head) = head else { return Ok(None) };
        if !["base_sha", "start_sha", "head_sha"]
            .iter()
            .all(|k| refs.get(*k).is_some_and(py_truthy))
        {
            return Ok(None);
        }
        let head_s = py_str(head);
        let mr_key = mr_ref(account_id, &pid_s, &iid_s);
        let ledger = review::ledger::Ledger::load(state_root, &mr_key);
        if !wanted
            && ledger.last_sha.as_deref().is_some_and(|l| l != head_s)
            && !last_review_answered(conn, &pid_s, &iid_s)
        {
            return Ok(None);
        }
        let project_path = detail
            .pointer("/references/full")
            .or_else(|| row.pointer("/references/full"))
            .and_then(Value::as_str)
            .and_then(|r| r.rsplit_once('!'))
            .map_or(String::new(), |(p, _)| p.to_string());
        let base_sha = py_str(&refs["base_sha"]);
        let project = self.personal_project(&pid_s, &project_path);
        let cfg = review::config::resolve(review::config::Sources {
            loop_min_severity,
            repo: self.repo_layer(conn, account_id, &pid_s, &base_sha),
            personal: project
                .as_ref()
                .and_then(|p| p.get("review"))
                .map(review::config::parse_personal),
        });
        if !wanted {
            let labels: Vec<String> = detail
                .get("labels")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|l| l.as_str().or_else(|| l["name"].as_str()))
                .map(str::to_string)
                .collect();
            let author = detail
                .pointer("/author/username")
                .or_else(|| row.pointer("/author/username"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let target = detail
                .get("target_branch")
                .and_then(Value::as_str)
                .unwrap_or("");
            let title = detail.get("title").and_then(Value::as_str).unwrap_or("");
            if cfg
                .auto_review_skip(title, &labels, author, target)
                .is_some()
            {
                return Ok(None);
            }
        }
        let mut changes: Vec<Value> = Vec::new();
        let mut size = 0usize;
        for page in 1..=MAX_DIFF_PAGES {
            let batch = conn.api(
                "GET",
                &format!("/projects/{pid_s}/merge_requests/{iid_s}/diffs?per_page=100&page={page}"),
                &ApiOpts::default(),
            )?;
            if !py_truthy(&batch) {
                break;
            }
            let rows = batch.as_array().cloned().unwrap_or_default();
            size += rows
                .iter()
                .map(|c| {
                    c.get("diff")
                        .filter(|v| py_truthy(v))
                        .map_or(0, |d| py_str(d).chars().count())
                })
                .sum::<usize>();
            changes.extend(rows);
            if size > DIFF_CAP_BYTES {
                break;
            }
        }
        let (reviewed, filtered): (Vec<&Value>, Vec<&Value>) = changes.iter().partition(|c| {
            let path = c
                .get("new_path")
                .filter(|v| py_truthy(v))
                .or_else(|| c.get("old_path"))
                .map_or(String::new(), py_str);
            cfg.reviews_path(&path)
        });
        if reviewed.is_empty() {
            return Ok(None);
        }
        let reviewed: Vec<Value> = reviewed.into_iter().cloned().collect();
        let (diff, truncated) = build_diff_text(&reviewed, DIFF_CAP_BYTES);
        let reviewed_paths: Vec<String> = reviewed
            .iter()
            .filter_map(|c| c.get("new_path").filter(|v| py_truthy(v)).map(py_str))
            .collect();
        let custom = project
            .as_ref()
            .and_then(|p| p["custom_instructions"].as_str())
            .unwrap_or("");
        let mut guidance = review::context::gather(
            &reviewed_paths,
            &cfg.path_instructions,
            custom,
            &mut |path| {
                mr_gates::fetch_text(
                    conn,
                    &pid_s,
                    path,
                    &base_sha,
                    review::config::MAX_FILE_BYTES,
                )
                .ok()
                .flatten()
                .and_then(Result::ok)
            },
        );
        let pick = |k: &str| {
            detail
                .get(k)
                .filter(|v| py_truthy(v))
                .or_else(|| row.get(k).filter(|v| py_truthy(v)))
                .map(py_str)
                .unwrap_or_default()
        };
        let (title, url) = (pick("title"), pick("web_url"));
        let description: String = detail
            .get("description")
            .filter(|v| py_truthy(v))
            .map(py_str)
            .unwrap_or_default()
            .chars()
            .take(MAX_DESCRIPTION)
            .collect();
        let changed: BTreeSet<String> = changes
            .iter()
            .filter_map(|c| c.get("new_path").filter(|v| py_truthy(v)).map(py_str))
            .collect();
        let mut old_paths = Map::new();
        for c in &changes {
            let (old, new) = (c.get("old_path"), c.get("new_path"));
            if let (Some(o), Some(n)) = (old.filter(|v| py_truthy(v)), new.filter(|v| py_truthy(v)))
            {
                if o != n {
                    old_paths.insert(py_str(n), json!(py_str(o)));
                }
            }
        }
        let reference = detail
            .pointer("/references/full")
            .or_else(|| row.pointer("/references/full"))
            .filter(|v| py_truthy(v))
            .map_or_else(|| format!("!{iid_s}"), py_str);
        let author = detail
            .get("author")
            .filter(|v| py_truthy(v))
            .or_else(|| row.get("author"))
            .cloned()
            .unwrap_or(Value::Null);
        if let Some(paths) = &self.you {
            let learned: Vec<String> = crate::user_memory::preferences(paths)
                .accepted
                .iter()
                .map(|p| format!("- {}", p.text))
                .collect();
            if !learned.is_empty() {
                let text: String = learned
                    .join("\n")
                    .chars()
                    .take(review::context::MAX_ITEM_CHARS)
                    .collect();
                guidance.push(json!({"source": "reviewer's learned preferences",
                                     "applies_to": ["*"], "text": text}));
            }
        }
        let delta = match ledger.last_sha.as_deref() {
            Some(last) if last != head_s => {
                delta_changes(conn, &pid_s, last, &head_s)?.map(|d| (last.to_string(), d))
            }
            _ => None,
        };
        let delta = match delta {
            Some((last, rows)) => {
                let rows: Vec<Value> = rows
                    .into_iter()
                    .filter(|c| {
                        cfg.reviews_path(
                            &c.get("new_path")
                                .filter(|v| py_truthy(v))
                                .or_else(|| c.get("old_path"))
                                .map_or(String::new(), py_str),
                        )
                    })
                    .collect();
                if rows.is_empty() {
                    return Ok(None);
                }
                Some((last, build_diff_text(&rows, DIFF_CAP_BYTES).0))
            }
            None => None,
        };
        let (checks, check_notes) = repo_checks(conn, &pid_s, &base_sha);
        let mut checks: Vec<review::checks::Check> = checks
            .into_iter()
            .filter(|c| c.applies(&reviewed_paths))
            .collect();
        let mut linked: Vec<Value> = Vec::new();
        if let Some(mode) = cfg.checks.get("issue_assessment").filter(|m| *m != "off") {
            for n in review::checks::linked_issue_numbers(&description) {
                if let Ok(issue) = conn.api(
                    "GET",
                    &format!("/projects/{pid_s}/issues/{n}"),
                    &ApiOpts::default(),
                ) {
                    let text: String = issue["description"]
                        .as_str()
                        .unwrap_or("")
                        .chars()
                        .take(2000)
                        .collect();
                    linked.push(json!({"iid": n, "title": issue["title"], "description": text}));
                }
            }
            if !linked.is_empty() {
                checks.push(review::checks::issue_assessment(mode));
            }
        }
        let builtin = review::checks::builtin_results(&cfg.checks, &title, &description);
        let guidance_count = guidance.len();
        let meta = json!({
            "label": format!("{title} ({reference})"),
            "title": title, "ref": reference,
            "author": author.get("name").map_or(String::new(), py_str),
            "author_username": author.get("username").map_or(String::new(), py_str),
            "created_at": pick("created_at"),
            "gates": {"security": mr_gates::gate_meta(&mr_gates::secret_scan(&changes, truncated))},
            "review": review_meta(&cfg, filtered.len(), guidance_count),
        });
        let mut meta = meta;
        meta["review"]["mode"] = json!(if delta.is_some() { "delta" } else { "full" });
        if let Some((last, _)) = &delta {
            meta["review"]["delta_from"] = json!(last);
        }
        if let Some(n) = cfg.auto_review.pause_after.filter(|n| *n > 0 && !wanted) {
            meta["review"]["pause_after"] = json!(n);
        }
        if cfg.walkthrough {
            meta["review"]["walkthrough"] = json!(true);
        }
        if let Some(notes) = meta["review"]["notes"].as_array_mut() {
            notes.extend(check_notes.into_iter().map(Value::from));
        }
        if !checks.is_empty() || !builtin.is_empty() {
            meta["review"]["checks"] = json!(checks
                .iter()
                .map(|c| json!({"id": c.id, "name": c.name, "mode": c.mode}))
                .collect::<Vec<_>>());
            meta["review"]["builtin_checks"] = json!(builtin);
        }
        let mut payload = json!({
            "account": account_id, "project_id": pid, "iid": iid, "title": title,
            "description": description, "web_url": url,
            "diff_refs": {"base_sha": refs["base_sha"], "start_sha": refs["start_sha"], "head_sha": refs["head_sha"]},
            "diff": diff, "truncated": truncated,
            "changed_paths": changed.into_iter().collect::<Vec<_>>(),
            "old_paths": old_paths,
        });
        if !guidance.is_empty() {
            payload["repo_guidance"] = json!(guidance);
        }
        if cfg.walkthrough {
            payload["walkthrough_requested"] = json!(true);
        }
        if !checks.is_empty() {
            payload["pre_merge_checks"] =
                json!(checks.iter().map(|c| c.prompt_json()).collect::<Vec<_>>());
        }
        if !linked.is_empty() {
            payload["linked_issues"] = json!(linked);
        }
        if let Some((last, text)) = delta {
            payload["delta_from"] = json!(last);
            payload["delta_diff"] = json!(text);
            let open: Vec<Value> = ledger.open().iter().map(|e| e.prompt_json()).collect();
            if !open.is_empty() {
                payload["previous_findings"] = json!(open);
            }
        }
        Ok(Some(
            WorkItem::new(
                item_key(account_id, &pid_s, &iid_s, &head_s),
                title.clone(),
                payload,
            )
            .with_url(url)
            .with_meta(meta),
        ))
    }
}

impl MrReview {
    /// The verification pass; `None` when off, not wired, or nothing to check.
    fn verify(
        &self,
        findings: Vec<Value>,
        payload: &Value,
        min_severity: &str,
        ctx: &LoopContext,
    ) -> (Vec<Value>, Option<review::verify::Verified>) {
        let model = ctx
            .settings
            .get("verify_model")
            .and_then(Value::as_str)
            .filter(|m| !m.trim().is_empty())
            .unwrap_or(review::verify::DEFAULT_MODEL)
            .to_string();
        let Some(verifier) = self.verifier.as_ref() else {
            return (findings, None);
        };
        if findings.is_empty() || model == "off" {
            return (findings, None);
        }
        let diff = payload.get("diff").and_then(Value::as_str).unwrap_or("");
        let prompt = review::verify::prompt(&findings, diff);
        match verifier(&prompt, &model, review::verify::BUDGET_USD, ctx) {
            Ok((reply, cost)) => {
                let v = review::verify::apply(findings, &reply, min_severity);
                ctx.log(&format!(
                    "mr-review: verification kept {}, dropped {}, downgraded {}{}{}",
                    v.findings.len(),
                    v.dropped,
                    v.downgraded,
                    cost.map_or(String::new(), |c| format!(" (${c:.3})")),
                    v.error
                        .as_ref()
                        .map_or(String::new(), |_| "; reply unusable, kept all".into())
                ));
                (v.findings.clone(), Some(v))
            }
            Err(e) => {
                let short: String = e.chars().take(120).collect();
                ctx.log(&format!("mr-review: verification skipped: {short}"));
                (findings, None)
            }
        }
    }

    fn dependency_check(&self, conn: &dyn Connector, payload: &Value) -> DependencyCheck {
        let changed: Vec<String> = payload
            .get("changed_paths")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        if !changed
            .iter()
            .any(|p| crate::dependency_audit::ecosystem_of(p).is_some())
        {
            return DependencyCheck::Omitted;
        }
        let not_run =
            |why: &str| DependencyCheck::Line(format!("- Dependency audit: not run ({why})"));
        if payload.get("provider").is_some_and(py_truthy) {
            return not_run("GitLab only for now");
        }
        let sha = |k: &str| {
            payload["diff_refs"]
                .get(k)
                .filter(|v| py_truthy(v))
                .map(py_str)
        };
        let (Some(base), Some(head)) = (sha("base_sha"), sha("head_sha")) else {
            return not_run("no base commit");
        };
        let spent = *self.audit_spent.lock().unwrap_or_else(|e| e.into_inner());
        if spent >= AUDIT_RUN_BUDGET {
            return DependencyCheck::Line(
                "- Dependency audit skipped: this run's audit time is used up".into(),
            );
        }
        let old_paths = payload
            .get("old_paths")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let tree = match mr_gates::lockfile_tree(
            conn,
            &py_str(&payload["project_id"]),
            &base,
            &head,
            &changed,
            &old_paths,
        ) {
            Ok(Some(t)) => t,
            Ok(None) => return DependencyCheck::Omitted,
            Err(e) => {
                let why = match e.status() {
                    Some(code) => format!("GitLab answered HTTP {code} when reading the lockfiles"),
                    None => "GitLab could not be reached to read the lockfiles".to_string(),
                };
                return DependencyCheck::Failed(format!(
                    "- Dependency audit: could not run ({why})"
                ));
            }
        };
        let notes = || {
            if tree.notes.is_empty() {
                DependencyCheck::Omitted
            } else {
                not_run(&tree.notes.join("; "))
            }
        };
        if tree.diff.is_empty() {
            return notes();
        }
        let runner: Arc<dyn AuditRunner> = self
            .auditor
            .clone()
            .unwrap_or_else(|| Arc::new(SystemRunner::default()));
        let start = Instant::now();
        let result = mr_gates::audit_lockfiles(&tree, runner.as_ref());
        *self.audit_spent.lock().unwrap_or_else(|e| e.into_inner()) += start.elapsed();
        // Nothing was audited at all (no added or upgraded package).
        if result.evidence.get("ecosystems").is_none() {
            return notes();
        }
        DependencyCheck::Ran(result)
    }

    /// The pull requests a provider-hosted (GitHub) account asks the user to
    /// review, as an assignee or a requested reviewer; never their own or a
    /// draft. Same choices (skip, failed, "Review now") as GitLab's.
    fn discover_hosted(
        &self,
        ctx: &LoopContext,
        account_id: &str,
        prefs: &MrPrefs,
        requested: &mut Vec<WorkItem>,
        items: &mut Vec<WorkItem>,
        load_failures: &mut Vec<(String, String)>,
    ) {
        let listed = (|| -> Result<(String, Vec<ChangeRequest>), ProviderError> {
            let host = crate::providers::account_host(self.connectors.as_ref(), account_id)?;
            let me = host.me()?;
            let mut rows: Vec<ChangeRequest> = Vec::new();
            for filter in [CrFilter::ReviewRequested, CrFilter::Assigned] {
                for cr in host.change_requests_anywhere(filter, &me, None, 50)? {
                    if !rows
                        .iter()
                        .any(|r| r.repo == cr.repo && r.number == cr.number)
                    {
                        rows.push(cr);
                    }
                }
            }
            // "Review now" on the user's own pull request: it is in neither list.
            for (_, repo, n) in requested_here(prefs, account_id) {
                let Ok(n) = n.parse::<u64>() else { continue };
                if rows.iter().any(|r| r.repo == repo && r.number == n) {
                    continue;
                }
                let fetched = crate::providers::resolve(
                    self.connectors.as_ref(),
                    &repo_binding(account_id, repo),
                )
                .and_then(|res| res.code.change_request(n));
                if let Ok(cr) = fetched {
                    if cr.state == crate::providers::CrState::Open {
                        rows.push(cr);
                    }
                }
            }
            Ok((me, rows))
        })();
        let (me, rows) = match listed {
            Ok(v) => v,
            Err(e) => {
                ctx.log(&format!(
                    "mr-review: account {account_id} failed: {}",
                    e.class_name()
                ));
                return;
            }
        };
        for cr in rows {
            let r = mr_ref(account_id, &cr.repo, &cr.number.to_string());
            let wanted = prefs.requested.contains(&r);
            if (cr.author == me && !wanted) || cr.draft || is_draft(&json!({"title": cr.title})) {
                continue;
            }
            if !wanted && (prefs.skip.contains(&r) || prefs.failed.contains_key(&r)) {
                continue;
            }
            match self.hosted_item(ctx, account_id, &cr, wanted) {
                Ok(Some(item)) if wanted => requested.push(item.with_force()),
                Ok(Some(item)) => items.push(item),
                Ok(None) => {}
                Err(e) => {
                    ctx.log(&format!(
                        "mr-review: {} failed to load: {}",
                        r,
                        e.class_name()
                    ));
                    load_failures.push((r, format!("could not load: {}", e.class_name())));
                }
            }
        }
    }

    fn hosted_item(
        &self,
        ctx: &LoopContext,
        account_id: &str,
        listed: &ChangeRequest,
        wanted: bool,
    ) -> Result<Option<WorkItem>, ProviderError> {
        let res = crate::providers::resolve(
            self.connectors.as_ref(),
            &repo_binding(account_id, &listed.repo),
        )?;
        // A search hit carries no head SHA: the detail does.
        let cr = res.code.change_request(listed.number)?;
        if cr.draft || cr.head_sha.is_empty() {
            return Ok(None);
        }
        let iid = cr.number.to_string();
        let key = item_key(account_id, &listed.repo, &iid, &cr.head_sha);
        if !ctx.force && !wanted && self.already_seen(&key, ctx) {
            return Ok(None);
        }
        let changes: Vec<Value> = res
            .code
            .diff(cr.number)?
            .iter()
            .map(|f| {
                json!({"old_path": f.old_path, "new_path": f.new_path, "diff": f.diff,
                       "new_file": f.new_file, "deleted_file": f.deleted_file,
                       "renamed_file": f.renamed_file})
            })
            .collect();
        let (diff, truncated) = build_diff_text(&changes, DIFF_CAP_BYTES);
        let (changed, old_paths) = changed_paths(&changes);
        let description: String = cr.description.chars().take(MAX_DESCRIPTION).collect();
        let reference = format!("{}#{}", listed.repo, cr.number);
        let meta = json!({
            "label": format!("{} ({reference})", cr.title),
            "title": cr.title, "ref": reference,
            "author": cr.author, "author_username": cr.author,
            "created_at": listed.raw.get("created_at").map_or(String::new(), py_str),
            "gates": {"security": mr_gates::gate_meta(&mr_gates::secret_scan(&changes, truncated))},
        });
        Ok(Some(
            WorkItem::new(
                key,
                cr.title.clone(),
                json!({
                    "provider": res.code.provider().kind(),
                    "account": account_id, "project_id": listed.repo, "iid": cr.number,
                    "title": cr.title, "description": description, "web_url": cr.web_url,
                    "diff_refs": {"head_sha": cr.head_sha},
                    "diff": diff, "truncated": truncated,
                    "changed_paths": changed.into_iter().collect::<Vec<_>>(),
                    "old_paths": old_paths,
                }),
            )
            .with_url(cr.web_url.clone())
            .with_meta(meta),
        ))
    }
}

impl LoopPlugin for MrReview {
    fn loop_name(&self) -> &str {
        "mr-review-loop"
    }
    fn definition_dir(&self) -> &str {
        "mr-review"
    }
    fn max_items_per_run(&self) -> usize {
        8
    }
    fn output_keys(&self) -> &[&'static str] {
        &["summary", "verdict", "overview", "risks", "findings"]
    }

    fn build_prompt(&self, item: &WorkItem, ctx: &LoopContext) -> Result<String, PluginError> {
        let Some(report) = self.tool_report(item, ctx) else {
            return loopkit::default_build_prompt(self.definition_dir(), item, ctx);
        };
        let mut with_hints = item.clone();
        if !report.hints.is_empty() {
            with_hints.payload["tool_hints"] =
                json!(report.hints.iter().map(|h| h.to_json()).collect::<Vec<_>>());
        }
        self.tool_reports
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(item.key.clone(), report);
        loopkit::default_build_prompt(self.definition_dir(), &with_hints, ctx)
    }

    /// "<reference> — <title>" (title on one line, at most 80 characters) for
    /// the dashboard's "Processing ..." line; the item's own meta carries both.
    fn item_label(&self, item: &WorkItem) -> Option<String> {
        let reference = item.meta.get("ref").and_then(Value::as_str)?.trim();
        if reference.is_empty() {
            return None;
        }
        let title = item
            .meta
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if title.is_empty() {
            return Some(reference.to_string());
        }
        let clipped: String = title.chars().take(80).collect();
        let ellipsis = if title.chars().count() > 80 {
            "…"
        } else {
            ""
        };
        Some(format!("{reference} — {clipped}{ellipsis}"))
    }

    fn discover(&self, ctx: &LoopContext) -> Result<Vec<WorkItem>, PluginError> {
        *self.audit_spent.lock().unwrap_or_else(|e| e.into_inner()) = Duration::ZERO;
        *self.tool_budget.lock().unwrap_or_else(|e| e.into_inner()) = review::tools::RUN_BUDGET;
        let state_root = ctx
            .state_dir
            .clone()
            .unwrap_or_else(crate::seen_store::default_state_root);
        let mut prefs = MrPrefs::load(&state_root);
        let (mut requested, mut items) = (Vec::new(), Vec::new());
        let mut load_failures: Vec<(String, String)> = Vec::new();
        for account in self
            .connectors
            .accounts_with_capability(crate::connectors::MERGE_REQUESTS)
        {
            if via_provider(&account.kind) {
                self.discover_hosted(
                    ctx,
                    &account.id,
                    &prefs,
                    &mut requested,
                    &mut items,
                    &mut load_failures,
                );
                continue;
            }
            if account.kind != "gitlab" {
                continue;
            }
            let loaded = (|| -> Result<(Box<dyn Connector>, Value, Vec<Value>), ConnectorError> {
                let conn =
                    self.connectors
                        .load(&account.id)
                        .map_err(|_| ConnectorError::Other {
                            class: "KeyError".into(),
                            detail: String::new(),
                        })?;
                let me = conn.api("GET", "/user", &ApiOpts::default())?;
                let id = me.get("id").ok_or_else(|| ConnectorError::Other {
                    class: "KeyError".into(),
                    detail: "id".into(),
                })?;
                // Assigned to me: as a reviewer or as an assignee.
                let mut rows: Vec<Value> = Vec::new();
                let mut listed: BTreeSet<String> = BTreeSet::new();
                for role in ["reviewer_id", "assignee_id"] {
                    let batch = conn.api(
                        "GET",
                        &format!(
                            "/merge_requests?{role}={}&state=opened&scope=all&draft=no&non_archived=true&per_page=50",
                            py_str(id)
                        ),
                        &ApiOpts::default(),
                    )?;
                    for row in batch.as_array().into_iter().flatten() {
                        if listed.insert(row_ref(&account.id, row)) {
                            rows.push(row.clone());
                        }
                    }
                }
                // "Review now" on the user's own MR: it is in neither list.
                for (r, pid, iid) in requested_here(&prefs, &account.id) {
                    if listed.contains(&r) || !digits(pid) || !digits(iid) {
                        continue;
                    }
                    let path = format!("/projects/{pid}/merge_requests/{iid}");
                    match conn.api("GET", &path, &ApiOpts::default()) {
                        Ok(row) if row.get("state").and_then(Value::as_str) == Some("opened") => {
                            rows.push(row)
                        }
                        Ok(_) => {}
                        Err(e) => {
                            load_failures.push((r, format!("could not load: {}", e.class_name())))
                        }
                    }
                }
                Ok((conn, me, rows))
            })();
            let (conn, me, rows) = match loaded {
                Ok(v) => v,
                Err(e) => {
                    ctx.log(&format!(
                        "mr-review: account {} failed: {}",
                        account.id,
                        e.class_name()
                    ));
                    continue;
                }
            };
            if self.apply_commands(conn.as_ref(), &account.id, &me, &state_root, ctx) {
                prefs = MrPrefs::load(&state_root);
            }
            let mut active = BTreeMap::new();
            for row in &rows {
                // Older GitLab ignores `draft=no`; never review a draft.
                if is_draft(row) {
                    continue;
                }
                let r = row_ref(&account.id, row);
                let wanted = prefs.requested.contains(&r);
                // Skipped by the user, or failed before: only "Review now" brings it back.
                if !wanted && (prefs.skip.contains(&r) || prefs.failed.contains_key(&r)) {
                    continue;
                }
                // The list already carries the head SHA: skip a reviewed one
                // before paying for its detail and diff requests.
                if let Some(sha) = row.get("sha").filter(|v| py_truthy(v)) {
                    let key = item_key(
                        &account.id,
                        &row.get("project_id").map_or("None".into(), py_str),
                        &row.get("iid").map_or("None".into(), py_str),
                        &py_str(sha),
                    );
                    if !ctx.force && !wanted && self.already_seen(&key, ctx) {
                        continue;
                    }
                }
                if !project_active(conn.as_ref(), &mut active, row) {
                    continue;
                }
                let loop_min = ctx.settings.get("min_severity").and_then(Value::as_str);
                match self.item(
                    conn.as_ref(),
                    &account.id,
                    &me,
                    row,
                    wanted,
                    loop_min,
                    &state_root,
                ) {
                    Ok(Some(item)) if wanted => requested.push(item.with_force()),
                    Ok(Some(item)) => items.push(item),
                    Ok(None) => {}
                    Err(e) => {
                        ctx.log(&format!(
                            "mr-review: MR !{} failed to load: {}",
                            row.get("iid").map_or("None".into(), py_str),
                            e.class_name()
                        ));
                        load_failures.push((r, format!("could not load: {}", e.class_name())));
                    }
                }
            }
        }
        // A request is answered by this run (or the MR is gone): drop it.
        if !prefs.requested.is_empty() || !load_failures.is_empty() {
            let taken = prefs.requested.clone();
            if let Err(e) = MrPrefs::update(&state_root, |p| {
                p.requested.retain(|r| !taken.contains(r));
                p.failed.extend(load_failures);
            }) {
                ctx.log(&format!("mr-review: could not save requests: {e}"));
            }
        }
        // Requested MRs first, so the per-run cap never drops them.
        requested.extend(items);
        Ok(requested)
    }

    fn after_item(
        &self,
        item: &WorkItem,
        answer: &Value,
        ctx: &LoopContext,
    ) -> Result<Outcome, PluginError> {
        let payload = &item.payload;
        let allowed: BTreeSet<&str> = payload
            .get("changed_paths")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let review_meta = item.meta.get("review");
        let min = review_meta
            .and_then(|r| r["min_severity"].as_str())
            .map(str::to_string)
            .unwrap_or_else(|| {
                ctx.settings
                    .get("min_severity")
                    .filter(|v| py_truthy(v))
                    .map_or("minor".to_string(), py_str)
            });
        let review::findings::Cleaned {
            summary,
            verdict,
            overview,
            risks,
            findings: kept,
        } = review::findings::clean(answer, &allowed, &min);
        let report = self
            .tool_reports
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&item.key);
        let known: BTreeSet<String> = report
            .iter()
            .flat_map(|r| r.hints.iter().map(|h| h.key()))
            .collect();
        let kept: Vec<Value> = kept
            .into_iter()
            .map(|mut f| {
                let hints: Vec<Value> = f["hints"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|h| h.as_str().is_some_and(|h| known.contains(h)))
                    .cloned()
                    .collect();
                f["hints"] = json!(hints);
                f
            })
            .collect();
        let (kept, verified) = self.verify(kept, payload, &min, ctx);
        let state_root = ctx
            .state_dir
            .clone()
            .unwrap_or_else(crate::seen_store::default_state_root);
        let gitlab = payload.get("provider").is_none();
        let mr_key = mr_ref(
            &py_str(&payload["account"]),
            &py_str(&payload["project_id"]),
            &py_str(&payload["iid"]),
        );
        let delta_from = review_meta
            .filter(|r| r["mode"] == "delta")
            .and_then(|r| r["delta_from"].as_str())
            .map(str::to_string);
        let mut ledger = review::ledger::Ledger::load(&state_root, &mr_key);
        let discussions = match self.connectors.load(&py_str(&payload["account"])) {
            Ok(c) if gitlab && !ledger.findings.is_empty() => mr_discussions(c.as_ref(), payload),
            _ => Vec::new(),
        };
        let sig = SIGNATURE.trim();
        let new_replies = ledger.add_replies(&discussions, &|b: &str| {
            b.trim_end().ends_with(sig) || review::render::parse_finding_marker(b).is_some()
        });
        if new_replies > 0 {
            ctx.log(&format!(
                "mr-review: {new_replies} new repl(ies) to earlier findings recorded"
            ));
        }
        let addressed = if delta_from.is_some() {
            review::ledger::addressed_ids(answer, &ledger)
        } else {
            Vec::new()
        };
        let still_open: BTreeSet<String> = if delta_from.is_some() {
            ledger
                .open()
                .iter()
                .map(|e| e.id.clone())
                .filter(|id| !addressed.contains(id))
                .collect()
        } else {
            BTreeSet::new()
        };
        // An earlier finding that is still open keeps its draft or thread; never post it twice.
        let kept: Vec<Value> = kept
            .into_iter()
            .filter(|f| !f["id"].as_str().is_some_and(|id| still_open.contains(id)))
            .collect();
        // The last review already saw every line the new commits did not add: a finding
        // there belonged in that review, so an incremental one never raises it late.
        let delta_text = payload
            .get("delta_diff")
            .and_then(Value::as_str)
            .filter(|t| delta_from.is_some() && !t.contains("[diff truncated"));
        let kept: Vec<Value> = match delta_text.map(review::tools::added_lines) {
            Some(added) => {
                let (new, late): (Vec<Value>, Vec<Value>) = kept.into_iter().partition(|f| {
                    f["path"]
                        .as_str()
                        .and_then(|p| added.get(p))
                        .is_some_and(|lines| f["line"].as_i64().is_some_and(|l| lines.contains(&l)))
                });
                if !late.is_empty() {
                    ctx.log(&format!(
                        "mr-review: dropped {} finding(s) on lines the new commits did not add",
                        late.len()
                    ));
                }
                new
            }
            None => kept,
        };
        let security_meta = item
            .meta
            .pointer("/gates/security")
            .filter(|v| v.is_object());
        let security = security_meta.map(security_result);
        // Gate findings first: at most MAX_GATE_INLINE, so the user's limit never drops them.
        let gated = security_meta.map(gate_findings).unwrap_or_default();
        let limit = MrPrefs::load(&state_root)
            .max_findings
            .map_or(usize::MAX, |n| n.max(gated.len()));
        let kept: Vec<Value> = gated.into_iter().chain(kept).take(limit).collect();
        let account = py_str(&payload["account"]);
        let conn = self
            .connectors
            .load(&account)
            .map_err(|_| PluginError::new("KeyError", account.clone()))?;
        let dependency = self.dependency_check(conn.as_ref(), payload);
        let mut checks = gate_checks(security.as_ref(), &dependency);
        if let Some(r) = report.as_ref().filter(|r| !r.lines.is_empty()) {
            let used: BTreeSet<&str> = kept
                .iter()
                .flat_map(|f| f["hints"].as_array().into_iter().flatten())
                .filter_map(Value::as_str)
                .collect();
            checks.push(format!(
                "\u{1f9f0} Linters (hints for the review, {} used): {}",
                used.len(),
                r.lines.join("; ")
            ));
        }
        let would_block = security.as_ref().is_some_and(|s| !s.passed) || dependency.blocks();
        let gates = json!({
            "security_blocking": security.as_ref().map_or(0, |s| s.evidence.get("blocking").and_then(Value::as_array).map_or(0, Vec::len)),
            "dependency_blocking": dependency.blocking(),
        });
        let mut scope: Vec<String> = review_meta
            .and_then(|r| r["notes"].as_array())
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        if let Some(v) = &verified {
            if v.dropped > 0 {
                scope.push(format!(
                    "{} candidate finding(s) dropped on verification",
                    v.dropped
                ));
            }
        }
        let head = py_str(&payload["diff_refs"]["head_sha"]);
        let short = |s: &str| s.chars().take(8).collect::<String>();
        let mut replies: Vec<Value> = Vec::new();
        if let Some(from) = &delta_from {
            let mut line = format!("Reviewed the changes since `{}`", short(from));
            if !addressed.is_empty() {
                line.push_str(&format!(
                    "; {} earlier finding(s) look addressed",
                    addressed.len()
                ));
            }
            if !still_open.is_empty() {
                line.push_str(&format!(
                    "; {} earlier finding(s) still open",
                    still_open.len()
                ));
            }
            scope.insert(0, line);
            if !addressed.is_empty() && gitlab {
                for (_, discussion) in finding_discussions(&discussions, &addressed) {
                    replies.push(json!({"discussion_id": discussion,
                        "body": format!("Looks addressed in `{}`.", short(&head))}));
                }
            }
        }
        let pause_after = review_meta.and_then(|r| r["pause_after"].as_u64());
        let pausing = delta_from.is_some()
            && pause_after.is_some_and(|n| u64::from(ledger.delta_reviews) + 1 >= n);
        if pausing {
            scope.push(format!(
                "Auto review paused after {} incremental review(s); turn Auto review back on in the Merge requests tab or use Review now",
                pause_after.unwrap_or(0)
            ));
        }
        let mut cleaned = json!({"summary": summary, "verdict": verdict, "overview": overview,
                                 "risks": risks, "findings": kept, "checks": checks, "scope": scope});
        if let Some(r) = review_meta.filter(|r| r.get("builtin_checks").is_some()) {
            let asked: Vec<review::checks::Check> = r["checks"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| review::checks::Check {
                    id: py_str(&c["id"]),
                    name: py_str(&c["name"]),
                    paths: Vec::new(),
                    mode: py_str(&c["mode"]),
                    instructions: String::new(),
                })
                .collect();
            let mut results: Vec<Value> =
                r["builtin_checks"].as_array().cloned().unwrap_or_default();
            results.extend(review::checks::model_results(answer, &asked));
            cleaned["check_results"] = json!(results);
        }
        if review_meta.is_some_and(|r| r["walkthrough"] == true) {
            let paths: Vec<&str> = allowed.iter().copied().collect();
            if let Some(mut w) = review::walkthrough::clean(answer, &paths) {
                w["sha"] = json!(short(&head));
                cleaned["walkthrough"] = w;
            }
        }
        if delta_from.is_some() {
            cleaned["keep_draft_ids"] = json!(still_open);
            cleaned["replies"] = json!(replies);
        }
        if MrPrefs::load(&state_root).auto_comment {
            cleaned["publish"] = json!(true);
        }
        let url = payload.get("web_url").map_or(String::new(), py_str);
        let posted = match &self.poster {
            Some(p) => p(conn.as_ref(), payload, &cleaned),
            None if payload
                .get("provider")
                .and_then(Value::as_str)
                .is_some_and(via_provider) =>
            {
                post_review_hosted(self.connectors.as_ref(), payload, &cleaned)
            }
            None => post_review(conn.as_ref(), payload, &cleaned),
        };
        let emit =
            |posted: bool| emit_gates_event(item, security.as_ref(), &dependency, posted, ctx);
        let result = match posted {
            Ok(r) => r,
            // "skipped" is marked seen for this MR SHA, so a read-only token
            // does not pay for the same model call on every run.
            Err(PostError::Denied(m)) => {
                emit(false);
                return Ok(Outcome::new(&item.key, Status::Skipped, m).with_url(url));
            }
            Err(e) => return Err(e.into_plugin()),
        };
        emit(true);
        emit_reviewed_event(item, &kept, ctx);
        if gitlab {
            ledger.record(&head, delta_from.is_none(), &addressed, &kept);
            if let Err(e) = ledger.save(&state_root, &mr_key) {
                ctx.log(&format!(
                    "mr-review: could not save the findings ledger: {e}"
                ));
            }
            if pausing {
                let _ = MrPrefs::update(&state_root, |p| {
                    p.skip.insert(mr_key.clone());
                });
            }
        }
        let blockers = kept.iter().filter(|f| f["severity"] == "blocker").count();
        let drafts = result.get("drafts").and_then(Value::as_u64).unwrap_or(0);
        let mut summary_text = match result.get("partial").filter(|v| py_truthy(v)) {
            Some(p) => format!("{drafts} draft notes (partial: {})", py_str(p)),
            None => format!(
                "{}: {} findings ({blockers} blocker), {} risks",
                verdict_label(verdict),
                kept.len(),
                risks.len()
            ),
        };
        if would_block {
            summary_text.push_str(" \u{b7} checks would block");
        }
        if result.get("published").is_some() {
            summary_text.push_str(" \u{b7} published");
        }
        Ok(Outcome::new(&item.key, Status::Done, summary_text)
            .with_url(url)
            .with_data(
                json!({"title": item.title, "drafts": drafts, "blockers": blockers,
                              "verdict": verdict, "gates": gates}),
            ))
    }

    fn digest(&self, outcomes: &[Outcome], ctx: &LoopContext) -> Option<String> {
        remember_failures(outcomes, ctx);
        let done: Vec<&Outcome> = outcomes
            .iter()
            .filter(|o| o.status == Status::Done)
            .collect();
        if done.is_empty() {
            return None;
        }
        let sum = |k: &str| {
            done.iter()
                .map(|o| o.data.get(k).and_then(Value::as_u64).unwrap_or(0))
                .sum::<u64>()
        };
        let gated = done
            .iter()
            .filter(|o| {
                ["security_blocking", "dependency_blocking"]
                    .iter()
                    .any(|k| o.data["gates"].get(*k).and_then(Value::as_u64).unwrap_or(0) > 0)
            })
            .count();
        let gated = if gated > 0 {
            format!(", {gated} with checks that would block")
        } else {
            String::new()
        };
        let mut lines = vec![format!(
            "MR pre-review: {} MRs, {} draft notes ({} blockers{gated}). Open each MR \u{2192} Review \u{2192} Submit to publish.",
            done.len(),
            sum("drafts"),
            sum("blockers")
        )];
        for o in done {
            let title = o
                .data
                .get("title")
                .filter(|v| py_truthy(v))
                .map_or(o.item_key.clone(), py_str);
            lines.push(format!("- {}", loopkit::chat_link(&title, &o.url)));
        }
        Some(lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defuse_neutralises_doubled_at_and_keeps_emails() {
        assert!(!defuse("@@all").contains("@all"));
        assert!(!defuse("x@@all").contains("@all"));
        assert!(!defuse("@all").contains("@all"));
        assert_eq!(defuse("a@b.com"), "a@b.com");
    }
    use crate::connectors::http::HttpError;
    use crate::connectors::{gitlab, Account, LoadFailure, TypeInfo};
    use crate::loop_definition::LoopDefinition;
    use crate::loopkit::LoopContext;
    use chrono::{TimeZone, Utc};
    use std::path::{Path, PathBuf};

    type Handler =
        Box<dyn Fn(&str, &str, Option<&Value>) -> Result<Value, ConnectorError> + Send + Sync>;

    struct Conn {
        account: Account,
        /// `(method, path, json_body, max_attempts)`
        calls: Mutex<Vec<(String, String, Option<Value>, u32)>>,
        handler: Handler,
    }

    impl Conn {
        fn new(
            h: impl Fn(&str, &str, Option<&Value>) -> Result<Value, ConnectorError>
                + Send
                + Sync
                + 'static,
        ) -> Arc<Self> {
            Arc::new(Self {
                account: Account::new("work", "gitlab"),
                calls: Mutex::new(vec![]),
                handler: Box::new(h),
            })
        }
        fn calls(&self) -> Vec<(String, String, Option<Value>, u32)> {
            self.calls.lock().unwrap().clone()
        }
        fn posts(&self) -> Vec<Value> {
            self.calls()
                .into_iter()
                .filter(|c| c.0 == "POST")
                .filter_map(|c| c.2)
                .collect()
        }
    }

    struct Shared(Arc<Conn>);

    impl Connector for Shared {
        fn info(&self) -> &'static TypeInfo {
            &gitlab::INFO
        }
        fn account(&self) -> &Account {
            &self.0.account
        }
        fn api(&self, method: &str, path: &str, opts: &ApiOpts) -> Result<Value, ConnectorError> {
            self.0.calls.lock().unwrap().push((
                method.into(),
                path.into(),
                opts.json_body.clone(),
                opts.max_attempts,
            ));
            (self.0.handler)(method, path, opts.json_body.as_ref())
        }
    }

    fn http_err(status: Option<u16>) -> ConnectorError {
        ConnectorError::Http(HttpError::new(status, "x", "u"))
    }

    fn ok_conn() -> Arc<Conn> {
        Conn::new(|_, _, _| Ok(json!({})))
    }

    struct Source {
        accounts: Vec<Account>,
        conn: Arc<Conn>,
    }

    impl ConnectorSource for Source {
        fn accounts_with_capability(&self, _c: &str) -> Vec<Account> {
            self.accounts.clone()
        }
        fn load(&self, id: &str) -> Result<Box<dyn Connector>, LoadFailure> {
            if id == "ghost" {
                return Err(LoadFailure::Unknown);
            }
            Ok(Box::new(Shared(self.conn.clone())))
        }
    }

    struct NoTools;

    impl AuditRunner for NoTools {
        fn run(&self, cmd: &ToolCommand, _dir: &Path) -> AuditOutcome {
            panic!("a test ran the real audit tool {}", cmd.tool)
        }
    }

    fn plugin_with(conn: Arc<Conn>) -> MrReview {
        MrReview::new(Arc::new(Source {
            accounts: vec![Account::new("work", "gitlab")],
            conn,
        }))
        .with_auditor(Arc::new(NoTools))
    }

    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn ctx(settings: Value, force: bool, logs: Arc<Mutex<Vec<String>>>) -> LoopContext {
        let def = LoopDefinition::from_yaml(&repo().join("loops/mr-review/loop.yaml")).unwrap();
        LoopContext {
            loop_name: "mr-review-loop".into(),
            run_id: "r".into(),
            now: Utc.with_ymd_and_hms(2026, 10, 6, 10, 0, 0).unwrap(),
            definition: Arc::new(def),
            settings,
            history_dir: PathBuf::from("/nonexistent"),
            log: Arc::new(move |m| logs.lock().unwrap().push(m.to_string())),
            repo_root: repo(),
            force,
            call_budget_usd: None,
            model: None,
            state_dir: Some(PathBuf::from("/nonexistent")),
            events_dir: Some(shared_events_dir()),
        }
    }

    /// One events dir per test process, under `target/`, emptied on first use:
    /// never the real events dir and never a leaked temp dir.
    fn shared_events_dir() -> PathBuf {
        static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        DIR.get_or_init(|| {
            let dir = repo().join("target/test-events/mr-review");
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            dir
        })
        .clone()
    }

    /// A context whose events land in a dir of its own, for tests that read them.
    fn ev_ctx() -> (tempfile::TempDir, LoopContext) {
        let dir = tempfile::tempdir().unwrap();
        let mut ctx = c();
        ctx.events_dir = Some(dir.path().to_path_buf());
        (dir, ctx)
    }

    fn c() -> LoopContext {
        ctx(json!({"min_severity": "minor"}), false, Default::default())
    }

    fn diff() -> Vec<Value> {
        vec![
            json!({"new_path": "app/a.rb", "diff": "@@ -1,2 +1,3 @@\n a\n+b = eval(params[:x])\n c\n"}),
        ]
    }

    fn mr() -> Value {
        json!({"project_id": 9, "iid": 7, "web_url": "https://gl/g/p/-/merge_requests/7",
               "diff_refs": {"base_sha": "b", "start_sha": "s", "head_sha": "h"}})
    }

    fn finding(path: &str, line: i64, sev: &str, body: &str) -> Value {
        json!({"path": path, "line": line, "severity": sev, "body": body})
    }

    fn f3() -> Vec<Value> {
        (0..3)
            .map(|i| finding("app/a.rb", 2, "major", &i.to_string()))
            .collect()
    }

    #[test]
    fn new_head_sha_is_new_item() {
        assert_ne!(
            item_key("work", "9", "7", "aaa"),
            item_key("work", "9", "7", "bbb")
        );
        assert_eq!(item_key("work", "9", "7", "h"), "mr:work:9!7@h");
    }

    #[test]
    fn diff_over_cap_is_truncated_with_marker() {
        let big = vec![json!({"new_path": "x", "diff": format!("+{}", "y".repeat(200_000))})];
        let (text, truncated) = build_diff_text(&big, 1000);
        assert!(truncated && text.chars().count() <= 1200);
        assert!(text.contains("[diff truncated") && text.contains("characters"));
    }

    #[test]
    fn small_diff_not_truncated() {
        let (text, truncated) = build_diff_text(&diff(), DIFF_CAP_BYTES);
        assert!(!truncated && text.contains("eval(params"));
    }

    #[test]
    fn findings_only_posted_as_draft_notes() {
        let conn = ok_conn();
        let answer = json!({"summary": "s", "findings": [finding("app/a.rb", 2, "blocker", "eval on params")]});
        post_review(&Shared(conn.clone()), &mr(), &answer).unwrap();
        let calls = conn.calls();
        for (m, p, _, _) in &calls {
            assert!(
                p.split('?').next().unwrap().ends_with("/draft_notes"),
                "{p}"
            );
            assert!(!p.contains("bulk_publish") && !p.contains("approve"));
            assert!(m == "GET" || m == "POST");
        }
        let first = &conn.posts()[0];
        assert_eq!(
            first["position"],
            json!({"position_type": "text", "base_sha": "b", "start_sha": "s", "head_sha": "h",
                   "old_path": "app/a.rb", "new_path": "app/a.rb", "new_line": 2})
        );
        assert!(first["note"]
            .as_str()
            .unwrap()
            .starts_with("\u{1f534} **Blocker** \u{b7} Correctness\n\neval on params"));
    }

    #[test]
    fn auto_comment_is_off_until_saved_on() {
        let d = tempfile::tempdir().unwrap();
        assert!(!MrPrefs::load(d.path()).auto_comment);
        MrPrefs::update(d.path(), |p| p.auto_comment = true).unwrap();
        assert!(MrPrefs::load(d.path()).auto_comment);
    }

    #[test]
    fn auto_comment_publishes_only_the_loops_own_drafts() {
        let conn = Conn::new(|m, p, _| {
            if m == "GET" && p.contains("/draft_notes") {
                return Ok(json!([
                    {"id": 5, "note": format!("finding{SIGNATURE}")},
                    {"id": 6, "note": "the user's own draft"}
                ]));
            }
            Ok(json!({}))
        });
        let answer = json!({"summary": "s", "publish": true,
                            "findings": [finding("app/a.rb", 2, "major", "x")]});
        let out = post_review(&Shared(conn.clone()), &mr(), &answer).unwrap();
        assert_eq!(out["published"], 1);
        let puts: Vec<String> = conn
            .calls()
            .into_iter()
            .filter(|(m, ..)| m == "PUT")
            .map(|(_, p, ..)| p)
            .collect();
        assert_eq!(puts.len(), 1);
        assert!(puts[0].ends_with("/draft_notes/5/publish"), "{puts:?}");
        assert!(conn
            .calls()
            .iter()
            .all(|(_, p, ..)| !p.contains("bulk_publish")));
    }

    #[test]
    fn position_rejected_falls_back_to_general_draft() {
        let conn = Conn::new(|m, _, body| {
            if m == "POST" && body.is_some_and(|b| b.get("position").is_some()) {
                return Err(http_err(Some(400)));
            }
            Ok(json!({}))
        });
        let answer = json!({"summary": "s", "findings": [finding("app/a.rb", 2, "major", "x")]});
        let out = post_review(&Shared(conn.clone()), &mr(), &answer).unwrap();
        assert_eq!(out["fallback_general"], 1);
        let posts = conn.posts();
        assert!(posts[1]["note"]
            .as_str()
            .unwrap()
            .starts_with("`app/a.rb:2`"));
        assert!(posts[1].get("position").is_none());
    }

    #[test]
    fn other_http_errors_propagate() {
        let conn = Conn::new(|m, _, _| {
            if m == "POST" {
                Err(http_err(Some(500)))
            } else {
                Ok(json!([]))
            }
        });
        let answer = json!({"summary": "s", "findings": [finding("a", 1, "major", "x")]});
        let err = post_review(&Shared(conn), &mr(), &answer).unwrap_err();
        assert!(matches!(err, PostError::Other(ConnectorError::Http(_))));
    }

    #[test]
    fn mentions_defused_in_posted_text() {
        let conn = ok_conn();
        let answer = json!({"summary": "cc @all",
            "findings": [finding("app/a.rb", 2, "major", "ping @group/team and a@b.com")]});
        post_review(&Shared(conn.clone()), &mr(), &answer).unwrap();
        let notes: Vec<String> = conn
            .posts()
            .iter()
            .map(|b| b["note"].as_str().unwrap().to_string())
            .collect();
        assert!(notes[1].contains("@\u{200b}all") && notes[0].contains("@\u{200b}group"));
        assert!(notes[0].contains("a@b.com"));
        assert!(!notes
            .iter()
            .any(|n| n.contains(" @all") || n.contains(" @group")));
    }

    fn fake2(existing: Value, fail_on: Option<u32>, status: u16) -> Arc<Conn> {
        let posts = Mutex::new(0u32);
        Conn::new(move |m, _, _| {
            if m == "GET" {
                return Ok(existing.clone());
            }
            if m == "POST" {
                let mut p = posts.lock().unwrap();
                *p += 1;
                if fail_on.is_some_and(|n| *p >= n) {
                    return Err(http_err(Some(status)));
                }
            }
            Ok(json!({}))
        })
    }

    const SIG_NOTE: &str = "x\n\n_\u{2014} LoopX pre-review_";

    #[test]
    fn old_loopx_drafts_deleted_foreign_untouched() {
        let conn = fake2(
            json!([{"id": 11, "note": SIG_NOTE}, {"id": 12, "note": "my own draft"}]),
            None,
            502,
        );
        post_review(
            &Shared(conn.clone()),
            &mr(),
            &json!({"summary": "s", "findings": [f3()[0].clone()]}),
        )
        .unwrap();
        let calls = conn.calls();
        let deletes: Vec<_> = calls
            .iter()
            .filter(|c| c.0 == "DELETE")
            .map(|c| c.1.clone())
            .collect();
        assert_eq!(deletes, ["/projects/9/merge_requests/7/draft_notes/11"]);
        assert_eq!(calls[0].0, "GET");
        let del = calls.iter().position(|c| c.0 == "DELETE").unwrap();
        assert!(del < calls.iter().position(|c| c.0 == "POST").unwrap());
    }

    #[test]
    fn incremental_cleanup_keeps_open_findings_and_replies() {
        let marked = |id: &str| {
            let note = finding_note(
                &json!({"id": id, "path": "a", "line": 1, "severity": "major",
                                            "category": "data", "body": "b"}),
            );
            format!("{note}{SIGNATURE}")
        };
        let conn = fake2(
            json!([
                {"id": 1, "note": marked("keepme0001")},
                {"id": 2, "note": marked("fixed00001")},
                {"id": 3, "note": SIG_NOTE, "discussion_id": "d9"},
                {"id": 4, "note": SIG_NOTE}
            ]),
            None,
            502,
        );
        post_review(
            &Shared(conn.clone()),
            &mr(),
            &json!({"summary": "s", "findings": [], "keep_draft_ids": ["keepme0001"],
                    "replies": [{"discussion_id": "d7", "body": "Looks addressed in `h`."}]}),
        )
        .unwrap();
        let calls = conn.calls();
        let deletes: Vec<&str> = calls
            .iter()
            .filter(|c| c.0 == "DELETE")
            .map(|c| c.1.as_str())
            .collect();
        assert_eq!(
            deletes,
            [
                "/projects/9/merge_requests/7/draft_notes/2",
                "/projects/9/merge_requests/7/draft_notes/4"
            ]
        );
        let reply = calls
            .iter()
            .find(|c| c.0 == "POST")
            .unwrap()
            .2
            .clone()
            .unwrap();
        assert_eq!(reply["in_reply_to_discussion_id"], "d7");
        assert!(reply["note"]
            .as_str()
            .unwrap()
            .starts_with("Looks addressed in `h`."));
    }

    fn delta_conn(base: &'static str) -> Arc<Conn> {
        Conn::new(move |m, p, _| {
            if p.contains("/repository/merge_base") {
                assert!(p.contains("refs[]=old") && p.contains("refs[]=h"), "{p}");
                return Ok(json!({"id": base}));
            }
            if p.contains("/repository/compare") {
                assert!(p.contains("from=old&to=h&straight=true"), "{p}");
                return Ok(
                    json!({"diffs": [{"new_path": "app/a.rb", "diff": "@@ -3 +3,2 @@\n c\n+d\n"},
                                           {"new_path": "yarn.lock", "diff": "@@ -1 +1 @@\n-a\n+b\n"}]}),
                );
            }
            d_handler(m, p, None)
        })
    }

    fn ledger_ctx(d: &tempfile::TempDir) -> LoopContext {
        let mut l = review::ledger::Ledger::default();
        l.record(
            "old",
            true,
            &[],
            &[json!({"id": "prev000001", "path": "app/a.rb", "line": 2,
                                             "severity": "major", "title": "Old"})],
        );
        l.save(d.path(), "work:9!7").unwrap();
        let mut ctx = c();
        ctx.state_dir = Some(d.path().to_path_buf());
        ctx
    }

    #[test]
    fn a_push_on_top_of_a_reviewed_sha_is_reviewed_incrementally() {
        let d = tempfile::tempdir().unwrap();
        let ctx = ledger_ctx(&d);
        let items = plugin_with(delta_conn("old")).discover(&ctx).unwrap();
        let p = &items[0].payload;
        assert_eq!(p["delta_from"], "old");
        let delta = p["delta_diff"].as_str().unwrap();
        assert!(
            delta.contains("+d") && !delta.contains("yarn.lock"),
            "{delta}"
        );
        assert_eq!(
            p["previous_findings"],
            json!([{"id": "prev000001", "path": "app/a.rb", "line": 2,
                                                   "severity": "major", "title": "Old"}])
        );
        assert_eq!(items[0].meta["review"]["mode"], "delta");

        let rebased = plugin_with(delta_conn("other")).discover(&ctx).unwrap();
        assert!(
            rebased[0].payload.get("delta_diff").is_none(),
            "force-push: full review"
        );
        assert_eq!(rebased[0].meta["review"]["mode"], "full");

        MrPrefs::update(d.path(), |p| {
            p.requested.insert("work:9!7".into());
        })
        .unwrap();
        let asked = plugin_with(delta_conn("old")).discover(&ctx).unwrap();
        assert_eq!(
            asked[0].meta["review"]["mode"], "delta",
            "Review now after a plain push reviews only the new commits"
        );
        assert!(
            asked[0].meta["review"].get("pause_after").is_none(),
            "a requested review never counts towards pausing Auto review"
        );

        let mut l = review::ledger::Ledger::load(d.path(), "work:9!7");
        l.last_sha = Some("h".into());
        l.save(d.path(), "work:9!7").unwrap();
        MrPrefs::update(d.path(), |p| {
            p.requested.insert("work:9!7".into());
        })
        .unwrap();
        let same_head = plugin_with(delta_conn("old")).discover(&ctx).unwrap();
        assert_eq!(
            same_head[0].meta["review"]["mode"], "full",
            "Review now on the reviewed head is a full review"
        );
    }

    fn answered_conn(drafts: Value, notes: Value, versions: Value) -> Arc<Conn> {
        Conn::new(move |m, p, _| {
            if p.contains("/draft_notes") {
                return Ok(drafts.clone());
            }
            if p.contains("/merge_requests/7/notes") {
                return Ok(notes.clone());
            }
            if p.contains("/merge_requests/7/versions") {
                return Ok(versions.clone());
            }
            if p.contains("/repository/merge_base") {
                return Ok(json!({"id": "old"}));
            }
            if p.contains("/repository/compare") {
                return Ok(
                    json!({"diffs": [{"new_path": "app/a.rb", "diff": "@@ -3 +3,2 @@\n c\n+d\n"}]}),
                );
            }
            d_handler(m, p, None)
        })
    }

    #[test]
    fn a_new_head_is_not_reviewed_again_until_someone_acts_on_the_last_review() {
        let d = tempfile::tempdir().unwrap();
        let ctx = ledger_ctx(&d);
        let signed = |at: &str| {
            json!({"id": 1, "system": false, "created_at": at,
                                       "body": format!("summary{SIGNATURE}")})
        };
        let human = json!({"id": 2, "system": false, "created_at": "2026-12-04T05:40:00Z",
                           "body": "pushed a fix"});
        let pushed = |at: &str| json!([{"id": 5, "created_at": at, "head_commit_sha": "h"}]);

        let pending = answered_conn(
            json!([{"id": 9, "note": format!("finding{SIGNATURE}")}]),
            json!([]),
            pushed("2026-12-04T05:00:00Z"),
        );
        assert!(
            plugin_with(pending).discover(&ctx).unwrap().is_empty(),
            "its last review is still unpublished drafts"
        );

        let unanswered = answered_conn(
            json!([]),
            json!([signed("2026-12-04T05:54:44Z"), human.clone()]),
            pushed("2026-12-04T05:34:21Z"),
        );
        assert!(
            plugin_with(unanswered).discover(&ctx).unwrap().is_empty(),
            "the new commit was pushed before the review was published"
        );

        let answered = answered_conn(
            json!([]),
            json!([signed("2026-12-04T05:54:44Z")]),
            pushed("2026-12-04T06:10:48Z"),
        );
        let items = plugin_with(answered).discover(&ctx).unwrap();
        assert_eq!(items.len(), 1, "a commit pushed after the review");
        assert_eq!(items[0].meta["review"]["mode"], "delta");

        MrPrefs::update(d.path(), |p| {
            p.requested.insert("work:9!7".into());
        })
        .unwrap();
        let pending = answered_conn(
            json!([{"id": 9, "note": format!("finding{SIGNATURE}")}]),
            json!([]),
            json!([]),
        );
        assert_eq!(
            plugin_with(pending).discover(&ctx).unwrap().len(),
            1,
            "Review now still reviews it"
        );
    }

    #[test]
    fn an_incremental_review_drops_findings_on_lines_the_new_commits_did_not_add() {
        let d = tempfile::tempdir().unwrap();
        let ctx = ledger_ctx(&d);
        let posted = Arc::new(Mutex::new(vec![]));
        let sink = posted.clone();
        let plugin = plugin_with(Conn::new(|_m, _p, _| Ok(json!([])))).with_poster(Box::new(
            move |_c, _m, a| {
                sink.lock().unwrap().push(a.clone());
                Ok(json!({"drafts": 1, "fallback_general": 0}))
            },
        ));
        let mut it = item();
        it.payload["diff_refs"]["head_sha"] = json!("h");
        it.payload["delta_from"] = json!("old");
        it.payload["delta_diff"] = json!("--- a/app/a.rb\n+++ b/app/a.rb\n@@ -3 +3,2 @@\n c\n+d\n");
        it.meta = json!({"review": {"mode": "delta", "delta_from": "old",
                                    "min_severity": "minor", "notes": []}});
        let answer = json!({"summary": "s", "findings": [
            {"path": "app/a.rb", "line": 4, "severity": "major", "category": "correctness",
             "title": "In the new commit", "body": "b"},
            {"path": "app/a.rb", "line": 2, "severity": "major", "category": "correctness",
             "title": "Was there at the last review", "body": "b"}]});
        plugin.after_item(&it, &answer, &ctx).unwrap();
        let p = posted.lock().unwrap();
        let titles: Vec<&str> = p[0]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["title"].as_str())
            .collect();
        assert_eq!(titles, ["In the new commit"]);
    }

    #[test]
    fn after_an_incremental_review_findings_are_deduped_replied_recorded_and_paused() {
        let d = tempfile::tempdir().unwrap();
        let ctx = ledger_ctx(&d);
        let mut l = review::ledger::Ledger::load(d.path(), "work:9!7");
        l.record(
            "old",
            false,
            &[],
            &[json!({"id": "open000002", "path": "app/a.rb", "line": 2,
                                              "severity": "minor", "title": "Still"})],
        );
        l.save(d.path(), "work:9!7").unwrap();
        let prev_note = finding_note(&json!({"id": "prev000001", "path": "app/a.rb", "line": 2,
                                             "severity": "major", "category": "data", "body": "b"}));
        let conn = Conn::new(move |_m, p, _| {
            if p.contains("/discussions") {
                return Ok(json!([{"id": "disc-1", "notes": [{"body": prev_note.clone()}]}]));
            }
            Ok(json!({}))
        });
        let posted = Arc::new(Mutex::new(vec![]));
        let sink = posted.clone();
        let plugin = plugin_with(conn).with_poster(Box::new(move |_c, _m, a| {
            sink.lock().unwrap().push(a.clone());
            Ok(json!({"drafts": 1, "fallback_general": 0}))
        }));
        let mut it = item();
        it.payload["diff_refs"]["head_sha"] = json!("h");
        it.meta = json!({"review": {"mode": "delta", "delta_from": "old", "pause_after": 2,
                                    "min_severity": "minor", "notes": []}});
        let still = review::findings::finding_id("app/a.rb", "correctness", "Still");
        assert_eq!(still.len(), 10);
        let answer = json!({"summary": "s", "previous": [{"id": "prev000001", "status": "addressed"},
                                                          {"id": "open000002", "status": "open"}],
                            "findings": [
                                {"path": "app/a.rb", "line": 2, "severity": "major", "title": "New one", "body": "b"}]});
        plugin.after_item(&it, &answer, &ctx).unwrap();
        let p = posted.lock().unwrap();
        assert_eq!(p[0]["keep_draft_ids"], json!(["open000002"]));
        assert_eq!(
            p[0]["replies"],
            json!([{"discussion_id": "disc-1", "body": "Looks addressed in `h`."}])
        );
        let note = summary_note(&p[0]).unwrap();
        assert!(note.contains("Reviewed the changes since `old`; 1 earlier finding(s) look addressed; 1 earlier finding(s) still open"), "{note}");
        assert!(note.contains("Auto review paused after 2 incremental review(s)"));
        let l = review::ledger::Ledger::load(d.path(), "work:9!7");
        assert_eq!(l.last_sha.as_deref(), Some("h"));
        assert_eq!(l.delta_reviews, 2);
        let status = |id: &str| {
            l.findings
                .iter()
                .find(|e| e.id == id)
                .map(|e| e.status.clone())
        };
        assert_eq!(status("prev000001").as_deref(), Some("addressed"));
        assert_eq!(status("open000002").as_deref(), Some("open"));
        assert_eq!(l.open().len(), 2, "the new finding is recorded");
        assert!(MrPrefs::load(d.path()).skip.contains("work:9!7"));
    }

    fn queue_cmd(
        root: &Path,
        verb: review::commands::Verb,
        author: &str,
        author_id: i64,
        iid: &str,
    ) {
        review::commands::Queued {
            verb,
            project_id: "9".into(),
            iid: iid.into(),
            author: author.into(),
            author_id,
            received_at: "2026-11-28T10:00:00".into(),
        }
        .save(&review::commands::dir(root))
        .unwrap();
    }

    fn cmd_conn(level: i64) -> Arc<Conn> {
        Conn::new(move |m, p, _| {
            if p.contains("/members/all/") {
                return Ok(json!({"access_level": level}));
            }
            if p.ends_with("/merge_requests/99") {
                return Err(http_err(Some(404)));
            }
            d_handler(m, p, None)
        })
    }

    #[test]
    fn mr_commands_from_me_or_developers_change_the_review_and_start_fixes() {
        use review::commands::Verb;
        let d = tempfile::tempdir().unwrap();
        let mut ctx = c();
        ctx.state_dir = Some(d.path().to_path_buf());
        queue_cmd(d.path(), Verb::Review, "me", 1, "7");
        let items = plugin_with(cmd_conn(30)).discover(&ctx).unwrap();
        assert_eq!(items.len(), 1);
        assert!(review::commands::pending(&review::commands::dir(d.path())).is_empty());

        queue_cmd(d.path(), Verb::Pause, "ana", 42, "7");
        plugin_with(cmd_conn(30)).discover(&ctx).unwrap();
        assert!(
            MrPrefs::load(d.path()).skip.contains("work:9!7"),
            "a Developer may pause"
        );
        queue_cmd(d.path(), Verb::Resume, "guest", 43, "7");
        plugin_with(cmd_conn(20)).discover(&ctx).unwrap();
        assert!(
            MrPrefs::load(d.path()).skip.contains("work:9!7"),
            "a Reporter is refused"
        );

        let projects = d.path().join("projects.json");
        std::fs::write(
            &projects,
            r#"{"projects": {"web": {"project_id": "9", "review": {"command_authors": "me"}}}}"#,
        )
        .unwrap();
        queue_cmd(d.path(), Verb::Resume, "ana", 42, "7");
        let conn = cmd_conn(50);
        plugin_with(conn.clone())
            .with_projects_path(projects)
            .discover(&ctx)
            .unwrap();
        assert!(
            MrPrefs::load(d.path()).skip.contains("work:9!7"),
            "command_authors: me"
        );
        assert!(
            !conn.calls().iter().any(|c| c.1.contains("/members/")),
            "no membership lookup needed"
        );

        let started = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let sink = started.clone();
        queue_cmd(d.path(), Verb::Fix, "me", 1, "7");
        plugin_with(cmd_conn(30))
            .with_fix_starter(Box::new(move |r, t| {
                sink.lock().unwrap().push((r.to_string(), t.to_string()));
                Ok("job1".into())
            }))
            .discover(&ctx)
            .unwrap();
        assert_eq!(
            started.lock().unwrap().as_slice(),
            [("work:9!7".to_string(), String::new())]
        );

        queue_cmd(d.path(), Verb::Review, "me", 1, "99");
        plugin_with(cmd_conn(30)).discover(&ctx).unwrap();
        assert_eq!(
            review::commands::pending(&review::commands::dir(d.path())).len(),
            1,
            "unknown here: kept for another account"
        );
    }

    #[test]
    fn the_walkthrough_is_cleaned_and_stamped_with_the_head_sha_when_asked_for() {
        let mut it = item();
        it.payload["diff_refs"]["head_sha"] = json!("abcdef1234567890");
        it.meta = json!({"review": {"walkthrough": true, "min_severity": "minor", "notes": []}});
        let answer = json!({"summary": "s", "findings": [], "walkthrough": {
            "groups": [{"title": "Eval", "paths": ["app/a.rb"], "summary": "x"}], "effort": 2, "merge_risk": "high"}});
        let posted = Arc::new(Mutex::new(vec![]));
        with_poster(posted.clone())
            .after_item(&it, &answer, &c())
            .unwrap();
        let w = posted.lock().unwrap()[0]["walkthrough"].clone();
        assert_eq!(
            (w["sha"].as_str(), w["merge_risk"].as_str()),
            (Some("abcdef12"), Some("high"))
        );
        let posted = Arc::new(Mutex::new(vec![]));
        with_poster(posted.clone())
            .after_item(&item(), &answer, &c())
            .unwrap();
        assert!(
            posted.lock().unwrap()[0].get("walkthrough").is_none(),
            "not asked for"
        );
    }

    #[test]
    fn repo_checks_and_linked_issues_reach_the_prompt_and_results_the_summary() {
        use base64::Engine;
        let enc = |t: &str| json!({"size": t.len(), "content": base64::engine::general_purpose::STANDARD.encode(t)});
        let conn = Conn::new(move |m, p, _| {
            if p.contains("/repository/tree") {
                assert!(p.contains("ref=b"), "{p}");
                return Ok(
                    json!([{"name": "secure.md", "type": "blob"}, {"name": "docs-only.md", "type": "blob"},
                                 {"name": "broken.md", "type": "blob"}, {"name": "sub", "type": "tree"}]),
                );
            }
            if p.contains("files/.loopx%2Fchecks%2Fsecure.md") {
                return Ok(enc(
                    "---\nname: No eval on input\nmode: error\n---\nNever eval request params.",
                ));
            }
            if p.contains("files/.loopx%2Fchecks%2Fdocs-only.md") {
                return Ok(enc("---\npaths: ['docs/**']\n---\nDocs are spell-checked."));
            }
            if p.contains("files/.loopx%2Fchecks%2Fbroken.md") {
                return Ok(enc("---\nmode: loud\n---\nx"));
            }
            if p.contains("files/.loopx%2Freview.yaml") {
                return Ok(enc("checks: {issue_assessment: warning, title: warning}\n"));
            }
            if p.ends_with("/issues/12") {
                return Ok(
                    json!({"title": "Support formulas", "description": "Admins enter a formula."}),
                );
            }
            if p.ends_with("/merge_requests/7") {
                return Ok(
                    json!({"sha": "h", "diff_refs": mr()["diff_refs"], "title": "Add formula support to exports",
                                 "description": "Closes #12"}),
                );
            }
            d_handler(m, p, None)
        });
        let items = plugin_with(conn).discover(&c()).unwrap();
        let it = &items[0];
        let ids: Vec<&str> = it.payload["pre_merge_checks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["id"].as_str().unwrap())
            .collect();
        assert_eq!(
            ids,
            ["secure", "issue_assessment"],
            "docs-only does not apply"
        );
        assert_eq!(it.payload["linked_issues"][0]["title"], "Support formulas");
        let notes = it.meta["review"]["notes"].as_array().unwrap();
        assert!(
            notes.iter().any(|n| n
                .as_str()
                .unwrap()
                .starts_with("`.loopx/checks/broken.md` ignored")),
            "{notes:?}"
        );

        let posted = Arc::new(Mutex::new(vec![]));
        let answer = json!({"summary": "s", "findings": [], "check_results": [{"id": "secure", "result": "failed", "reason": "eval(params)"}]});
        with_poster(posted.clone())
            .after_item(it, &answer, &c())
            .unwrap();
        let results = posted.lock().unwrap()[0]["check_results"].clone();
        let got: Vec<(&str, &str)> = results
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (r["id"].as_str().unwrap(), r["result"].as_str().unwrap()))
            .collect();
        assert_eq!(
            got,
            [
                ("title", "passed"),
                ("secure", "failed"),
                ("issue_assessment", "inconclusive")
            ]
        );
    }

    #[test]
    fn replies_to_published_findings_are_recorded_and_learned_preferences_reach_the_prompt() {
        let d = tempfile::tempdir().unwrap();
        let mut ctx = c();
        ctx.state_dir = Some(d.path().to_path_buf());
        let mut l = review::ledger::Ledger::default();
        l.record(
            "old",
            true,
            &[],
            &[json!({"id": "prev000001", "path": "app/a.rb", "line": 2,
                                             "severity": "major", "title": "Old"})],
        );
        l.save(d.path(), "work:9!7").unwrap();
        let ours = finding_note(&json!({"id": "prev000001", "path": "app/a.rb", "line": 2,
                                        "severity": "major", "category": "data", "body": "b"}));
        let conn = Conn::new(move |_m, p, _| {
            if p.contains("/discussions") {
                return Ok(
                    json!([{"id": "d1", "notes": [{"id": 1, "body": ours.clone()},
                    {"id": 2, "body": "We never add timeouts to tiny tables.", "author": {"username": "ana"}}]}]),
                );
            }
            Ok(json!({}))
        });
        let posted = Arc::new(Mutex::new(vec![]));
        let sink = posted.clone();
        plugin_with(conn)
            .with_poster(Box::new(move |_c, _m, a| {
                sink.lock().unwrap().push(a.clone());
                Ok(json!({"drafts": 0, "fallback_general": 0}))
            }))
            .after_item(&item(), &json!({"summary": "s", "findings": []}), &ctx)
            .unwrap();
        let l = review::ledger::Ledger::load(d.path(), "work:9!7");
        let kept = l.findings.iter().find(|e| e.id == "prev000001").unwrap();
        assert_eq!(
            kept.status, "closed",
            "a full review closes earlier findings"
        );
        assert_eq!(
            kept.replies[0]["text"], "We never add timeouts to tiny tables.",
            "but keeps replies"
        );
        assert!(l.open().is_empty());

        let mut l = review::ledger::Ledger::default();
        l.record(
            "old",
            true,
            &[],
            &[json!({"id": "prev000001", "path": "app/a.rb", "line": 2,
                                             "severity": "major", "title": "Old"})],
        );
        let added = l.add_replies(
            &[json!({"id": "d1", "notes": [{"id": 1, "body": finding_note(&json!({"id": "prev000001", "path": "a",
                "line": 1, "severity": "major", "category": "data", "body": "b"}))},
                {"id": 2, "body": "We never add timeouts to tiny tables.", "author": {"username": "ana"}}]})],
            &|b: &str| review::render::parse_finding_marker(b).is_some(),
        );
        assert_eq!(added, 1);

        let you = crate::user_memory::Paths {
            home: d.path().join("home"),
            memory_root: d.path().join("home/memory"),
            approvals_dir: d.path().join("approvals"),
            events_dir: d.path().join("events"),
            loops_root: d.path().to_path_buf(),
        };
        std::fs::create_dir_all(d.path().join("home/you")).unwrap();
        std::fs::write(
            d.path().join("home/you/preferences.json"),
            r#"{"accepted": [{"id": "p1", "text": "Do not flag missing timeouts on tiny tables.",
                "accepted_at": "2026-11-20T10:00:00Z", "source": "review"}]}"#,
        )
        .unwrap();
        let items = plugin_with(d_conn()).with_you(you).discover(&c()).unwrap();
        let g = items[0].payload["repo_guidance"].as_array().unwrap();
        let learned = g
            .iter()
            .find(|x| x["source"] == "reviewer's learned preferences")
            .unwrap();
        assert_eq!(
            learned["text"],
            "- Do not flag missing timeouts on tiny tables."
        );
    }

    #[test]
    fn draft_writes_never_retry() {
        let conn = fake2(
            json!([{"id": 11, "note": "_\u{2014} LoopX pre-review_"}]),
            None,
            502,
        );
        post_review(
            &Shared(conn.clone()),
            &mr(),
            &json!({"summary": "s", "findings": [f3()[0].clone()]}),
        )
        .unwrap();
        let writes: Vec<_> = conn
            .calls()
            .into_iter()
            .filter(|c| c.0 == "POST" || c.0 == "DELETE")
            .collect();
        assert!(!writes.is_empty() && writes.iter().all(|c| c.3 == 1));
    }

    fn item() -> WorkItem {
        let mut payload = mr();
        payload["account"] = json!("work");
        payload["diff"] = json!(build_diff_text(&diff(), DIFF_CAP_BYTES).0);
        payload["changed_paths"] = json!(["app/a.rb"]);
        WorkItem::new("k", "t", payload)
    }

    #[test]
    fn item_label_is_the_reference_and_a_short_one_line_title() {
        let plugin = plugin_with(ok_conn());
        let mut it = item();
        it.meta = json!({"ref": "g/p!7", "title": "Fix the\n  login   bug"});
        assert_eq!(
            plugin.item_label(&it).as_deref(),
            Some("g/p!7 — Fix the login bug")
        );
        it.meta = json!({"ref": "o/r#3", "title": "x".repeat(200)});
        let label = plugin.item_label(&it).unwrap();
        assert_eq!(label, format!("o/r#3 — {}…", "x".repeat(80)));
        // No reference in the meta: nothing to say.
        it.meta = json!({"title": "t"});
        assert_eq!(plugin.item_label(&it), None);
        it.meta = json!({"ref": "g/p!7", "title": "  "});
        assert_eq!(plugin.item_label(&it).as_deref(), Some("g/p!7"));
    }

    #[test]
    fn partial_failure_is_done_and_seen() {
        let conn = fake2(json!([]), Some(2), 502);
        let out = plugin_with(conn)
            .after_item(&item(), &json!({"summary": "s", "findings": f3()}), &c())
            .unwrap();
        assert_eq!(out.status, Status::Done);
        assert_eq!(out.summary, "1 draft notes (partial: MailHTTPError)");
    }

    #[test]
    fn failure_with_nothing_posted_raises() {
        let err = post_review(
            &Shared(fake2(json!([]), Some(1), 502)),
            &mr(),
            &json!({"summary": "s", "findings": f3()}),
        );
        assert!(matches!(
            err,
            Err(PostError::Other(ConnectorError::Http(_)))
        ));
    }

    #[test]
    fn read_only_token_skips_item_so_it_is_seen() {
        let conn = fake2(json!([]), Some(1), 403);
        let out = plugin_with(conn)
            .after_item(&item(), &json!({"summary": "s", "findings": f3()}), &c())
            .unwrap();
        assert_eq!(out.status, Status::Skipped);
        assert_eq!(
            out.summary,
            "token needs the api scope to write draft notes"
        );
    }

    #[test]
    fn images_neutralised_in_body() {
        let conn = ok_conn();
        let answer =
            json!({"summary": "", "findings": [finding("a", 1, "major", "![x](http://t/p.png)")]});
        post_review(&Shared(conn.clone()), &mr(), &answer).unwrap();
        assert!(!conn.posts()[0]["note"].as_str().unwrap().contains("!["));
    }

    fn with_poster(posted: Arc<Mutex<Vec<Value>>>) -> MrReview {
        plugin_with(ok_conn()).with_poster(Box::new(move |_c, _m, a| {
            posted.lock().unwrap().push(a.clone());
            Ok(json!({"drafts": a["findings"].as_array().unwrap().len(), "fallback_general": 0}))
        }))
    }

    #[test]
    fn the_users_findings_limit_keeps_the_most_severe() {
        let d = tempfile::tempdir().unwrap();
        let mut ctx = c();
        ctx.state_dir = Some(d.path().to_path_buf());
        MrPrefs::update(d.path(), |p| p.max_findings = Some(2)).unwrap();
        let findings: Vec<Value> = ["minor", "major", "minor", "blocker"]
            .iter()
            .enumerate()
            .map(|(i, s)| finding("app/a.rb", 2, s, &i.to_string()))
            .collect();
        let posted = Arc::new(Mutex::new(vec![]));
        with_poster(posted.clone())
            .after_item(
                &item(),
                &json!({"summary": "s", "findings": findings}),
                &ctx,
            )
            .unwrap();
        let p = posted.lock().unwrap();
        let sev: Vec<&str> = p[0]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["severity"].as_str().unwrap())
            .collect();
        assert_eq!(sev, ["blocker", "major"]);
    }

    #[test]
    fn findings_limit_is_off_by_default_and_saved_with_the_prefs() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(MrPrefs::load(d.path()).max_findings, None);
        MrPrefs::update(d.path(), |p| p.max_findings = Some(5)).unwrap();
        assert_eq!(MrPrefs::load(d.path()).max_findings, Some(5));
        MrPrefs::update(d.path(), |p| p.max_findings = None).unwrap();
        assert_eq!(MrPrefs::load(d.path()).max_findings, None);
    }

    #[test]
    fn after_item_asks_to_publish_only_when_auto_comment_is_on() {
        let d = tempfile::tempdir().unwrap();
        let mut ctx = c();
        ctx.state_dir = Some(d.path().to_path_buf());
        let answer = json!({"summary": "s", "findings": [finding("app/a.rb", 2, "major", "x")]});
        let posted = Arc::new(Mutex::new(vec![]));
        with_poster(posted.clone())
            .after_item(&item(), &answer, &ctx)
            .unwrap();
        MrPrefs::update(d.path(), |p| p.auto_comment = true).unwrap();
        with_poster(posted.clone())
            .after_item(&item(), &answer, &ctx)
            .unwrap();
        let p = posted.lock().unwrap();
        assert!(p[0].get("publish").is_none());
        assert_eq!(p[1]["publish"], true);
    }

    #[test]
    fn after_item_filters_severity_and_unknown_paths_and_keeps_the_rest() {
        let mut findings = vec![
            finding("app/a.rb", 2, "nit", "n"),
            finding("ghost.rb", 1, "blocker", "g"),
        ];
        findings.extend((0..30).map(|i| finding("app/a.rb", 2, "major", &i.to_string())));
        let posted = Arc::new(Mutex::new(vec![]));
        with_poster(posted.clone())
            .after_item(
                &item(),
                &json!({"summary": "s", "findings": findings}),
                &c(),
            )
            .unwrap();
        let p = posted.lock().unwrap();
        let kept = p[0]["findings"].as_array().unwrap();
        assert_eq!(kept.len(), 30, "no limit unless the user sets one");
        assert!(kept
            .iter()
            .all(|f| f["path"] == "app/a.rb" && f["severity"] != "nit"));
    }

    #[test]
    fn after_item_drops_malformed_and_trims() {
        let findings = json!([
            {"path": "app/a.rb", "line": "2", "severity": "major", "body": "str line"},
            {"path": "app/a.rb", "line": true, "severity": "major", "body": "bool line"},
            {"path": "app/a.rb", "line": 2, "severity": "catastrophic", "body": "bad sev"},
            {"path": "app/a.rb", "line": 2, "severity": "major", "body": 5},
            "junk",
            {"path": "app/a.rb", "line": 2, "severity": "major", "body": "z".repeat(5000)}
        ]);
        let posted = Arc::new(Mutex::new(vec![]));
        with_poster(posted.clone())
            .after_item(
                &item(),
                &json!({"summary": "s".repeat(900), "findings": findings}),
                &c(),
            )
            .unwrap();
        let p = posted.lock().unwrap();
        let kept = p[0]["findings"].as_array().unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0]["body"].as_str().unwrap().len(), 2000);
        assert!(p[0]["summary"].as_str().unwrap().len() <= 600);
    }

    #[test]
    fn after_item_outcome_counts_blockers() {
        let posted = Arc::new(Mutex::new(vec![]));
        let out = with_poster(posted)
            .after_item(
                &item(),
                &json!({"summary": "s", "findings": [finding("app/a.rb", 2, "blocker", "b")]}),
                &c(),
            )
            .unwrap();
        assert_eq!(out.status, Status::Done);
        assert_eq!(out.summary, "Comments: 1 findings (1 blocker), 0 risks");
        assert_eq!(out.data["verdict"], "comment");
        assert_eq!(out.url, "https://gl/g/p/-/merge_requests/7");
    }

    #[test]
    fn digest_text_is_chat_safe() {
        let o = Outcome::new("k", Status::Done, "x")
            .with_url("https://gl/mr/1")
            .with_data(json!({"title": "T <!channel>", "drafts": 2, "blockers": 1}));
        let p = plugin_with(ok_conn());
        let text = p.digest(&[o], &c()).unwrap();
        assert!(text.starts_with("MR pre-review: 1 MRs, 2 draft notes (1 blockers). Open each MR"));
        assert!(!text.contains('<') && text.contains("(https://gl/mr/1)"));
        assert!(p.digest(&[], &c()).is_none());
    }

    fn is_guide_or_config(path: &str) -> bool {
        [
            ".loopx",
            "CLAUDE.md",
            "AGENTS.md",
            "cursorrules",
            "copilot-instructions",
        ]
        .iter()
        .any(|n| path.contains(n))
    }

    fn d_handler(m: &str, path: &str, extra: Option<Value>) -> Result<Value, ConnectorError> {
        let _ = m;
        if (path.contains("/repository/files/") && is_guide_or_config(path))
            || path.contains("/repository/tree")
        {
            return Err(http_err(Some(404)));
        }
        if path == "/user" {
            return Ok(json!({"id": 1, "username": "me"}));
        }
        if path.starts_with("/merge_requests?") {
            return Ok(extra.unwrap_or_else(|| {
                json!([
                    {"project_id": 9, "iid": 7, "author": {"id": 2}, "title": "T", "web_url": "u"},
                    {"project_id": 9, "iid": 8, "author": {"id": 1}, "title": "mine", "web_url": "u"}
                ])
            }));
        }
        if path == "/projects/9" {
            return Ok(json!({"id": 9, "archived": false}));
        }
        if path.ends_with("/merge_requests/7") {
            return Ok(
                json!({"sha": "h", "diff_refs": mr()["diff_refs"], "description": "d".repeat(9000)}),
            );
        }
        if ["/draft_notes", "/notes?", "/versions?"]
            .iter()
            .any(|s| path.contains(s))
        {
            return Ok(json!([]));
        }
        if path.contains("/diffs") {
            return Ok(if path.contains("page=1") {
                json!(diff())
            } else {
                json!([])
            });
        }
        panic!("unexpected {path}")
    }

    fn d_conn() -> Arc<Conn> {
        Conn::new(|m, p, _| d_handler(m, p, None))
    }

    #[test]
    fn discover_skips_own_mrs_and_builds_keys() {
        let items = plugin_with(d_conn()).discover(&c()).unwrap();
        assert_eq!(
            items.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(),
            ["mr:work:9!7@h"]
        );
        let p = &items[0].payload;
        assert_eq!(p["changed_paths"], json!(["app/a.rb"]));
        assert!(p["description"].as_str().unwrap().chars().count() <= 4096);
        assert_eq!(p["truncated"], false);
    }

    fn requested_ctx(refs: &[&str]) -> (tempfile::TempDir, LoopContext) {
        let d = tempfile::tempdir().unwrap();
        let mut ctx = c();
        ctx.state_dir = Some(d.path().to_path_buf());
        MrPrefs::update(d.path(), |p| {
            p.requested.extend(refs.iter().map(|r| r.to_string()));
        })
        .unwrap();
        (d, ctx)
    }

    #[test]
    fn review_now_reviews_an_own_mr_that_is_not_assigned_to_me() {
        let own = |state: &'static str| {
            Conn::new(move |m, p, _| {
                if p.starts_with("/merge_requests?") {
                    return Ok(
                        json!([{"project_id": 9, "iid": 7, "author": {"id": 2}, "title": "T"}]),
                    );
                }
                if p.ends_with("/merge_requests/8") {
                    return Ok(
                        json!({"project_id": 9, "iid": 8, "author": {"id": 1}, "title": "mine",
                                     "state": state, "sha": "h8", "diff_refs": mr()["diff_refs"]}),
                    );
                }
                d_handler(m, p, None)
            })
        };
        let keys = |conn, refs: &[&str]| {
            let (_d, ctx) = requested_ctx(refs);
            plugin_with(conn)
                .discover(&ctx)
                .unwrap()
                .into_iter()
                .map(|i| i.key)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            keys(own("opened"), &[]),
            ["mr:work:9!7@h"],
            "never on its own"
        );
        assert_eq!(
            keys(own("opened"), &["work:9!8"]),
            ["mr:work:9!8@h8", "mr:work:9!7@h"]
        );
        assert_eq!(keys(own("merged"), &["work:9!8"]), ["mr:work:9!7@h"]);
        assert_eq!(
            keys(own("opened"), &["other:9!8"]),
            ["mr:work:9!7@h"],
            "another account's request is not fetched here"
        );
    }

    #[test]
    fn review_now_reviews_an_own_mr_listed_because_i_assigned_myself() {
        let (_d, ctx) = requested_ctx(&["work:9!8"]);
        let conn = Conn::new(|m, p, _| {
            if p.ends_with("/merge_requests/8") {
                return Ok(json!({"sha": "h8", "diff_refs": mr()["diff_refs"]}));
            }
            d_handler(m, p, None)
        });
        let items = plugin_with(conn).discover(&ctx).unwrap();
        assert_eq!(
            items.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(),
            ["mr:work:9!8@h8", "mr:work:9!7@h"]
        );
    }

    #[test]
    fn review_now_reviews_an_own_github_pull_request() {
        let conn = Arc::new(Conn {
            account: Account::new("gh", "github").with_setting("api_url", "https://api.github.com"),
            calls: Mutex::new(vec![]),
            handler: Box::new(|m, p, b| match (m, p) {
                ("GET", "/repos/o/r/pulls/2") => Ok(gh_pr(2, "me")),
                ("GET", p) if p.starts_with("/repos/o/r/pulls/2/files") => Ok(json!([
                    {"filename": "app/b.rb", "status": "modified", "patch": "@@ -1 +1,2 @@\n a\n+b\n"}
                ])),
                _ => gh_handler(m, p, b),
            }),
        });
        let plain = gh_plugin(conn.clone()).discover(&c()).unwrap();
        assert_eq!(
            plain.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(),
            ["mr:gh:o/r!1@h1"]
        );
        let (_d, ctx) = requested_ctx(&["gh:o/r!2"]);
        let items = gh_plugin(conn).discover(&ctx).unwrap();
        assert_eq!(
            items.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(),
            ["mr:gh:o/r!2@h2", "mr:gh:o/r!1@h1"]
        );
    }

    #[test]
    fn discover_isolates_accounts_and_mrs() {
        struct Multi;
        impl ConnectorSource for Multi {
            fn accounts_with_capability(&self, _c: &str) -> Vec<Account> {
                vec![
                    Account::new("bad", "gitlab"),
                    Account::new("gh", "github"),
                    Account::new("work", "gitlab"),
                ]
            }
            fn load(&self, id: &str) -> Result<Box<dyn Connector>, LoadFailure> {
                let conn = match id {
                    "bad" => Conn::new(|_, _, _| {
                        Err(ConnectorError::Other {
                            class: "RuntimeError".into(),
                            detail: "secret https://x/token".into(),
                        })
                    }),
                    "gh" => gh_conn(),
                    _ => Conn::new(|m, p, _| d_handler(m, p, None)),
                };
                Ok(Box::new(Shared(conn)))
            }
        }
        let logs: Arc<Mutex<Vec<String>>> = Default::default();
        let ctx = ctx(json!({}), false, logs.clone());
        let items = MrReview::new(Arc::new(Multi)).discover(&ctx).unwrap();
        assert_eq!(
            items.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(),
            ["mr:gh:o/r!1@h1", "mr:work:9!7@h"]
        );
        let logs = logs.lock().unwrap();
        assert!(
            !logs.is_empty()
                && logs
                    .iter()
                    .all(|l| !l.contains("secret") && !l.contains("token"))
        );
    }

    // ---- GitHub accounts ------------------------------------------------------

    fn gh_hit(n: u64, author: &str, draft: bool) -> Value {
        json!({"number": n, "title": format!("PR {n}"), "user": {"login": author},
               "html_url": format!("https://github.com/o/r/pull/{n}"), "draft": draft,
               "repository_url": "https://api.github.com/repos/o/r", "state": "open",
               "pull_request": {}, "created_at": format!("2026-10-0{n}T00:00:00Z")})
    }

    fn gh_pr(n: u64, author: &str) -> Value {
        json!({"number": n, "title": format!("PR {n}"), "body": "why", "user": {"login": author},
               "html_url": format!("https://github.com/o/r/pull/{n}"), "draft": false, "state": "open",
               "head": {"ref": "feat", "sha": format!("h{n}")},
               "base": {"ref": "main", "repo": {"full_name": "o/r"}}})
    }

    /// A fake GitHub API: #1 by `x` assigned to and review-requested from
    /// `me`, #2 by `me`, #3 a draft by `x`.
    fn gh_handler(m: &str, p: &str, _b: Option<&Value>) -> Result<Value, ConnectorError> {
        let search = p.starts_with("/search/issues");
        match (m, p) {
            ("GET", "/user") => Ok(json!({"login": "me"})),
            ("GET", p) if search && p.contains("author%3Ame") => {
                Ok(json!({"items": [gh_hit(2, "me", false)]}))
            }
            ("GET", p) if search && p.contains("assignee%3Ame") => {
                Ok(json!({"items": [gh_hit(1, "x", false), gh_hit(3, "x", true)]}))
            }
            ("GET", _) if search => Ok(json!({"items": [gh_hit(1, "x", false)]})),
            ("GET", "/repos/o/r/pulls/1") => Ok(gh_pr(1, "x")),
            ("GET", p) if p.starts_with("/repos/o/r/pulls/1/files") => Ok(json!([
                {"filename": "app/a.rb", "status": "modified",
                 "patch": "@@ -1,2 +1,3 @@\n a\n+b = eval(params[:x])\n c\n"},
                {"filename": "app/new.rb", "previous_filename": "app/old.rb", "status": "renamed", "patch": ""}
            ])),
            ("GET", p) if p.starts_with("/repos/o/r/pulls/1/reviews") => Ok(json!([])),
            ("POST", "/repos/o/r/pulls/1/reviews") => Ok(json!({"id": 5})),
            _ => Err(ConnectorError::Other {
                class: "NotFound".into(),
                detail: p.into(),
            }),
        }
    }

    fn gh_conn() -> Arc<Conn> {
        Arc::new(Conn {
            account: Account::new("gh", "github").with_setting("api_url", "https://api.github.com"),
            calls: Mutex::new(vec![]),
            handler: Box::new(gh_handler),
        })
    }

    fn gh_plugin(conn: Arc<Conn>) -> MrReview {
        MrReview::new(Arc::new(Source {
            accounts: vec![Account::new("gh", "github")],
            conn,
        }))
    }

    #[test]
    fn github_pull_requests_are_listed_with_their_roles() {
        let accounts = list_my_mrs(&Source {
            accounts: vec![Account::new("gh", "github")],
            conn: gh_conn(),
        });
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].error, None);
        let mrs = &accounts[0].mrs;
        let by_iid = |n: &str| mrs.iter().find(|m| m.iid == n).unwrap();
        let one = by_iid("1");
        assert_eq!(
            (one.assignee, one.reviewer, one.authored),
            (true, true, false)
        );
        assert_eq!(one.reference, "o/r#1");
        assert_eq!(one.project_id, "o/r");
        assert_eq!(one.web_url, "https://github.com/o/r/pull/1");
        assert!(one.reviewable());
        assert!(by_iid("2").authored);
        assert!(by_iid("3").draft);
    }

    #[test]
    fn discover_reviews_assigned_github_pull_requests_but_not_own_or_drafts() {
        let items = gh_plugin(gh_conn()).discover(&c()).unwrap();
        assert_eq!(
            items.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(),
            ["mr:gh:o/r!1@h1"]
        );
        let p = &items[0].payload;
        assert_eq!(p["provider"], "github");
        assert_eq!(p["diff_refs"]["head_sha"], "h1");
        assert_eq!(p["changed_paths"], json!(["app/a.rb", "app/new.rb"]));
        assert_eq!(p["old_paths"], json!({"app/new.rb": "app/old.rb"}));
        assert!(p["diff"].as_str().unwrap().contains("eval(params[:x])"));
        assert_eq!(p["web_url"], "https://github.com/o/r/pull/1");
    }

    #[test]
    fn a_github_review_is_one_pending_review_with_line_comments() {
        let conn = gh_conn();
        let plugin = gh_plugin(conn.clone());
        let item = plugin.discover(&c()).unwrap().remove(0);
        let answer = json!({"summary": "Risky.", "verdict": "request_changes",
                            "findings": [finding("app/a.rb", 2, "major", "eval of user input")]});
        let out = plugin.after_item(&item, &answer, &c()).unwrap();
        assert_eq!(out.status, Status::Done);
        let posts = conn.posts();
        assert_eq!(posts.len(), 1, "{posts:?}");
        let review = &posts[0];
        assert_eq!(review["commit_id"], "h1");
        assert!(review.get("event").is_none(), "never submitted: {review}");
        assert_eq!(review["comments"][0]["path"], "app/a.rb");
        assert_eq!(review["comments"][0]["line"], 2);
        assert!(review["comments"][0]["body"]
            .as_str()
            .unwrap()
            .contains("eval of user input"));
        let body = review["body"].as_str().unwrap();
        assert!(body.contains("Risky."), "{body}");
        assert!(body.trim_end().ends_with(SIGNATURE.trim()), "{body}");
    }

    #[test]
    fn definition_and_template() {
        let d = LoopDefinition::from_yaml(&repo().join("loops/mr-review/loop.yaml")).unwrap();
        assert!(d.actions.iter().any(|a| a == "create_draft_review_note"));
        assert!(crate::policy::PolicyEngine::new()
            .validate_definition(&d.actions, &d.human_gates)
            .is_empty());
        let tpl: Value = serde_json::from_str(
            &std::fs::read_to_string(repo().join("config/loops.json.template")).unwrap(),
        )
        .unwrap();
        let e = tpl
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["name"] == "mr-review-loop")
            .unwrap();
        assert_eq!(e["requires"], json!(["merge_requests"]));
        assert_eq!(e["routes_notifications"], true);
        assert_eq!(
            e["schedule"],
            json!({"frequency": "hourly", "interval_hours": 2})
        );
        assert_eq!(e["entry_point"], "bin.loop_plugins.mr_review");
        assert_eq!(e["enabled"], false);
        let prompt = std::fs::read_to_string(repo().join("loops/mr-review/prompt.md")).unwrap();
        assert!(prompt.contains("untrusted") && prompt.contains("{{item_json}}"));
        for key in MrReview::new(Arc::new(Source {
            accounts: vec![],
            conn: ok_conn(),
        }))
        .output_keys()
        {
            assert!(prompt.contains(&format!("\"{key}\"")), "{key}");
        }
        for (area, _) in crate::review::taxonomy::AREAS {
            assert!(prompt.contains(area), "{area}");
        }
    }

    #[test]
    fn foreign_draft_quoting_signature_midtext_not_deleted() {
        let quoted = "I disagree with \u{201c}_\u{2014} LoopX pre-review_\u{201d} being added here, thoughts?";
        let conn = fake2(
            json!([{"id": 11, "note": "x\n\n_\u{2014} LoopX pre-review_\n"}, {"id": 12, "note": quoted}]),
            None,
            502,
        );
        post_review(
            &Shared(conn.clone()),
            &mr(),
            &json!({"summary": "s", "findings": [f3()[0].clone()]}),
        )
        .unwrap();
        let deletes: Vec<_> = conn
            .calls()
            .into_iter()
            .filter(|c| c.0 == "DELETE")
            .map(|c| c.1)
            .collect();
        assert_eq!(deletes, ["/projects/9/merge_requests/7/draft_notes/11"]);
    }

    fn seen_d() -> Arc<Conn> {
        Conn::new(|m, p, _| {
            if p.starts_with("/merge_requests?") {
                return d_handler(
                    m,
                    p,
                    Some(
                        json!([{"project_id": 9, "iid": 7, "sha": "h", "author": {"id": 2}, "title": "T", "web_url": "u"}]),
                    ),
                );
            }
            d_handler(m, p, None)
        })
    }

    #[test]
    fn discover_skips_an_already_reviewed_sha_before_fetching_anything() {
        let conn = seen_d();
        let plugin = plugin_with(conn.clone()).with_seen(Box::new(|k| k == "mr:work:9!7@h"));
        assert!(plugin.discover(&c()).unwrap().is_empty());
        assert!(!conn
            .calls()
            .iter()
            .any(|c| c.1.contains("/diffs") || c.1.ends_with("/merge_requests/7")));
    }

    #[test]
    fn discover_force_reviews_a_seen_sha_again() {
        let plugin = plugin_with(seen_d()).with_seen(Box::new(|k| k == "mr:work:9!7@h"));
        let ctx = ctx(json!({}), true, Default::default());
        let keys: Vec<_> = plugin
            .discover(&ctx)
            .unwrap()
            .into_iter()
            .map(|i| i.key)
            .collect();
        assert_eq!(keys, ["mr:work:9!7@h"]);
    }

    #[test]
    fn old_drafts_are_found_beyond_the_first_page() {
        let conn = Conn::new(|m, p, _| {
            if m == "GET" {
                let page: u32 = p.split("&page=").nth(1).unwrap().parse().unwrap();
                return Ok(match page {
                    1 => json!((0..100)
                        .map(|n| json!({"id": n, "note": "foreign"}))
                        .collect::<Vec<_>>()),
                    2 => json!([{"id": 500, "note": SIG_NOTE}]),
                    _ => json!([]),
                });
            }
            Ok(json!({}))
        });
        post_review(
            &Shared(conn.clone()),
            &mr(),
            &json!({"summary": "", "findings": []}),
        )
        .unwrap();
        let deletes: Vec<_> = conn
            .calls()
            .into_iter()
            .filter(|c| c.0 == "DELETE")
            .map(|c| c.1)
            .collect();
        assert_eq!(deletes, ["/projects/9/merge_requests/7/draft_notes/500"]);
    }

    #[test]
    fn positions_carry_old_line_for_context_lines_and_old_path_for_renames() {
        let mut payload = mr();
        payload["diff"] = json!("--- a/new.rb\n+++ b/new.rb\n@@ -1,2 +1,3 @@\n a\n+b\n c\n");
        payload["old_paths"] = json!({"new.rb": "old.rb"});
        let conn = ok_conn();
        let findings = json!([
            finding("new.rb", 3, "major", "context"),
            finding("new.rb", 2, "major", "added")
        ]);
        post_review(
            &Shared(conn.clone()),
            &payload,
            &json!({"summary": "", "findings": findings}),
        )
        .unwrap();
        let posts = conn.posts();
        let (context, added) = (&posts[0]["position"], &posts[1]["position"]);
        assert_eq!(
            (&context["old_path"], &context["new_path"]),
            (&json!("old.rb"), &json!("new.rb"))
        );
        assert_eq!(
            (&context["old_line"], &context["new_line"]),
            (&json!(2), &json!(3))
        );
        assert!(added.get("old_line").is_none() && added["new_line"] == 2);
    }

    #[test]
    fn discover_records_old_paths_of_renamed_files() {
        let conn = Conn::new(|m, p, _| {
            if p.contains("/diffs") {
                return Ok(if p.contains("page=1") {
                    json!([{"old_path": "old.rb", "new_path": "new.rb", "diff": "@@ -1 +1 @@\n-a\n+b\n"}])
                } else {
                    json!([])
                });
            }
            d_handler(m, p, None)
        });
        let items = plugin_with(conn).discover(&c()).unwrap();
        assert_eq!(items[0].payload["old_paths"], json!({"new.rb": "old.rb"}));
    }

    #[test]
    fn finding_note_reads_severity_area_title_body_and_fix() {
        let f = json!({"path": "db/m.rb", "line": 3, "severity": "major", "category": "data",
                       "title": "No lock_timeout", "body": "ATTACH can stall traffic.",
                       "suggestion": "Set `lock_timeout` first."});
        assert_eq!(
            finding_note(&f),
            "\u{1f7e0} **Major** \u{b7} Data & migrations \u{2014} No lock_timeout\n\n\
ATTACH can stall traffic.\n\n**Suggested fix:** Set `lock_timeout` first."
        );
    }

    #[test]
    fn summary_note_has_verdict_overview_risk_table_and_findings_index() {
        let answer = json!({
            "summary": "Sound, but ATTACH needs a lock timeout.",
            "verdict": "request_changes",
            "overview": ["Adds a partial index on ml_ratings", "Updates structure.sql"],
            "risks": [{"area": "data", "level": "high", "note": "ATTACH | no timeout\nstalls"}],
            "findings": [{"path": "db/m.rb", "line": 3, "severity": "blocker", "category": "data",
                          "title": "No lock_timeout", "body": "b"}]
        });
        let note = summary_note(&answer).unwrap();
        assert!(
            note.starts_with("### LoopX pre-review \u{2014} \u{26d4} Changes requested\n\n"),
            "{note}"
        );
        assert!(note.contains(
            "**What this MR does**\n- Adds a partial index on ml_ratings\n- Updates structure.sql"
        ));
        assert!(note.contains("| Area | Level | Notes |\n| --- | --- | --- |\n| Data & migrations | \u{1f534} High | ATTACH \\| no timeout stalls |"), "{note}");
        assert!(note.contains(
            "- \u{1f534} **Blocker** \u{b7} Data & migrations \u{2014} `db/m.rb:3` No lock_timeout"
        ));
        assert!(summary_note(&json!({"summary": "", "findings": []})).is_none());
        let quiet = summary_note(
            &json!({"summary": "Fine.", "verdict": "approve", "risks": [], "findings": []}),
        )
        .unwrap();
        assert!(
            quiet.contains("\u{2705} Looks good to merge")
                && quiet.contains("no notable risks found")
        );
    }

    #[test]
    fn after_item_cleans_verdict_overview_risks_and_sorts_findings() {
        let posted = Arc::new(Mutex::new(vec![]));
        let answer = json!({
            "summary": "s", "verdict": "ship it!!",
            "overview": ["a", "", 5, "b", "c", "d", "e"],
            "risks": [
                {"area": "performance", "level": "low", "note": "n1"},
                {"area": "weather", "level": "high", "note": "bad area"},
                {"area": "security", "level": "high", "note": "n2"},
                {"area": "tests", "level": "medium", "note": "  "}
            ],
            "findings": [
                finding("app/a.rb", 2, "minor", "m"),
                {"path": "app/a.rb", "line": 2, "severity": "blocker", "category": "nonsense", "title": "t", "body": "b"}
            ]
        });
        with_poster(posted.clone())
            .after_item(&item(), &answer, &c())
            .unwrap();
        let p = &posted.lock().unwrap()[0];
        assert_eq!(p["verdict"], "comment");
        assert_eq!(p["overview"], json!(["a", "b", "c", "d"]));
        assert_eq!(
            p["risks"],
            json!([{"area": "security", "level": "high", "note": "n2"},
                   {"area": "performance", "level": "low", "note": "n1"}])
        );
        assert_eq!(p["findings"][0]["severity"], "blocker");
        assert_eq!(p["findings"][0]["category"], "correctness");
        assert_eq!(p["findings"][1]["suggestion"], "");
    }

    #[test]
    fn drafts_are_recognised_by_flag_or_title() {
        for mr in [
            json!({"draft": true, "title": "x"}),
            json!({"work_in_progress": true, "title": "x"}),
            json!({"title": "Draft: speed up"}),
            json!({"title": "  [Draft] speed up"}),
            json!({"title": "WIP: speed up"}),
        ] {
            assert!(is_draft(&mr), "{mr}");
        }
        assert!(!is_draft(
            &json!({"draft": false, "title": "Drafting rules for exports"})
        ));
    }

    fn rows_handler(rows: Value) -> Arc<Conn> {
        Conn::new(move |m, p, _| {
            if p.starts_with("/merge_requests?") {
                return Ok(rows.clone());
            }
            d_handler(m, p, None)
        })
    }

    fn cfg_conn(repo_yaml: Option<&'static str>, detail: Value, files: Vec<Value>) -> Arc<Conn> {
        use base64::Engine;
        Conn::new(move |m, p, _| {
            if p.contains("/repository/files/.loopx") {
                assert!(p.contains("ref=b"), "read at the base sha: {p}");
                return match repo_yaml {
                    Some(y) => Ok(json!({"size": y.len(),
                        "content": base64::engine::general_purpose::STANDARD.encode(y)})),
                    None => Err(http_err(Some(404))),
                };
            }
            if p.ends_with("/merge_requests/7") {
                let mut d = detail.clone();
                d["sha"] = json!("h");
                d["diff_refs"] = mr()["diff_refs"].clone();
                return Ok(d);
            }
            if p.contains("/diffs") {
                return Ok(if p.ends_with("&page=1") {
                    json!(files.clone())
                } else {
                    json!([])
                });
            }
            d_handler(m, p, None)
        })
    }

    fn two_files() -> Vec<Value> {
        vec![
            json!({"new_path": "app/a.rb", "diff": "@@ -1 +1,2 @@\n a\n+b\n"}),
            json!({"new_path": "yarn.lock", "diff": "@@ -1 +1,2 @@\n a\n+b\n"}),
            json!({"new_path": "docs/x.md", "diff": "@@ -1 +1,2 @@\n a\n+b\n"}),
        ]
    }

    #[test]
    fn repo_config_filters_paths_and_sets_the_profile() {
        let conn = cfg_conn(
            Some("profile: quiet\npath_filters: ['!docs/**']\n"),
            json!({"title": "T"}),
            two_files(),
        );
        let items = plugin_with(conn).discover(&c()).unwrap();
        let diff = items[0].payload["diff"].as_str().unwrap();
        assert!(diff.contains("+++ b/app/a.rb"));
        assert!(
            !diff.contains("yarn.lock") && !diff.contains("docs/x.md"),
            "{diff}"
        );
        assert_eq!(
            items[0].payload["changed_paths"],
            json!(["app/a.rb", "docs/x.md", "yarn.lock"]),
            "changed_paths stays complete for the gates"
        );
        let review = &items[0].meta["review"];
        assert_eq!(review["min_severity"], "major");
        assert_eq!(
            review["notes"],
            json!(["2 file(s) not reviewed (path filters)", "Profile: quiet"])
        );
    }

    #[test]
    fn auto_review_rules_skip_unless_review_now() {
        let conn = cfg_conn(
            Some("auto_review: {labels: ['!no-review']}\n"),
            json!({"title": "T", "labels": ["no-review"]}),
            diff(),
        );
        assert!(plugin_with(conn.clone()).discover(&c()).unwrap().is_empty());
        assert!(
            !conn.calls().iter().any(|c| c.1.contains("/diffs")),
            "no diff fetched for a skipped MR"
        );
        let d = tempfile::tempdir().unwrap();
        let mut ctx = c();
        ctx.state_dir = Some(d.path().to_path_buf());
        MrPrefs::update(d.path(), |p| {
            p.requested.insert("work:9!7".into());
        })
        .unwrap();
        assert_eq!(
            plugin_with(conn).discover(&ctx).unwrap().len(),
            1,
            "Review now bypasses auto review"
        );
    }

    #[test]
    fn only_filtered_files_means_no_review_and_a_bad_file_is_a_note() {
        let lock_only = vec![json!({"new_path": "yarn.lock", "diff": "@@ -1 +1,2 @@\n a\n+b\n"})];
        assert!(
            plugin_with(cfg_conn(None, json!({"title": "T"}), lock_only))
                .discover(&c())
                .unwrap()
                .is_empty()
        );
        let items = plugin_with(cfg_conn(
            Some("profile: loud\n"),
            json!({"title": "T"}),
            diff(),
        ))
        .discover(&c())
        .unwrap();
        let notes = items[0].meta["review"]["notes"].as_array().unwrap();
        assert!(
            notes[0]
                .as_str()
                .unwrap()
                .starts_with("`.loopx/review.yaml` ignored:"),
            "{notes:?}"
        );
        assert_eq!(items[0].meta["review"]["profile"], "chill");
    }

    #[test]
    fn repo_guidance_read_at_the_base_commit_goes_into_the_payload() {
        use base64::Engine;
        let enc = |t: &str| json!({"size": t.len(), "content": base64::engine::general_purpose::STANDARD.encode(t)});
        let conn = Conn::new(move |m, p, _| {
            if p.contains("/repository/files/") {
                assert!(p.ends_with("ref=b"), "base sha: {p}");
                if p.contains(".loopx%2Freview.yaml") {
                    return Ok(enc("path_instructions:\n  - {path: 'app/**', instructions: 'Never eval params.'}\n"));
                }
                if p.contains("/files/CLAUDE.md") {
                    return Ok(enc("Use Result, never panic."));
                }
                if p.contains("app%2FAGENTS.md") {
                    return Ok(enc("App rules."));
                }
                return Err(http_err(Some(404)));
            }
            d_handler(m, p, None)
        });
        let d = tempfile::tempdir().unwrap();
        let projects = d.path().join("projects.json");
        std::fs::write(
            &projects,
            r#"{"projects": {"web": {"project_id": "9", "custom_instructions": "Mine."}}}"#,
        )
        .unwrap();
        let items = plugin_with(conn)
            .with_projects_path(projects)
            .discover(&c())
            .unwrap();
        let g = items[0].payload["repo_guidance"].as_array().unwrap();
        let sources: Vec<&str> = g.iter().map(|x| x["source"].as_str().unwrap()).collect();
        assert_eq!(
            sources,
            [
                "path_instructions: app/**",
                "app/AGENTS.md",
                "CLAUDE.md",
                "reviewer's project instructions"
            ]
        );
        assert_eq!(
            items[0].meta["review"]["notes"],
            json!(["4 repository guidance source(s) used"])
        );
        let plain = plugin_with(d_conn()).discover(&c()).unwrap();
        assert!(
            plain[0].payload.get("repo_guidance").is_none(),
            "no key without guidance"
        );
    }

    #[test]
    fn personal_projects_json_block_wins_over_the_repo() {
        let d = tempfile::tempdir().unwrap();
        let projects = d.path().join("projects.json");
        std::fs::write(
            &projects,
            r#"{"projects": {"web": {"project_id": "9", "review": {"profile": "assertive"}}}}"#,
        )
        .unwrap();
        let conn = cfg_conn(Some("profile: quiet\n"), json!({"title": "T"}), diff());
        let items = plugin_with(conn)
            .with_projects_path(projects)
            .discover(&c())
            .unwrap();
        assert_eq!(items[0].meta["review"]["profile"], "assertive");
        assert_eq!(items[0].meta["review"]["min_severity"], "nit");
    }

    #[test]
    fn verification_drops_findings_and_says_so_and_fails_open() {
        let findings = json!([
            finding("app/a.rb", 2, "major", "real"),
            finding("app/a.rb", 2, "major", "bogus")
        ]);
        let run = |verifier: VerifyFn, settings: Value| {
            let posted = Arc::new(Mutex::new(vec![]));
            let mut ctx = c();
            ctx.settings = settings;
            with_poster(posted.clone())
                .with_verifier(verifier)
                .after_item(
                    &item(),
                    &json!({"summary": "s", "findings": findings}),
                    &ctx,
                )
                .unwrap();
            let p = posted.lock().unwrap();
            p[0].clone()
        };
        let calls = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = calls.clone();
        let cleaned = run(
            Box::new(move |prompt, model, budget, _| {
                seen.lock().unwrap().push(model.to_string());
                assert!(prompt.contains("bogus") && budget <= 0.25);
                let bogus = review::findings::finding_id("app/a.rb", "correctness", "bogus");
                Ok((
                    json!({"decisions": [{"id": bogus, "decision": "drop"}]}).to_string(),
                    Some(0.01),
                ))
            }),
            json!({}),
        );
        assert_eq!(calls.lock().unwrap().as_slice(), ["sonnet"]);
        let titles: Vec<&str> = cleaned["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["body"].as_str().unwrap())
            .collect();
        assert_eq!(titles, ["real"]);
        assert!(summary_note(&cleaned)
            .unwrap()
            .contains("1 candidate finding(s) dropped on verification"));

        let off = run(
            Box::new(|_, _, _, _| panic!("verification is off")),
            json!({"verify_model": "off"}),
        );
        assert_eq!(off["findings"].as_array().unwrap().len(), 2);
        let failed = run(Box::new(|_, _, _, _| Err("budget".into())), json!({}));
        assert_eq!(failed["findings"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn after_item_uses_the_profile_floor_and_shows_the_scope() {
        let mut it = item();
        it.meta = json!({"review": {"min_severity": "major", "profile": "quiet",
                                    "notes": ["Profile: quiet"]}});
        let findings: Vec<Value> = ["minor", "major", "major", "blocker"]
            .iter()
            .enumerate()
            .map(|(i, s)| finding("app/a.rb", 2, s, &i.to_string()))
            .collect();
        let posted = Arc::new(Mutex::new(vec![]));
        with_poster(posted.clone())
            .after_item(&it, &json!({"summary": "s", "findings": findings}), &c())
            .unwrap();
        let p = posted.lock().unwrap();
        let kept = p[0]["findings"].as_array().unwrap();
        assert_eq!(kept.len(), 3);
        assert!(kept.iter().all(|f| f["severity"] != "minor"));
        assert!(summary_note(&p[0])
            .unwrap()
            .contains("**Review scope:** Profile: quiet"));
    }

    #[test]
    fn discover_asks_for_reviewer_and_assignee_mrs_once_each_and_skips_drafts() {
        let conn = rows_handler(json!([
            {"project_id": 9, "iid": 7, "author": {"id": 2}, "title": "T"},
            {"project_id": 9, "iid": 8, "author": {"id": 2}, "title": "Draft: later", "draft": true}
        ]));
        let items = plugin_with(conn.clone()).discover(&c()).unwrap();
        assert_eq!(
            items.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(),
            ["mr:work:9!7@h"]
        );
        let lists: Vec<String> = conn
            .calls()
            .into_iter()
            .map(|c| c.1)
            .filter(|p| p.starts_with("/merge_requests?"))
            .collect();
        assert!(
            lists[0].contains("reviewer_id=1") && lists[1].contains("assignee_id=1"),
            "{lists:?}"
        );
        assert!(!conn
            .calls()
            .iter()
            .any(|c| c.1.contains("/merge_requests/8")));
    }

    #[test]
    fn discover_drops_a_draft_seen_only_in_the_detail() {
        let conn = Conn::new(|m, p, _| {
            if p.ends_with("/merge_requests/7") {
                return Ok(json!({"sha": "h", "diff_refs": mr()["diff_refs"], "draft": true}));
            }
            d_handler(m, p, None)
        });
        assert!(plugin_with(conn).discover(&c()).unwrap().is_empty());
    }

    #[test]
    fn discover_items_carry_meta_for_the_dashboard() {
        let conn = rows_handler(json!([{
            "project_id": 9, "iid": 7, "title": "Fix login",
            "author": {"id": 2, "name": "Ana Lee", "username": "ana"},
            "created_at": "2026-10-01T09:00:00Z", "references": {"full": "web/app!7"}
        }]));
        let mut items = plugin_with(conn).discover(&c()).unwrap();
        let gates = items[0].meta.as_object_mut().unwrap().remove("gates");
        assert!(gates.is_some_and(|g| g["security"]["passed"] == true));
        let review = items[0].meta.as_object_mut().unwrap().remove("review");
        assert_eq!(
            review,
            Some(json!({"min_severity": "minor", "profile": "chill", "notes": [], "mode": "full"}))
        );
        assert_eq!(
            items[0].meta,
            json!({"label": "Fix login (web/app!7)", "title": "Fix login", "ref": "web/app!7", "author": "Ana Lee",
                   "author_username": "ana", "created_at": "2026-10-01T09:00:00Z"})
        );
        assert!(items[0].payload.get("meta").is_none());
    }

    fn aws_key() -> String {
        format!("AKIA{}", "Z".repeat(16))
    }

    fn key_diff() -> Vec<Value> {
        vec![
            json!({"old_path": "config/app.rb", "new_path": "config/app.rb",
                    "diff": format!("@@ -1,2 +1,3 @@\n a\n+KEY = \"{}\"\n c\n", aws_key())}),
        ]
    }

    fn key_conn() -> Arc<Conn> {
        Conn::new(|m, p, _| {
            if p.contains("/diffs") {
                return Ok(if p.contains("page=1") {
                    json!(key_diff())
                } else {
                    json!([])
                });
            }
            d_handler(m, p, None)
        })
    }

    #[test]
    fn discover_attaches_the_secret_scan_to_meta_not_payload() {
        let items = plugin_with(key_conn()).discover(&c()).unwrap();
        let it = &items[0];
        let security = &it.meta["gates"]["security"];
        assert_eq!(security["passed"], false);
        assert_eq!(
            security["evidence"]["blocking"][0]["rule"],
            "aws_access_key"
        );
        assert_eq!(security["evidence"]["blocking"][0]["path"], "config/app.rb");
        let keys: BTreeSet<&str> = it
            .payload
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            BTreeSet::from([
                "account",
                "project_id",
                "iid",
                "title",
                "description",
                "web_url",
                "diff_refs",
                "diff",
                "truncated",
                "changed_paths",
                "old_paths"
            ])
        );
        assert!(!it.meta.to_string().contains(&aws_key()));
    }

    struct FakeLint;
    impl review::tools::LintRunner for FakeLint {
        fn run(
            &self,
            program: &str,
            args: &[String],
            dir: &Path,
            _t: Duration,
        ) -> crate::dependency_audit::Outcome {
            let file = args.last().unwrap();
            assert!(dir.join(file).is_file(), "the changed file is materialised");
            let stdout = match program {
                "ruff" => {
                    r#"[{"code":"S307","message":"Use of eval","filename":"app/q.py","location":{"row":2}}]"#
                }
                _ => "[]",
            };
            crate::dependency_audit::Outcome::Finished {
                code: Some(1),
                stdout: stdout.into(),
                stderr: String::new(),
            }
        }
        fn installed(&self, program: &str) -> bool {
            program != "semgrep"
        }
    }

    #[test]
    fn linter_hints_reach_the_prompt_and_only_known_ones_stay_on_findings() {
        use base64::Engine;
        let conn = Conn::new(|_m, p, _| {
            if p.contains("/repository/files/app%2Fq.py") {
                assert!(p.ends_with("ref=h"), "head sha: {p}");
                let t = "import os\neval(x)\n";
                return Ok(
                    json!({"size": t.len(), "content": base64::engine::general_purpose::STANDARD.encode(t)}),
                );
            }
            panic!("unexpected {p}")
        });
        let plugin = plugin_with(conn).with_linters(Arc::new(FakeLint));
        let mut it = item();
        it.key = "mr:work:9!7@h".into();
        it.payload["diff_refs"]["head_sha"] = json!("h");
        it.payload["diff"] =
            json!("--- a/app/q.py\n+++ b/app/q.py\n@@ -1,1 +1,2 @@\n import os\n+eval(x)\n");
        it.payload["changed_paths"] = json!(["app/q.py"]);
        let mut ctx = c();
        ctx.repo_root = repo();
        let prompt = plugin.build_prompt(&it, &ctx).unwrap();
        assert!(prompt.contains("\"tool_hints\"") && prompt.contains("S307"));

        let posted = Arc::new(Mutex::new(vec![]));
        let sink = posted.clone();
        let plugin = plugin.with_poster(Box::new(move |_c, _m, a| {
            sink.lock().unwrap().push(a.clone());
            Ok(json!({"drafts": 1, "fallback_general": 0}))
        }));
        let f = json!({"path": "app/q.py", "line": 2, "severity": "major", "category": "security",
                       "title": "eval on input", "body": "b", "hints": ["ruff:S307", "ruff:B001", "eslint:x"]});
        plugin
            .after_item(&it, &json!({"summary": "s", "findings": [f]}), &ctx)
            .unwrap();
        let p = posted.lock().unwrap();
        assert_eq!(p[0]["findings"][0]["hints"], json!(["ruff:S307"]));
        assert!(finding_note(&p[0]["findings"][0]).contains("\u{1f9f0} Tools: ruff `S307`"));
        let summary = summary_note(&p[0]).unwrap();
        assert!(
            summary
                .contains("Linters (hints for the review, 1 used): ruff: 1 hint(s) on added lines"),
            "{summary}"
        );
    }

    #[test]
    fn prompt_is_byte_identical_with_gates() {
        let plugin = plugin_with(key_conn());
        let it = plugin.discover(&c()).unwrap().remove(0);
        assert!(it.meta["gates"].is_object());
        let mut bare = it.clone();
        bare.meta = Value::Null;
        let with = plugin.build_prompt(&it, &c()).unwrap();
        assert_eq!(with, plugin.build_prompt(&bare, &c()).unwrap());
        assert_eq!(
            with,
            loopkit::default_build_prompt("mr-review", &bare, &c()).unwrap()
        );
        assert!(!with.contains("\"gates\""));
    }

    #[test]
    fn hosted_items_carry_the_secret_scan_too() {
        let it = gh_plugin(gh_conn()).discover(&c()).unwrap().remove(0);
        let security = &it.meta["gates"]["security"];
        assert_eq!(security["passed"], true);
        assert_eq!(security["evidence"]["advisory"][0]["rule"], "dynamic_eval");
        assert_eq!(
            security["evidence"]["unscanned"], 0,
            "a pure rename has nothing to scan"
        );
    }

    fn gated_item(changes: &[Value]) -> WorkItem {
        let mut it = item();
        it.meta = json!({"ref": "group/app!7", "title": "t", "gates": {
            "security": mr_gates::gate_meta(&mr_gates::secret_scan(changes, false))}});
        it
    }

    fn keys_diff(n: usize) -> Vec<Value> {
        let mut diff = format!("@@ -0,0 +1,{n} @@\n");
        for _ in 0..n {
            diff.push_str(&format!("+K = \"{}\"\n", aws_key()));
        }
        vec![json!({"old_path": "config/keys.rb", "new_path": "config/keys.rb", "diff": diff})]
    }

    fn run_gated(it: &WorkItem, answer: Value) -> (Outcome, Value) {
        let posted = Arc::new(Mutex::new(vec![]));
        let out = with_poster(posted.clone())
            .after_item(it, &answer, &c())
            .unwrap();
        let cleaned = posted.lock().unwrap()[0].clone();
        (out, cleaned)
    }

    fn checks(cleaned: &Value) -> Vec<String> {
        cleaned["checks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l.as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn blocking_scan_hit_is_an_inline_blocker_draft() {
        let (out, cleaned) = run_gated(
            &gated_item(&key_diff()),
            json!({"summary": "s", "findings": []}),
        );
        let f = &cleaned["findings"][0];
        assert_eq!(
            (
                &f["path"],
                &f["line"],
                &f["severity"],
                &f["category"],
                &f["source"]
            ),
            (
                &json!("config/app.rb"),
                &json!(2),
                &json!("blocker"),
                &json!("security"),
                &json!("secret_scan")
            )
        );
        assert_eq!(
            f["title"],
            "Possible secret: `aws_access_key` (secret scan)"
        );
        let note = finding_note(f);
        assert!(
            note.starts_with("\u{1f534} **Blocker** \u{b7} Security"),
            "{note}"
        );
        assert!(!note.contains(&aws_key()));
        assert!(
            out.summary.ends_with(" \u{b7} checks would block"),
            "{}",
            out.summary
        );
        assert_eq!(out.data["gates"]["security_blocking"], 1);
        assert_eq!(out.data["gates"]["dependency_blocking"], 0);
    }

    #[test]
    fn gate_findings_are_capped_and_counted() {
        let (_, cleaned) = run_gated(
            &gated_item(&keys_diff(8)),
            json!({"summary": "s", "findings": []}),
        );
        let inline = cleaned["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["source"] == "secret_scan")
            .count();
        assert_eq!(inline, MAX_GATE_INLINE);
        assert!(checks(&cleaned)
            .iter()
            .any(|l| l.starts_with("- Security scan: 8 finding(s)")));
        assert!(summary_note(&cleaned).unwrap().contains("8 finding(s)"));
    }

    #[test]
    fn gate_findings_survive_the_users_findings_limit() {
        let d = tempfile::tempdir().unwrap();
        let mut ctx = c();
        ctx.state_dir = Some(d.path().to_path_buf());
        MrPrefs::update(d.path(), |p| p.max_findings = Some(1)).unwrap();
        let ai: Vec<Value> = (0..5)
            .map(|i| finding("app/a.rb", 2, "blocker", &i.to_string()))
            .collect();
        let posted = Arc::new(Mutex::new(vec![]));
        with_poster(posted.clone())
            .after_item(
                &gated_item(&keys_diff(2)),
                &json!({"summary": "s", "findings": ai}),
                &ctx,
            )
            .unwrap();
        let cleaned = posted.lock().unwrap()[0].clone();
        let findings = cleaned["findings"].as_array().unwrap();
        assert_eq!(findings.len(), 2);
        assert_eq!(
            findings
                .iter()
                .filter(|f| f["source"] == "secret_scan")
                .count(),
            2
        );
    }

    #[test]
    fn summary_has_automated_checks_block_and_keeps_model_verdict() {
        let (_, cleaned) = run_gated(
            &gated_item(&key_diff()),
            json!({"summary": "Fine.", "verdict": "approve", "overview": ["Adds a key"], "findings": []}),
        );
        assert_eq!(cleaned["verdict"], "approve");
        let lines = checks(&cleaned);
        assert!(
            lines[0].starts_with("\u{26d4} Would block a LoopX fix: secret scan"),
            "{lines:?}"
        );
        let note = summary_note(&cleaned).unwrap();
        assert!(
            note.starts_with("### LoopX pre-review \u{2014} \u{2705} Looks good to merge"),
            "{note}"
        );
        let block = note.find("**Automated checks** (the same model-free gates LoopX runs on its own fixes; advisory)").unwrap();
        assert!(block > note.find("Fine.").unwrap());
        assert!(block < note.find("**What this MR does**").unwrap());
    }

    #[test]
    fn clean_mr_says_secret_scan_clean() {
        let (out, cleaned) =
            run_gated(&gated_item(&diff()), json!({"summary": "", "findings": []}));
        assert_eq!(checks(&cleaned), ["- Security scan: clean"]);
        assert!(summary_note(&cleaned)
            .unwrap()
            .contains("- Security scan: clean"));
        assert!(!out.summary.contains("checks would block"));
    }

    #[test]
    fn unscanned_files_are_never_called_clean() {
        let mut changes = diff();
        changes.push(json!({"old_path": "logo.png", "new_path": "logo.png", "diff": ""}));
        let mut it = gated_item(&changes);
        it.meta["gates"]["security"]["evidence"]["truncated"] = json!(true);
        let (_, cleaned) = run_gated(&it, json!({"summary": "", "findings": []}));
        assert_eq!(
            checks(&cleaned),
            ["- Security scan: clean (1 file(s) without a text diff not scanned; diff truncated)"]
        );
    }

    #[test]
    fn gate_text_never_starts_a_line_with_a_quick_action() {
        let evil = "a\n/approve.rb";
        let security = json!({"passed": false, "output": "", "evidence": {
            "gate": "security", "advisory": [],
            "blocking": [{"rule": "aws_access_key", "path": evil, "line": 2}]}});
        let findings = gate_findings(&security);
        let mut it = item();
        it.meta = json!({"gates": {"security": security}});
        let (_, cleaned) = run_gated(&it, json!({"summary": "s", "findings": []}));
        assert_eq!(cleaned["findings"][0]["path"], evil);
        let mut notes = vec![finding_note(&findings[0]), summary_note(&cleaned).unwrap()];
        let conn = Conn::new(|m, _, body| {
            if m == "POST" && body.is_some_and(|b| b.get("position").is_some()) {
                return Err(http_err(Some(400)));
            }
            Ok(json!([]))
        });
        post_review(&Shared(conn.clone()), &mr(), &cleaned).unwrap();
        notes.extend(
            conn.posts()
                .iter()
                .map(|b| b["note"].as_str().unwrap().to_string()),
        );
        for n in &notes {
            assert!(!crate::mr_feedback::has_quick_action(n), "{n}");
        }
        let checks_text = gate_checks(
            Some(&security_result(&security)),
            &DependencyCheck::Line(
                "- Dependency audit: 1 advisory(ies): GHSA-1 in x\n/merge @all".into(),
            ),
        )
        .join("\n");
        let rendered = summary_note(
            &json!({"summary": "", "checks": checks_text.lines().collect::<Vec<_>>()}),
        )
        .unwrap();
        assert!(
            !crate::mr_feedback::has_quick_action(&rendered),
            "{rendered}"
        );
        assert!(!rendered.contains("@all"), "{rendered}");
    }

    #[test]
    fn line_start_slash_is_neutralised_in_model_text() {
        let f = json!({"path": "app/a.rb", "line": 2, "severity": "major", "category": "security",
                       "title": "t", "body": "ok\n/merge", "suggestion": "x\n  /approve"});
        let note = finding_note(&f);
        assert!(!crate::mr_feedback::has_quick_action(&note), "{note}");
        assert!(note.contains("ok\n\u{200b}/merge"), "{note}");
        let summary = summary_note(&json!({"summary": "fine\n/close", "findings": []})).unwrap();
        assert!(!crate::mr_feedback::has_quick_action(&summary), "{summary}");
        assert_eq!(defuse("a/b /c"), "a/b /c");
    }

    #[test]
    fn summary_index_flattens_paths() {
        let note = summary_note(&json!({"summary": "s", "findings": [
            {"path": "a\nb`c.rb", "line": 1, "severity": "major", "title": "t", "body": "b"}]}))
        .unwrap();
        assert!(note.contains("`a b'c.rb:1`"), "{note}");
    }

    // ---- dependency audit ----------------------------------------------------

    use crate::dependency_audit::{AuditRunner, Outcome as AuditOutcome, ToolCommand};

    struct FakeAudit {
        out: AuditOutcome,
        calls: Mutex<Vec<(&'static str, PathBuf)>>,
    }

    impl AuditRunner for FakeAudit {
        fn run(&self, cmd: &ToolCommand, dir: &Path) -> AuditOutcome {
            self.calls
                .lock()
                .unwrap()
                .push((cmd.tool, dir.to_path_buf()));
            self.out.clone()
        }
    }

    fn npm_audit(package: &str) -> AuditOutcome {
        let stdout = json!({"vulnerabilities": {package: {"via": [{
            "name": package, "severity": "high", "title": "Prototype pollution\n/merge @all",
            "url": "https://github.com/advisories/GHSA-35jh-r3h4-6jhm"}]}}});
        AuditOutcome::Finished {
            code: Some(1),
            stdout: stdout.to_string(),
            stderr: String::new(),
        }
    }

    fn lock(lodash: &str) -> String {
        crate::mr_gates::tests::npm_lock(lodash)
    }

    /// A GitLab MR whose `web/package-lock.json` upgrades lodash.
    fn lock_conn(files_status: Option<u16>) -> Arc<Conn> {
        use base64::Engine;
        Conn::new(move |m, p, _| {
            if let Some(rest) = p.strip_prefix("/projects/9/repository/files/") {
                if let Some(s) = files_status {
                    return Err(http_err(Some(s)));
                }
                let content = match rest {
                    "web%2Fpackage-lock.json?ref=b" => lock("4.17.20"),
                    "web%2Fpackage-lock.json?ref=h" => lock("4.17.21"),
                    "web%2Fpackage.json?ref=h" => "{\"name\": \"web\"}\n".into(),
                    _ => return Err(http_err(Some(404))),
                };
                return Ok(json!({"size": content.len(), "encoding": "base64",
                    "content": base64::engine::general_purpose::STANDARD.encode(content)}));
            }
            Ok(if m == "GET" {
                json!([])
            } else {
                json!({"id": 1})
            })
        })
    }

    fn lock_item() -> WorkItem {
        let mut it = gated_item(&diff());
        it.payload["changed_paths"] = json!(["app/a.rb", "web/package-lock.json"]);
        it
    }

    fn audited(conn: Arc<Conn>, runner: Arc<dyn AuditRunner>) -> MrReview {
        MrReview::new(Arc::new(Source {
            accounts: vec![Account::new("work", "gitlab")],
            conn,
        }))
        .with_auditor(runner)
    }

    fn summary_posted(conn: &Conn) -> String {
        conn.posts()
            .iter()
            .filter(|b| b.get("position").is_none())
            .map(|b| b["note"].as_str().unwrap().to_string())
            .next_back()
            .unwrap()
    }

    #[test]
    fn high_advisory_on_touched_package_appears_in_checks() {
        let conn = lock_conn(None);
        let runner = Arc::new(FakeAudit {
            out: npm_audit("lodash"),
            calls: Default::default(),
        });
        let out = audited(conn.clone(), runner.clone())
            .after_item(&lock_item(), &json!({"summary": "s", "findings": []}), &c())
            .unwrap();
        assert_eq!(out.status, Status::Done);
        assert_eq!(runner.calls.lock().unwrap()[0].0, "npm");
        let note = summary_posted(&conn);
        assert!(
            note.contains("\u{26d4} Would block a LoopX fix: dependency audit"),
            "{note}"
        );
        assert!(
            note.contains("- Dependency audit: 1 advisory(ies): GHSA-35jh-r3h4-6jhm in lodash"),
            "{note}"
        );
        assert!(!note.contains("@all") && !crate::mr_feedback::has_quick_action(&note));
        assert_eq!(out.data["gates"]["dependency_blocking"], 1);
        assert!(out.summary.ends_with("checks would block"));
        assert!(conn
            .posts()
            .iter()
            .filter(|b| b.get("position").is_some())
            .all(|b| !b["note"].as_str().unwrap().contains("GHSA")));
    }

    #[test]
    fn advisory_on_untouched_package_is_ignored() {
        let conn = lock_conn(None);
        let runner = Arc::new(FakeAudit {
            out: npm_audit("left-pad"),
            calls: Default::default(),
        });
        let out = audited(conn.clone(), runner)
            .after_item(&lock_item(), &json!({"summary": "s", "findings": []}), &c())
            .unwrap();
        let note = summary_posted(&conn);
        assert!(note.contains("- Dependency audit: clean (npm)"), "{note}");
        assert!(!note.contains("Would block"), "{note}");
        assert_eq!(out.data["gates"]["dependency_blocking"], 0);
    }

    #[test]
    fn missing_audit_tool_still_posts_the_review() {
        let conn = lock_conn(None);
        let runner = Arc::new(FakeAudit {
            out: AuditOutcome::Missing,
            calls: Default::default(),
        });
        let out = audited(conn.clone(), runner)
            .after_item(&lock_item(), &json!({"summary": "s", "findings": []}), &c())
            .unwrap();
        assert_eq!(out.status, Status::Done);
        let note = summary_posted(&conn);
        assert!(note.contains("not installed"), "{note}");
        assert!(note.starts_with("### LoopX pre-review"));
    }

    #[test]
    fn audit_time_budget_skips_later_mrs() {
        let conn = lock_conn(None);
        let plugin = audited(conn.clone(), Arc::new(NoTools));
        *plugin.audit_spent.lock().unwrap() = AUDIT_RUN_BUDGET;
        plugin
            .after_item(&lock_item(), &json!({"summary": "s", "findings": []}), &c())
            .unwrap();
        let note = summary_posted(&conn);
        assert!(
            note.contains("- Dependency audit skipped: this run's audit time is used up"),
            "{note}"
        );
        assert!(!conn
            .calls()
            .iter()
            .any(|c| c.1.contains("/repository/files/")));
        plugin.discover(&c()).unwrap();
        assert_eq!(*plugin.audit_spent.lock().unwrap(), Duration::ZERO);
    }

    #[test]
    fn audit_time_is_added_to_the_run_budget() {
        let conn = lock_conn(None);
        let runner = Arc::new(FakeAudit {
            out: npm_audit("left-pad"),
            calls: Default::default(),
        });
        let plugin = audited(conn, runner);
        *plugin.audit_spent.lock().unwrap() = Duration::from_secs(10);
        plugin
            .after_item(&lock_item(), &json!({"summary": "s", "findings": []}), &c())
            .unwrap();
        assert!(*plugin.audit_spent.lock().unwrap() > Duration::from_secs(10));
    }

    #[test]
    fn files_api_error_is_a_could_not_run_line() {
        let conn = lock_conn(Some(500));
        let out = audited(conn.clone(), Arc::new(NoTools))
            .after_item(&lock_item(), &json!({"summary": "s", "findings": []}), &c())
            .unwrap();
        assert_eq!(out.status, Status::Done);
        let note = summary_posted(&conn);
        assert!(
            note.contains(
                "- Dependency audit: could not run (GitLab answered HTTP 500 when reading the lockfiles)"
            ),
            "{note}"
        );
    }

    #[test]
    fn github_pull_request_gets_no_dependency_audit() {
        let posted = Arc::new(Mutex::new(vec![]));
        let conn = ok_conn();
        let plugin = audited(conn.clone(), Arc::new(NoTools)).with_poster({
            let posted = posted.clone();
            Box::new(move |_c, _m, a| {
                posted.lock().unwrap().push(a.clone());
                Ok(json!({"drafts": 1, "fallback_general": 0}))
            })
        });
        let mut it = lock_item();
        it.payload["provider"] = json!("github");
        plugin
            .after_item(&it, &json!({"summary": "s", "findings": []}), &c())
            .unwrap();
        let cleaned = posted.lock().unwrap()[0].clone();
        assert!(checks(&cleaned)
            .contains(&"- Dependency audit: not run (GitLab only for now)".to_string()));
        assert!(conn.calls().is_empty());
    }

    #[test]
    fn no_lockfile_means_no_dependency_line() {
        let (_, cleaned) = run_gated(
            &gated_item(&diff()),
            json!({"summary": "s", "findings": []}),
        );
        assert!(!checks(&cleaned).iter().any(|l| l.contains("Dependency")));
    }

    #[test]
    fn no_test_runs_a_real_audit_tool() {
        let result = std::panic::catch_unwind(|| {
            NoTools.run(
                &crate::dependency_audit::tool_command(
                    crate::dependency_audit::Ecosystem::Npm,
                    Path::new("package-lock.json"),
                )
                .unwrap(),
                Path::new("."),
            )
        });
        assert!(result.is_err());
        assert!(plugin_with(ok_conn()).auditor.is_some());
    }

    // ---- gates event and digest ------------------------------------------------

    fn gate_events(ctx: &LoopContext) -> Vec<Value> {
        crate::events::iter_events(ctx.events_dir.as_deref(), None, None)
            .into_iter()
            .filter(|e| e["event_type"] == "mr_review.gates_completed")
            .collect()
    }

    #[test]
    fn a_posted_review_emits_each_findings_severity_and_category_only() {
        let (_events, ctx) = ev_ctx();
        let posted = Arc::new(Mutex::new(vec![]));
        with_poster(posted)
            .after_item(
                &gated_item(&key_diff()),
                &json!({"summary": "s", "verdict": "comment", "findings": [
                    {"path": "config/app.rb", "line": 2, "severity": "major", "category": "security",
                     "title": "Hard-coded key", "body": "secret text"}]}),
                &ctx,
            )
            .unwrap();
        let evs: Vec<Value> = crate::events::iter_events(ctx.events_dir.as_deref(), None, None)
            .into_iter()
            .filter(|e| e["event_type"] == review::stats::REVIEWED_EVENT)
            .collect();
        assert_eq!(evs.len(), 1, "{evs:?}");
        assert_eq!(evs[0]["project"], "group/app");
        assert_eq!(
            evs[0]["data"],
            json!({"findings": [{"severity": "blocker", "category": "security"}]}),
            "the key gate raises the finding; the event records what was posted"
        );
    }

    #[test]
    fn gates_event_is_emitted_once_per_reviewed_sha() {
        let (_events, ctx) = ev_ctx();
        let posted = Arc::new(Mutex::new(vec![]));
        with_poster(posted)
            .after_item(
                &gated_item(&key_diff()),
                &json!({"summary": "s", "findings": []}),
                &ctx,
            )
            .unwrap();
        let evs = gate_events(&ctx);
        assert_eq!(evs.len(), 1, "{evs:?}");
        let ev = &evs[0];
        assert_eq!(ev["project"], "group/app");
        assert_eq!(ev["issue_iid"], Value::Null);
        assert_eq!(ev["run_id"], "r");
        assert_eq!(
            ev["data"],
            json!({"source": "human_mr", "mr": "group/app!7", "iid": 7, "head_sha": "h", "posted": true,
                   "security": {"observed_passed": false, "blocking_rules": ["aws_access_key"],
                                "advisory": 0, "unscanned": 0},
                   "dependency": {"ran": false, "observed_passed": null, "error": false, "blocking_ids": []}})
        );
    }

    #[test]
    fn gates_event_carries_no_paths_or_text() {
        let (_events, ctx) = ev_ctx();
        let conn = lock_conn(None);
        let runner = Arc::new(FakeAudit {
            out: npm_audit("lodash"),
            calls: Default::default(),
        });
        let mut it = lock_item();
        it.meta["gates"]["security"] =
            mr_gates::gate_meta(&mr_gates::secret_scan(&key_diff(), false));
        audited(conn, runner)
            .after_item(&it, &json!({"summary": "s", "findings": []}), &ctx)
            .unwrap();
        let evs = gate_events(&ctx);
        assert_eq!(evs.len(), 1);
        let text = evs[0].to_string();
        for leak in ["config/app.rb", "package-lock", "Prototype", &aws_key()] {
            assert!(!text.contains(leak), "{leak} in {text}");
        }
        assert_eq!(
            evs[0]["data"]["dependency"],
            json!({"ran": true, "observed_passed": false, "error": false,
                   "blocking_ids": ["GHSA-35jh-r3h4-6jhm"]})
        );
    }

    #[test]
    fn files_api_error_is_recorded_as_a_dependency_error() {
        let (_events, ctx) = ev_ctx();
        audited(lock_conn(Some(500)), Arc::new(NoTools))
            .after_item(&lock_item(), &json!({"summary": "s", "findings": []}), &ctx)
            .unwrap();
        assert_eq!(
            gate_events(&ctx)[0]["data"]["dependency"],
            json!({"ran": false, "observed_passed": null, "error": true, "blocking_ids": []})
        );
    }

    #[test]
    fn read_only_token_still_records_gates_as_not_posted() {
        let (_events, ctx) = ev_ctx();
        let out = plugin_with(fake2(json!([]), Some(1), 403))
            .after_item(
                &gated_item(&key_diff()),
                &json!({"summary": "s", "findings": []}),
                &ctx,
            )
            .unwrap();
        assert_eq!(out.status, Status::Skipped);
        let evs = gate_events(&ctx);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0]["data"]["posted"], false);
        assert_eq!(evs[0]["data"]["security"]["observed_passed"], false);
    }

    #[test]
    fn digest_mentions_checks_that_would_block() {
        let p = plugin_with(ok_conn());
        let o = |gates: Value| {
            Outcome::new("k", Status::Done, "x")
                .with_url("https://gl/mr/1")
                .with_data(json!({"title": "T", "drafts": 2, "blockers": 1, "gates": gates}))
        };
        let blocking = o(json!({"security_blocking": 1, "dependency_blocking": 0}));
        let clean = o(json!({"security_blocking": 0, "dependency_blocking": 0}));
        let text = p.digest(&[blocking.clone(), clean.clone()], &c()).unwrap();
        assert!(
            text.starts_with("MR pre-review: 2 MRs, 4 draft notes (2 blockers, 1 with checks that would block). Open each MR"),
            "{text}"
        );
        let text = p.digest(&[clean], &c()).unwrap();
        assert!(
            text.starts_with("MR pre-review: 1 MRs, 2 draft notes (1 blockers). Open"),
            "{text}"
        );
    }

    fn ctx_in(dir: &Path) -> LoopContext {
        let mut ctx = c();
        ctx.state_dir = Some(dir.to_path_buf());
        ctx
    }

    #[test]
    fn skipped_mrs_are_left_alone_and_requested_ones_jump_the_queue_once() {
        let d = tempfile::tempdir().unwrap();
        let rows = json!([
            {"project_id": 9, "iid": 6, "sha": "h", "author": {"id": 2}, "title": "A"},
            {"project_id": 9, "iid": 7, "sha": "h", "author": {"id": 2}, "title": "B"}
        ]);
        let conn = Conn::new(move |m, p, _| {
            if p.starts_with("/merge_requests?") {
                return Ok(rows.clone());
            }
            if p.ends_with("/merge_requests/6") {
                return Ok(json!({"sha": "h", "diff_refs": mr()["diff_refs"]}));
            }
            d_handler(m, p, None)
        });
        MrPrefs::update(d.path(), |p| {
            p.skip.insert("work:9!6".into());
        })
        .unwrap();
        // Both already reviewed: nothing to do.
        let seen = || -> SeenFn { Box::new(|_k| true) };
        let plugin = plugin_with(conn.clone()).with_seen(seen());
        assert!(plugin.discover(&ctx_in(d.path())).unwrap().is_empty());
        // "Review now" on both: the skipped one too, forced, and only once.
        MrPrefs::update(d.path(), |p| {
            p.requested.insert("work:9!7".into());
            p.requested.insert("work:9!6".into());
        })
        .unwrap();
        let items = plugin.discover(&ctx_in(d.path())).unwrap();
        assert_eq!(
            items
                .iter()
                .map(|i| (i.key.as_str(), i.force))
                .collect::<Vec<_>>(),
            [("mr:work:9!6@h", true), ("mr:work:9!7@h", true)]
        );
        let prefs = MrPrefs::load(d.path());
        assert!(prefs.requested.is_empty() && prefs.skip.contains("work:9!6"));
        assert!(plugin.discover(&ctx_in(d.path())).unwrap().is_empty());
    }

    fn archive_handler(rows: Value) -> Arc<Conn> {
        Conn::new(move |m, p, _| match p {
            "/projects/3" => Ok(json!({"id": 3, "archived": true})),
            "/projects/4" => {
                Ok(json!({"id": 4, "archived": false, "marked_for_deletion_at": "2026-10-01"}))
            }
            "/projects/5" => Err(http_err(Some(500))),
            _ if p.starts_with("/merge_requests?") => Ok(rows.clone()),
            _ => d_handler(m, p, None),
        })
    }

    #[test]
    fn discover_skips_mrs_in_archived_or_deleted_projects() {
        let conn = archive_handler(json!([
            {"project_id": 3, "iid": 1, "author": {"id": 2}, "title": "archived"},
            {"project_id": 4, "iid": 2, "author": {"id": 2}, "title": "being deleted"},
            {"project_id": 9, "iid": 7, "author": {"id": 2}, "title": "T"}
        ]));
        let items = plugin_with(conn.clone()).discover(&c()).unwrap();
        assert_eq!(
            items.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(),
            ["mr:work:9!7@h"]
        );
        let calls: Vec<String> = conn.calls().into_iter().map(|c| c.1).collect();
        assert!(!calls
            .iter()
            .any(|p| p.contains("/projects/3/") || p.contains("/projects/4/")));
        // One lookup per project, however many roles listed its MRs.
        assert_eq!(calls.iter().filter(|p| *p == "/projects/9").count(), 1);
        assert!(calls
            .iter()
            .filter(|p| p.starts_with("/merge_requests?"))
            .all(|p| p.contains("non_archived=true")));
    }

    #[test]
    fn list_my_mrs_hides_archived_projects_and_keeps_unknown_ones() {
        let conn = archive_handler(json!([
            {"project_id": 3, "iid": 1, "title": "archived", "author": {"id": 2}},
            {"project_id": 5, "iid": 2, "title": "lookup failed", "author": {"id": 2}},
            {"project_id": 9, "iid": 3, "title": "active", "author": {"id": 2}}
        ]));
        let out = list_my_mrs(&Source {
            accounts: vec![Account::new("work", "gitlab")],
            conn,
        });
        assert!(out[0].error.is_none());
        let mut iids: Vec<&str> = out[0].mrs.iter().map(|m| m.iid.as_str()).collect();
        iids.sort();
        assert_eq!(iids, ["2", "3"]);
    }

    #[test]
    fn failed_mrs_round_trip_with_their_reason() {
        let d = tempfile::tempdir().unwrap();
        MrPrefs::update(d.path(), |p| {
            p.failed.insert("a:1!2".into(), "HTTPError".into());
        })
        .unwrap();
        assert_eq!(
            MrPrefs::load(d.path())
                .failed
                .get("a:1!2")
                .map(String::as_str),
            Some("HTTPError")
        );
    }

    #[test]
    fn a_failed_mr_is_skipped_on_every_commit_until_review_now() {
        let d = tempfile::tempdir().unwrap();
        MrPrefs::update(d.path(), |p| {
            p.failed.insert("work:9!7".into(), "boom".into());
        })
        .unwrap();
        // A new head SHA does not bring it back.
        let conn = rows_handler(json!([
            {"project_id": 9, "iid": 7, "sha": "new", "author": {"id": 2}, "title": "T"}
        ]));
        let plugin = plugin_with(conn.clone());
        assert!(plugin.discover(&ctx_in(d.path())).unwrap().is_empty());
        assert!(!conn
            .calls()
            .iter()
            .any(|c| c.1.contains("/merge_requests/7")));
        // "Review now" is the way to continue: it is tried once more.
        MrPrefs::update(d.path(), |p| {
            p.requested.insert("work:9!7".into());
        })
        .unwrap();
        let items = plugin.discover(&ctx_in(d.path())).unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0].force);
    }

    #[test]
    fn an_mr_that_fails_to_load_is_remembered_as_failed() {
        let d = tempfile::tempdir().unwrap();
        let conn = Conn::new(|m, p, _| {
            if p.ends_with("/merge_requests/7") {
                return Err(http_err(Some(500)));
            }
            d_handler(m, p, None)
        });
        assert!(plugin_with(conn)
            .discover(&ctx_in(d.path()))
            .unwrap()
            .is_empty());
        let failed = MrPrefs::load(d.path()).failed;
        assert!(failed.contains_key("work:9!7"), "{failed:?}");
    }

    #[test]
    fn digest_remembers_failed_reviews_and_forgets_ones_that_now_work() {
        let d = tempfile::tempdir().unwrap();
        MrPrefs::update(d.path(), |p| {
            p.failed.insert("work:9!6".into(), "old".into());
        })
        .unwrap();
        let outcomes = [
            Outcome::new("mr:work:9!7@h", Status::Failed, "model timed out"),
            Outcome::new("mr:work:9!6@h2", Status::Done, "ok"),
        ];
        plugin_with(ok_conn()).digest(&outcomes, &ctx_in(d.path()));
        let failed = MrPrefs::load(d.path()).failed;
        assert_eq!(
            failed.get("work:9!7").map(String::as_str),
            Some("model timed out")
        );
        assert!(!failed.contains_key("work:9!6"));
    }

    #[test]
    fn prefs_round_trip_and_tolerate_a_broken_file() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(MrPrefs::load(d.path()), MrPrefs::default());
        MrPrefs::update(d.path(), |p| {
            p.skip.insert("a:1!2".into());
        })
        .unwrap();
        assert!(MrPrefs::load(d.path()).skip.contains("a:1!2"));
        std::fs::write(MrPrefs::path(d.path()), "{nope").unwrap();
        assert_eq!(MrPrefs::load(d.path()), MrPrefs::default());
    }

    #[test]
    fn list_my_mrs_merges_roles_and_sorts_newest_first() {
        let conn = Conn::new(|_, p, _| {
            if p == "/user" {
                return Ok(json!({"id": 1}));
            }
            let mine = json!({"project_id": 9, "iid": 1, "title": "Mine", "author": {"id": 1, "name": "Me"},
                              "created_at": "2026-10-03T00:00:00Z", "references": {"full": "g/p!1"}});
            let theirs = json!({"project_id": 9, "iid": 2, "title": "Draft: theirs", "sha": "s2",
                                "author": {"id": 2, "name": "Ana", "username": "ana"},
                                "created_at": "2026-10-05T00:00:00Z", "web_url": "https://gl/2"});
            Ok(if p.contains("author_id=1") {
                json!([mine])
            } else if p.contains("assignee_id=1") {
                json!([theirs, mine])
            } else {
                json!([theirs])
            })
        });
        let out = list_my_mrs(&Source {
            accounts: vec![Account::new("work", "gitlab")],
            conn,
        });
        assert_eq!(out.len(), 1);
        assert!(out[0].error.is_none());
        let mrs = &out[0].mrs;
        assert_eq!(
            mrs.iter().map(|m| m.iid.as_str()).collect::<Vec<_>>(),
            ["2", "1"]
        );
        let (theirs, mine) = (&mrs[0], &mrs[1]);
        assert!(theirs.assignee && theirs.reviewer && !theirs.authored && theirs.draft);
        assert_eq!(
            (theirs.reference.as_str(), theirs.author.as_str()),
            ("!2", "Ana")
        );
        assert!(mine.authored && mine.assignee && !mine.reviewable());
        assert_eq!(mine.reference, "g/p!1");
    }

    #[test]
    fn my_mr_carries_source_branch_and_project_from_the_listing() {
        let conn = Conn::new(|_, p, _| {
            if p == "/user" {
                return Ok(json!({"id": 1}));
            }
            Ok(if p.contains("author_id=1") {
                json!([{"project_id": 9, "iid": 1, "title": "Mine", "author": {"id": 1},
                        "source_branch": "feat/x", "source_project_id": 12}])
            } else {
                json!([])
            })
        });
        let out = list_my_mrs(&Source {
            accounts: vec![Account::new("work", "gitlab")],
            conn,
        });
        let mr = &out[0].mrs[0];
        assert_eq!(mr.source_branch, "feat/x");
        assert_eq!(mr.source_project_id, "12");
        assert_eq!(mr.project_id, "9");
    }

    #[test]
    fn list_my_mrs_reports_a_failing_account_without_secrets() {
        let conn = Conn::new(|_, _, _| {
            Err(ConnectorError::Other {
                class: "RuntimeError".into(),
                detail: "https://x/token".into(),
            })
        });
        let out = list_my_mrs(&Source {
            accounts: vec![Account::new("work", "gitlab")],
            conn,
        });
        assert_eq!(out[0].error.as_deref(), Some("RuntimeError"));
    }

    #[test]
    fn review_state_covers_each_case() {
        let mr = MyMr {
            account: "w".into(),
            project_id: "9".into(),
            iid: "7".into(),
            sha: "h".into(),
            reviewer: true,
            ..MyMr::default()
        };
        let none = MrPrefs::default();
        let never = |_: &str| false;
        assert_eq!(review_state(&mr, &none, never), ReviewState::Pending);
        assert_eq!(
            review_state(&mr, &none, |k| k == "mr:w:9!7@h"),
            ReviewState::Reviewed
        );
        let mut prefs = MrPrefs::default();
        prefs.skip.insert("w:9!7".into());
        assert_eq!(review_state(&mr, &prefs, never), ReviewState::Skipped);
        prefs.requested.insert("w:9!7".into());
        assert_eq!(review_state(&mr, &prefs, never), ReviewState::Requested);
        let mut failed = MrPrefs::default();
        failed.failed.insert("w:9!7".into(), "x".into());
        assert_eq!(review_state(&mr, &failed, never), ReviewState::Failed);
        failed.requested.insert("w:9!7".into());
        assert_eq!(review_state(&mr, &failed, never), ReviewState::Requested);
        let draft = MyMr {
            draft: true,
            ..mr.clone()
        };
        assert_eq!(review_state(&draft, &prefs, never), ReviewState::Draft);
        let own = MyMr {
            authored: true,
            ..mr.clone()
        };
        assert_eq!(review_state(&own, &none, never), ReviewState::Own);
        assert_eq!(review_state(&own, &prefs, never), ReviewState::Requested);
        assert_eq!(review_state(&own, &failed, never), ReviewState::Requested);
        failed.requested.clear();
        assert_eq!(review_state(&own, &failed, never), ReviewState::Failed);
        assert_eq!(
            review_state(&own, &none, |k| k == "mr:w:9!7@h"),
            ReviewState::Reviewed
        );
        let mut skipped = MrPrefs::default();
        skipped.skip.insert("w:9!7".into());
        assert_eq!(
            review_state(&own, &skipped, never),
            ReviewState::Own,
            "never auto-reviewed anyway"
        );
        let own_draft = MyMr {
            draft: true,
            ..own.clone()
        };
        assert_eq!(review_state(&own_draft, &prefs, never), ReviewState::Own);
    }
}
