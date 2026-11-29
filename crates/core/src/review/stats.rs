//! Review quality from the MR Review findings ledgers: how many findings were posted,
//! how many the next commits addressed, and how many drew replies.

use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReviewStats {
    pub mrs: usize,
    pub findings: usize,
    pub addressed: usize,
    pub replied: usize,
    pub by_severity: BTreeMap<String, usize>,
}

impl ReviewStats {
    /// Share of findings a later commit addressed, `None` before any finding.
    pub fn addressed_rate(&self) -> Option<f64> {
        (self.findings > 0).then(|| self.addressed as f64 / self.findings as f64)
    }
}

pub fn compute(loops_root: &Path) -> ReviewStats {
    let dir = loops_root.join("mr-review-loop").join("findings");
    let mut s = ReviewStats::default();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let findings = v["findings"].as_array().cloned().unwrap_or_default();
        if findings.is_empty() {
            continue;
        }
        s.mrs += 1;
        for f in &findings {
            s.findings += 1;
            if f["status"] == "addressed" {
                s.addressed += 1;
            }
            if f["replies"].as_array().is_some_and(|r| !r.is_empty()) {
                s.replied += 1;
            }
            let sev = f["severity"].as_str().unwrap_or("minor").to_string();
            *s.by_severity.entry(sev).or_default() += 1;
        }
    }
    s
}

/// Emitted once per posted MR review: project, and each finding's severity and category.
pub const REVIEWED_EVENT: &str = "mr_review.reviewed";
/// A category this often in one project's week earns a suggested check.
pub const RECURRING: usize = 3;
const MAX_PROJECTS: usize = 5;
const MAX_CATEGORIES: usize = 3;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProjectWeek {
    pub project: String,
    pub reviews: usize,
    pub findings: usize,
    pub by_category: BTreeMap<String, usize>,
}

impl ProjectWeek {
    fn top_categories(&self) -> Vec<(&str, usize)> {
        let mut top: Vec<(&str, usize)> = self
            .by_category
            .iter()
            .map(|(c, n)| (c.as_str(), *n))
            .collect();
        top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        top
    }
}

/// Per-project totals from [`REVIEWED_EVENT`] events, most findings first.
pub fn weekly(events: &[Value]) -> Vec<ProjectWeek> {
    let mut by_project: BTreeMap<String, ProjectWeek> = BTreeMap::new();
    for e in events.iter().filter(|e| e["event_type"] == REVIEWED_EVENT) {
        let project = e["project"].as_str().unwrap_or("").to_string();
        let week = by_project
            .entry(project.clone())
            .or_insert_with(|| ProjectWeek {
                project,
                ..ProjectWeek::default()
            });
        week.reviews += 1;
        for f in e["data"]["findings"].as_array().into_iter().flatten() {
            week.findings += 1;
            let category = f["category"].as_str().unwrap_or("other").to_string();
            *week.by_category.entry(category).or_default() += 1;
        }
    }
    let mut weeks: Vec<ProjectWeek> = by_project.into_values().collect();
    weeks.sort_by(|a, b| b.findings.cmp(&a.findings).then(b.reviews.cmp(&a.reviews)));
    weeks
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The digest's weekly block (Slack mrkdwn), `None` when nothing was reviewed.
pub fn weekly_block(weeks: &[ProjectWeek]) -> Option<String> {
    if weeks.is_empty() {
        return None;
    }
    let text = |s: &str| crate::loopkit::chat_text(s, 120);
    let mut lines = vec!["*Review quality this week*".to_string()];
    let mut suggestions = Vec::new();
    for w in weeks.iter().take(MAX_PROJECTS) {
        let top = w.top_categories();
        let mut line = format!(
            "\u{2022} {}: {} reviewed, {}",
            text(&w.project),
            plural(w.reviews, "MR", "MRs"),
            plural(w.findings, "finding", "findings")
        );
        if !top.is_empty() {
            let shown: Vec<String> = top
                .iter()
                .take(MAX_CATEGORIES)
                .map(|(c, n)| format!("{} {n}", text(c)))
                .collect();
            line.push_str(&format!(" ({})", shown.join(", ")));
        }
        lines.push(line);
        for (c, n) in top.iter().filter(|(_, n)| *n >= RECURRING) {
            suggestions.push(format!(
                "\u{2022} {} came up {n} times in {}: consider a `.loopx/checks` rule or a `path_instructions` entry for it.",
                text(c),
                text(&w.project)
            ));
        }
    }
    if !suggestions.is_empty() {
        lines.push("_Suggested checks_".into());
        lines.extend(suggestions);
    }
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_findings_addressed_and_replied_across_ledgers() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(compute(d.path()), ReviewStats::default());
        let dir = d.path().join("mr-review-loop/findings");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("a.json"),
            r#"{"findings": [
            {"id": "1", "severity": "major", "status": "addressed"},
            {"id": "2", "severity": "minor", "status": "open", "replies": [{"note_id": 1}]}]}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("b.json"),
            r#"{"findings": [{"id": "3", "severity": "major", "status": "open"}]}"#,
        )
        .unwrap();
        std::fs::write(dir.join("empty.json"), r#"{"findings": []}"#).unwrap();
        let s = compute(d.path());
        assert_eq!((s.mrs, s.findings, s.addressed, s.replied), (2, 3, 1, 1));
        assert_eq!(s.by_severity["major"], 2);
        assert!((s.addressed_rate().unwrap() - 1.0 / 3.0).abs() < 1e-9);
    }

    fn reviewed(project: &str, findings: &[(&str, &str)]) -> Value {
        serde_json::json!({"event_type": REVIEWED_EVENT, "project": project, "data": {
            "findings": findings.iter().map(|(s, c)| serde_json::json!({"severity": s, "category": c})).collect::<Vec<_>>()}})
    }

    #[test]
    fn a_week_of_reviews_groups_findings_by_project_and_category() {
        let events = vec![
            reviewed(
                "g/app",
                &[("major", "correctness"), ("minor", "correctness")],
            ),
            reviewed(
                "g/app",
                &[("major", "correctness"), ("nit", "maintainability")],
            ),
            reviewed("g/lib", &[]),
            serde_json::json!({"event_type": "mr_review.gates_completed", "project": "g/app", "data": {}}),
        ];
        let weeks = weekly(&events);
        assert_eq!(weeks.len(), 2);
        assert_eq!(
            (
                weeks[0].project.as_str(),
                weeks[0].reviews,
                weeks[0].findings
            ),
            ("g/app", 2, 4)
        );
        assert_eq!(weeks[0].by_category["correctness"], 3);
        assert_eq!((weeks[1].reviews, weeks[1].findings), (1, 0));
    }

    #[test]
    fn the_weekly_block_lists_projects_and_suggests_a_check_for_recurring_categories() {
        assert_eq!(weekly_block(&[]), None);
        let block = weekly_block(&weekly(&[
            reviewed("g/app", &[("major", "correctness"); 3]),
            reviewed("g/lib", &[("minor", "performance")]),
        ]))
        .unwrap();
        assert!(block.starts_with("*Review quality this week*"), "{block}");
        assert!(
            block.contains("g/app: 1 MR reviewed, 3 findings (correctness 3)"),
            "{block}"
        );
        assert!(
            block.contains("g/lib: 1 MR reviewed, 1 finding (performance 1)"),
            "{block}"
        );
        assert!(
            block.contains("correctness came up 3 times in g/app"),
            "{block}"
        );
        assert!(!block.contains("performance came up"), "{block}");
    }
}
