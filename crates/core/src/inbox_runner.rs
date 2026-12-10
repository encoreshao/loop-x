//! The Inbox Triage loop (`inbox-triage-loop`). Ports
//! `bin/inbox_triage_runner.py`: Rust owns every mail call; the AI gets one
//! tool-less, MCP-less call per inbox ([`crate::agents::sealed`]) and returns
//! JSON decisions. One [`LoopRuntime`] iteration per inbox, failures contained per
//! inbox, exit 0 even when an inbox fails.
//!
//! Runs on any selected AI CLI. Claude gets no tools at all; the others get the
//! most restrictive headless call they offer ([`sealed::sealed_command_for`]) but
//! are still `Unrestricted` in [`ai_cli_safety`] (codex also records the prompt,
//! with the email bodies, under `~/.codex/sessions/`). Each outcome therefore
//! carries [`ai_cli_safety::warning`] for the Inbox Triage page instead of the
//! run being refused.

use crate::agents::sealed::{self, SealedCallFailed, SealedFailKind, SealedHooks};
use crate::ai_cli_safety::{self, CallSite};
use crate::inbox_config::{self, categories_for, string_list};
use crate::inbox_seen;
use crate::inbox_status;
use crate::inbox_triage::{self, Decision, TriageResponseError};
use crate::loop_definition::LoopDefinition;
use crate::loop_runtime::{AgentFailure, AgentFn, AgentSuccess, LoopRuntime};
use crate::loop_serialize::write_result;
use crate::loop_verifiers::build_verifiers;
use crate::loopkit::{self, RunLock};
use crate::mail_auth;
use crate::mail_http::MailError;
use crate::mail_provider::{self, MailMessage, MailProvider, RefreshFn};
use crate::mail_time::isoformat_utc;
use crate::runner_util::{append_unified_log, repo_root, unified_log_path};
use crate::{ai_cli_config, config, content_archive, cost, slack, slack_report};
use chrono::{DateTime, Local, Utc};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const MESSAGE_CAP: usize = 50;
pub const DEFINITION_RELATIVE_PATH: &str = "loops/inbox-triage/loop.yaml";
/// `inbox-triage` instructions: the loopx-flavoured copy, else the original.
const INSTRUCTION_FILES: [&str; 2] = [
    "instructions/loopx/inbox-triage.md",
    "instructions/inbox-triage.md",
];
const REAUTH_FALLBACK: &str = "Sign-in expired - reconnect this inbox";
const DRAFT_CAP: usize = 300;
const BRIEF_CAP: usize = 2000;

// ------------------------------------------------------------------ context

/// Every path a run touches; `new` is the production layout.
#[derive(Debug, Clone)]
pub struct InboxCtx {
    pub repo_root: PathBuf,
    /// The loop-engineering home (custom instructions live here).
    pub home: PathBuf,
    pub events_dir: Option<PathBuf>,
    pub results_dir: Option<PathBuf>,
    pub status_path: PathBuf,
    pub history_dir: PathBuf,
    pub drafts_path: PathBuf,
    /// Every run's email brief, for the Inbox Triage History page.
    pub briefs_path: PathBuf,
    pub lock_path: PathBuf,
    pub state_dir: PathBuf,
    pub config_path: PathBuf,
    pub unified_log: PathBuf,
    pub slack_config: PathBuf,
}

impl InboxCtx {
    pub fn new(repo_root: PathBuf) -> Self {
        let out = inbox_seen::output_dir_for(&repo_root);
        Self {
            home: config::home_dir(),
            events_dir: None,
            results_dir: None,
            status_path: out.join("status.json"),
            history_dir: out.join("history"),
            drafts_path: out.join("drafts.json"),
            briefs_path: out.join("briefs.json"),
            lock_path: out.join("run.lock"),
            state_dir: out.join("state"),
            config_path: inbox_config::default_config_path(),
            unified_log: unified_log_path(&repo_root),
            slack_config: slack::default_config_path(),
            repo_root,
        }
    }

    pub fn definition_path(&self) -> PathBuf {
        self.repo_root.join(DEFINITION_RELATIVE_PATH)
    }
}

// --------------------------------------------------------------------- deps

/// What the AI call returned.
#[derive(Debug, Clone, PartialEq)]
pub struct AiOut {
    pub text: String,
    pub cost_usd: Option<f64>,
}

/// How every inbox error from a failed AI call starts (the dashboard keys on it).
pub const AI_CALL_FAILED: &str = "AI call failed";

/// Why an AI call failed; the Python exception class names are what the
/// status/Slack text shows. The `Timeout`, `Exited` and `NotStarted` payloads
/// are text loopx generated itself (never the CLI's output, which can echo
/// email text) and are shown after the class name.
#[derive(Debug, Clone, PartialEq)]
pub enum AiFail {
    /// `subprocess.TimeoutExpired`
    Timeout(String),
    /// `subprocess.CalledProcessError`
    Exited(String),
    /// `FileNotFoundError`: the CLI could not be started.
    NotStarted(String),
    /// `TriageFailed`; its message can quote the CLI's output, so it is never shown.
    Triage(String),
}

impl AiFail {
    pub fn class_name(&self) -> &'static str {
        match self {
            AiFail::Timeout(_) => "TimeoutExpired",
            AiFail::Exited(_) => "CalledProcessError",
            AiFail::NotStarted(_) => "FileNotFoundError",
            AiFail::Triage(_) => "TriageFailed",
        }
    }

    /// The loopx-generated detail that may be shown and persisted.
    pub fn detail(&self) -> Option<&str> {
        match self {
            AiFail::Timeout(d) | AiFail::Exited(d) | AiFail::NotStarted(d) => Some(d),
            AiFail::Triage(_) => None,
        }
    }
}

pub type TokenFn = Arc<dyn Fn(&Value) -> Result<String, MailError> + Send + Sync>;
pub type ProviderFactory =
    Arc<dyn Fn(&Value, &str, RefreshFn) -> Result<Box<dyn MailProvider>, String> + Send + Sync>;
pub type Invoker = Arc<dyn Fn(&str, Option<f64>) -> Result<AiOut, AiFail> + Send + Sync>;
/// Replaces [`triage_inbox`] wholesale (tests).
pub type TriageFn = Arc<dyn Fn(&Value, &Value, DateTime<Utc>) -> Outcome + Send + Sync>;
pub type SlackPost = Arc<dyn Fn(&str, &str, Option<&Value>) -> Result<(), String> + Send + Sync>;

/// The injection points of a run (tests substitute their own).
#[derive(Clone)]
pub struct Deps {
    pub token_fn: TokenFn,
    pub provider_factory: ProviderFactory,
    pub invoke: Invoker,
    /// The selected AI CLI (`claude` / `codex`).
    pub cli_fn: Arc<dyn Fn() -> String + Send + Sync>,
    pub slack_post: SlackPost,
    /// Composed instructions; `None` reads them from disk per inbox.
    pub instructions: Option<String>,
    /// Per-inbox spend cap (`stop_conditions.max_cost_usd`).
    pub max_cost_usd: Option<f64>,
    /// Replaces the whole per-inbox triage (tests); `None` is the real thing.
    pub triage: Option<TriageFn>,
    /// Takes over a digest that cannot go out now; `None` only reports it.
    pub outbox: Option<crate::outbox::Outbox>,
}

/// `$LOOPX_GMAIL_BASE_URL` / `$LOOPX_GRAPH_BASE_URL` point the providers at a
/// fake server (tests and sandboxes); unset means the real API.
fn provider_base_url(inbox: &Value) -> Option<String> {
    let var = match inbox.get("provider").and_then(Value::as_str) {
        Some("gmail") => "LOOPX_GMAIL_BASE_URL",
        Some("outlook") => "LOOPX_GRAPH_BASE_URL",
        _ => return None,
    };
    std::env::var(var).ok().filter(|v| !v.is_empty())
}

