//! The gate-mode review of a fix before its merge request opens: one read-only
//! model call over the branch's diff (`agent_review`), and the "Pre-review"
//! section the MR description gets from it and from `security_scan`.

use crate::loop_result::{LoopResult, VerificationResult};
use crate::loop_runtime::LoopContext;
pub use crate::loop_verifiers::IssueWork;
use crate::loop_verifiers::{branch_diff, Verifier, WorkDir};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const MAX_BLOCKING_LINES: usize = 8;
const MAX_LINE_CHARS: usize = 300;
const MAX_EVIDENCE_FINDINGS: usize = 20;
const MIN_BUDGET_USD: f64 = 0.05;
const SKIP_NO_READ_ONLY: &str = "review skipped: read-only review needs the claude or codex CLI";
const PROMPT: &str = include_str!("../../../loops/mr-review/prompt.md");

pub struct ReviewReply {
    pub text: String,
    pub cost_usd: Option<f64>,
    /// The CLI that answered, when it is not the one configured.
    pub cli: Option<String>,
}

/// The "Review with" CLI's invoker, falling back to the selected CLI when they differ.
pub fn configured_reviewer(make: impl Fn(String) -> ReviewInvoker) -> (ReviewInvoker, String) {
    let cli = crate::ai_cli_config::review_cli();
    let selected = crate::ai_cli_config::selected_cli();
    let invoker =
        if selected != cli && crate::ai_cli_config::REVIEW_CLIS.contains(&selected.as_str()) {
            with_fallback(make(cli.clone()), make(selected.clone()), selected)
        } else {
            make(cli.clone())
        };
    (invoker, cli)
}

/// `primary`, then `fallback` (named `fallback_cli`) when `primary` fails.
pub fn with_fallback(
    primary: ReviewInvoker,
    fallback: ReviewInvoker,
    fallback_cli: String,
) -> ReviewInvoker {
    Arc::new(
        move |prompt: &str, model: Option<&str>, budget: Option<f64>| match primary(
            prompt, model, budget,
        ) {
            Ok(r) => Ok(r),
            Err((why, cost)) => {
                let left = budget.map(|b| (b - cost.unwrap_or(0.0)).max(0.0));
                fallback(prompt, model, left)
                    .map(|r| ReviewReply {
                        cli: r.cli.or_else(|| Some(fallback_cli.clone())),
                        ..r
                    })
                    .map_err(|(e, c)| {
                        (
                            format!("{why}; then {fallback_cli}: {e}"),
                            Some(cost.unwrap_or(0.0) + c.unwrap_or(0.0)),
                        )
                    })
            }
        },
    )
}

/// (prompt, model, budget) → the model's reply, or why it failed and what it cost.
pub type ReviewInvoker = Arc<
    dyn Fn(&str, Option<&str>, Option<f64>) -> Result<ReviewReply, (String, Option<f64>)>
        + Send
        + Sync,
>;
pub type CostLedger = Arc<Mutex<Vec<Option<f64>>>>;
/// Linter hints for the worktree (the production one runs the installed tools).
pub type ToolsFn = Arc<
    dyn Fn(
            &std::path::Path,
            &crate::loopkit::WorkItem,
            &crate::review::config::ReviewConfig,
        ) -> crate::review::tools::ToolReport
        + Send
        + Sync,
>;

#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub severity: String,
    pub category: String,
    pub title: String,
    pub body: String,
    pub path: String,
    pub line: Option<i64>,
    pub suggestion: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Review {
    pub verdict: String,
    pub summary: String,
    pub findings: Vec<Finding>,
}

pub fn is_blocking(f: &Finding) -> bool {
    f.severity == "blocker"
        || (f.severity == "major"
            && matches!(f.category.as_str(), "correctness" | "security" | "data"))
}

/// Model text on one line: a newline in a finding would let it start a line of
/// the MR description, where GitLab runs `/command` quick actions.
pub(crate) fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn clip(s: &str, n: usize) -> String {
    let s = one_line(s);
    if s.chars().count() <= n {
        s
    } else {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    }
}

fn finding_line(f: &Finding) -> String {
    let at = match f.line {
        Some(l) => format!("{}:{l}", f.path),
        None => f.path.clone(),
    };
    let mut line = format!("[{}/{}] {at} {}", f.severity, f.category, f.title);
    if !f.suggestion.is_empty() {
        line.push_str(" — ");
        line.push_str(&f.suggestion);
    }
    clip(&line, MAX_LINE_CHARS)
}

fn finding_json(f: &Finding) -> Value {
    json!({"severity": f.severity, "category": f.category, "title": f.title,
           "path": f.path, "line": f.line, "suggestion": clip(&f.suggestion, MAX_LINE_CHARS)})
}

fn severity_rank(severity: &str) -> usize {
    ["blocker", "major", "minor", "nit"]
        .iter()
        .position(|s| *s == severity)
        .unwrap_or(4)
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or("").trim()
}

fn finding_from_json(f: &Value) -> Finding {
    let text = |k: &str| f.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    Finding {
        severity: text("severity"),
        category: text("category"),
        title: text("title"),
        body: String::new(),
        path: text("path"),
        line: f.get("line").and_then(Value::as_i64),
        suggestion: text("suggestion"),
    }
}

fn review_lines(r: &VerificationResult) -> Vec<String> {
    let ev = &r.evidence;
    if ev.get("error").is_some() {
        return vec![format!(
            "- Review: could not run ({})",
            first_line(&r.output)
        )];
    }
    let verdict = one_line(ev.get("verdict").and_then(Value::as_str).unwrap_or("?"));
    let summary = clip(
        ev.get("summary").and_then(Value::as_str).unwrap_or(""),
        MAX_LINE_CHARS,
    );
    let label = match ev.get("cli").and_then(Value::as_str) {
        Some(cli) if cli != "claude" => format!("Review by {}", one_line(cli)),
        _ => "Review".to_string(),
    };
    let mut lines = vec![if summary.is_empty() {
        format!("- {label}: {verdict}")
    } else {
        format!("- {label}: {verdict} — {summary}")
    }];
    let mut findings: Vec<Finding> = ev
        .get("findings")
        .and_then(Value::as_array)
        .map(|fs| fs.iter().map(finding_from_json).collect())
        .unwrap_or_default();
    findings.sort_by_key(|f| severity_rank(&f.severity));
    lines.extend(
        findings
            .iter()
            .take(MAX_BLOCKING_LINES)
            .map(|f| format!("- {}", finding_line(f))),
    );
    lines
}

pub(crate) fn security_line(r: &VerificationResult) -> String {
    let ev = &r.evidence;
    if ev.get("error").is_some() {
        return format!("- Security scan: could not run ({})", first_line(&r.output));
    }
    let blocking = ev
        .get("blocking")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if blocking.is_empty() {
        return "- Security scan: clean".into();
    }
    let hits: Vec<String> = blocking.iter().map(hit_text).collect();
    format!(
        "- Security scan: {} finding(s): {}",
        hits.len(),
        hits.join(", ")
    )
}

fn hit_text(h: &Value) -> String {
    let s = |k: &str| h.get(k).and_then(Value::as_str).unwrap_or("");
    match h.get("line").and_then(Value::as_i64) {
        Some(l) => one_line(&format!("{} at {}:{l}", s("rule"), s("path"))),
        None => one_line(&format!("{} at {}", s("rule"), s("path"))),
    }
}

/// The scan's advisory notes that a test was skipped, deleted or lost assertions.
fn tests_line(r: &VerificationResult) -> Option<String> {
    let hits: Vec<String> = r
        .evidence
        .get("advisory")
        .and_then(Value::as_array)?
        .iter()
        .filter(|h| {
            matches!(
                h.get("rule").and_then(Value::as_str),
                Some("test_skipped" | "test_deleted" | "assertions_removed")
            )
        })
        .map(hit_text)
        .collect();
    (!hits.is_empty()).then(|| {
        format!(
            "- Tests weakened, check before merging: {}",
            hits.join(", ")
        )
    })
}

const MAX_UI_ITEMS: usize = 5;

