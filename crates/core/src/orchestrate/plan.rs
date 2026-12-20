//! The planner's output: validation, the dependency graph, and the approval gate.

use super::config::Settings;
use super::record::{check_sub_id, SubState, SubStatus, Subtask};
use std::collections::{BTreeMap, BTreeSet};

/// The longest a subtask's prompt may be; the planner is told the same.
pub const MAX_PROMPT_CHARS: usize = 4_000;

#[derive(serde::Deserialize)]
struct RawPlan {
    subtasks: Vec<Subtask>,
}

/// Parses `{"subtasks": [...]}` and checks it; `Err` lists every problem, for the
/// planner's one retry.
pub fn parse_and_validate(text: &str, max_subtasks: usize) -> Result<Vec<Subtask>, Vec<String>> {
    let plan: RawPlan = serde_json::from_str(text.trim()).map_err(|e| {
        vec![format!(
            "the plan is not valid JSON of the required shape: {e}"
        )]
    })?;
    let subs = plan.subtasks;
    let mut errs = vec![];
    if subs.is_empty() {
        errs.push("the plan needs at least one subtask".to_string());
    }
    if subs.len() > max_subtasks {
        errs.push(format!(
            "the plan has {} subtasks; split into at most {max_subtasks}",
            subs.len()
        ));
    }
    let mut seen = BTreeSet::new();
    for s in &subs {
        if check_sub_id(&s.id).is_err() {
            errs.push(format!(
                "subtask id {:?} must be 1-24 lowercase letters, digits or dashes",
                s.id
            ));
        }
        if !seen.insert(s.id.as_str()) {
            errs.push(format!("duplicate subtask id {:?}", s.id));
        }
        for (field, value) in [
            ("title", &s.title),
            ("prompt", &s.prompt),
            ("done_when", &s.done_when),
        ] {
            if value.trim().is_empty() {
                errs.push(format!("subtask {:?} has an empty {field}", s.id));
            }
        }
        if s.prompt.chars().count() > MAX_PROMPT_CHARS {
            errs.push(format!(
                "subtask {:?} has a prompt over {MAX_PROMPT_CHARS} characters",
                s.id
            ));
        }
    }
    for s in &subs {
        for d in &s.depends_on {
            if !seen.contains(d.as_str()) {
                errs.push(format!(
                    "subtask {:?} depends on unknown subtask {d:?}",
                    s.id
                ));
            }
        }
    }
    if errs.is_empty() {
        if let Some(id) = in_cycle(&subs) {
            errs.push(format!("the dependencies form a cycle through {id:?}"));
        }
    }
    if errs.is_empty() {
        Ok(subs)
    } else {
        Err(errs)
    }
}

/// A subtask on a dependency cycle, if any (Kahn's algorithm).
fn in_cycle(subs: &[Subtask]) -> Option<String> {
    let mut left: Vec<&Subtask> = subs.iter().collect();
    let mut done: BTreeSet<&str> = BTreeSet::new();
    loop {
        let before = left.len();
        left.retain(|s| {
            let free = s.depends_on.iter().all(|d| done.contains(d.as_str()));
            if free {
                done.insert(&s.id);
            }
            !free
        });
        if left.is_empty() {
            return None;
        }
        if left.len() == before {
            return Some(left[0].id.clone());
        }
    }
}

/// Queued subtasks whose dependencies have all succeeded, in plan order.
pub fn ready(plan: &[Subtask], states: &BTreeMap<String, SubState>) -> Vec<String> {
    let status = |id: &str| states.get(id).map(|s| s.status);
    plan.iter()
        .filter(|s| status(&s.id) == Some(SubStatus::Queued))
        .filter(|s| {
            s.depends_on
                .iter()
                .all(|d| status(d) == Some(SubStatus::Succeeded))
        })
        .map(|s| s.id.clone())
        .collect()
}

/// Every subtask that depends on `id`, directly or through others, in plan order.
pub fn dependents(plan: &[Subtask], id: &str) -> Vec<String> {
    let mut hit: BTreeSet<&str> = BTreeSet::from([id]);
    loop {
        let before = hit.len();
        for s in plan {
            if s.depends_on.iter().any(|d| hit.contains(d.as_str())) {
                hit.insert(&s.id);
            }
        }
        if hit.len() == before {
            break;
        }
    }
    plan.iter()
        .filter(|s| s.id != id && hit.contains(s.id.as_str()))
        .map(|s| s.id.clone())
        .collect()
}

