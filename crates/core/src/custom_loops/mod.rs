//! Automations a user made (Automations -> New automation, or chat): one
//! `loops.json` entry each, holding plain-language instructions, the read-only
//! tools they may use and a cost limit. [`crate::loop_plugins::custom`] runs them.
//! This module owns what such an entry may hold and every write to it.

pub mod describe;
pub mod gate;

use crate::loop_scheduler;
use crate::loops_config::{self, py_truthy};
use crate::run_queue::RunQueue;
use chrono::NaiveDateTime;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// Keeps user names clear of any built-in loop, present or future.
pub const NAME_PREFIX: &str = "custom-";
/// The entry point is this plus the entry's own name.
pub const ENTRY_PREFIX: &str = "custom:";
pub const MAX_LABEL_CHARS: usize = 60;
pub const MAX_DESCRIPTION_CHARS: usize = 300;
pub const MAX_INSTRUCTIONS_CHARS: usize = 4000;
pub const MAX_TOOLS: usize = 12;
pub const MIN_BUDGET_USD: f64 = 0.10;
pub const MAX_BUDGET_USD: f64 = 10.0;
pub const DEFAULT_BUDGET_USD: f64 = 1.0;
pub const MAX_CUSTOM: usize = 50;
const TIMEOUT_SECONDS: i64 = 900;

/// Everything a custom automation can ever call. All read-only: this list, not
/// the entry or `chat_tools.json`, is what keeps a run from writing anywhere.
pub const READ_TOOLS: [&str; 12] = [
    "gitlab.list_issues",
    "gitlab.read_issue",
    "gitlab.list_users",
    "github.read_issue",
    "github.read_pr",
    "mail.search",
    "mail.read",
    "calendar.list_events",
    "calendar.free_busy",
    "rss.read_feed",
    "web.search",
    "project_profile.read",
];

/// What the user decides about an automation.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub label: String,
    pub description: String,
    pub instructions: String,
    /// `None`: it runs only when started by hand.
    pub schedule: Option<Value>,
    pub tools: Vec<String>,
    /// Connector ids; empty means the default Slack webhook.
    pub notify: Vec<String>,
    pub budget_usd: f64,
}

/// A JSON value, or a string holding one (models often send the latter).
fn json_arg(args: &Map<String, Value>, key: &str) -> Result<Option<Value>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => serde_json::from_str(s)
            .map(Some)
            .map_err(|_| format!("{key} must be JSON")),
        Some(v) => Ok(Some(v.clone())),
    }
}

fn strings(value: Option<Value>, key: &str) -> Result<Vec<String>, String> {
    let bad = || format!("{key} must be a list of names");
    match value {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| v.as_str().map(str::to_string).ok_or_else(bad))
            .collect(),
        Some(_) => Err(bad()),
    }
}

