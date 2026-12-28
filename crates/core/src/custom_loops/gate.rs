//! The only door a custom automation's agent has: `loopx automation-tool <name>
//! call <tool> '<json>'`. It checks every call against [`READ_TOOLS`] and the
//! automation's saved entry, limits web searches, and once a run has read
//! private data refuses to search, so text planted in a mail or an issue cannot
//! send that data out in a query. A Bot's routine may use only what its Bot may
//! use now.

use super::{Draft, READ_TOOLS};
use crate::bots::{self, conversation, Bots};
use crate::chat_tools::{self, Env, Mode, ToolError};
use crate::file_lock::update_locked;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub const MAX_SEARCHES: u32 = 5;
/// Each search's share of the run's budget; [`MAX_SEARCHES`] of them are half.
const SEARCH_SHARE: f64 = 0.1;
pub(crate) const SEARCH: &str = "web.search";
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
    /// What else the file holds, kept as it is: a Bot's turn has more in it.
    #[serde(flatten)]
    other: Map<String, Value>,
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

/// Whether the run read private data. Yes when its record cannot be read.
pub(crate) fn was_private(repo_root: &Path, name: &str, run_id: &str) -> bool {
    match std::fs::read_to_string(usage_path(repo_root, name, run_id)) {
        Ok(text) => serde_json::from_str::<Usage>(&text).map_or(true, |u| u.private),
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}

/// Beside the usage, not in it: a record that cannot be read must stay that way.
fn told_path(repo_root: &Path, name: &str, run_id: &str) -> PathBuf {
    usage_path(repo_root, name, run_id).with_extension("told")
}

/// Notes that the run of a Bot's routine told its Bot how it ended.
pub(crate) fn mark_told(repo_root: &Path, name: &str, run_id: &str) {
    if !valid_run_id(run_id) {
        return;
    }
    let path = told_path(repo_root, name, run_id);
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, ""));
    if let Err(e) = written {
        eprintln!("loopx: {}: {e}", path.display());
    }
}

/// Forgets [`mark_told`]: the run starts again, on another account or CLI.
pub(crate) fn clear_told(repo_root: &Path, name: &str, run_id: &str) {
    let path = told_path(repo_root, name, run_id);
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            eprintln!("loopx: {}: {e}", path.display());
        }
        _ => {}
    }
}

pub(crate) fn was_told(repo_root: &Path, name: &str, run_id: &str) -> bool {
    told_path(repo_root, name, run_id).exists()
}

/// The file with a run's or a Bot's turn's [`Usage`].
pub(crate) struct Record<'a> {
    pub path: &'a Path,
    /// The Bot whose turn it is, and the turn: once that is over, nothing is written.
    pub turn: Option<(&'a Bots, &'a str, &'a str)>,
}

impl Record<'_> {
    fn change(&self, f: impl FnOnce(&mut Usage) -> Result<(), String>) -> Result<(), String> {
        match self.turn {
            Some((bots, id, turn)) => conversation::locked(bots, id, || {
                bots::gate::in_turn(bots, id, turn)?;
                change(self.path, f)
            }),
            None => change(self.path, f),
        }
    }
}

/// Changes the usage under its lock. `f`'s error leaves it as it was.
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

/// What the agent's own session may spend of `budget_usd`; its searches get the rest.
pub fn session_budget(tools: &[String], budget_usd: f64) -> f64 {
    if tools.iter().any(|t| t == SEARCH) {
        budget_usd - search_cap(budget_usd) * f64::from(MAX_SEARCHES)
    } else {
        budget_usd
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

/// Whether the answers of `tool` are public.
pub(crate) fn is_public(tool: &str) -> bool {
    PUBLIC_TOOLS.contains(&tool)
}

pub(crate) fn allowed(entry_tools: &[String], tool: &str) -> bool {
    READ_TOOLS.contains(&tool)
        && entry_tools.iter().any(|t| t == tool)
        && chat_tools::tool_mode(tool) == Some(Mode::Read)
}

/// Runs one tool call for the run `run_id` of the automation `entry`. For a Bot's
/// routine `bot_tools` is what the Bot may use now, `None` once it is gone.
pub fn call(
    env: &Env,
    entry: &Value,
    run_id: &str,
    tool: &str,
    args_json: &str,
    search: SearchFn,
    bot_tools: Option<&[String]>,
) -> Value {
    match checked(env, entry, run_id, tool, args_json, search, bot_tools) {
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
    bot_tools: Option<&[String]>,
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
    if let Some(bot) = &draft.bot {
        let tools = bot_tools.ok_or_else(|| bots::gone(bot))?;
        if !allowed(tools, tool) {
            return Err(format!(
                "{tool} is not available to this routine: its Bot may not use it any more"
            ));
        }
    }
    let name = entry["name"].as_str().unwrap_or_default();
    let record = Record {
        path: &usage_path(&env.repo_root, name, run_id),
        turn: None,
    };
    guarded(env, &record, draft.budget_usd, tool, args_json, search)
}

/// Runs a tool the caller has found [`allowed`], and keeps the count of searches
/// and the private mark in `usage`: what this gate and the Bots' share.
pub(crate) fn guarded(
    env: &Env,
    usage: &Record,
    budget_usd: f64,
    tool: &str,
    args_json: &str,
    search: SearchFn,
) -> Result<Value, String> {
    if tool != SEARCH {
        if !is_public(tool) {
            // Recorded first: a search started meanwhile is already refused.
            usage.change(|u| {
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
    let cap = search_cap(budget_usd);
    usage.change(|u| {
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
        usage.change(|u| {
            u.search_cost_usd += cost - cap;
            Ok(())
        })?;
    }
    Ok(json!({"tool": tool, "result": value}))
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
