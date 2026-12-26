//! The only door a custom automation's agent has: `loopx automation-tool <name>
//! call <tool> '<json>'`. It checks every call against [`READ_TOOLS`] and the
//! automation's saved entry, limits web searches, and once a run has read
//! private data refuses to search, so text planted in a mail or an issue cannot
//! send that data out in a query.

use super::{Draft, READ_TOOLS};
use crate::chat_tools::{self, Env, Mode, ToolError};
use crate::file_lock::update_locked;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub const MAX_SEARCHES: u32 = 5;
/// Each search's share of the run's budget; [`MAX_SEARCHES`] of them are half.
const SEARCH_SHARE: f64 = 0.1;
const SEARCH: &str = "web.search";
/// Tools whose answers are public. Everything else marks the run private. A feed
/// call only takes a feed the user saved, so it cannot carry text out.
const PUBLIC_TOOLS: [&str; 2] = [SEARCH, "rss.read_feed"];

/// Runs one search under a cost cap: the result and what it cost, if known.
pub type SearchFn<'a> =
    &'a dyn Fn(&Map<String, Value>, f64) -> Result<(Value, Option<f64>), ToolError>;

/// What one run has done so far.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    pub private: bool,
    pub searches: u32,
    pub search_cost_usd: f64,
}

fn valid_run_id(run_id: &str) -> bool {
    !run_id.is_empty()
        && run_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn usage_path(repo_root: &Path, name: &str, run_id: &str) -> PathBuf {
    repo_root
        .join("outputs")
        .join("loops")
        .join(name)
        .join("usage")
        .join(format!("{run_id}.json"))
}

fn parse(text: &str) -> Usage {
    serde_json::from_str(text).unwrap_or_default()
}

pub fn read_usage(repo_root: &Path, name: &str, run_id: &str) -> Usage {
    std::fs::read_to_string(usage_path(repo_root, name, run_id))
        .map(|t| parse(&t))
        .unwrap_or_default()
}

/// Changes the run's usage under its lock. `f`'s error leaves it as it was.
fn change(path: &Path, f: impl FnOnce(&mut Usage) -> Result<(), String>) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    update_locked(path, |text| {
        let mut usage = parse(text);
        match f(&mut usage) {
            Ok(()) => (json!(usage).to_string(), Ok(())),
            Err(e) => (text.to_string(), Err(e)),
        }
    })
    .map_err(|e| format!("could not record the call: {e}"))?
}

/// The cost cap of each web search in a run with this budget.
pub fn search_cap(budget_usd: f64) -> f64 {
    budget_usd * SEARCH_SHARE
}

/// What the agent's own session may spend.
pub fn session_budget(draft: &Draft) -> f64 {
    if draft.tools.iter().any(|t| t == SEARCH) {
        draft.budget_usd - search_cap(draft.budget_usd) * f64::from(MAX_SEARCHES)
    } else {
        draft.budget_usd
    }
}

/// The tool list for the agent's prompt.
pub fn describe(tools: &[String]) -> String {
    let allowed: Vec<chat_tools::Tool> = chat_tools::tools()
        .iter()
        .filter(|t| allowed(tools, t.name))
        .copied()
        .collect();
    chat_tools::describe_in(&allowed)
}

fn allowed(entry_tools: &[String], tool: &str) -> bool {
    READ_TOOLS.contains(&tool)
        && entry_tools.iter().any(|t| t == tool)
        && chat_tools::tool_mode(tool) == Some(Mode::Read)
}

/// Runs one tool call for the run `run_id` of the automation `entry`.
pub fn call(
    env: &Env,
    entry: &Value,
    run_id: &str,
    tool: &str,
    args_json: &str,
    search: SearchFn,
) -> Value {
    match checked(env, entry, run_id, tool, args_json, search) {
        Ok(v) => v,
        Err(message) => json!({ "error": message }),
    }
}

fn checked(
    env: &Env,
    entry: &Value,
    run_id: &str,
    tool: &str,
    args_json: &str,
    search: SearchFn,
) -> Result<Value, String> {
    if !valid_run_id(run_id) {
        return Err("this command only works inside an automation run".into());
    }
    let draft = Draft::from_entry(entry).ok_or("this is not a custom automation")?;
    if !allowed(&draft.tools, tool) {
        return Err(format!(
            "{tool} is not available to this automation; it can use: {}",
            draft.tools.join(", ")
        ));
    }
    let name = entry["name"].as_str().unwrap_or_default();
    let path = usage_path(&env.repo_root, name, run_id);
    if tool != SEARCH {
        if !PUBLIC_TOOLS.contains(&tool) {
            // Recorded first: a search started meanwhile is already refused.
            change(&path, |u| {
                u.private = true;
                Ok(())
            })?;
        }
        return Ok(chat_tools::run(env, tool, args_json, ""));
    }
    let args = match serde_json::from_str::<Value>(args_json) {
        Ok(Value::Object(m)) => m,
        _ => return Err("Arguments must be a JSON object".into()),
    };
    let cap = search_cap(draft.budget_usd);
    change(&path, |u| {
        if u.private {
            return Err(
                "web.search must come before reading mail, calendar, issues or project notes, \
                 so nothing private can end up in a search. Finish without searching."
                    .into(),
            );
        }
        if u.searches >= MAX_SEARCHES {
            return Err(format!(
                "this run has used its {MAX_SEARCHES} web searches; finish with what you have"
            ));
        }
        u.searches += 1;
        u.search_cost_usd += cap;
        Ok(())
    })?;
    let (value, cost) = search(&args, cap).map_err(|e| match e {
        ToolError::Input(m) => m,
        _ => "web.search failed".into(),
    })?;
    if let Some(cost) = cost {
        // Booked at the cap above; now it is known.
        change(&path, |u| {
            u.search_cost_usd += cost - cap;
            Ok(())
        })?;
    }
    Ok(json!({"tool": tool, "result": value}))
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