impl Deps {
    /// The production wiring for `ctx`; `timeout_seconds` bounds each AI call.
    pub fn real(ctx: &InboxCtx, timeout_seconds: f64, max_cost_usd: Option<f64>) -> Self {
        let log = ctx.unified_log.clone();
        Self {
            token_fn: Arc::new(mail_auth::get_access_token_default),
            provider_factory: Arc::new(|inbox, token, refresh| {
                mail_provider::get_provider(
                    inbox,
                    token,
                    Some(refresh),
                    provider_base_url(inbox).as_deref(),
                )
            }),
            invoke: Arc::new(move |prompt, cap| {
                invoke_triage_agent(prompt, timeout_seconds, cap, &log)
            }),
            cli_fn: Arc::new(ai_cli_config::selected_cli),
            slack_post: Arc::new(|url, text, blocks| {
                slack::post_message(url, text, blocks).map(|_| ())
            }),
            instructions: None,
            max_cost_usd,
            triage: None,
            outbox: Some(crate::outbox::Outbox::at(&ctx.repo_root)),
        }
    }
}

/// The one AI subprocess boundary. Only exit status, timing and error class are
/// logged: stdout/stderr can echo message content, which must never persist. The
/// call runs in a disposable scratch directory ([`sealed::sealed_call`]).
pub fn invoke_triage_agent(
    prompt: &str,
    timeout_seconds: f64,
    max_budget_usd: Option<f64>,
    unified_log: &Path,
) -> Result<AiOut, AiFail> {
    let cli = ai_cli_config::selected_cli();
    let mut log = |msg: &str| {
        let stamp = Local::now().format("%Y-%m-%d %H:%M:%S");
        append_unified_log(
            &format!("[{stamp}] inbox-triage: {cli} triage call {msg}"),
            unified_log,
        );
    };
    invoke_sealed(
        prompt,
        timeout_seconds,
        max_budget_usd,
        &mut log,
        &SealedHooks::default(),
    )
}

/// [`invoke_triage_agent`] with the sealed call's seams (tests).
pub fn invoke_sealed(
    prompt: &str,
    timeout_seconds: f64,
    max_budget_usd: Option<f64>,
    log: &mut dyn FnMut(&str),
    hooks: &SealedHooks<'_>,
) -> Result<AiOut, AiFail> {
    match sealed::sealed_call(prompt, timeout_seconds, log, max_budget_usd, hooks) {
        Ok(out) => Ok(AiOut {
            text: out.text,
            cost_usd: out.cost_usd,
        }),
        // Only the kinds whose text loopx wrote itself keep it (see SealedFailKind).
        Err(SealedCallFailed(_, SealedFailKind::TimedOut)) => Err(AiFail::Timeout(format!(
            "timed out after {}s",
            crate::agents::fmt_seconds(timeout_seconds)
        ))),
        Err(SealedCallFailed(m, SealedFailKind::Exited)) => Err(AiFail::Exited(m)),
        Err(SealedCallFailed(m, SealedFailKind::NotStarted)) => Err(AiFail::NotStarted(m)),
        Err(SealedCallFailed(m, SealedFailKind::Reply)) => Err(AiFail::Triage(m)),
    }
}

// ----------------------------------------------------------------- outcomes

#[derive(Debug, Clone, PartialEq)]
pub struct UrgentItem {
    pub from: String,
    pub subject: String,
    pub summary: String,
    pub draft_link: Option<String>,
    pub needs_manual_reply: bool,
    pub draft_failed: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub date: String,
    pub thread_id: String,
    pub from: String,
    pub subject: String,
    pub category: String,
    pub reason: String,
    /// What the email says (the AI's brief line); empty when it gave none.
    pub summary: String,
    pub topic: String,
    pub topic_summary: String,
    pub todo: String,
    /// `#12` / `!34` in the brief's text, with their GitLab URLs.
    pub refs: Vec<(String, String)>,
    pub draft_link: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DraftRecord {
    pub from: String,
    pub subject: String,
    pub date: String,
    pub category: String,
    pub body: String,
    pub draft_link: String,
}

/// One inbox's result: `status` is `ok`, `quiet`, `failed` or `needs_reauth`.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub name: String,
    pub label: String,
    pub status: String,
    pub counts: Map<String, Value>,
    pub urgent: Vec<UrgentItem>,
    pub rows: Vec<Row>,
    pub drafts: Vec<DraftRecord>,
    pub overflow: bool,
    pub error: Option<String>,
    pub cost_usd: Option<f64>,
    pub slack_bundle: Option<String>,
    /// `ai_cli_safety::warning` for the AI CLI that triaged this inbox; `None`
    /// when it is fully restricted (Claude). Shown on the Inbox Triage page.
    pub ai_cli_warning: Option<String>,
}

impl Outcome {
    pub fn new(inbox: &Value, status: &str, error: Option<&str>) -> Self {
        let name = inbox
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let label = inbox
            .get("label")
            .and_then(Value::as_str)
            .map_or_else(|| name.clone(), str::to_owned);
        Self {
            name,
            label,
            status: status.into(),
            counts: Map::new(),
            urgent: vec![],
            rows: vec![],
            drafts: vec![],
            overflow: false,
            error: error.map(str::to_owned),
            cost_usd: None,
            slack_bundle: inbox
                .get("slack_bundle")
                .and_then(Value::as_str)
                .map(str::to_owned),
            ai_cli_warning: None,
        }
    }

    fn failed(inbox: &Value, error: impl AsRef<str>) -> Self {
        Self::new(inbox, "failed", Some(error.as_ref()))
    }

    pub fn urgent_value(&self) -> Value {
        Value::Array(
            self.urgent
                .iter()
                .map(|u| {
                    json!({"from": u.from, "subject": u.subject, "draft_link": u.draft_link,
                           "needs_manual_reply": u.needs_manual_reply, "draft_failed": u.draft_failed})
                })
                .collect(),
        )
    }
}

fn status_state(status: &str) -> &'static str {
    match status {
        "ok" | "quiet" => "idle",
        "needs_reauth" => "needs_reauth",
        _ => "failed",
    }
}

// ----------------------------------------------------------------- classify

/// Up to two AI attempts; each is capped at what is left of the inbox's
/// `max_cost_usd` (an attempt with unknown cost is booked at its cap).
pub fn classify(
    prompt: &str,
    messages: &[MailMessage],
    categories: &[Value],
    invoke: &Invoker,
    max_cost_usd: Option<f64>,
) -> Result<(Vec<Decision>, Option<f64>), String> {
    let (mut total_cost, mut last_error, mut spent): (Option<f64>, String, f64) =
        (None, String::new(), 0.0);
    for _ in 0..2 {
        let cap = cost::remaining_budget(max_cost_usd, Some(spent), 0.05);
        let out = match invoke(prompt, cap) {
            Ok(o) => o,
            Err(f) => {
                last_error = match f.detail() {
                    Some(d) => format!("{AI_CALL_FAILED}: {}: {d}", f.class_name()),
                    None => format!("{AI_CALL_FAILED}: {}", f.class_name()),
                };
                spent += cap.unwrap_or(0.0);
                continue;
            }
        };
        spent += out.cost_usd.unwrap_or(cap.unwrap_or(0.0));
        if let Some(c) = out.cost_usd {
            total_cost = Some(total_cost.unwrap_or(0.0) + c);
        }
        match inbox_triage::parse_response(&out.text, messages, categories) {
            Ok(d) => return Ok((d, total_cost)),
            Err(TriageResponseError(m)) => last_error = m,
        }
    }
    Err(last_error)
}

// ------------------------------------------------------------- instructions