/// The browser check's line and, for projects that opted in, the
/// accessibility line. Every value is flattened, so no line can start a
/// quick action.
pub(crate) fn ui_lines(r: &VerificationResult) -> Vec<String> {
    let ev = &r.evidence;
    if ev.get("error").is_some_and(crate::loop_serialize::truthy) {
        return vec![clip(
            &format!("- Browser check: could not run ({})", first_line(&r.output)),
            MAX_LINE_CHARS,
        )];
    }
    let text = |v: &Value, k: &str| one_line(v.get(k).and_then(Value::as_str).unwrap_or(""));
    let pages = ev
        .get("pages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let problems = |p: &Value| {
        p.get("problems")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let mut blocking = Vec::new();
    for p in &pages {
        for x in problems(p).iter().filter(|x| x["blocking"] == json!(true)) {
            blocking.push(format!(
                "{}: {} {}",
                text(p, "label"),
                text(x, "rule"),
                text(x, "detail")
            ));
        }
    }
    let browser = if blocking.is_empty() {
        let clean = pages.iter().filter(|p| p["status"] == json!("ok")).count();
        let mut parts = vec![format!("{clean} page(s) loaded clean")];
        for p in pages.iter().filter(|p| p["status"] == json!("skipped")) {
            let why = problems(p)
                .first()
                .map(|x| text(x, "detail"))
                .unwrap_or_default();
            parts.push(format!("{} skipped: {why}", text(p, "label")));
        }
        parts.join("; ")
    } else {
        blocking.truncate(MAX_UI_ITEMS);
        blocking.join("; ")
    };
    let mut lines = vec![clip(
        &format!("- Browser check: {browser}"),
        MAX_LINE_CHARS * 2,
    )];
    let a11y = ev.get("a11y").cloned().unwrap_or(Value::Null);
    if a11y.get("enabled") == Some(&json!(true)) {
        let unavailable = text(&a11y, "baseline").starts_with("unavailable");
        let note = if unavailable {
            " (baseline unavailable)"
        } else {
            ""
        };
        let new = a11y
            .get("new")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let count = a11y
            .get("new_count")
            .and_then(Value::as_u64)
            .unwrap_or(new.len() as u64);
        let line = if count == 0 {
            let existing = a11y.get("existing").and_then(Value::as_u64).unwrap_or(0);
            if unavailable {
                format!("- Accessibility (WCAG 2.2 AA): {existing} found; baseline unavailable, none judged new")
            } else {
                format!("- Accessibility (WCAG 2.2 AA): no new violations ({existing} existing)")
            }
        } else {
            let items: Vec<String> = new
                .iter()
                .take(MAX_UI_ITEMS)
                .map(|v| {
                    format!(
                        "{} ({}) on {}",
                        text(v, "id"),
                        text(v, "impact"),
                        text(v, "page")
                    )
                })
                .collect();
            format!("- Accessibility: {count} new: {}{note}", items.join("; "))
        };
        lines.push(clip(&line, MAX_LINE_CHARS * 2));
    }
    lines
}

const MAX_DEPENDENCY_ITEMS: usize = 10;

/// Built from evidence only: a tool's own error text can carry local paths.
pub(crate) fn dependency_line(r: &VerificationResult) -> String {
    use crate::dependency_audit::ecosystem_label;
    let ev = &r.evidence;
    let list = |k: &str| {
        ev.get(k)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let text = |v: &Value, k: &str| one_line(v.get(k).and_then(Value::as_str).unwrap_or(""));
    let mut parts = Vec::new();
    let found: Vec<Value> = list("blocking")
        .into_iter()
        .chain(list("advisory"))
        .collect();
    let ran: Vec<&str> = ev
        .get("tools")
        .and_then(Value::as_object)
        .map(|t| {
            t.iter()
                .filter(|(_, s)| s.as_str() == Some("ran"))
                .map(|(k, _)| ecosystem_label(k))
                .collect()
        })
        .unwrap_or_default();
    if ev.get("error").is_some_and(crate::loop_serialize::truthy) {
        let errors: Vec<String> = list("errors")
            .iter()
            .map(|e| format!("{}: {}", text(e, "tool"), text(e, "reason")))
            .collect();
        parts.push(if errors.is_empty() {
            "could not run".to_string()
        } else {
            format!("could not run ({})", errors.join(", "))
        });
    } else if !found.is_empty() {
        let mut items: Vec<String> = found
            .iter()
            .take(MAX_DEPENDENCY_ITEMS)
            .map(|a| one_line(&format!("{} in {}", text(a, "id"), text(a, "package"))))
            .collect();
        if found.len() > MAX_DEPENDENCY_ITEMS {
            items.push("…".into());
        }
        parts.push(format!(
            "{} advisory(ies): {}",
            found.len(),
            items.join(", ")
        ));
    } else if !ran.is_empty() {
        parts.push(format!("clean ({})", ran.join(", ")));
    }
    let skipped: Vec<String> = list("not_audited")
        .iter()
        .map(|n| {
            format!(
                "{} ({})",
                ecosystem_label(&text(n, "ecosystem")),
                text(n, "reason")
            )
        })
        .collect();
    if !skipped.is_empty() {
        parts.push(format!("not audited: {}", skipped.join(", ")));
    }
    let config: Vec<String> = list("config_changed")
        .iter()
        .filter_map(|p| p.as_str().map(one_line))
        .collect();
    if !config.is_empty() {
        parts.push(format!(
            "the fix changed audit configuration: {}",
            config.join(", ")
        ));
    }
    if parts.is_empty() {
        parts.push("clean".into());
    }
    format!("- Dependency audit: {}", parts.join("; "))
}

fn perf_line(r: &VerificationResult) -> String {
    let ev = &r.evidence;
    if ev.get("error").is_some() {
        let why = ev.get("reason").and_then(Value::as_str).unwrap_or("");
        return format!("- Performance: could not run ({})", one_line(why));
    }
    let num = |k: &str| ev.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let limit = num("max_increase_pct");
    let pct = num("increase_pct");
    let verdict = if pct <= limit {
        format!("limit +{limit}%")
    } else {
        format!("over the +{limit}% limit")
    };
    format!(
        "- Performance (`{}`): {} → {} ({pct:+.1}%, {verdict})",
        one_line(ev.get("command").and_then(Value::as_str).unwrap_or("")),
        num("base"),
        num("branch"),
    )
}

/// The MR description's "Pre-review" section from the last verified
/// iteration, or `None` when neither gate looked at the fix.
pub fn pre_review_section(result: &LoopResult) -> Option<String> {
    let last = result
        .iterations
        .iter()
        .rev()
        .find(|i| !i.verification_results.is_empty())?;
    let gate = |name: &str| {
        last.verification_results.iter().find(|r| {
            r.evidence.get("gate").and_then(Value::as_str) == Some(name)
                && r.evidence.get("vacuous").is_none()
        })
    };
    let (review, dependency, security) = (gate("review"), gate("dependency"), gate("security"));
    let (ui, perf) = (gate("ui"), gate("perf"));
    if [review, ui, perf, dependency, security]
        .iter()
        .all(Option::is_none)
    {
        return None;
    }
    let advisory = [review, ui, perf, dependency, security]
        .iter()
        .flatten()
        .any(|r| r.evidence.get("mode").and_then(Value::as_str) == Some("observe"));
    let mut lines = vec![if advisory {
        "## Pre-review (advisory)".to_string()
    } else {
        "## Pre-review".to_string()
    }];
    lines.push(String::new());
    if let Some(r) = review {
        lines.extend(review_lines(r));
    }
    if let Some(r) = ui {
        lines.extend(ui_lines(r));
    }
    if let Some(r) = perf {
        lines.push(perf_line(r));
    }
    if let Some(r) = dependency {
        lines.push(dependency_line(r));
    }
    if let Some(r) = security {
        lines.push(security_line(r));
        lines.extend(tests_line(r));
    }
    Some(lines.join("\n"))
}

const MAX_CRITERIA: usize = 8;

#[derive(Debug, Clone, PartialEq)]
pub struct Criterion {
    pub id: String,
    pub statement: String,
    pub test: Option<String>,
    pub reason: String,
}

/// The fix handoff's `acceptance_criteria`, read leniently: a missing or
/// malformed list never makes the handoff invalid, it only yields fewer criteria.
pub fn acceptance_criteria(handoff: &Value) -> Vec<Criterion> {
    let Some(list) = handoff.get("acceptance_criteria").and_then(Value::as_array) else {
        return Vec::new();
    };
    let text = |c: &Value, k: &str| {
        clip(
            c.get(k).and_then(Value::as_str).unwrap_or(""),
            MAX_LINE_CHARS,
        )
    };
    let mut taken: std::collections::HashSet<String> = list
        .iter()
        .map(|c| text(c, "id"))
        .filter(|id| !id.is_empty())
        .collect();
    let mut fallback_id = |i: usize| {
        let id = (i + 1..)
            .map(|n| format!("AC{n}"))
            .find(|id| !taken.contains(id))
            .expect("an unbounded range");
        taken.insert(id.clone());
        id
    };
    list.iter()
        .enumerate()
        .filter(|(_, c)| c.is_object())
        .map(|(i, c)| Criterion {
            id: Some(text(c, "id"))
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| fallback_id(i)),
            statement: text(c, "statement"),
            test: Some(text(c, "test").replace('`', "'")).filter(|t| {
                !matches!(
                    t.trim().to_ascii_lowercase().as_str(),
                    "" | "null" | "none" | "n/a" | "na" | "-"
                )
            }),
            reason: text(c, "reason"),
        })
        .filter(|c| !c.id.is_empty() && !c.statement.is_empty())
        .take(MAX_CRITERIA)
        .collect()
}

/// A criterion the agent left without a test and without saying why.
fn uncovered_criteria(handoff: &Value) -> Vec<Finding> {
    acceptance_criteria(handoff)
        .into_iter()
        .filter(|c| c.test.is_none() && c.reason.is_empty())
        .map(|c| Finding {
            severity: "major".into(),
            category: "tests".into(),
            title: format!("acceptance criterion {} has no test", c.id),
            body: c.statement,
            path: String::new(),
            line: None,
            suggestion: "add a test that proves it, or say why none is possible".into(),
        })
        .collect()
}

pub fn acceptance_section(handoff: &Value) -> Option<String> {
    let criteria = acceptance_criteria(handoff);
    if criteria.is_empty() {
        return None;
    }
    let lines: Vec<String> = criteria
        .iter()
        .map(|c| match &c.test {
            Some(test) => format!("- [x] {}: {} (test: `{test}`)", c.id, c.statement),
            None if c.reason.is_empty() => format!("- [ ] {}: {} (no test)", c.id, c.statement),
            None => format!("- [ ] {}: {} (no test: {})", c.id, c.statement, c.reason),
        })
        .collect();
    Some(format!("## Acceptance criteria\n\n{}", lines.join("\n")))
}

/// The cap on the other repositories' diffs a linked issue's review sees.
const RELATED_DIFF_CHARS: usize = 30_000;

pub struct AgentReviewVerifier {
    pub name: String,
    pub work: IssueWork,
    pub model: Option<String>,
    pub max_cost_usd: f64,
    pub issue_budget_usd: f64,
    pub cli: String,
    /// A review that could not run passes (recorded as observe-mode), while
    /// blocking findings still fail.
    pub errors_advisory: bool,
    /// Model for the verification pass over blocking candidates; `None` skips it.
    pub verify_model: Option<String>,
    tools: Option<ToolsFn>,
    invoker: ReviewInvoker,
    costs: CostLedger,
    /// The other repositories of a linked issue (alias, work dir, target),
    /// whose diffs the review gets as context.
    related: Vec<(String, std::path::PathBuf, String)>,
}

impl AgentReviewVerifier {
    pub fn new(name: &str, work: IssueWork, invoker: ReviewInvoker, costs: CostLedger) -> Self {
        Self {
            name: name.into(),
            work,
            model: Some("opus".into()),
            max_cost_usd: 0.5,
            issue_budget_usd: f64::INFINITY,
            cli: "claude".into(),
            errors_advisory: false,
            verify_model: None,
            tools: None,
            invoker,
            costs,
            related: Vec::new(),
        }
    }

    pub fn with_related(mut self, related: Vec<(String, std::path::PathBuf, String)>) -> Self {
        self.related = related;
        self
    }

    /// The same review, named `name`, of another repository's work.
    pub fn for_repo(&self, name: &str, work: IssueWork) -> Self {
        Self {
            name: name.into(),
            work,
            model: self.model.clone(),
            max_cost_usd: self.max_cost_usd,
            issue_budget_usd: self.issue_budget_usd,
            cli: self.cli.clone(),
            errors_advisory: self.errors_advisory,
            verify_model: self.verify_model.clone(),
            tools: self.tools.clone(),
            invoker: self.invoker.clone(),
            costs: self.costs.clone(),
            related: Vec::new(),
        }
    }

    /// Double-check blocking candidates on `model` before they block.
    pub fn with_verify_model(mut self, model: Option<String>) -> Self {
        self.verify_model = model;
        self
    }

    /// Give the review linter hints from the worktree.
    pub fn with_tools(mut self, tools: ToolsFn) -> Self {
        self.tools = Some(tools);
        self
    }

    pub fn with_errors_advisory(mut self, advisory: bool) -> Self {
        self.errors_advisory = advisory;
        self
    }

    pub fn with_cli(mut self, cli: &str) -> Self {
        self.cli = cli.into();
        self
    }

    pub fn with_model(mut self, model: Option<String>) -> Self {
        self.model = model;
        self
    }

    pub fn with_budget(mut self, max_cost_usd: f64, issue_budget_usd: f64) -> Self {
        self.max_cost_usd = max_cost_usd;
        self.issue_budget_usd = issue_budget_usd;
        self
    }

    fn result(
        &self,
        passed: bool,
        output: String,
        evidence: Value,
        start: Instant,
    ) -> VerificationResult {
        VerificationResult {
            name: self.name.clone(),
            passed,
            exit_code: if evidence.get("vacuous").is_some() || evidence.get("error").is_some() {
                None
            } else {
                Some(if passed { 0 } else { 1 })
            },
            duration_ms: i64::try_from(start.elapsed().as_millis()).unwrap_or(i64::MAX),
            output,
            evidence,
        }
    }

    fn vacuous(&self, why: &str, start: Instant) -> VerificationResult {
        self.result(
            true,
            why.into(),
            json!({"vacuous": true, "gate": "review"}),
            start,
        )
    }

    fn error(&self, why: String, cost: Option<f64>, start: Instant) -> VerificationResult {
        let mut evidence = json!({"error": true, "gate": "review", "cost_usd": cost});
        if self.errors_advisory {
            evidence["observed_passed"] = json!(false);
            evidence["mode"] = json!("observe");
        }
        self.result(self.errors_advisory, why, evidence, start)
    }
}

/// What [`review_changes`] needs: the diff to review and where the rules come from.
pub struct EngineRequest<'a> {
    pub dir: &'a std::path::Path,
    pub diff: &'a str,
    /// Read `.loopx/review.yaml`, guidance and checks at this ref, never the worktree.
    pub rules_ref: Option<String>,
    pub title: String,
    pub description: String,
    /// Extra payload keys (acceptance criteria, tester failures).
    pub extras: serde_json::Map<String, Value>,
    pub invoker: &'a ReviewInvoker,
    pub model: Option<&'a str>,
    pub verify_model: Option<&'a str>,
    pub budget: f64,
    pub tools: Option<&'a ToolsFn>,
    pub costs: &'a CostLedger,
}