impl Draft {
    /// A checked draft from a chat tool call's arguments.
    pub fn from_args(args: &Map<String, Value>) -> Result<Draft, String> {
        let text = |key: &str| {
            args.get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let budget_usd = match args.get("budget_usd") {
            None | Some(Value::Null) => DEFAULT_BUDGET_USD,
            Some(Value::String(s)) if s.trim().is_empty() => DEFAULT_BUDGET_USD,
            Some(Value::String(s)) => s
                .trim()
                .trim_start_matches('$')
                .parse()
                .map_err(|_| "budget_usd must be a number".to_string())?,
            Some(v) => v.as_f64().ok_or("budget_usd must be a number")?,
        };
        let draft = Draft {
            label: text("label"),
            description: text("description"),
            instructions: text("instructions"),
            schedule: json_arg(args, "schedule")?,
            tools: strings(json_arg(args, "tools")?, "tools")?,
            notify: strings(json_arg(args, "notify")?, "notify")?,
            budget_usd,
        };
        draft.validate()?;
        Ok(draft)
    }

    /// What a registry entry holds; `None` when it is not a custom automation.
    pub fn from_entry(entry: &Value) -> Option<Draft> {
        if !is_custom_entry(entry) {
            return None;
        }
        let custom = entry.get("custom")?.as_object()?;
        let text = |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or("").to_string();
        let list = |v: Option<&Value>| -> Vec<String> {
            v.and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        };
        Some(Draft {
            label: text(entry.get("label")),
            description: text(entry.get("description")),
            instructions: text(custom.get("instructions")),
            schedule: entry.get("schedule").filter(|s| py_truthy(s)).cloned(),
            tools: list(custom.get("tools")),
            notify: list(entry.get("notify")),
            budget_usd: custom
                .get("budget_usd")
                .and_then(Value::as_f64)
                .unwrap_or(DEFAULT_BUDGET_USD),
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        let chars = |s: &str| s.chars().count();
        if self.label.trim().is_empty() {
            return Err("Give the automation a name".into());
        }
        if chars(&self.label) > MAX_LABEL_CHARS {
            return Err(format!(
                "The name can have at most {MAX_LABEL_CHARS} characters"
            ));
        }
        if self.label.chars().any(char::is_control)
            || self.description.chars().any(char::is_control)
        {
            return Err("The name and description must each be one line".into());
        }
        if chars(&self.description) > MAX_DESCRIPTION_CHARS {
            return Err(format!(
                "The description can have at most {MAX_DESCRIPTION_CHARS} characters"
            ));
        }
        if self.instructions.trim().is_empty() {
            return Err("Write the instructions: what should it do?".into());
        }
        if chars(&self.instructions) > MAX_INSTRUCTIONS_CHARS {
            return Err(format!(
                "The instructions can have at most {MAX_INSTRUCTIONS_CHARS} characters"
            ));
        }
        if self.tools.is_empty() {
            return Err("Choose at least one thing it can use".into());
        }
        if let Some(bad) = self
            .tools
            .iter()
            .find(|t| !READ_TOOLS.contains(&t.as_str()))
        {
            return Err(format!(
                "{bad} cannot be used by an automation; choose from {}",
                READ_TOOLS.join(", ")
            ));
        }
        if self.tools.len() > MAX_TOOLS {
            return Err(format!("It can use at most {MAX_TOOLS} tools"));
        }
        if !(MIN_BUDGET_USD..=MAX_BUDGET_USD).contains(&self.budget_usd) {
            return Err(format!(
                "The limit per run must be between ${MIN_BUDGET_USD:.2} and ${MAX_BUDGET_USD:.0}"
            ));
        }
        if let Some(bad) = self
            .notify
            .iter()
            .find(|id| !loops_config::valid_connector_id(id))
        {
            return Err(format!("{bad} is not a connector id"));
        }
        if let Some(schedule) = &self.schedule {
            // It runs in a shell, so neither chat nor this form may set it.
            if schedule.get("precheck").is_some() {
                return Err("A custom automation cannot have a precheck command".into());
            }
            loops_config::check_schedule(schedule)?;
        }
        Ok(())
    }

    /// Writes the user's choices onto `entry`, leaving every other key alone.
    fn apply(&self, entry: &mut Map<String, Value>) {
        entry.insert("label".into(), json!(self.label.trim()));
        entry.insert("description".into(), json!(self.description.trim()));
        match &self.schedule {
            Some(s) => entry.insert("schedule".into(), s.clone()),
            None => entry.shift_remove("schedule"),
        };
        if self.notify.is_empty() {
            entry.shift_remove("notify");
        } else {
            entry.insert("notify".into(), json!(self.notify));
        }
        let mut tools: Vec<&String> = Vec::new();
        for t in &self.tools {
            if !tools.contains(&t) {
                tools.push(t);
            }
        }
        // Still without a place to send to: only turning it on settles that.
        let off_reason = entry
            .get("custom")
            .and_then(|c| c.get("off_reason"))
            .filter(|_| self.notify.is_empty())
            .cloned();
        let mut custom = json!({"instructions": self.instructions, "tools": tools, "budget_usd": self.budget_usd});
        if let Some(why) = off_reason {
            custom["off_reason"] = why;
        }
        entry.insert("custom".into(), custom);
    }
}

/// The files a custom automation lives in.
#[derive(Debug, Clone)]
pub struct Store {
    /// `loops.json`.
    pub config: PathBuf,
    /// The built-in registry, or `None` for the shipped one.
    pub template: Option<PathBuf>,
    /// The scheduler's state file.
    pub state: PathBuf,
}

impl Store {
    pub fn live() -> Store {
        Store::at(loops_config::default_config_path(), None)
    }

    pub fn at(config: PathBuf, template: Option<PathBuf>) -> Store {
        Store {
            state: state_beside(&config),
            config,
            template,
        }
    }

    fn list(&self) -> Result<Vec<Value>, String> {
        loops_config::list_loops(&self.config, self.template.as_deref()).map_err(|e| e.to_string())
    }

    /// The registry entry, when `name` is a custom automation.
    pub fn get(&self, name: &str) -> Option<Value> {
        self.list()
            .ok()?
            .into_iter()
            .find(|l| is_custom_entry(l) && l["name"] == name)
    }

    /// Every custom automation, in registry order.
    pub fn all(&self) -> Vec<Value> {
        let mut all = self.list().unwrap_or_default();
        all.retain(is_custom_entry);
        all
    }

    /// Reads, changes and writes the registry under its lock.
    fn change<T>(&self, f: impl FnOnce(&mut Vec<Value>) -> Result<T, String>) -> Result<T, String> {
        crate::file_lock::with_lock(&self.config, || {
            let mut loops = self.list()?;
            let out = f(&mut loops)?;
            loops_config::write_loops(&loops, &self.config).map_err(|e| e.to_string())?;
            Ok(out)
        })
        .map_err(|e| e.to_string())?
    }
}

/// The scheduler state that belongs to the registry at `config`.
pub(crate) fn state_beside(config: &Path) -> PathBuf {
    config.with_file_name("loop_scheduler_state.json")
}

pub fn is_custom(name: &str) -> bool {
    name.starts_with(NAME_PREFIX)
}

/// Whether the entry is run by the custom runner under its own name.
pub fn is_custom_entry(entry: &Value) -> bool {
    let text = |k: &str| entry.get(k).and_then(Value::as_str);
    match (text("name"), text("entry_point")) {
        (Some(name), Some(ep)) => is_custom(name) && ep.strip_prefix(ENTRY_PREFIX) == Some(name),
        _ => false,
    }
}

pub(crate) fn gone(name: &str) -> String {
    format!("There is no custom automation named {name}; it may have been deleted")
}

fn slug(label: &str) -> String {
    let mut out = String::new();
    for c in label.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(40).collect();
    match out.trim_matches('-') {
        "" => "automation".into(),
        s => s.into(),
    }
}

/// Makes `name` wait for its next scheduled time: a slot that already passed
/// today is not caught up, and one still ahead today does run.
pub(crate) fn wait_for_next_slot(
    name: &str,
    schedule: Option<&Value>,
    now: NaiveDateTime,
    state: &Path,
) {
    use chrono::Timelike;
    let Some(schedule) = schedule else { return };
    let int = |k: &str| schedule.get(k).and_then(Value::as_i64).unwrap_or(0);
    let hourly = schedule.get("frequency").and_then(Value::as_str) == Some("hourly");
    let passed = (i64::from(now.hour()), i64::from(now.minute())) >= (int("hour"), int("minute"));
    if hourly || passed {
        loop_scheduler::record_attempt(name, now, state);
    } else {
        loop_scheduler::forget_attempt(name, state);
    }
}

/// Adds the automation and returns the name it was given.
pub fn create(
    store: &Store,
    draft: &Draft,
    enabled: bool,
    now: NaiveDateTime,
) -> Result<String, String> {
    draft.validate()?;
    let name = store.change(|loops| {
        if loops.iter().filter(|l| is_custom_entry(l)).count() >= MAX_CUSTOM {
            return Err(format!(
                "There are already {MAX_CUSTOM} custom automations; delete one first"
            ));
        }
        let base = format!("{NAME_PREFIX}{}", slug(&draft.label));
        let taken = |n: &str| loops.iter().any(|l| l["name"] == n);
        let name = (1..)
            .map(|i| {
                if i == 1 {
                    base.clone()
                } else {
                    format!("{base}-{i}")
                }
            })
            .find(|n| !taken(n))
            .unwrap_or_default();
        // Before the entry exists, so no scheduler tick sees it without this.
        wait_for_next_slot(&name, draft.schedule.as_ref(), now, &store.state);
        let mut entry = Map::new();
        entry.insert("name".into(), json!(name));
        draft.apply(&mut entry);
        entry.insert("entry_point".into(), json!(format!("{ENTRY_PREFIX}{name}")));
        entry.insert("enabled".into(), json!(false));
        entry.insert("timeout_seconds".into(), json!(TIMEOUT_SECONDS));
        entry.insert("log_suffix".into(), json!(format!("-{name}")));
        entry.insert("emit_run_events".into(), json!(false));
        entry.insert("routes_notifications".into(), json!(true));
        loops.push(Value::Object(entry));
        Ok(name)
    })?;
    if enabled {
        // The usual switch, so it is pinned to the sidebar like any other.
        loops_config::set_enabled_at(&name, true, &store.config, store.template.as_deref(), now)?;
    }
    Ok(name)
}

/// Replaces what the user decided; the name, on/off and any other key stay.
pub fn update(store: &Store, name: &str, draft: &Draft, now: NaiveDateTime) -> Result<(), String> {
    draft.validate()?;
    store.change(|loops| {
        let entry = loops
            .iter_mut()
            .find(|l| is_custom_entry(l) && l["name"] == name)
            .and_then(Value::as_object_mut)
            .ok_or_else(|| gone(name))?;
        if entry.get("schedule") != draft.schedule.as_ref() {
            wait_for_next_slot(name, draft.schedule.as_ref(), now, &store.state);
        }
        draft.apply(entry);
        Ok(())
    })
}

/// Removes the automation with its pin, scheduler state, waiting run and output.
/// Refused while it runs. Its past runs stay in Insights.
pub fn delete(
    store: &Store,
    name: &str,
    queue: &RunQueue,
    repo_root: &Path,
    now: &str,
) -> Result<(), String> {
    if store.get(name).is_none() {
        return Err(gone(name));
    }
    let output = repo_root.join("outputs").join("loops").join(name);
    let snapshot = queue.snapshot(0);
    if snapshot.running.iter().any(|e| e.loop_name == name)
        || crate::file_lock::is_held(&output.join("run.lock"))
    {
        return Err("It is running now; stop it first, then delete it".into());
    }
    for entry in snapshot.queued.iter().filter(|e| e.loop_name == name) {
        queue.cancel(&entry.id, now).map_err(|e| e.to_string())?;
    }
    store.change(|loops| {
        loops.retain(|l| !(is_custom_entry(l) && l["name"] == name));
        Ok(())
    })?;
    // The entry is gone; leftovers below are harmless if one cannot be removed.
    let _ = crate::sidebar_pins::set_pinned(
        &crate::sidebar_pins::pins_path(&store.config),
        name,
        false,
        &[],
    );
    loop_scheduler::forget_attempt(name, &store.state);
    let _ = std::fs::remove_file(loop_scheduler::status_path_for_loop(name, Some(repo_root)));
    let _ = std::fs::remove_dir_all(output);
    Ok(())
}

/// How often it runs in a week, rounded up; `None` without a schedule.
pub fn runs_per_week(schedule: Option<&Value>) -> Option<u32> {
    let schedule = schedule?;
    let int = |k: &str| schedule.get(k).and_then(Value::as_u64);
    Some(match schedule.get("frequency").and_then(Value::as_str)? {
        "daily" => 7,
        "monthly" => 1,
        "hourly" => {
            let minutes =
                int("interval_minutes").or_else(|| int("interval_hours").map(|h| h * 60))?;
            u32::try_from((7 * 24 * 60u64).div_ceil(minutes.max(1))).ok()?
        }
        _ => match schedule.get("weekdays")? {
            Value::Array(days) => u32::try_from(days.len()).ok()?,
            _ => 7,
        },
    })
}

#[cfg(test)]
mod tests;