/// The built-in instructions plus the user's own, on top of (never in place of)
/// them (`bin/instructions.py`'s `compose`).
pub fn compose_instructions(repo_root: &Path, home: &Path) -> Result<String, String> {
    let path = INSTRUCTION_FILES
        .iter()
        .map(|f| repo_root.join(f))
        .find(|p| p.exists())
        .ok_or_else(|| {
            format!(
                "instructions/inbox-triage.md not found under {}",
                repo_root.display()
            )
        })?;
    let mut text =
        std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let custom: Vec<String> = [
        home.join("instructions.md"),
        home.join("instructions").join("inbox-triage.md"),
        home.join("you").join("you.md"),
    ]
    .iter()
    .filter_map(|p| std::fs::read_to_string(p).ok())
    .map(|t| t.trim().to_string())
    .filter(|t| !t.is_empty())
    .collect();
    if !custom.is_empty() {
        text = format!(
            "{}\n\n## Custom instructions\n\nThe user's own instructions, on top of (never in place of) everything above:\n\n{}\n",
            text.trim_end(),
            custom.join("\n\n")
        );
    }
    Ok(text)
}

// ------------------------------------------------------------------- triage

type Fetched = Result<(Box<dyn MailProvider>, Vec<MailMessage>), Outcome>;

/// What `triage_inbox` needs beyond the injected [`Deps`].
pub struct TriageEnv<'a> {
    pub deps: &'a Deps,
    pub state_dir: &'a Path,
    pub repo_root: &'a Path,
    pub home: &'a Path,
}

fn reauth_text(e: &MailError) -> String {
    let m = e.to_string();
    if m.is_empty() {
        REAUTH_FALLBACK.into()
    } else {
        m
    }
}

fn is_reauth(e: &MailError) -> bool {
    e.is_auth_expired() || matches!(e, MailError::Reauth(_))
}

/// Triage one inbox end to end; never panics, never returns an error: every
/// failure is an [`Outcome`] with `status` `failed` / `needs_reauth`.
pub fn triage_inbox(
    inbox: &Value,
    config: &Value,
    now: DateTime<Utc>,
    env: &TriageEnv<'_>,
) -> Outcome {
    let mut outcome = triage_inbox_inner(inbox, config, now, env);
    outcome.ai_cli_warning =
        ai_cli_safety::warning(&(env.deps.cli_fn)(), CallSite::InboxTriage).map(str::to_owned);
    outcome
}

fn triage_inbox_inner(
    inbox: &Value,
    config: &Value,
    now: DateTime<Utc>,
    env: &TriageEnv<'_>,
) -> Outcome {
    let deps = env.deps;
    let instructions = match &deps.instructions {
        Some(i) => i.clone(),
        None => match compose_instructions(env.repo_root, env.home) {
            Ok(i) => i,
            Err(e) => return Outcome::failed(inbox, e),
        },
    };
    let categories = categories_for(inbox, config);
    let labels: HashMap<String, String> = categories
        .iter()
        .filter_map(|c| {
            Some((
                c.get("key")?.as_str()?.to_string(),
                c.get("label")?.as_str()?.to_string(),
            ))
        })
        .collect();
    let name = inbox
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let account = inbox
        .get("account")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let exclude = string_list(inbox, "exclude_senders");

    let fetched = (|| -> Result<Fetched, MailError> {
        let token = (deps.token_fn)(inbox)?;
        let (token_fn, inbox_for_refresh) = (deps.token_fn.clone(), inbox.clone());
        let refresh: RefreshFn = Box::new(move || token_fn(&inbox_for_refresh));
        let mut provider = match (deps.provider_factory)(inbox, &token, refresh) {
            Ok(p) => p,
            Err(e) => return Ok(Err(Outcome::failed(inbox, e))),
        };
        let address = provider.profile_address()?;
        if address != account.trim().to_lowercase() {
            return Ok(Err(Outcome::failed(
                inbox,
                format!("Signed in as {address}, expected {account}"),
            )));
        }
        let state = inbox_seen::load(name, env.state_dir);
        let seen: HashSet<String> = state.seen.keys().cloned().collect();
        let fetched = provider.fetch_new(
            inbox_seen::since(&state, now),
            &seen,
            &exclude,
            MESSAGE_CAP + 1,
        )?;
        Ok(Ok((provider, fetched)))
    })();
    let (mut provider, fetched) = match fetched {
        Ok(Ok(pair)) => pair,
        Ok(Err(outcome)) => return outcome,
        Err(e) if is_reauth(&e) => {
            return Outcome::new(inbox, "needs_reauth", Some(&reauth_text(&e)))
        }
        Err(e) => return Outcome::failed(inbox, e.to_string()),
    };

    let overflow = fetched.len() > MESSAGE_CAP;
    let messages =
        inbox_triage::filter_excluded(fetched.into_iter().take(MESSAGE_CAP).collect(), &exclude);
    if messages.is_empty() {
        let mut o = Outcome::new(inbox, "quiet", None);
        o.overflow = overflow;
        return o;
    }

    let prompt = inbox_triage::build_prompt(&instructions, inbox, &categories, &messages);
    let (decisions, cost) = match classify(
        &prompt,
        &messages,
        &categories,
        &deps.invoke,
        deps.max_cost_usd,
    ) {
        Ok(r) => r,
        Err(e) => return Outcome::failed(inbox, format!("AI triage failed: {e}")),
    };
    let decisions = inbox_triage::apply_rules(decisions, &messages, inbox);
    let by_id: HashMap<&str, &MailMessage> = messages.iter().map(|m| (m.id.as_str(), m)).collect();
    let label_of = |d: &Decision| labels.get(&d.category).cloned().unwrap_or_default();

    let record = |labelled: &[&MailMessage]| {
        let pairs: Vec<(String, String)> = labelled
            .iter()
            .map(|m| (m.id.clone(), m.date.clone()))
            .collect();
        if let Err(e) = inbox_seen::record(name, &pairs, now, env.state_dir) {
            eprintln!("inbox_triage_runner: recording seen ids for {name} failed: {e}");
        }
    };

    let mut labelled: Vec<&MailMessage> = Vec::new();
    let labelling = (|| -> Result<(), MailError> {
        let mut wanted: Vec<String> = decisions.iter().map(label_of).collect();
        wanted.sort();
        wanted.dedup();
        let label_ids = provider.ensure_labels(&wanted)?;
        for d in &decisions {
            let id = label_ids.get(&label_of(d)).cloned().unwrap_or_default();
            provider.apply_label(&d.id, &id)?;
            labelled.push(by_id[d.id.as_str()]);
        }
        Ok(())
    })();
    if let Err(e) = labelling {
        record(&labelled);
        let mut o = if is_reauth(&e) {
            Outcome::new(inbox, "needs_reauth", Some(&reauth_text(&e)))
        } else {
            Outcome::failed(
                inbox,
                format!(
                    "Labelling stopped after {} of {}: {e}",
                    labelled.len(),
                    decisions.len()
                ),
            )
        };
        o.cost_usd = cost;
        return o;
    }
    record(&labelled);

    let (mut rows, mut urgent, mut drafts) = (Vec::new(), Vec::new(), Vec::new());
    let gitlab_hosts = trusted_gitlab_hosts();
    let run_gitlab = RunGitlab::scan(messages.iter().map(|m| m.body_text.as_str()), &gitlab_hosts);
    let mut gitlab_exists = gitlab_url_checker(crate::gitlab::load_config());
    for d in &decisions {
        let message = by_id[d.id.as_str()];
        let (mut link, mut draft_failed) = (None, false);
        if let Some(body) = &d.draft_body {
            // Any failure, not just the HTTP/auth ones: labels and seen ids are
            // already recorded, so an escape here would throw away the urgent
            // list and never retry the remaining drafts. Only the class name is
            // logged - the message text can quote mail content.
            match provider.create_reply_draft(message, body) {
                Ok(l) => link = Some(l).filter(|l| !l.is_empty()),
                Err(e) => {
                    draft_failed = true;
                    eprintln!(
                        "inbox_triage_runner: draft for one message in {name} failed: {}",
                        e.class_name()
                    );
                }
            }
        }
        if let (Some(l), Some(body)) = (&link, &d.draft_body) {
            drafts.push(DraftRecord {
                from: message.from.clone(),
                subject: message.subject.clone(),
                date: message.date.clone(),
                category: d.category.clone(),
                body: body.clone(),
                draft_link: l.clone(),
            });
        }
        rows.push(Row {
            date: message.date.clone(),
            thread_id: message.thread_id.clone(),
            from: message.from.clone(),
            subject: message.subject.clone(),
            category: d.category.clone(),
            reason: d.reason.clone(),
            summary: d.summary.clone(),
            topic: d.topic.clone(),
            topic_summary: d.topic_summary.clone(),
            todo: d.todo.clone(),
            refs: gitlab_refs(
                &[&message.subject, &d.summary, &d.topic_summary, &d.todo],
                &format!("{}\n{}", message.subject, message.body_text),
                &gitlab_hosts,
                &run_gitlab,
                &mut gitlab_exists,
            ),
            draft_link: link.clone(),
        });
        if d.category == "urgent" {
            urgent.push(UrgentItem {
                from: message.from.clone(),
                subject: message.subject.clone(),
                summary: d.summary.clone(),
                draft_link: link,
                needs_manual_reply: d.needs_manual_reply,
                draft_failed,
            });
        }
    }
    let mut o = Outcome::new(inbox, "ok", None);
    o.counts = inbox_triage::count_by_category(&decisions);
    (o.urgent, o.rows, o.drafts, o.overflow, o.cost_usd) = (urgent, rows, drafts, overflow, cost);
    o
}