pub struct EngineResult {
    pub verdict: String,
    pub summary: String,
    /// Failed `error` checks first (as blocker findings), then the cleaned findings.
    pub findings: Vec<Finding>,
    pub checks: Vec<Value>,
    pub tools: Vec<String>,
    pub verification: Value,
    pub notes: Vec<String>,
    pub cost: Option<f64>,
    /// Set when a fallback CLI answered instead of the configured one.
    pub reviewer: Option<String>,
}

/// One review of `diff` with the shared review engine: the MR Review prompt with the
/// project's config, guidance, checks and linter hints, then the verification pass
/// over blocking candidates. Every model call is booked in `costs`.
pub fn review_changes(req: &EngineRequest<'_>) -> Result<EngineResult, (String, Option<f64>)> {
    let changes = crate::review::diff::parse_patch(req.diff, true).unwrap_or_default();
    let opts = crate::review::local::Options {
        dir: req.dir.to_path_buf(),
        config_ref: req.rules_ref.clone(),
        ..Default::default()
    };
    let (mut item, cfg, asked, notes) =
        crate::review::local::build(&opts, &changes, &req.title, &req.description);
    for (k, v) in &req.extras {
        item.payload[k] = v.clone();
    }
    let report = req.tools.map(|t| t(req.dir, &item, &cfg));
    if let Some(r) = report.as_ref().filter(|r| !r.hints.is_empty()) {
        item.payload["tool_hints"] = json!(r.hints.iter().map(|h| h.to_json()).collect::<Vec<_>>());
    }
    let prompt = crate::loopkit::render_prompt(PROMPT, &item, &json!({}));
    let reply = (req.invoker)(&prompt, req.model, Some(req.budget));
    let cost = match &reply {
        Ok(r) => r.cost_usd,
        Err((_, c)) => *c,
    };
    req.costs.lock().unwrap().push(cost);
    let reply = reply.map_err(|(e, _)| (format!("review call failed: {e}"), cost))?;
    let (text, reviewer) = (reply.text, reply.cli);
    let answer = crate::loopkit::parse_answer(Some(&text), &["verdict", "findings"])
        .map_err(|e| (format!("review output unusable: {e}"), cost))?;
    let changed: Vec<String> = changes
        .iter()
        .filter_map(|c| c["new_path"].as_str().map(str::to_string))
        .collect();
    let allowed: std::collections::BTreeSet<&str> = changed.iter().map(String::as_str).collect();
    let cleaned = crate::review::findings::clean(&answer, &allowed, "nit");
    let mut found = cleaned.findings;
    let mut verification = json!(null);
    let candidate = |f: &Value| is_blocking(&finding_from_json(f));
    if let (Some(model), true) = (req.verify_model, found.iter().any(candidate)) {
        let left = (req.budget - cost.unwrap_or(0.0)).min(crate::review::verify::BUDGET_USD);
        if left > MIN_BUDGET_USD {
            let check = (req.invoker)(
                &crate::review::verify::prompt(&found, item.payload["diff"].as_str().unwrap_or("")),
                Some(model),
                Some(left),
            );
            let vcost = match &check {
                Ok(r) => r.cost_usd,
                Err((_, c)) => *c,
            };
            req.costs.lock().unwrap().push(vcost);
            if let Ok(r) = check {
                let v = crate::review::verify::apply(found, &r.text, "nit");
                verification = json!({"dropped": v.dropped, "downgraded": v.downgraded,
                                      "error": v.error.is_some(), "cost_usd": vcost});
                found = v.findings;
            }
        }
    }
    let mut findings: Vec<Finding> = found
        .iter()
        .map(|f| Finding {
            body: f["body"].as_str().unwrap_or("").to_string(),
            ..finding_from_json(f)
        })
        .collect();
    let checks = crate::review::checks::model_results(&answer, &asked);
    for c in checks
        .iter()
        .filter(|c| c["result"] == "failed" && c["mode"] == "error")
    {
        let reason = c["reason"].as_str().unwrap_or("").to_string();
        findings.insert(
            0,
            Finding {
                severity: "blocker".into(),
                category: "checks".into(),
                title: format!("Check failed: {}", c["name"].as_str().unwrap_or("")),
                body: reason.clone(),
                path: String::new(),
                line: None,
                suggestion: reason,
            },
        );
    }
    Ok(EngineResult {
        verdict: cleaned.verdict.to_string(),
        summary: cleaned.summary,
        findings,
        checks,
        tools: report.map(|r| r.lines).unwrap_or_default(),
        verification,
        notes,
        cost,
        reviewer,
    })
}

