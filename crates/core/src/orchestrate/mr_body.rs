//! The draft merge request's title and description for a finished orchestration.

use super::record::{Record, SubStatus};
use serde_json::Value;

const TITLE_CHARS: usize = 72;

/// `Draft: <the task's first line>`, cut to a readable length.
pub fn title(r: &Record) -> String {
    let first = r
        .task
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("Orchestrated change");
    let mut t: String = first.chars().take(TITLE_CHARS).collect();
    if first.chars().count() > TITLE_CHARS {
        t.push('…');
    }
    format!("Draft: {t}")
}

fn list(v: Option<&Value>, key: &str) -> Vec<String> {
    v.and_then(|r| r.get(key))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn text<'a>(v: Option<&'a Value>, key: &str) -> &'a str {
    v.and_then(|r| r.get(key))
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// The description: the task, each subtask's result, what did not land, the checks and
/// the cost.
pub fn body(r: &Record) -> String {
    let mut out = format!(
        "Orchestrated by LoopX (`{}`): {} subtask(s) worked in parallel and merged here.\n\n## Task\n\n{}\n",
        r.id,
        r.plan.len(),
        r.task.trim()
    );
    let mut merged = String::new();
    let mut not_merged = String::new();
    for s in &r.plan {
        let Some(st) = r.subtasks.get(&s.id) else {
            continue;
        };
        let rep = st.report.as_ref();
        if st.status == SubStatus::Succeeded {
            merged.push_str(&format!("\n### {} (`{}`)\n\n", s.title, s.id));
            let summary = text(rep, "summary");
            merged.push_str(if summary.is_empty() {
                "No report; its commits were merged."
            } else {
                summary
            });
            merged.push('\n');
            for (label, key) in [("Evidence", "evidence"), ("Open problems", "blockers")] {
                let items = list(rep, key);
                if !items.is_empty() {
                    merged.push_str(&format!("\n{label}:\n"));
                    for i in items {
                        merged.push_str(&format!("- {i}\n"));
                    }
                }
            }
            if !st.out_of_scope.is_empty() {
                merged.push_str(&format!(
                    "\n⚠️ Changed outside its planned paths: {}\n",
                    st.out_of_scope
                        .iter()
                        .map(|f| format!("`{f}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        } else {
            let status = match st.status {
                SubStatus::Failed => "failed",
                SubStatus::NeedsHuman => "needs a decision",
                SubStatus::Skipped => "skipped",
                SubStatus::Conflict => "merge conflict",
                _ => "not finished",
            };
            let why = [
                text(rep, "question"),
                text(rep, "summary"),
                st.note.as_deref().unwrap_or(""),
            ]
            .into_iter()
            .find(|t| !t.is_empty())
            .unwrap_or("");
            not_merged.push_str(&format!(
                "- **{}** (`{}`): {status}. {why}\n",
                s.title, s.id
            ));
        }
    }
    out.push_str("\n## Merged subtasks\n");
    out.push_str(if merged.is_empty() {
        "\nNone.\n"
    } else {
        &merged
    });
    if !not_merged.is_empty() {
        out.push_str("\n## Not merged\n\n");
        out.push_str(&not_merged);
    }
    if let Some(v) = &r.verify {
        let ok = v.get("ok").and_then(Value::as_bool).unwrap_or(false);
        out.push_str(&format!(
            "\n## Checks\n\n{}\n",
            if ok { "Passed." } else { "Failed (see below)." }
        ));
        let tail = text(Some(v), "output");
        if !tail.trim().is_empty() {
            out.push_str(&format!("\n```\n{}\n```\n", tail.trim()));
        }
    }
    out.push_str(&format!("\nAgent cost: ${:.2}\n", r.cost_usd));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestrate::record::{sample, SubState, Subtask};
    use serde_json::json;

    fn sub(id: &str) -> Subtask {
        Subtask {
            id: id.into(),
            title: format!("Title {id}"),
            prompt: "p".into(),
            may_edit: vec![],
            done_when: "d".into(),
            depends_on: vec![],
        }
    }

    fn st(status: SubStatus, report: Option<Value>) -> SubState {
        SubState {
            status,
            attempts: 1,
            pid: None,
            branch: "b".into(),
            worktree: None,
            cost_usd: 0.0,
            report,
            session: None,
            out_of_scope: vec![],
            note: None,
        }
    }

    #[test]
    fn the_title_is_a_short_draft_title() {
        let mut r = sample("20261220-141503-a3f9");
        r.task = "\n  Add CSV export\nwith details".into();
        assert_eq!(title(&r), "Draft: Add CSV export");
        r.task = "x".repeat(100);
        assert_eq!(title(&r).chars().count(), "Draft: ".len() + 73);
    }

    #[test]
    fn the_body_reports_every_subtask() {
        let mut r = sample("20261220-141503-a3f9");
        r.plan = vec![sub("api"), sub("ui"), sub("docs")];
        let mut api = st(
            SubStatus::Succeeded,
            Some(
                json!({"outcome":"succeeded","summary":"Added the endpoint","evidence":["cargo test api: 4 passed"],"blockers":["lint warns"]}),
            ),
        );
        api.out_of_scope = vec!["Cargo.lock".into()];
        r.subtasks.insert("api".into(), api);
        r.subtasks.insert(
            "ui".into(),
            st(
                SubStatus::NeedsHuman,
                Some(json!({"outcome":"needs_human","question":"Which icon?"})),
            ),
        );
        let mut docs = st(SubStatus::Skipped, None);
        docs.note = Some("depends on ui".into());
        r.subtasks.insert("docs".into(), docs);
        r.verify = Some(json!({"ok": false, "output": "1 test failed"}));
        r.cost_usd = 3.456;
        let b = body(&r);
        for want in [
            "Add a CSV export",
            "### Title api (`api`)",
            "Added the endpoint",
            "- cargo test api: 4 passed",
            "Open problems:\n- lint warns",
            "`Cargo.lock`",
            "**Title ui** (`ui`): needs a decision. Which icon?",
            "**Title docs** (`docs`): skipped. depends on ui",
            "Failed (see below)",
            "1 test failed",
            "$3.46",
        ] {
            assert!(b.contains(want), "missing {want:?} in\n{b}");
        }
    }
}