// ------------------------------------------------- history, digest, drafts

/// Untrusted text (sender, subject, AI reason, error) -> markdown the dashboard
/// shows literally: every metacharacter it honours is backslash-escaped, `://`
/// is broken up so a bare URL isn't auto-linked, a leading list marker can't
/// start a list, and newlines/control characters become spaces. Links the loop
/// writes itself (draft links) are built outside this.
pub fn md(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| {
            if c.is_control() && (c as u32) < 0x20 || c == '\u{7f}' {
                ' '
            } else {
                c
            }
        })
        .collect();
    let mut escaped = String::with_capacity(cleaned.len());
    for c in cleaned.chars() {
        if "\\`*_[]!|#<>".contains(c) {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    let escaped = escaped.replace("://", "\\://");
    // "- x" / "+ x" -> backslash before the marker.
    let lead = escaped.len() - escaped.trim_start().len();
    let (indent, rest) = escaped.split_at(lead);
    let mut chars = rest.chars();
    let bullet =
        matches!(chars.next(), Some('-' | '+')) && chars.next().is_some_and(char::is_whitespace);
    let escaped = if bullet {
        format!("{indent}\\{rest}")
    } else {
        escaped
    };
    // "12. x" -> backslash before the dot.
    let lead = escaped.len() - escaped.trim_start().len();
    let digits = escaped[lead..]
        .chars()
        .take_while(char::is_ascii_digit)
        .count();
    if digits > 0 && escaped[lead + digits..].starts_with('.') {
        let at = lead + digits;
        return format!("{}\\{}", &escaped[..at], &escaped[at..]);
    }
    escaped
}

/// Slack's own required escaping of `& < >`, so untrusted text can't ping
/// (`<!channel>`) or spoof a link (`<https://evil|Open draft>`).
pub fn slack_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn local_hhmm(now: DateTime<Utc>) -> String {
    now.with_timezone(&Local).format("%H:%M").to_string()
}

pub fn write_history(
    outcome: &Outcome,
    now: DateTime<Utc>,
    history_dir: &Path,
) -> std::io::Result<PathBuf> {
    let date = now.format("%Y-%m-%d").to_string();
    let path = history_dir.join(format!("{date}-{}.md", outcome.name));
    std::fs::create_dir_all(history_dir)?;
    let mut text = String::new();
    if !path.exists() {
        text.push_str(&format!("# {} - {date}\n", outcome.label));
    }
    text.push_str(&format!(
        "\n## Run {} - {}\n",
        local_hhmm(now),
        outcome.status
    ));
    if let Some(e) = outcome.error.as_deref().filter(|e| !e.is_empty()) {
        text.push_str(&format!("\n{}\n", md(e)));
    }
    if !outcome.rows.is_empty() {
        text.push_str("\n| Received | From | Subject | Category | Reason | Draft |\n|---|---|---|---|---|---|\n");
        for row in &outcome.rows {
            let draft = row
                .draft_link
                .as_ref()
                .map(|l| format!("[draft]({l})"))
                .unwrap_or_default();
            let hhmm: String = row.date.chars().skip(11).take(5).collect();
            text.push_str(&format!(
                "| {hhmm} | {} | {} | {} | {} | {draft} |\n",
                md(&row.from),
                md(&row.subject),
                row.category,
                md(&row.reason)
            ));
        }
    } else if outcome.status == "quiet" {
        text.push_str("\nNo new mail.\n");
    }
    use std::io::Write;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?
        .write_all(text.as_bytes())?;
    Ok(path)
}

/// The hosts of the GitLab instances in `~/.gitlab/config.json`, plus
/// gitlab.com: the only hosts a brief links an issue or MR number to.
fn trusted_gitlab_hosts() -> Vec<String> {
    let mut hosts = vec!["gitlab.com".to_string()];
    let config = crate::gitlab::load_config();
    let instances = config
        .as_ref()
        .and_then(|c| c.get("instances"))
        .and_then(Value::as_object);
    for inst in instances.into_iter().flat_map(|i| i.values()) {
        if let Some(host) = inst.get("url").and_then(Value::as_str).and_then(url_host) {
            hosts.push(host.to_lowercase());
        }
    }
    hosts
}

fn url_host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    Some(rest.split(['/', '?', '#']).next().unwrap_or(rest)).filter(|h| !h.is_empty())
}

/// The GitLab issue / MR URLs in `source` on `hosts` (as `("#12", url)` /
/// `("!34", url)`), and the projects it links to, first seen first.
fn gitlab_urls(source: &str, hosts: &[String]) -> (Vec<(String, String)>, Vec<String>) {
    let (mut exact, mut projects) = (Vec::new(), Vec::<String>::new());
    for word in source.split(|c: char| c.is_whitespace() || "<>\"'()[]".contains(c)) {
        let url = word.trim_end_matches(['.', ',', ';', ':']);
        let url = url.split(['?', '#']).next().unwrap_or(url);
        let Some(host) = url_host(url) else { continue };
        if !hosts.contains(&host.to_lowercase()) {
            continue;
        }
        let Some((base, tail)) = url.split_once("/-/") else {
            continue;
        };
        if base.len() <= url.find(host).unwrap_or(0) + host.len() {
            continue;
        }
        if !projects.iter().any(|p| p == base) {
            projects.push(base.to_string());
        }
        let mut parts = tail.split('/');
        let (sigil, kind) = match parts.next() {
            Some("issues") => ('#', "issues"),
            Some("merge_requests") => ('!', "merge_requests"),
            _ => continue,
        };
        if let Some(n) = parts
            .next()
            .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        {
            exact.push((format!("{sigil}{n}"), format!("{base}/-/{kind}/{n}")));
        }
    }
    (exact, projects)
}

/// The GitLab URLs in all of a run's mail: see [`gitlab_refs`].
#[derive(Debug, Default)]
pub struct RunGitlab {
    pub exact: Vec<(String, String)>,
    pub projects: Vec<String>,
}

impl RunGitlab {
    pub fn scan<'a>(sources: impl IntoIterator<Item = &'a str>, hosts: &[String]) -> Self {
        let mut run = Self::default();
        for source in sources {
            let (exact, projects) = gitlab_urls(source, hosts);
            for e in exact {
                if !run.exact.contains(&e) {
                    run.exact.push(e);
                }
            }
            for p in projects {
                if !run.projects.contains(&p) {
                    run.projects.push(p);
                }
            }
        }
        run
    }

    /// The one URL the run's mail gives for `token`; none when it gives two.
    fn only_url(&self, token: &str) -> Option<String> {
        let mut urls = self.exact.iter().filter(|(t, _)| t == token);
        match (urls.next(), urls.next()) {
            (Some((_, u)), None) => Some(u.clone()),
            _ => None,
        }
    }
}

