//! `loopx project lesson`: durable cross-run lessons per GitLab project, stored in the
//! project's cache entry under `_memory.fix_learnings`.

use loopx_core::gitlab_cache;
use loopx_core::pyjson;
use serde_json::{json, Value};
use std::process::ExitCode;

const MEMORY_KEY: &str = "fix_learnings";

/// `loopx project lesson list <project>`: the lessons as a JSON array.
pub fn list(instance: &str, project_id: &str) -> ExitCode {
    println!(
        "{}",
        pyjson::to_string_pretty(&Value::Array(learnings(instance, project_id)))
    );
    ExitCode::SUCCESS
}

/// `loopx project lesson add <project> <lesson> [--from-issue N] [--tags a,b]`.
pub fn add(
    instance: &str,
    project_id: &str,
    lesson: &str,
    from_issue: Option<u64>,
    tags: Option<&str>,
) -> ExitCode {
    match append(instance, project_id, lesson, from_issue, tags) {
        Ok(()) => {
            println!("OK");
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::from(1)
        }
    }
}

fn learnings(instance: &str, project_id: &str) -> Vec<Value> {
    let project = gitlab_cache::read_json(&gitlab_cache::project_path(instance, project_id));
    project
        .pointer(&format!("/_memory/{MEMORY_KEY}"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn entry(lesson: &str, from_issue: Option<u64>, tags: Option<&str>) -> Value {
    let mut entry = json!({ "lesson": lesson });
    if let Some(iid) = from_issue {
        entry["issue_iid"] = json!(iid);
    }
    if let Some(tags) = tags.filter(|t| !t.is_empty()) {
        entry["tags"] = json!(tags.split(',').collect::<Vec<_>>());
    }
    entry
}

fn append(
    instance: &str,
    project_id: &str,
    lesson: &str,
    from_issue: Option<u64>,
    tags: Option<&str>,
) -> Result<(), String> {
    let mut all = learnings(instance, project_id);
    all.push(entry(lesson, from_issue, tags));
    gitlab_cache::annotate_project(instance, project_id, MEMORY_KEY, Value::Array(all))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_keeps_the_old_shape() {
        assert_eq!(
            entry("x", Some(7), Some("a,b")),
            json!({"lesson": "x", "issue_iid": 7, "tags": ["a", "b"]})
        );
        assert_eq!(entry("x", None, Some("")), json!({"lesson": "x"}));
    }
}