/// Whether a plan of `n` subtasks waits for the user before any worker starts.
pub fn gate_needed(n: usize, s: &Settings, ask: bool, approved: bool) -> bool {
    !approved
        && (ask
            || n > s.ask_above_workers
            || n as f64 * s.worker_budget_usd > s.ask_above_budget_usd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestrate::config::DEFAULTS;

    fn sub(id: &str, deps: &[&str]) -> String {
        format!(
            r#"{{"id":"{id}","title":"T {id}","prompt":"Do {id}","may_edit":["src/{id}/**"],"done_when":"tests pass","depends_on":{}}}"#,
            serde_json::to_string(deps).unwrap()
        )
    }

    fn plan_json(subs: &[String]) -> String {
        format!(r#"{{"subtasks":[{}]}}"#, subs.join(","))
    }

    #[test]
    fn a_valid_plan_parses_in_order() {
        let p = parse_and_validate(&plan_json(&[sub("api", &[]), sub("ui", &["api"])]), 6).unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[1].id, "ui");
        assert_eq!(p[1].depends_on, ["api"]);
        assert_eq!(p[0].may_edit, ["src/api/**"]);
        assert_eq!(
            parse_and_validate(&plan_json(&[sub("one", &[])]), 6)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn every_problem_is_listed() {
        let errs = |t: &str| parse_and_validate(t, 3).unwrap_err().join("\n");
        assert!(errs("not json").contains("JSON"));
        assert!(errs(r#"{"subtasks": []}"#).contains("at least one"));
        let four = plan_json(&[sub("a", &[]), sub("b", &[]), sub("c", &[]), sub("d", &[])]);
        assert!(errs(&four).contains("at most 3"), "{}", errs(&four));
        let e = errs(&plan_json(&[
            sub("a", &[]),
            sub("a", &[]),
            sub("Bad/Id", &["zz"]),
        ]));
        assert!(
            e.contains("duplicate") && e.contains("Bad/Id") && e.contains("zz"),
            "{e}"
        );
        let e = errs(&plan_json(&[sub("a", &["b"]), sub("b", &["a"])]));
        assert!(e.contains("cycle"), "{e}");
        assert!(errs(&plan_json(&[sub("a", &["a"])])).contains("cycle"));
        let empty = r#"{"subtasks":[{"id":"a","title":"","prompt":" ","done_when":""}]}"#;
        let e = errs(empty);
        assert!(
            e.contains("title") && e.contains("prompt") && e.contains("done_when"),
            "{e}"
        );
        let long = format!(
            r#"{{"subtasks":[{{"id":"a","title":"t","prompt":"{}","done_when":"d"}}]}}"#,
            "x".repeat(MAX_PROMPT_CHARS + 1)
        );
        assert!(errs(&long).contains("prompt"));
    }

    fn state(status: SubStatus) -> SubState {
        SubState {
            status,
            attempts: 0,
            pid: None,
            branch: String::new(),
            worktree: None,
            cost_usd: 0.0,
            report: None,
            session: None,
            out_of_scope: vec![],
            note: None,
        }
    }

    #[test]
    fn ready_follows_the_graph_and_dependents_are_transitive() {
        let p = parse_and_validate(
            &plan_json(&[
                sub("a", &[]),
                sub("b", &[]),
                sub("c", &["a"]),
                sub("d", &["c", "b"]),
            ]),
            6,
        )
        .unwrap();
        let mut st: BTreeMap<String, SubState> = ["a", "b", "c", "d"]
            .iter()
            .map(|i| (i.to_string(), state(SubStatus::Queued)))
            .collect();
        assert_eq!(ready(&p, &st), ["a", "b"]);
        st.get_mut("a").unwrap().status = SubStatus::Succeeded;
        st.get_mut("b").unwrap().status = SubStatus::Running;
        assert_eq!(ready(&p, &st), ["c"]);
        st.get_mut("c").unwrap().status = SubStatus::Succeeded;
        st.get_mut("b").unwrap().status = SubStatus::Failed;
        assert!(
            ready(&p, &st).is_empty(),
            "a failed dependency never unblocks"
        );
        assert_eq!(dependents(&p, "a"), ["c", "d"]);
        assert_eq!(dependents(&p, "b"), ["d"]);
        assert!(dependents(&p, "d").is_empty());
    }

    #[test]
    fn the_gate_trips_on_count_or_budget_unless_approved() {
        let s = DEFAULTS;
        assert!(!gate_needed(2, &s, false, false), "2 × $2 = $4");
        assert!(gate_needed(3, &s, false, false), "3 × $2 = $6 is above $5");
        let cheap = Settings {
            worker_budget_usd: 1.0,
            ..s
        };
        assert!(!gate_needed(3, &cheap, false, false));
        assert!(gate_needed(4, &cheap, false, false), "more than 3 workers");
        let pricey = Settings {
            worker_budget_usd: 2.5,
            ..s
        };
        assert!(
            !gate_needed(2, &pricey, false, false),
            "2 × 2.5 = 5 is not above 5"
        );
        assert!(
            gate_needed(3, &pricey, false, false),
            "3 × 2.5 = 7.5 is above 5"
        );
        assert!(gate_needed(1, &s, true, false), "--ask always asks");
        assert!(
            !gate_needed(6, &s, true, true),
            "approved (or --yes) never asks"
        );
        let always = Settings {
            ask_above_workers: 0,
            ..s
        };
        assert!(gate_needed(1, &always, false, false));
    }
}