/// Each `#N` (issue) and `!N` (merge request) in `shown`, linked to the URL
/// `source` gives for it, else the one URL the rest of the run's mail gives,
/// else the first project - this email's, then the run's - where `exists`
/// confirms that number. A GitLab number often lives in another project than
/// the email's, so anything unconfirmed stays plain. Only URLs on `hosts` count.
pub fn gitlab_refs(
    shown: &[&str],
    source: &str,
    hosts: &[String],
    run: &RunGitlab,
    exists: &mut dyn FnMut(&str) -> bool,
) -> Vec<(String, String)> {
    let (exact, mut projects) = gitlab_urls(source, hosts);
    for p in &run.projects {
        if !projects.contains(p) {
            projects.push(p.clone());
        }
    }
    let mut refs: Vec<(String, String)> = Vec::new();
    for token in shown.iter().flat_map(|t| ref_tokens(t)) {
        if refs.iter().any(|(t, _)| *t == token) {
            continue;
        }
        let kind = if token.starts_with('#') {
            "issues"
        } else {
            "merge_requests"
        };
        let url = exact
            .iter()
            .find(|(t, _)| *t == token)
            .map(|(_, u)| u.clone())
            .or_else(|| run.only_url(&token))
            .or_else(|| {
                projects
                    .iter()
                    .map(|p| format!("{p}/-/{kind}/{}", &token[1..]))
                    .find(|u| exists(u))
            });
        if let Some(url) = url {
            refs.push((token, url));
        }
    }
    refs
}

/// Does this issue / MR URL exist? Asked of the GitLab instance in
/// `~/.gitlab/config.json` that serves its host, once per URL; any failure
/// (no instance, no token, offline) is "no", so the number is left unlinked.
fn gitlab_url_checker(config: Option<Value>) -> impl FnMut(&str) -> bool {
    let mut seen: HashMap<String, bool> = HashMap::new();
    move |url: &str| {
        *seen.entry(url.to_string()).or_insert_with(|| {
            let check = || -> Option<bool> {
                let config = config.as_ref()?;
                let host = url_host(url)?.to_lowercase();
                let name = config
                    .get("instances")?
                    .as_object()?
                    .iter()
                    .find(|(_, i)| {
                        i.get("url")
                            .and_then(Value::as_str)
                            .and_then(url_host)
                            .is_some_and(|h| h.to_lowercase() == host)
                    })?
                    .0;
                let (base, tail) = url.split_once("/-/")?;
                let path = base
                    .split_once(&*host)
                    .map(|(_, p)| p.trim_start_matches('/'))?;
                let client =
                    crate::gitlab::Client::from_config(Some(config), Some(name), None).ok()?;
                Some(
                    client
                        .get_json(&format!("projects/{}/{tail}", crate::gitlab::quote(path)))
                        .is_ok(),
                )
            };
            check().unwrap_or(false)
        })
    }
}

/// `#12` and `!34` standing alone in `text` (not `a#12`, not inside `#123`).
fn ref_tokens(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    for (i, c) in chars.iter().enumerate() {
        if !matches!(c, '#' | '!') || (i > 0 && chars[i - 1].is_alphanumeric()) {
            continue;
        }
        let digits: String = chars[i + 1..]
            .iter()
            .take_while(|d| d.is_ascii_digit())
            .collect();
        let next = chars.get(i + 1 + digits.len());
        if !digits.is_empty() && !next.is_some_and(|n| n.is_alphanumeric()) {
            out.push(format!("{c}{digits}"));
        }
    }
    out
}

/// The sender's name without the address, a mailing-list relay or a handle:
/// `'Pawel (@pawel)' via Team <g@x.com>` -> `Pawel`.
pub fn sender_name(from: &str) -> String {
    const QUOTES: [char; 2] = ['"', '\''];
    let name = from.split('<').next().unwrap_or(from).trim();
    let name = name.trim_matches(QUOTES).trim();
    let name = name.rsplit_once(" via ").map_or(name, |(n, _)| n);
    let name = name.trim().trim_matches(QUOTES).trim();
    let name = name
        .strip_suffix(')')
        .and_then(|n| n.rsplit_once(" (@"))
        .map_or(name, |(n, _)| n.trim());
    if name.is_empty() {
        from.trim().trim_matches(['<', '>']).to_string()
    } else {
        name.to_string()
    }
}

/// What a brief line says about one email: the AI's summary, else its reason.
pub fn brief_text(row: &Row) -> String {
    match (row.subject.trim(), brief_text_only(row).as_str()) {
        ("", w) => w.to_string(),
        (s, "") => s.to_string(),
        (s, w) => format!("{s}: {w}"),
    }
}

fn without_reply_prefix(subject: &str) -> &str {
    let mut s = subject.trim();
    loop {
        let Some((head, rest)) = s.split_once(':') else {
            return s;
        };
        if !["re", "fw", "fwd"].contains(&head.trim().to_lowercase().as_str()) {
            return s;
        }
        s = rest.trim();
    }
}

/// The brief's groups, most pressing first: what needs the owner (urgent mail,
/// mail awaiting a reply, and anything with a draft), then FYI, then automated
/// mail.
fn rank(row: &Row) -> usize {
    match row.category.as_str() {
        "urgent" => 0,
        "action" => 1,
        _ if row.draft_link.is_some() => 1,
        "notifications" | "newsletters" => 3,
        _ => 2,
    }
}

/// One conversation's emails from one inbox, each with its urgent flag.
struct Thread<'a> {
    label: &'a str,
    emails: Vec<(&'a Row, Option<&'a UrgentItem>)>,
}

impl<'a> Thread<'a> {
    fn rank(&self) -> usize {
        self.emails.iter().map(|(r, _)| rank(r)).min().unwrap_or(2)
    }

    /// Oldest first.
    fn rows(&self) -> Vec<&'a Row> {
        let mut rows: Vec<&Row> = self.emails.iter().map(|(r, _)| *r).collect();
        rows.sort_by(|a, b| a.date.cmp(&b.date));
        rows
    }

    fn newest(&self) -> &'a Row {
        self.rows().last().copied().expect("a thread has an email")
    }

    /// The newest non-empty value of `field` in the thread.
    fn latest(&self, field: fn(&Row) -> &str) -> &'a str {
        self.rows()
            .into_iter()
            .rev()
            .map(field)
            .find(|t| !t.trim().is_empty())
            .unwrap_or("")
    }

    fn is_todo(&self) -> bool {
        self.rank() <= 1 || !self.latest(|r| &r.todo).is_empty()
    }

    /// "Subject (3 emails): what the newest says".
    fn gist(&self) -> String {
        let newest = self.newest();
        if self.emails.len() == 1 {
            return brief_text(newest);
        }
        let subject = without_reply_prefix(&newest.subject);
        let count = format!("({} emails)", self.emails.len());
        match brief_text_only(newest).as_str() {
            "" => format!("{subject} {count}"),
            w => format!("{subject} {count}: {w}"),
        }
    }

    fn draft(&self) -> Option<String> {
        self.rows().iter().rev().find_map(|r| r.draft_link.clone())
    }

    fn todo_line(&self, several_inboxes: bool) -> String {
        let senders = senders(&[self]);
        let title = match self.latest(|r| &r.todo) {
            "" if self.rank() <= 1 => format!("Reply to {}", sender_name(&self.newest().from)),
            "" => without_reply_prefix(&self.newest().subject).to_string(),
            todo => todo.to_string(),
        };
        let mut text = format!("{}: {}", senders.join(", "), self.gist());
        let draft = self.draft();
        let flags: Vec<&UrgentItem> = self.emails.iter().filter_map(|(_, f)| *f).collect();
        if draft.is_none() && !flags.is_empty() {
            text.push_str(if flags.iter().any(|f| f.draft_failed) {
                " (couldn't write a draft - please reply yourself)"
            } else {
                " (reply needed)"
            });
        }
        brief_line(&title, &text, &[self], several_inboxes, draft)
    }
}