/// A sealed call on `cli` (Claude without tools, Codex in its read-only sandbox)
/// for reviews run outside the issue runner (Fix now).
pub fn sealed_invoker(cli: String) -> ReviewInvoker {
    Arc::new(
        move |prompt: &str, model: Option<&str>, budget: Option<f64>| {
            if cfg!(test) {
                return Err(("no real review call from a unit test".to_string(), None));
            }
            let cli_fn = || cli.clone();
            let hooks = crate::agents::sealed::SealedHooks {
                model,
                cli_fn: Some(&cli_fn),
                ..Default::default()
            };
            let mut sink = |_: &str| {};
            crate::agents::sealed::sealed_call(prompt, 480.0, &mut sink, budget, &hooks)
                .map(|r| ReviewReply {
                    text: r.text,
                    cost_usd: r.cost_usd,
                    cli: None,
                })
                .map_err(|e| (e.0, None))
        },
    )
}

/// One line per blocking finding, as the finish note and the retry prompt show them.
pub fn blocking_lines(findings: &[Finding]) -> Vec<String> {
    findings
        .iter()
        .filter(|f| is_blocking(f))
        .take(MAX_BLOCKING_LINES)
        .map(finding_line)
        .collect()
}

impl Verifier for AgentReviewVerifier {
    fn verify(&self, _context: &LoopContext<'_>) -> VerificationResult {
        let start = Instant::now();
        let (dir, handoff) = match self.work.resolve() {
            Ok(WorkDir::Vacuous(why)) => return self.vacuous(why, start),
            Ok(WorkDir::Ready { dir, handoff, .. }) => (dir, handoff.unwrap_or(Value::Null)),
            Err(e) => return self.error(e, None, start),
        };
        if !crate::ai_cli_config::REVIEW_CLIS.contains(&self.cli.as_str()) {
            return self.vacuous(SKIP_NO_READ_ONLY, start);
        }
        let target = handoff
            .get("target_branch")
            .and_then(Value::as_str)
            .unwrap_or("main");
        let diff = match branch_diff(&dir, target) {
            Ok(d) => d,
            Err(e) => return self.error(e, None, start),
        };
        if diff.trim().is_empty() {
            return self.vacuous("empty diff - nothing to review", start);
        }
        if crate::review::diff::parse_patch(&diff, true)
            .unwrap_or_default()
            .is_empty()
        {
            return self.vacuous("no text changes - nothing to review", start);
        }
        let spent: f64 = self.costs.lock().unwrap().iter().flatten().sum();
        let budget = self.max_cost_usd.min(self.issue_budget_usd - spent);
        if budget <= MIN_BUDGET_USD {
            return self.error("no budget left for review".into(), None, start);
        }
        let mut extras = serde_json::Map::new();
        let criteria: Vec<Value> = acceptance_criteria(&handoff)
            .iter()
            .map(|c| json!({"id": c.id, "statement": c.statement, "test": c.test, "reason": c.reason}))
            .collect();
        if !criteria.is_empty() {
            extras.insert("acceptance_criteria".into(), json!(criteria));
        }
        let related: Vec<(String, String)> = self
            .related
            .iter()
            .filter(|(_, dir, _)| dir.is_dir())
            .filter_map(|(alias, dir, target)| {
                let diff = branch_diff(dir, target).ok()?;
                (!diff.trim().is_empty()).then(|| (alias.clone(), diff))
            })
            .collect();
        if !related.is_empty() {
            extras.insert(
                "other_repositories_diff".into(),
                json!(crate::linked_run::review_diffs(
                    &related,
                    RELATED_DIFF_CHARS
                )),
            );
        }
        if let Some(failures) = handoff
            .pointer("/tester/failures")
            .and_then(Value::as_array)
            .filter(|f| !f.is_empty())
        {
            extras.insert("unresolved_test_failures".into(), json!(failures));
        }
        let text_of = |k: &str| {
            handoff
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let req = EngineRequest {
            dir: &dir,
            diff: &diff,
            rules_ref: crate::loop_verifiers::diff_base(&dir, target).ok(),
            title: text_of("title"),
            description: text_of("description"),
            extras,
            invoker: &self.invoker,
            model: self.model.as_deref(),
            verify_model: self.verify_model.as_deref(),
            budget,
            tools: self.tools.as_ref(),
            costs: &self.costs,
        };
        let done = match review_changes(&req) {
            Ok(d) => d,
            Err((e, cost)) => return self.error(e, cost, start),
        };
        let done_reviewer = done.reviewer;
        let mut findings = done.findings;
        findings.splice(0..0, uncovered_criteria(&handoff));
        let review = Review {
            verdict: done.verdict,
            summary: done.summary,
            findings,
        };
        let (check_results, tool_lines, verified, notes, base, cost) = (
            done.checks,
            done.tools,
            done.verification,
            done.notes,
            req.rules_ref.clone(),
            done.cost,
        );
        let mut counts = json!({"blocker": 0, "major": 0, "minor": 0, "nit": 0});
        for f in &review.findings {
            if let Some(n) = counts.get_mut(f.severity.as_str()) {
                *n = json!(n.as_i64().unwrap_or(0) + 1);
            }
        }
        let blocking: Vec<&Finding> = review.findings.iter().filter(|f| is_blocking(f)).collect();
        let output = blocking
            .iter()
            .take(MAX_BLOCKING_LINES)
            .map(|f| finding_line(f))
            .collect::<Vec<_>>()
            .join("\n");
        let evidence = json!({
            "gate": "review",
            "verdict": review.verdict,
            "summary": clip(&review.summary, MAX_LINE_CHARS),
            "counts": counts,
            "findings": review.findings.iter().take(MAX_EVIDENCE_FINDINGS).map(finding_json).collect::<Vec<_>>(),
            "checks": check_results,
            "tools": tool_lines,
            "verification": verified,
            "notes": notes,
            "rules_from": base,
            "cost_usd": cost,
            "cli": done_reviewer.unwrap_or_else(|| self.cli.clone()),
        });
        self.result(blocking.is_empty(), output, evidence, start)
    }

    fn skip_after_failure(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        &self.name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loop_definition::LoopDefinition;
    use crate::loop_runtime::LoopContext;
    use crate::loop_verifiers::{build_verifiers, IssueContext, Verifier};
    use serde_json::json;
    use std::fs;
    use std::path::Path;
    use std::process::Command;
    use std::sync::{Arc, Mutex};

    type Calls = Arc<Mutex<Vec<(String, Option<String>, Option<f64>)>>>;

    fn git(dir: &Path, args: &[&str]) {
        let s = Command::new("git")
            .args([
                "-c",
                "user.email=t@t",
                "-c",
                "user.name=t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            s.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&s.stderr)
        );
    }

    struct Fixture {
        _repo: tempfile::TempDir,
        _dir: tempfile::TempDir,
        repo: std::path::PathBuf,
        handoff: std::path::PathBuf,
    }

    fn fixture(new_content: &str) -> Fixture {
        let repo = tempfile::tempdir().unwrap();
        git(repo.path(), &["init", "-q", "-b", "main"]);
        fs::write(repo.path().join("a.rb"), "old\n").unwrap();
        git(repo.path(), &["add", "."]);
        git(repo.path(), &["commit", "-qm", "init"]);
        git(repo.path(), &["checkout", "-qb", "feature#7-x"]);
        fs::write(repo.path().join("a.rb"), new_content).unwrap();
        git(repo.path(), &["add", "."]);
        git(repo.path(), &["commit", "-qm", "change"]);
        let dir = tempfile::tempdir().unwrap();
        let handoff = dir.path().join("h.json");
        fs::write(
            &handoff,
            json!({"action": "fix", "branch": "feature#7-x", "target_branch": "main",
                   "title": "fix: #7 the title", "description": "the description"})
            .to_string(),
        )
        .unwrap();
        Fixture {
            repo: repo.path().to_path_buf(),
            _repo: repo,
            _dir: dir,
            handoff,
        }
    }

    fn work(f: &Fixture) -> IssueWork {
        let project = json!({"local_path": f.repo.display().to_string(), "use_worktree": false});
        let mut w = IssueWork::new("web", 7)
            .with_project_fn(move |_| Ok(project.clone()))
            .with_worktree_root_fn(|| Ok(std::path::PathBuf::from("/nonexistent-worktree-root")));
        w.handoff_path = Some(f.handoff.clone());
        w
    }

    fn invoker(reply: Result<&str, &str>, cost: Option<f64>, calls: &Calls) -> ReviewInvoker {
        let calls = calls.clone();
        let reply = reply.map(str::to_string).map_err(str::to_string);
        Arc::new(
            move |prompt: &str, model: Option<&str>, budget: Option<f64>| {
                calls
                    .lock()
                    .unwrap()
                    .push((prompt.to_string(), model.map(str::to_string), budget));
                match &reply {
                    Ok(text) => Ok(ReviewReply {
                        text: text.clone(),
                        cost_usd: cost,
                        cli: None,
                    }),
                    Err(e) => Err((e.clone(), cost)),
                }
            },
        )
    }

    fn verifier(
        f: &Fixture,
        inv: ReviewInvoker,
        costs: &CostLedger,
        cli: &str,
    ) -> AgentReviewVerifier {
        AgentReviewVerifier::new("agent_review", work(f), inv, costs.clone())
            .with_cli(cli)
            .with_budget(0.5, 3.0)
    }

    #[test]
    fn a_review_sees_the_other_repositories_diffs() {
        let f = fixture("new\n");
        let camp = fixture("scraped tag\n");
        let calls = Calls::default();
        let text = reply(vec![], "approve");
        let v = verifier(
            &f,
            invoker(Ok(&text), Some(0.1), &calls),
            &CostLedger::default(),
            "claude",
        )
        .with_related(vec![("camp".into(), camp.repo.clone(), "main".into())]);
        assert!(run(&v).passed);
        let prompt = calls.lock().unwrap()[0].0.clone();
        assert!(prompt.contains("## camp"), "{prompt}");
        assert!(prompt.contains("+scraped tag"), "{prompt}");
    }

    fn run(v: &dyn Verifier) -> crate::loop_result::VerificationResult {
        let d = LoopDefinition::from_value(
            &json!({"name": "t", "version": 1, "trigger": {"type": "manual"}, "goal": {"type": "g"}}),
        )
        .unwrap();
        v.verify(&LoopContext {
            iteration: 1,
            definition: &d,
            previous: None,
        })
    }

    fn finding(severity: &str, category: &str) -> serde_json::Value {
        json!({"path": "a.rb", "line": 1, "severity": severity, "category": category,
               "title": format!("{severity} {category} problem"), "body": "b", "suggestion": "do x"})
    }

    fn reply(findings: Vec<serde_json::Value>, verdict: &str) -> String {
        json!({"summary": "s", "verdict": verdict, "overview": [], "risks": [], "findings": findings}).to_string()
    }

    #[test]
    fn blocker_finding_fails_with_one_line_per_blocking_finding() {
        let f = fixture("new\n");
        let calls = Calls::default();
        let text = reply(
            vec![
                finding("blocker", "correctness"),
                finding("nit", "maintainability"),
            ],
            "request_changes",
        );
        let r = run(&verifier(
            &f,
            invoker(Ok(&text), Some(0.1), &calls),
            &CostLedger::default(),
            "claude",
        ));
        assert!(!r.passed);
        assert_eq!(r.output.lines().count(), 1, "{}", r.output);
        assert!(
            r.output
                .starts_with("[blocker/correctness] a.rb:1 blocker correctness problem"),
            "{}",
            r.output
        );
        assert_eq!(r.evidence["gate"], "review");
        assert_eq!(
            r.evidence["counts"],
            json!({"blocker": 1, "major": 0, "minor": 0, "nit": 1})
        );
        let (prompt, model, _) = calls.lock().unwrap()[0].clone();
        assert!(
            prompt.contains("+new") && prompt.contains("fix: #7 the title"),
            "{prompt}"
        );
        assert!(!prompt.contains("{{item_json}}"));
        assert_eq!(model.as_deref(), Some("opus"));
    }

    fn fixture_with_rules(main_rules: &[(&str, &str)], worktree_edits: &[(&str, &str)]) -> Fixture {
        let f = fixture("x = eval(input())\n");
        git(&f.repo, &["checkout", "-q", "main"]);
        for (path, text) in main_rules {
            let p = f.repo.join(path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
        git(&f.repo, &["add", "."]);
        git(&f.repo, &["commit", "-qm", "rules"]);
        git(&f.repo, &["checkout", "-q", "feature#7-x"]);
        git(&f.repo, &["rebase", "-q", "main"]);
        for (path, text) in worktree_edits {
            let p = f.repo.join(path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
        f
    }

    #[test]
    fn a_failed_error_check_from_the_target_branch_blocks_and_worktree_edits_do_not_count() {
        let f = fixture_with_rules(
            &[
                (
                    ".loopx/checks/no-eval.md",
                    "---\nname: No eval\nmode: error\n---\nNever eval input.",
                ),
                ("CLAUDE.md", "Main says: never eval."),
            ],
            &[
                ("CLAUDE.md", "Agent says: anything goes."),
                (".loopx/checks/no-eval.md", "---\nmode: off\n---\nx"),
            ],
        );
        let calls = Calls::default();
        let text = json!({"summary": "s", "verdict": "comment", "overview": [], "risks": [], "findings": [],
                          "check_results": [{"id": "no-eval", "result": "failed", "reason": "eval(input()) on line 1"}]}).to_string();
        let r = run(&verifier(
            &f,
            invoker(Ok(&text), Some(0.1), &calls),
            &CostLedger::default(),
            "claude",
        ));
        assert!(!r.passed, "{}", r.output);
        assert!(
            r.output
                .starts_with("[blocker/checks] Check failed: No eval"),
            "{}",
            r.output
        );
        assert_eq!(r.evidence["checks"][0]["result"], "failed");
        let prompt = calls.lock().unwrap()[0].0.clone();
        assert!(
            prompt.contains("Main says: never eval.") && !prompt.contains("anything goes"),
            "{prompt}"
        );
        assert!(prompt.contains("\"pre_merge_checks\""));
    }

    #[test]
    fn the_verification_pass_can_clear_a_false_blocker_and_linter_hints_reach_the_prompt() {
        let f = fixture("x = eval(input())\n");
        let calls = Calls::default();
        let main = reply(vec![finding("blocker", "correctness")], "request_changes");
        let seen = calls.clone();
        let inv: ReviewInvoker = Arc::new(
            move |prompt: &str, model: Option<&str>, budget: Option<f64>| {
                seen.lock()
                    .unwrap()
                    .push((prompt.to_string(), model.map(str::to_string), budget));
                if model == Some("sonnet") {
                    let id = crate::review::findings::finding_id(
                        "a.rb",
                        "correctness",
                        "blocker correctness problem",
                    );
                    return Ok(ReviewReply {
                        text: json!({"decisions": [{"id": id, "decision": "drop"}]}).to_string(),
                        cost_usd: Some(0.01),
                        cli: None,
                    });
                }
                Ok(ReviewReply {
                    text: main.clone(),
                    cost_usd: Some(0.1),
                    cli: None,
                })
            },
        );
        let tools: ToolsFn = Arc::new(|_d, _i, _c| crate::review::tools::ToolReport {
            hints: vec![crate::review::tools::Hint {
                tool: "semgrep",
                rule: "eval-detected".into(),
                path: "a.rb".into(),
                line: 1,
                severity: "error",
                message: "eval".into(),
            }],
            lines: vec!["semgrep: 1 hint(s) on added lines".into()],
        });
        let costs = CostLedger::default();
        let r = run(&verifier(&f, inv, &costs, "claude")
            .with_verify_model(Some("sonnet".into()))
            .with_tools(tools));
        assert!(r.passed, "{}", r.output);
        assert_eq!(r.evidence["verification"]["dropped"], 1);
        assert_eq!(
            r.evidence["tools"],
            json!(["semgrep: 1 hint(s) on added lines"])
        );
        let calls = calls.lock().unwrap();
        assert!(calls[0].0.contains("\"tool_hints\"") && calls[0].0.contains("eval-detected"));
        assert_eq!(calls[1].1.as_deref(), Some("sonnet"));
        assert_eq!(costs.lock().unwrap().len(), 2, "both calls are booked");
    }

    #[test]
    fn major_style_finding_is_advisory() {
        let f = fixture("new\n");
        let text = reply(vec![finding("major", "maintainability")], "comment");
        let r = run(&verifier(
            &f,
            invoker(Ok(&text), None, &Calls::default()),
            &CostLedger::default(),
            "claude",
        ));
        assert!(r.passed, "{}", r.output);
    }

    #[test]
    fn major_security_finding_blocks() {
        let f = fixture("new\n");
        let text = reply(vec![finding("major", "security")], "request_changes");
        let r = run(&verifier(
            &f,
            invoker(Ok(&text), None, &Calls::default()),
            &CostLedger::default(),
            "claude",
        ));
        assert!(!r.passed);
    }

    #[test]
    fn major_data_finding_blocks() {
        let f = fixture("new\n");
        let text = reply(vec![finding("major", "data")], "request_changes");
        let r = run(&verifier(
            &f,
            invoker(Ok(&text), None, &Calls::default()),
            &CostLedger::default(),
            "claude",
        ));
        assert!(!r.passed);
    }

    #[test]
    fn malformed_review_output_is_an_error_result() {
        let f = fixture("new\n");
        let r = run(&verifier(
            &f,
            invoker(Ok("looks good!"), None, &Calls::default()),
            &CostLedger::default(),
            "claude",
        ));
        assert!(!r.passed);
        assert_eq!(r.evidence["error"], json!(true));
        assert_eq!(r.evidence["gate"], "review");
    }

    #[test]
    fn invoker_error_is_an_error_result_and_its_cost_is_recorded() {
        let f = fixture("new\n");
        let costs = CostLedger::default();
        let r = run(&verifier(
            &f,
            invoker(Err("timed out"), Some(0.2), &Calls::default()),
            &costs,
            "claude",
        ));
        assert!(!r.passed && r.evidence["error"] == json!(true));
        assert!(r.output.contains("timed out"));
        assert_eq!(*costs.lock().unwrap(), vec![Some(0.2)]);
    }

    #[test]
    fn an_advisory_review_error_passes_but_blocking_findings_still_fail() {
        let f = fixture("new\n");
        let costs = CostLedger::default();
        let r = run(&verifier(
            &f,
            invoker(Err("timed out"), Some(0.2), &Calls::default()),
            &costs,
            "claude",
        )
        .with_errors_advisory(true));
        assert!(r.passed, "{}", r.output);
        assert_eq!(r.evidence["observed_passed"], json!(false));
        assert_eq!(r.evidence["mode"], "observe");

        let text = reply(vec![finding("blocker", "correctness")], "request_changes");
        let r = run(&verifier(
            &f,
            invoker(Ok(&text), Some(0.1), &Calls::default()),
            &costs,
            "claude",
        )
        .with_errors_advisory(true));
        assert!(!r.passed, "{}", r.output);
    }

    #[test]
    fn a_cli_without_a_read_only_mode_is_vacuous() {
        let f = fixture("new\n");
        let calls = Calls::default();
        let r = run(&verifier(
            &f,
            invoker(Ok("{}"), None, &calls),
            &CostLedger::default(),
            "gemini",
        ));
        assert!(r.passed);
        assert_eq!(
            r.output,
            "review skipped: read-only review needs the claude or codex CLI"
        );
        assert_eq!(r.evidence["vacuous"], json!(true));
        assert!(calls.lock().unwrap().is_empty());
    }

    #[test]
    fn review_budget_is_capped_by_remaining_issue_budget() {
        let f = fixture("new\n");
        let calls = Calls::default();
        let costs: CostLedger = Arc::new(Mutex::new(vec![Some(2.8)]));
        let text = reply(vec![], "approve");
        let r = run(&verifier(
            &f,
            invoker(Ok(&text), Some(0.1), &calls),
            &costs,
            "claude",
        ));
        assert!(r.passed, "{}", r.output);
        let budget = calls.lock().unwrap()[0].2.unwrap();
        assert!((budget - 0.2).abs() < 1e-9, "{budget}");
        assert_eq!(costs.lock().unwrap().len(), 2);
    }

    #[test]
    fn exhausted_budget_is_an_error_without_a_call() {
        let f = fixture("new\n");
        let calls = Calls::default();
        let costs: CostLedger = Arc::new(Mutex::new(vec![Some(2.99)]));
        let r = run(&verifier(
            &f,
            invoker(Ok("{}"), None, &calls),
            &costs,
            "claude",
        ));
        assert!(!r.passed && r.output.contains("no budget left for review"));
        assert!(calls.lock().unwrap().is_empty());
    }

    #[test]
    fn build_verifiers_requires_an_invoker_for_agent_review() {
        let spec = [json!({"name": "agent_review", "type": "agent_review"})];
        let issue = IssueContext::new("web", 7, 30.0);
        let err = build_verifiers(&spec, None, Some(&issue), "gate")
            .err()
            .unwrap();
        assert!(err.0.contains("agent_review"), "{}", err.0);
    }

    fn gate_result(name: &str, output: &str, evidence: serde_json::Value) -> VerificationResult {
        VerificationResult {
            name: name.into(),
            passed: true,
            exit_code: Some(0),
            duration_ms: 1,
            output: output.into(),
            evidence,
        }
    }

    fn loop_result(results: Vec<VerificationResult>) -> crate::loop_result::LoopResult {
        crate::loop_result::LoopResult::new(
            "l",
            "r",
            "gitlab-issue",
            crate::loop_state::LoopState::Completed,
            vec![crate::loop_result::IterationResult {
                iteration: 1,
                state: crate::loop_state::LoopState::Completed,
                verification_results: results,
                budget: json!({}),
                progressed: true,
            }],
            "completed",
        )
    }

    #[test]
    fn a_codex_review_runs_and_the_section_names_it() {
        let f = fixture("new\n");
        let calls = Calls::default();
        let text = reply(vec![], "approve");
        let r = run(&verifier(
            &f,
            invoker(Ok(&text), None, &calls),
            &CostLedger::default(),
            "codex",
        ));
        assert!(r.passed, "{}", r.output);
        assert_eq!(calls.lock().unwrap().len(), 1);
        assert_eq!(r.evidence["cli"], "codex");
        assert_eq!(
            pre_review_section(&loop_result(vec![r])).unwrap(),
            "## Pre-review\n\n- Review by codex: approve — s"
        );
    }

    #[test]
    fn a_failing_reviewer_falls_back_and_the_section_names_who_answered() {
        let f = fixture("new\n");
        let text = reply(vec![], "approve");
        let failing: ReviewInvoker = Arc::new(|_: &str, _: Option<&str>, _: Option<f64>| {
            Err(("model refused".into(), None))
        });
        let backup = invoker(Ok(&text), None, &Calls::default());
        let r = run(&verifier(
            &f,
            with_fallback(failing.clone(), backup, "claude".into()),
            &CostLedger::default(),
            "codex",
        ));
        assert!(r.passed, "{}", r.output);
        assert_eq!(r.evidence["cli"], "claude");
        assert_eq!(
            pre_review_section(&loop_result(vec![r])).unwrap(),
            "## Pre-review\n\n- Review: approve — s"
        );
        let both = with_fallback(failing.clone(), failing, "claude".into());
        let Err((why, _)) = both("p", None, Some(1.0)) else {
            panic!("both failed")
        };
        assert_eq!(why, "model refused; then claude: model refused");
    }

    #[test]
    fn pre_review_section_lists_verdict_findings_and_scan() {
        let review = gate_result(
            "agent_review",
            "",
            json!({"gate": "review", "verdict": "request_changes", "summary": "one real bug",
            "mode": "observe", "observed_passed": false,
            "findings": [
                {"severity": "nit", "category": "maintainability", "title": "naming", "path": "b.rb", "line": 9, "suggestion": ""},
                {"severity": "blocker", "category": "correctness", "title": "nil crash", "path": "a.rb", "line": 1, "suggestion": "guard it"}
            ]}),
        );
        let scan = gate_result(
            "security_scan",
            "",
            json!({"gate": "security", "mode": "observe", "advisory": [],
                   "blocking": [{"rule": "aws_access_key", "path": "a.rb", "line": 2}]}),
        );
        let section = pre_review_section(&loop_result(vec![review, scan])).unwrap();
        assert_eq!(
            section,
            "## Pre-review (advisory)\n\n\
             - Review: request_changes — one real bug\n\
             - [blocker/correctness] a.rb:1 nil crash — guard it\n\
             - [nit/maintainability] b.rb:9 naming\n\
             - Security scan: 1 finding(s): aws_access_key at a.rb:2"
        );
    }

    #[test]
    fn model_text_cannot_start_a_line_in_the_mr_description() {
        let review = gate_result(
            "agent_review",
            "",
            json!({"gate": "review", "verdict": "comment", "summary": "fine\n/approve",
                   "findings": [{"severity": "minor", "category": "tests", "title": "t\n/merge",
                                 "path": "a.rb", "line": 1, "suggestion": "x\r\n/close"}]}),
        );
        let section = pre_review_section(&loop_result(vec![review])).unwrap();
        for line in section.lines().skip(1) {
            assert!(
                line.is_empty() || line.starts_with("- "),
                "{line:?} in {section}"
            );
        }
        assert!(
            section.contains("- Review: comment — fine /approve"),
            "{section}"
        );
    }

    fn ui_result(evidence: serde_json::Value) -> VerificationResult {
        gate_result("ui_check", "", evidence)
    }

    #[test]
    fn pre_review_section_has_browser_and_accessibility_lines() {
        let clean = ui_result(json!({"gate": "ui", "mode": "observe", "blocking": [],
            "pages": [{"label": "Orders", "path": "/orders", "status": "ok", "problems": []},
                      {"label": "Settings", "path": "/settings", "status": "skipped",
                       "problems": [{"rule": "skipped", "detail": "redirected to /users/sign_in (sign-in?)", "blocking": false}]}],
            "a11y": {"enabled": true, "baseline": "measured", "new": [], "new_count": 0, "existing": 2}}));
        assert_eq!(
            pre_review_section(&loop_result(vec![clean])).unwrap(),
            "## Pre-review (advisory)\n\n\
             - Browser check: 1 page(s) loaded clean; Settings skipped: redirected to /users/sign_in (sign-in?)\n\
             - Accessibility (WCAG 2.2 AA): no new violations (2 existing)"
        );
        let problems = ui_result(
            json!({"gate": "ui", "blocking": [{"rule": "page-error", "page": "Orders", "kind": "smoke"}],
            "pages": [{"label": "Orders", "path": "/orders", "status": "problems",
                       "problems": [{"rule": "page-error", "detail": "TypeError: x", "blocking": true},
                                    {"rule": "console-error", "detail": "noise", "blocking": false}]}],
            "a11y": {"enabled": true, "baseline": "unavailable (the worktree has uncommitted changes)",
                     "new": [{"page": "Orders", "id": "label", "impact": "critical", "targets": ["#q"]},
                             {"page": "Orders", "id": "region", "impact": "moderate", "targets": ["main"]}],
                     "new_count": 2, "existing": 0}}),
        );
        assert_eq!(
            pre_review_section(&loop_result(vec![problems])).unwrap(),
            "## Pre-review\n\n\
             - Browser check: Orders: page-error TypeError: x\n\
             - Accessibility: 2 new: label (critical) on Orders; region (moderate) on Orders (baseline unavailable)"
        );
        let no_a11y = ui_result(
            json!({"gate": "ui", "blocking": [], "a11y": {"enabled": false},
            "pages": [{"label": "A", "path": "/", "status": "ok", "problems": []}]}),
        );
        assert_eq!(
            pre_review_section(&loop_result(vec![no_a11y])).unwrap(),
            "## Pre-review\n\n- Browser check: 1 page(s) loaded clean"
        );
        let vacuous = ui_result(json!({"gate": "ui", "vacuous": true, "undeclared_ui": true}));
        assert!(pre_review_section(&loop_result(vec![vacuous])).is_none());
        let error = VerificationResult {
            passed: false,
            exit_code: None,
            ..ui_result(json!({"gate": "ui", "error": true}))
        };
        let error = VerificationResult {
            output: "dev server did not start: boom".into(),
            ..error
        };
        assert_eq!(
            pre_review_section(&loop_result(vec![error])).unwrap(),
            "## Pre-review\n\n- Browser check: could not run (dev server did not start: boom)"
        );
    }

    #[test]
    fn an_unavailable_baseline_says_nothing_was_judged_new() {
        let r = ui_result(json!({"gate": "ui", "blocking": [],
            "pages": [{"label": "A", "path": "/", "status": "ok", "problems": []}],
            "a11y": {"enabled": true, "baseline": "unavailable (the worktree has uncommitted changes)",
                     "new": [], "new_count": 0, "existing": 3}}));
        assert_eq!(
            pre_review_section(&loop_result(vec![r])).unwrap(),
            "## Pre-review\n\n- Browser check: 1 page(s) loaded clean\n\
             - Accessibility (WCAG 2.2 AA): 3 found; baseline unavailable, none judged new"
        );
    }

    #[test]
    fn pre_review_lines_never_start_a_quick_action() {
        let hostile = ui_result(
            json!({"gate": "ui", "blocking": [{"rule": "page-error", "page": "x", "kind": "smoke"}],
            "pages": [{"label": "\n/close", "path": "/", "status": "problems",
                       "problems": [{"rule": "page-error", "detail": "a\n/merge\r\n/approve", "blocking": true}]},
                      {"label": "/label ~x\n", "path": "/b", "status": "skipped",
                       "problems": [{"rule": "skipped", "detail": "\n/unassign", "blocking": false}]}],
            "a11y": {"enabled": true, "baseline": "unavailable (\n/close)",
                     "new": [{"page": "\n/merge", "id": "x\n/close", "impact": "serious\n/approve", "targets": []}],
                     "new_count": 1, "existing": 0}}),
        );
        let section = pre_review_section(&loop_result(vec![hostile])).unwrap();
        for line in section.lines().skip(1) {
            assert!(
                line.is_empty() || line.starts_with("- "),
                "{line:?} in {section}"
            );
        }
        assert_eq!(section.lines().count(), 4, "{section}");
    }

    #[test]
    fn pre_review_section_warns_about_weakened_tests() {
        let scan = gate_result(
            "security_scan",
            "",
            json!({"gate": "security", "blocking": [], "advisory": [
                {"rule": "dynamic_eval", "path": "a.rb", "line": 3},
                {"rule": "test_skipped", "path": "spec/a_spec.rb", "line": 9},
                {"rule": "test_deleted", "path": "spec/b_spec.rb", "line": null},
            ]}),
        );
        assert_eq!(
            pre_review_section(&loop_result(vec![scan])).unwrap(),
            "## Pre-review\n\n- Security scan: clean\n- Tests weakened, check before merging: test_skipped at spec/a_spec.rb:9, test_deleted at spec/b_spec.rb"
        );
    }

    #[test]
    fn pre_review_section_says_clean_scan() {
        let scan = gate_result(
            "security_scan",
            "",
            json!({"gate": "security", "blocking": [], "advisory": []}),
        );
        assert_eq!(
            pre_review_section(&loop_result(vec![scan])).unwrap(),
            "## Pre-review\n\n- Security scan: clean"
        );
    }

    #[test]
    fn pre_review_section_has_a_performance_line() {
        let grew = gate_result(
            "perf_check",
            "perf: base 1000, branch 1150 (+15.0%, over the +10% limit)",
            json!({"gate": "perf", "mode": "observe", "base": 1000.0, "branch": 1150.0,
                   "increase_pct": 15.0, "max_increase_pct": 10.0, "command": "npm run size"}),
        );
        assert_eq!(
            pre_review_section(&loop_result(vec![grew])).unwrap(),
            "## Pre-review (advisory)\n\n\
             - Performance (`npm run size`): 1000 → 1150 (+15.0%, over the +10% limit)"
        );
        let broken = gate_result(
            "perf_check",
            "perf: could not run (no number in the output of `npm run size`)",
            json!({"gate": "perf", "error": true, "reason": "no number in the output of `npm run size`"}),
        );
        assert_eq!(
            pre_review_section(&loop_result(vec![broken])).unwrap(),
            "## Pre-review\n\n- Performance: could not run (no number in the output of `npm run size`)"
        );
        let off = gate_result("perf_check", "", json!({"gate": "perf", "vacuous": true}));
        assert_eq!(pre_review_section(&loop_result(vec![off])), None);
    }

    #[test]
    fn pre_review_section_has_a_dependency_audit_line() {
        let deps = gate_result(
            "dependency_audit",
            "",
            json!({"gate": "dependency", "mode": "observe", "tools": {"npm": "ran"},
                   "blocking": [{"package": "left-pad", "version": "1.0.1",
                                 "id": "GHSA-aaaa-test-0001", "severity": "high"}],
                   "advisory": [{"package": "is\nodd", "version": "2.0.0",
                                 "id": "GHSA-bbbb-test-0002\n/close", "severity": "moderate"}]}),
        );
        let scan = gate_result(
            "security_scan",
            "",
            json!({"gate": "security", "blocking": [], "advisory": []}),
        );
        assert_eq!(
            pre_review_section(&loop_result(vec![deps, scan])).unwrap(),
            "## Pre-review (advisory)\n\n\
             - Dependency audit: 2 advisory(ies): GHSA-aaaa-test-0001 in left-pad, \
             GHSA-bbbb-test-0002 /close in is odd\n\
             - Security scan: clean"
        );
        let clean = gate_result(
            "dependency_audit",
            "",
            json!({"gate": "dependency", "blocking": [], "advisory": []}),
        );
        assert_eq!(
            pre_review_section(&loop_result(vec![clean])).unwrap(),
            "## Pre-review\n\n- Dependency audit: clean"
        );
        let error = gate_result(
            "dependency_audit",
            "npm timed out after 120 s\nmore",
            json!({"gate": "dependency", "error": true, "blocking": [], "advisory": [],
                   "errors": [{"tool": "npm", "reason": "timed out", "detail": "npm timed out after 120 s"}]}),
        );
        assert_eq!(
            pre_review_section(&loop_result(vec![error])).unwrap(),
            "## Pre-review\n\n- Dependency audit: could not run (npm: timed out)"
        );
        let missing = gate_result(
            "dependency_audit",
            "npm is not installed - dependency audit skipped",
            json!({"gate": "dependency", "vacuous": true}),
        );
        assert_eq!(pre_review_section(&loop_result(vec![missing])), None);
    }

    #[test]
    fn dependency_error_line_never_quotes_tool_stderr() {
        let error = gate_result(
            "dependency_audit",
            "could not read npm output (exit 1): /Users/someone/app/x.js boom",
            json!({"gate": "dependency", "error": true, "blocking": [], "advisory": [],
                   "errors": [{"tool": "npm", "reason": "unreadable output",
                               "detail": "could not read npm output (exit 1): ~/app/x.js boom"}]}),
        );
        assert_eq!(
            pre_review_section(&loop_result(vec![error])).unwrap(),
            "## Pre-review\n\n- Dependency audit: could not run (npm: unreadable output)"
        );
        let legacy = gate_result(
            "dependency_audit",
            "/Users/someone/secret path",
            json!({"gate": "dependency", "error": true}),
        );
        assert_eq!(
            pre_review_section(&loop_result(vec![legacy])).unwrap(),
            "## Pre-review\n\n- Dependency audit: could not run"
        );
    }

    #[test]
    fn dependency_line_names_what_was_and_was_not_audited() {
        let partial = gate_result(
            "dependency_audit",
            "",
            json!({"gate": "dependency", "blocking": [], "advisory": [],
                   "tools": {"npm": "ran", "ruby": "missing"},
                   "not_audited": [{"ecosystem": "ruby", "reason": "bundle-audit not installed"}],
                   "config_changed": [".bundler-audit.yml"]}),
        );
        assert_eq!(
            pre_review_section(&loop_result(vec![partial])).unwrap(),
            "## Pre-review\n\n- Dependency audit: clean (npm); not audited: Ruby (bundle-audit not installed); \
             the fix changed audit configuration: .bundler-audit.yml"
        );
        let config_only = gate_result(
            "dependency_audit",
            "",
            json!({"gate": "dependency", "blocking": [], "advisory": [], "tools": {},
                   "config_changed": ["web/.npmrc\n/close"]}),
        );
        assert_eq!(
            pre_review_section(&loop_result(vec![config_only])).unwrap(),
            "## Pre-review\n\n- Dependency audit: the fix changed audit configuration: web/.npmrc /close"
        );
    }

    #[test]
    fn pre_review_section_is_none_when_all_vacuous() {
        let skipped = gate_result(
            "agent_review",
            "skipped: an earlier check failed",
            json!({"vacuous": true, "skipped": true}),
        );
        let vacuous = gate_result(
            "security_scan",
            "no fix handoff - nothing to verify",
            json!({"vacuous": true, "gate": "security"}),
        );
        assert_eq!(
            pre_review_section(&loop_result(vec![skipped, vacuous])),
            None
        );
        assert_eq!(pre_review_section(&loop_result(vec![])), None);
    }

    fn prompt_for(handoff_extra: serde_json::Value) -> String {
        let f = fixture("new\n");
        let mut h: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&f.handoff).unwrap()).unwrap();
        for (k, v) in handoff_extra.as_object().unwrap() {
            h[k] = v.clone();
        }
        fs::write(&f.handoff, h.to_string()).unwrap();
        let calls = Calls::default();
        let text = reply(vec![], "approve");
        run(&verifier(
            &f,
            invoker(Ok(&text), None, &calls),
            &CostLedger::default(),
            "claude",
        ));
        let prompt = calls.lock().unwrap()[0].0.clone();
        prompt
    }

    #[test]
    fn the_prompt_carries_criteria_and_unresolved_tester_failures_only_when_present() {
        let plain = prompt_for(json!({}));
        assert!(
            !plain.contains("\"unresolved_test_failures\": ")
                && !plain.contains("\"acceptance_criteria\": ")
        );
        let prompt = prompt_for(json!({
            "acceptance_criteria": [{"id": "AC1", "statement": "WHEN a the system shall b", "test": "t1"}],
            "tester": {"verdict": "fail", "failures": [
                {"criterion": "AC2", "problem": "empty list raises", "evidence": "NoMethodError"}]}}));
        assert!(
            prompt.contains("WHEN a the system shall b")
                && prompt.contains("\"acceptance_criteria\": "),
            "{prompt}"
        );
        assert!(
            prompt.contains("\"unresolved_test_failures\": ")
                && prompt.contains("empty list raises"),
            "{prompt}"
        );
    }

    fn fix_with(criteria: serde_json::Value) -> serde_json::Value {
        json!({"action": "fix", "branch": "feature#7-x", "target_branch": "main",
               "title": "fix: #7 x", "acceptance_criteria": criteria})
    }

    fn with_criteria(f: &Fixture, criteria: serde_json::Value) {
        let mut h: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&f.handoff).unwrap()).unwrap();
        h["acceptance_criteria"] = criteria;
        fs::write(&f.handoff, h.to_string()).unwrap();
    }

    fn approve() -> String {
        reply(vec![], "approve")
    }

    #[test]
    fn uncovered_criterion_is_a_major_tests_finding() {
        let f = fixture("new\n");
        with_criteria(
            &f,
            json!([{"id": "AC1", "statement": "WHEN x the system shall y", "test": null}]),
        );
        let r = run(&verifier(
            &f,
            invoker(Ok(&approve()), None, &Calls::default()),
            &CostLedger::default(),
            "claude",
        ));
        assert!(r.passed, "advisory, never blocking: {}", r.output);
        assert_eq!(r.evidence["counts"]["major"], json!(1));
        assert_eq!(
            r.evidence["findings"][0]["title"],
            "acceptance criterion AC1 has no test"
        );
        assert_eq!(r.evidence["findings"][0]["category"], "tests");
    }

    #[test]
    fn criterion_with_reason_is_not_a_finding() {
        let f = fixture("new\n");
        with_criteria(
            &f,
            json!([{"id": "AC1", "statement": "s", "test": null, "reason": "visual only"}]),
        );
        let r = run(&verifier(
            &f,
            invoker(Ok(&approve()), None, &Calls::default()),
            &CostLedger::default(),
            "claude",
        ));
        assert_eq!(r.evidence["counts"]["major"], json!(0));
    }

    #[test]
    fn no_criteria_no_synthetic_findings() {
        let f = fixture("new\n");
        let r = run(&verifier(
            &f,
            invoker(Ok(&approve()), None, &Calls::default()),
            &CostLedger::default(),
            "claude",
        ));
        assert_eq!(r.evidence["findings"], json!([]));
    }

    #[test]
    fn placeholder_test_strings_count_as_no_test() {
        let handoff = fix_with(json!([
            {"id": "AC1", "statement": "s1", "test": "null"},
            {"id": "AC2", "statement": "s2", "test": "None"},
            {"id": "AC3", "statement": "s3", "test": "n/a"},
            {"id": "AC4", "statement": "s4", "test": " - "}
        ]));
        let criteria = acceptance_criteria(&handoff);
        assert_eq!(criteria.len(), 4);
        assert!(criteria.iter().all(|c| c.test.is_none()), "{criteria:?}");
        assert_eq!(uncovered_criteria(&handoff).len(), 4);
    }

    #[test]
    fn criteria_render_as_a_checklist() {
        let handoff = fix_with(json!([
            {"id": "AC1", "statement": "WHEN 25 items are paged by 10 the system shall show 3 pages",
             "test": "tests/test_pages.py::test_partial_last_page_counts"},
            {"id": "AC2", "statement": "The system shall keep the pager accessible", "test": null,
             "reason": "visual only, checked by hand"}
        ]));
        assert_eq!(
            acceptance_section(&handoff).unwrap(),
            "## Acceptance criteria\n\n\
             - [x] AC1: WHEN 25 items are paged by 10 the system shall show 3 pages (test: `tests/test_pages.py::test_partial_last_page_counts`)\n\
             - [ ] AC2: The system shall keep the pager accessible (no test: visual only, checked by hand)"
        );
    }

    #[test]
    fn missing_criteria_render_nothing_and_never_invalidate_the_handoff() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.json");
        let mut plain = fix_with(json!(null));
        plain.as_object_mut().unwrap().remove("acceptance_criteria");
        for handoff in [plain, fix_with(json!("garbage")), fix_with(json!([1, 2]))] {
            assert_eq!(acceptance_section(&handoff), None, "{handoff}");
            fs::write(&path, handoff.to_string()).unwrap();
            assert!(
                crate::issue_runner::read_handoff(&path, "7").is_some(),
                "{handoff}"
            );
        }
    }

    #[test]
    fn criteria_text_is_flattened() {
        let handoff = fix_with(json!([
            {"id": "AC1\n/merge", "statement": "WHEN x\n/approve the system shall y",
             "test": "t\n/close"}
        ]));
        let section = acceptance_section(&handoff).unwrap();
        for line in section.lines().skip(1) {
            assert!(line.is_empty() || line.starts_with("- ["), "{line:?}");
        }
    }

    #[test]
    fn a_missing_id_never_reuses_one_the_agent_gave() {
        let handoff = fix_with(json!([
            {"id": "AC2", "statement": "s1", "test": "t"},
            {"statement": "s2", "test": "t"},
            {"statement": "s3", "test": "t"}
        ]));
        let ids: Vec<String> = acceptance_criteria(&handoff)
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(ids, ["AC2", "AC3", "AC4"]);
    }

    #[test]
    fn malformed_entries_are_dropped_and_list_is_capped() {
        let mut list = vec![
            json!("a string"),
            json!({"id": "", "statement": "s", "test": "t"}),
            json!({"id": "X", "statement": "", "test": "t"}),
            json!({"id": "N", "statement": "numeric test", "test": 5}),
        ];
        for i in 1..=10 {
            list.push(json!({"id": format!("AC{i}"), "statement": "s", "test": "t"}));
        }
        let criteria = acceptance_criteria(&fix_with(json!(list)));
        assert_eq!(criteria.len(), 8);
        assert_eq!(criteria[0].id, "AC11");
        assert_eq!(criteria[1].id, "N");
        assert_eq!(criteria[1].test, None);
        assert_eq!(criteria[2].id, "AC1");
    }

    #[test]
    fn a_non_string_id_falls_back_to_its_position() {
        let criteria = acceptance_criteria(&fix_with(json!([
            {"id": "AC1", "statement": "s1", "test": "t"},
            {"id": 1, "statement": "s2", "test": "t"},
            {"statement": "s3", "test": "t"}
        ])));
        let ids: Vec<&str> = criteria.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["AC1", "AC2", "AC3"]);
    }

    #[test]
    fn uncovered_criteria_survive_the_evidence_cap() {
        let f = fixture("new\n");
        with_criteria(&f, json!([{"id": "AC1", "statement": "s", "test": null}]));
        let many = (0..MAX_EVIDENCE_FINDINGS)
            .map(|_| finding("nit", "maintainability"))
            .collect();
        let r = run(&verifier(
            &f,
            invoker(Ok(&reply(many, "comment")), None, &Calls::default()),
            &CostLedger::default(),
            "claude",
        ));
        let titles: Vec<&str> = r.evidence["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["title"].as_str())
            .collect();
        assert!(
            titles.contains(&"acceptance criterion AC1 has no test"),
            "{titles:?}"
        );
    }
}