fn senders(threads: &[&Thread]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for t in threads {
        for r in t.rows() {
            let name = sender_name(&r.from);
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

/// Several conversations about one project or person as one line: where the
/// topic stands, then how many emails from whom.
fn topic_line(topic: &str, threads: &[&Thread], several_inboxes: bool) -> String {
    let names = senders(threads);
    let emails: usize = threads.iter().map(|t| t.emails.len()).sum();
    if topic.is_empty() || (threads.len() == 1 && emails == 1) {
        let title = if topic.is_empty() {
            names.join(", ")
        } else {
            topic.to_string()
        };
        let mut text = threads[0].gist();
        if !topic.is_empty() {
            text = format!("{}: {text}", names.join(", "));
        }
        return brief_line(&title, &text, threads, several_inboxes, threads[0].draft());
    }
    let newest = threads
        .iter()
        .max_by(|a, b| a.newest().date.cmp(&b.newest().date))
        .expect("a topic has a thread");
    let state = threads
        .iter()
        .flat_map(|t| t.rows())
        .filter(|r| !r.topic_summary.trim().is_empty())
        .max_by(|a, b| a.date.cmp(&b.date))
        .map(|r| r.topic_summary.clone())
        .unwrap_or_else(|| brief_text_only(newest.newest()));
    let count = if emails == 1 {
        "1 email".to_string()
    } else {
        format!("{emails} emails")
    };
    let text = format!("{state} ({count} from {})", names.join(", "));
    brief_line(topic, &text, threads, several_inboxes, None)
}

/// One mrkdwn bullet. The title and text are mail- or AI-written, so only the
/// links added here survive as links; `#12` / `!34` link to GitLab.
fn brief_line(
    title: &str,
    text: &str,
    threads: &[&Thread],
    several_inboxes: bool,
    draft: Option<String>,
) -> String {
    let refs: Vec<(String, String)> = threads
        .iter()
        .flat_map(|t| t.rows())
        .flat_map(|r| r.refs.iter().cloned())
        .collect();
    let mut title = title.to_string();
    if several_inboxes {
        title = format!("{title} ({})", threads[0].label);
    }
    let mut line = format!(
        "\u{2022} *{}* \u{2014} {}",
        linked(&inert(&title), &refs),
        linked(&inert(text), &refs)
    );
    if let Some(url) = draft.filter(|u| !u.contains(['|', '>', ' '])) {
        line.push_str(&format!(" <{url}|Open draft>"));
    }
    line
}

/// Untrusted text can't open a `<http...>` link of its own.
fn inert(text: &str) -> String {
    text.replace("<http", "\u{2039}http")
        .replace(['\n', '\r'], " ")
}

/// `text` with each known `#N` / `!N` turned into a Slack link.
fn linked(text: &str, refs: &[(String, String)]) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let standalone = matches!(c, '#' | '!') && (i == 0 || !chars[i - 1].is_alphanumeric());
        let digits = chars[i + 1..]
            .iter()
            .take_while(|d| d.is_ascii_digit())
            .count();
        let ends = !chars
            .get(i + 1 + digits)
            .is_some_and(|n| n.is_alphanumeric());
        if standalone && digits > 0 && ends {
            let token: String = chars[i..=i + digits].iter().collect();
            if let Some((_, url)) = refs.iter().find(|(t, _)| *t == token) {
                out.push_str(&format!("<{url}|{token}>"));
                i += digits + 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

fn capped_lines(lines: Vec<String>) -> String {
    const MAX: usize = 15;
    let extra = lines.len().saturating_sub(MAX);
    let mut shown: Vec<String> = lines.into_iter().take(MAX).collect();
    if extra > 0 {
        shown.push(format!("\u{2022} …and {extra} more in LoopX"));
    }
    shown.join("\n")
}

/// The email brief for Slack: suggested to-dos (mail that needs the owner),
/// then the rest grouped into topics - one line per project or person.
/// Returns the headline ("2 to-dos and 3 topics to catch up on.") too.
fn brief_sections(outcomes: &[&Outcome]) -> (String, Vec<slack_report::Section>) {
    use slack_report::Section;
    let mut threads: Vec<(usize, &str, Thread)> = Vec::new();
    for (inbox, o) in outcomes.iter().enumerate() {
        // `urgent` was filled in row order, so the two walk together.
        let mut flags = o.urgent.iter();
        for row in &o.rows {
            let flag = if row.category == "urgent" {
                flags.next()
            } else {
                None
            };
            let key = row.thread_id.as_str();
            match threads
                .iter_mut()
                .find(|(i, t, _)| *i == inbox && !key.is_empty() && *t == key)
            {
                Some((_, _, thread)) => thread.emails.push((row, flag)),
                None => threads.push((
                    inbox,
                    key,
                    Thread {
                        label: &o.label,
                        emails: vec![(row, flag)],
                    },
                )),
            }
        }
    }
    let mut threads: Vec<Thread> = threads.into_iter().map(|(_, _, t)| t).collect();
    threads.sort_by_key(Thread::rank);
    let several = outcomes.len() > 1;
    let (todos, rest): (Vec<&Thread>, Vec<&Thread>) = threads.iter().partition(|t| t.is_todo());
    // Topics merge across inboxes only when the brief has one inbox, so a
    // topic line's inbox label stays true.
    let mut topics: Vec<(String, Vec<&Thread>)> = Vec::new();
    for t in rest {
        let topic = t.latest(|r| &r.topic).trim();
        let key = format!(
            "{}\u{0}{}",
            if several { t.label } else { "" },
            topic.to_lowercase()
        );
        match topics
            .iter_mut()
            .find(|(k, _)| !topic.is_empty() && *k == key)
        {
            Some((_, group)) => group.push(t),
            None => topics.push((key, vec![t])),
        }
    }
    topics.sort_by_key(|(_, g)| {
        let newest = g
            .iter()
            .map(|t| t.newest().date.clone())
            .max()
            .unwrap_or_default();
        (g.iter().map(|t| t.rank()).min(), std::cmp::Reverse(newest))
    });
    let todo_lines: Vec<String> = todos.iter().map(|t| t.todo_line(several)).collect();
    let topic_lines: Vec<String> = topics
        .iter()
        .map(|(_, g)| {
            let newest = g
                .iter()
                .max_by(|a, b| a.newest().date.cmp(&b.newest().date));
            let topic = newest.map_or("", |t| t.latest(|r| &r.topic).trim());
            topic_line(topic, g, several)
        })
        .collect();
    let plural = |n: usize, one: &str, many: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {many}")
        }
    };
    let headline = match (todo_lines.len(), topic_lines.len()) {
        (0, 0) => String::new(),
        (0, k) => format!(
            "Nothing needs you - {} to catch up on.",
            plural(k, "topic", "topics")
        ),
        (n, 0) => format!("You have {}.", plural(n, "to-do", "to-dos")),
        (n, k) => format!(
            "You have {} and {} to catch up on.",
            plural(n, "to-do", "to-dos"),
            plural(k, "topic", "topics")
        ),
    };
    let sections = [
        ("Suggested to-dos", todo_lines),
        ("Topics to catch up on", topic_lines),
    ]
    .into_iter()
    .filter(|(_, lines)| !lines.is_empty())
    .map(|(heading, lines)| Section::Text {
        heading: format!("{heading} ({})", lines.len()),
        text: capped_lines(lines),
    })
    .collect();
    (headline, sections)
}

/// What an empty brief says; varied so a quiet day doesn't read the same
/// every run, picked by the minute so a run is reproducible.
const QUIET: [&str; 5] = [
    "No new mail - you're all caught up.",
    "Inbox zero. Nothing new since the last check.",
    "All quiet. Nothing needs you right now.",
    "Nothing new in your inbox. Enjoy the focus time.",
    "No new mail. Your inbox is clear.",
];

fn quiet_line(inboxes: usize, now: DateTime<Utc>) -> String {
    let line = QUIET[(now.timestamp() / 60).rem_euclid(QUIET.len() as i64) as usize];
    match inboxes {
        1 => line.to_string(),
        n => format!("{line} (all {n} inboxes)"),
    }
}

/// One bundle's share of the run as a Slack report: totals, an inbox table,
/// the urgent mail with its drafts, and the inboxes that need a human.
pub fn digest_report(outcomes: &[&Outcome], now: DateTime<Utc>) -> slack_report::Report {
    use slack_report::{Item, Link, Report, Section, State, Status};
    let failed = outcomes.iter().any(|o| o.status == "failed");
    let attention = outcomes
        .iter()
        .any(|o| o.status == "needs_reauth" || o.overflow);
    let n = outcomes.len();
    let at = now.with_timezone(&Local).format("%H:%M");
    let status = Status {
        state: if failed {
            State::Failed
        } else if attention {
            State::Warning
        } else {
            State::Done
        },
        text: match outcomes {
            [only] => format!("Checked {} at {at}", only.label),
            _ => format!("Checked {n} inboxes at {at}"),
        },
    };
    let (headline, sections_of_mail) = brief_sections(outcomes);
    let summary = Some(match headline.as_str() {
        "" if failed || attention => "No new mail.".to_string(),
        "" => quiet_line(n, now),
        _ => headline,
    });
    let mut needs = Vec::new();
    for o in outcomes {
        let mut note = |text: String| {
            needs.push(Item {
                title: o.label.clone(),
                text,
                ..Item::default()
            })
        };
        match o.status.as_str() {
            "needs_reauth" => {
                note("the sign-in expired - reconnect it on the Inbox Triage page in LoopX".into())
            }
            "failed" => note(format!(
                "couldn't check this inbox - {}",
                o.error.as_deref().unwrap_or("no reason was given")
            )),
            _ => {}
        }
        if o.overflow {
            note(format!(
                "more than {MESSAGE_CAP} new emails - the rest will be handled on the next run"
            ));
        }
    }
    let mut sections = sections_of_mail;
    if !needs.is_empty() {
        sections.push(Section::Callout {
            heading: if needs.len() == 1 {
                "One thing needs your attention".into()
            } else {
                format!("{} things need your attention", needs.len())
            },
            text: String::new(),
            items: needs,
        });
    }
    Report {
        title: "Inbox Triage".into(),
        status: Some(status),
        summary,
        fields: Vec::new(),
        sections,
        footer: vec![Link {
            text: "LoopX Inbox Triage".into(),
            url: None,
        }],
    }
}

/// One report per Slack bundle; best-effort, never fails the run. A Block Kit
/// template bound to `inbox_triage_digest` in Settings still overrides the
/// message template (its `{{message}}` gets the report as plain text).
pub fn send_digests(
    outcomes: &[Outcome],
    now: DateTime<Utc>,
    slack_config: &Path,
    post: &SlackPost,
    outbox: Option<&crate::outbox::Outbox>,
) {
    use crate::outbox::{Outgoing, Target};
    let mut groups: Vec<(Option<String>, Vec<&Outcome>)> = Vec::new();
    for o in outcomes {
        match groups.iter_mut().find(|(b, _)| *b == o.slack_bundle) {
            Some((_, g)) => g.push(o),
            None => groups.push((o.slack_bundle.clone(), vec![o])),
        }
    }
    let post = |u: &str, t: &str, b: Option<&Value>| post(u, t, b);
    let transport = crate::outbox::webhook_transport(slack_config, &post);
    for (bundle, group) in groups {
        let report = digest_report(&group, now);
        let text = slack_report::plain_text(&report);
        let msg = match crate::loop_notify::resolve_blocks(Some(DIGEST_KEY), &text, slack_config) {
            Some(blocks) => Outgoing::slack_text(&text, Some(blocks), bundle.as_deref()),
            None => Outgoing::report(
                &report,
                slack_report::configured_template_in(slack_config),
                Target::slack(bundle.as_deref()),
            ),
        };
        let msg = msg.for_loop("inbox-triage-loop");
        if let crate::outbox::Delivery::Failed(e) = crate::outbox::send(outbox, msg, &transport) {
            eprintln!("loopx: inbox digest not sent: {e}");
        }
    }
}

const DIGEST_KEY: &str = "inbox_triage_digest";

/// Keep the reply drafts this run wrote (text included) so the dashboard's
/// Drafts tab can show them any time. Best-effort, like [`write_history`].
pub fn save_drafts(outcome: &Outcome, inbox: &Value, now: DateTime<Utc>, drafts_path: &Path) {
    let account = inbox
        .get("account")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let records: Vec<Value> = outcome
        .drafts
        .iter()
        .map(|d| {
            json!({"from": d.from, "subject": d.subject, "date": d.date, "category": d.category,
                   "body": d.body, "draft_link": d.draft_link, "inbox": outcome.name,
                   "inbox_label": outcome.label, "account": account, "saved_at": isoformat_utc(now)})
        })
        .collect();
    if let Err(e) = content_archive::append(drafts_path, &records, DRAFT_CAP) {
        eprintln!(
            "inbox_triage_runner: saving drafts for {} failed: {}",
            outcome.name,
            e.kind()
        );
    }
}

/// Keep this run's brief (one line per email) so the History page can show a
/// day's mail any time and a weekly report can be built from it. Best-effort.
pub fn save_brief(outcome: &Outcome, inbox: &Value, now: DateTime<Utc>, path: &Path) {
    if outcome.rows.is_empty() {
        return;
    }
    let entries: Vec<Value> = outcome
        .rows
        .iter()
        .map(|r| {
            json!({"received": r.date, "from": sender_name(&r.from), "subject": r.subject,
                   "category": r.category, "brief": brief_text_only(r), "draft_link": r.draft_link})
        })
        .collect();
    let record = json!({
        "saved_at": isoformat_utc(now),
        "inbox": outcome.name,
        "inbox_label": outcome.label,
        "account": inbox.get("account").and_then(Value::as_str).unwrap_or_default(),
        "entries": entries,
    });
    if let Err(e) = content_archive::append(path, &[record], BRIEF_CAP) {
        eprintln!(
            "inbox_triage_runner: saving the brief for {} failed: {}",
            outcome.name,
            e.kind()
        );
    }
}

/// The summary alone (no subject), falling back to the reason.
fn brief_text_only(row: &Row) -> String {
    [row.summary.trim(), row.reason.trim()]
        .into_iter()
        .find(|t| !t.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// Write this inbox's terminal `failed` state ourselves when the normal
/// end-of-inbox write never happened. `trigger_inbox_triage_run` refuses a new
/// run while an inbox reads "running", so an inbox left there would latch.
/// Best-effort: failing to record a failure must not take down the rest of the run.
pub fn mark_inbox_failed(name: &str, reason: &str, status_path: &Path) -> bool {
    match inbox_status::write(name, "failed", status_path, &[("error", json!(reason))]) {
        Ok(_) => true,
        Err(e) => {
            eprintln!(
                "inbox_triage_runner: writing failed status for {name} failed: {}",
                e.kind()
            );
            false
        }
    }
}

// --------------------------------------------------------------------- run

fn run_one_inbox(
    ctx: &InboxCtx,
    inbox: &Value,
    config: &Value,
    now: DateTime<Utc>,
    run_id: &str,
    definition: &LoopDefinition,
    deps: &Deps,
) -> Outcome {
    let name = inbox
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let captured: Arc<Mutex<Option<Outcome>>> = Arc::default();
    let agent_fn: AgentFn = {
        let (captured, inbox, config, deps) = (
            captured.clone(),
            inbox.clone(),
            config.clone(),
            deps.clone(),
        );
        let (state_dir, repo_root, home) = (
            ctx.state_dir.clone(),
            ctx.repo_root.clone(),
            ctx.home.clone(),
        );
        Box::new(move |_context| {
            let env = TriageEnv {
                deps: &deps,
                state_dir: &state_dir,
                repo_root: &repo_root,
                home: &home,
            };
            // A panic is contained per inbox, like Python's `except Exception`.
            let outcome =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &deps.triage {
                    Some(t) => t(&inbox, &config, now),
                    None => triage_inbox(&inbox, &config, now, &env),
                }))
                .unwrap_or_else(|p| {
                    let what = p
                        .downcast_ref::<String>()
                        .cloned()
                        .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                        .unwrap_or_default();
                    Outcome::failed(&inbox, format!("panic: {what}"))
                });
            let result = if matches!(outcome.status.as_str(), "failed" | "needs_reauth") {
                Err(AgentFailure {
                    message: outcome.error.clone().unwrap_or_default(),
                    cost_usd: None,
                })
            } else {
                Ok(AgentSuccess {
                    cost_usd: outcome.cost_usd,
                })
            };
            *captured.lock().unwrap() = Some(outcome);
            result
        })
    };
    let runtime_result = (|| -> Result<(), String> {
        let verifiers = build_verifiers(&definition.verifiers, None, None, "observe")
            .map_err(|e| e.to_string())?;
        let mut runtime = LoopRuntime::new(agent_fn, verifiers);
        if let Some(dir) = &ctx.events_dir {
            runtime = runtime.with_events_dir(dir.clone());
        }
        let result = runtime
            .start(definition, &format!("{run_id}_{name}"), None)
            .map_err(|e| e.to_string())?;
        write_result(
            &result,
            ctx.results_dir.as_deref(),
            ctx.events_dir.as_deref(),
            None,
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    })();
    if let Err(e) = runtime_result {
        // A triage result, if any, is kept.
        eprintln!("inbox_triage_runner: loop runtime for {name} failed: {e}");
        let mut slot = captured.lock().unwrap();
        if slot.is_none() {
            *slot = Some(Outcome::failed(inbox, format!("Loop runtime error: {e}")));
        }
    }
    let outcome = captured
        .lock()
        .unwrap()
        .take()
        .unwrap_or_else(|| Outcome::failed(inbox, "runtime stopped before triage"));
    if let Err(e) = write_history(&outcome, now, &ctx.history_dir) {
        // History is observability; the status write still has to happen.
        eprintln!(
            "inbox_triage_runner: writing history for {name} failed: {}",
            e.kind()
        );
    }
    save_drafts(&outcome, inbox, now, &ctx.drafts_path);
    save_brief(&outcome, inbox, now, &ctx.briefs_path);
    outcome
}

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("{0}")]
    Config(String),
    /// SIGTERM arrived (a `timeout` stop): the in-flight inbox was marked failed.
    #[error("interrupted")]
    Interrupted,
}

/// What this run learned about the mailbox's sign-in goes to the sign-in check
/// (`auth_health`), so "Needs you" agrees with this page without waiting for it.
fn record_sign_in(ctx: &InboxCtx, inbox: &Value, outcome: &Outcome) {
    let state = ctx.home.join("auth_health.json");
    let name = inbox["name"].as_str().unwrap_or_default();
    let probe = format!("mailbox:{name}");
    match outcome.status.as_str() {
        "ok" | "quiet" => crate::auth_health::mark_reconnected(Some(&state), &probe, None),
        "needs_reauth" => {
            let label = format!(
                "{name} ({})",
                inbox["provider"].as_str().unwrap_or_default()
            );
            let message = outcome.error.as_deref().unwrap_or("Sign-in expired");
            crate::auth_health::mark_dead(Some(&state), &probe, &label, message, None);
        }
        _ => {}
    }
}

/// One lock for the whole run: the scheduler and the dashboard's run-now can both
/// launch a run, and two overlapping runs would each draft replies to the same
/// not-yet-recorded messages. A second run exits at once (`Ok` with no outcomes).
pub fn run_all_inboxes(
    ctx: &InboxCtx,
    run_id: &str,
    now: DateTime<Utc>,
    deps: &Deps,
) -> Result<Vec<Outcome>, RunError> {
    let _lock = match RunLock::acquire(&ctx.lock_path) {
        Ok(Some(l)) => l,
        Ok(None) => {
            eprintln!("inbox_triage_runner: another Inbox Triage run is already running - exiting");
            return Ok(vec![]);
        }
        Err(e) => {
            return Err(RunError::Config(format!(
                "cannot take {}: {e}",
                ctx.lock_path.display()
            )))
        }
    };
    let config =
        inbox_config::load_config(&ctx.config_path).map_err(|e| RunError::Config(e.to_string()))?;
    let definition = LoopDefinition::from_yaml(&ctx.definition_path())
        .map_err(|e| RunError::Config(e.to_string()))?;
    let mut outcomes = Vec::new();
    let enabled: Vec<Value> = config["inboxes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|i| i.get("enabled").is_none_or(crate::loops_config::py_truthy))
        .cloned()
        .collect();
    for inbox in &enabled {
        let name = inbox["name"].as_str().unwrap_or_default().to_string();
        let _ = inbox_status::write(&name, "running", &ctx.status_path, &[]);
        let outcome = run_one_inbox(ctx, inbox, &config, now, run_id, &definition, deps);
        if loopkit::terminated() {
            mark_inbox_failed(
                &name,
                "Run was interrupted before this inbox finished",
                &ctx.status_path,
            );
            return Err(RunError::Interrupted);
        }
        let extra = [
            ("last_run_at", json!(isoformat_utc(now))),
            ("counts", Value::Object(outcome.counts.clone())),
            ("urgent", outcome.urgent_value()),
            ("error", json!(outcome.error)),
            ("overflow", json!(outcome.overflow)),
            ("ai_cli_warning", json!(outcome.ai_cli_warning)),
        ];
        if let Err(e) = inbox_status::write(
            &name,
            status_state(&outcome.status),
            &ctx.status_path,
            &extra,
        ) {
            // Contained per inbox, like every other failure here.
            eprintln!(
                "inbox_triage_runner: {name}: Run stopped unexpectedly ({})",
                e.kind()
            );
            mark_inbox_failed(
                &name,
                "Run was interrupted before this inbox finished",
                &ctx.status_path,
            );
        }
        record_sign_in(ctx, inbox, &outcome);
        outcomes.push(outcome);
    }
    send_digests(
        &outcomes,
        now,
        &ctx.slack_config,
        &deps.slack_post,
        deps.outbox.as_ref(),
    );
    Ok(outcomes)
}

/// `<run_id>`. Exit 0 even when inboxes failed: each failure is contained,
/// recorded in status/history, and announced in the digest - same reasoning as
/// the topic runner.
pub fn main(ctx: &InboxCtx, argv: &[String], deps: Option<Deps>) -> i32 {
    if argv.len() != 1 {
        eprintln!("Usage: loopx run inbox-triage-loop: <run_id>");
        return 2;
    }
    loopkit::install_sigterm_flag();
    let deps = match deps {
        Some(d) => d,
        None => {
            let (timeout, max_cost) = match LoopDefinition::from_yaml(&ctx.definition_path()) {
                Ok(d) => (
                    d.stop_conditions.max_runtime_minutes * 60.0,
                    Some(d.stop_conditions.max_cost_usd),
                ),
                Err(e) => {
                    eprintln!("{e}");
                    return 1;
                }
            };
            Deps::real(ctx, timeout, max_cost)
        }
    };
    match run_all_inboxes(ctx, &argv[0], Utc::now(), &deps) {
        Ok(_) => 0,
        Err(RunError::Interrupted) => 128 + libc::SIGTERM,
        Err(RunError::Config(e)) => {
            eprintln!("{e}");
            1
        }
    }
}

/// The checkout / install root a run uses.
pub fn default_ctx() -> InboxCtx {
    InboxCtx::new(repo_root())
}

#[cfg(test)]
#[path = "inbox_runner_tests.rs"]
mod tests;
