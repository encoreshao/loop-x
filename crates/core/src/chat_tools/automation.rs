//! `automation.*`: a user's own automations ([`crate::custom_loops`]) from chat.
//! Creating or changing one always stops at the Approve card, which shows
//! everything it will do ([`facts`]).

use super::{Arg, Env, Mode, Tool, ToolError, ToolResult};
use crate::connectors::{self, Account, Connector, NOTIFY};
use crate::custom_loops::describe::{self, Facts, Tr};
use crate::custom_loops::{self, Draft, Store};
use serde_json::{json, Map, Value};

/// Write tools that always stop at the Approve card.
pub const ALWAYS_REVIEW: [&str; 2] = [CREATE, UPDATE];
pub const CREATE: &str = "automation.create";
pub const UPDATE: &str = "automation.update";

const FROM_SLACK: &str = "Automations cannot be created or changed from Slack. Tell the user to \
    open LoopX, go to Automations and choose New automation (or open the one to change).";

pub fn store(env: &Env) -> Store {
    Store::at(env.home_dir.join("loops.json"), None)
}

pub(crate) fn accounts(env: &Env) -> Vec<Account> {
    // An unreadable connectors.json counts as "no accounts".
    env.provider.list_accounts().unwrap_or_default()
}

/// Whether results can be sent to `a`.
pub fn can_notify(a: &Account) -> bool {
    a.enabled && connectors::get_type(&a.kind).is_some_and(|t| t.has_capability(NOTIFY))
}

/// The connector type `tool` needs and nobody has connected.
fn missing_connector(tool: &str, accounts: &[Account]) -> Option<&'static str> {
    let kind = super::tools()
        .iter()
        .find(|t| t.name == tool)?
        .connector_type?;
    (!accounts.iter().any(|a| a.enabled && a.kind == kind)).then_some(kind)
}

/// Whether what `tool` reads from is set up here.
pub fn connected(tool: &str, accounts: &[Account]) -> bool {
    missing_connector(tool, accounts).is_none()
}

/// Whether everything in `draft` exists here: its connectors and its targets.
pub fn check_setup(draft: &Draft, accounts: &[Account]) -> Result<(), String> {
    for tool in &draft.tools {
        if let Some(kind) = missing_connector(tool, accounts) {
            return Err(format!(
                "{tool} needs a {kind} connector; it can be added on the Connectors page"
            ));
        }
    }
    for id in &draft.notify {
        if !accounts.iter().any(|a| &a.id == id && can_notify(a)) {
            return Err(format!(
                "{id} is not a place results can be sent to; automation.list names them"
            ));
        }
    }
    Ok(())
}

pub(crate) fn draft_args(draft: &Draft) -> Map<String, Value> {
    let all = json!({
        "label": draft.label, "description": draft.description,
        "instructions": draft.instructions, "schedule": draft.schedule,
        "tools": draft.tools, "notify": draft.notify, "budget_usd": draft.budget_usd,
    });
    all.as_object().cloned().unwrap_or_default()
}

/// The draft a call describes and, for an update, what it is now.
pub fn drafts(
    env: &Env,
    tool: &str,
    args: &Map<String, Value>,
) -> Result<(Draft, Option<Draft>), String> {
    // The card has no line for it, and a card never hides what it approves.
    if args.get("schedule").is_some_and(|s| {
        s.get("max_late_minutes").is_some()
            || s.as_str().is_some_and(|s| s.contains("max_late_minutes"))
    }) {
        return Err("schedule cannot set max_late_minutes for an automation; leave it out".into());
    }
    if tool != UPDATE {
        return Ok((Draft::from_args(args)?, None));
    }
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let old = store(env)
        .get(name)
        .as_ref()
        .and_then(Draft::from_entry)
        .ok_or_else(|| custom_loops::gone(name))?;
    let mut merged = draft_args(&old);
    for (key, value) in args {
        match value {
            // Left out or left blank: it stays as it is.
            Value::Null => {}
            Value::String(s) if s.trim().is_empty() => {}
            Value::String(s) if key == "schedule" && s.trim() == "none" => {
                merged.insert(key.clone(), Value::Null);
            }
            v => {
                merged.insert(key.clone(), v.clone());
            }
        }
    }
    let draft = Draft {
        // It stays whose it is, whatever the call says.
        bot: old.bot.clone(),
        ..Draft::from_args(&merged)?
    };
    Ok((draft, Some(old)))
}

/// What the call will do, for its card. `None` when it cannot run any more.
pub fn facts(env: &Env, tool: &str, args: &Map<String, Value>, tr: Tr) -> Option<Facts> {
    let (draft, old) = drafts(env, tool, args).ok()?;
    let cli = crate::ai_cli_config::get_selected_cli(&env.home_dir.join("ai_cli.json"));
    Some(describe::facts(
        &draft,
        old.as_ref(),
        &accounts(env),
        &cli,
        tr,
    ))
}

/// The approval text for `tool`; `None` for any tool that is not one of these.
pub(crate) fn summary(env: &Env, tool: &str, args: &Map<String, Value>) -> Option<String> {
    ALWAYS_REVIEW
        .contains(&tool)
        .then(|| facts(env, tool, args, &describe::english))
        .flatten()
        .map(|f| f.text())
}

fn check(env: &Env, tool: &str, args: &Map<String, Value>) -> Result<(), ToolError> {
    if env.from_slack {
        return Err(ToolError::input(FROM_SLACK));
    }
    let (draft, _) = drafts(env, tool, args).map_err(ToolError::input)?;
    check_setup(&draft, &accounts(env)).map_err(ToolError::input)
}

pub(crate) fn checks() -> Vec<(&'static str, super::Check)> {
    vec![
        (CREATE, |e, _, a| check(e, CREATE, a)),
        (UPDATE, |e, _, a| check(e, UPDATE, a)),
    ]
}

fn now() -> chrono::NaiveDateTime {
    chrono::Local::now().naive_local()
}

/// Adds the automation a create call describes; returns its name.
pub fn create_as(env: &Env, args: &Map<String, Value>, enabled: bool) -> Result<String, String> {
    let (draft, _) = drafts(env, CREATE, args)?;
    check_setup(&draft, &accounts(env))?;
    custom_loops::create(&store(env), &draft, enabled, now())
}

fn made(name: &str) -> Value {
    json!({"name": name, "web_url": format!("/loops/{name}")})
}

fn create(env: &Env, _c: Option<&dyn Connector>, args: &Map<String, Value>) -> ToolResult {
    create_as(env, args, true)
        .map(|name| made(&name))
        .map_err(ToolError::input)
}

fn update(env: &Env, _c: Option<&dyn Connector>, args: &Map<String, Value>) -> ToolResult {
    let name = super::req_str(args, "name")?.trim().to_string();
    let (draft, _) = drafts(env, UPDATE, args).map_err(ToolError::input)?;
    check_setup(&draft, &accounts(env)).map_err(ToolError::input)?;
    custom_loops::update(&store(env), &name, &draft, now()).map_err(ToolError::input)?;
    Ok(made(&name))
}

fn list(env: &Env, _c: Option<&dyn Connector>, _args: &Map<String, Value>) -> ToolResult {
    let all: Vec<Value> = store(env)
        .all()
        .iter()
        .filter_map(|entry| {
            let mut row = draft_args(&Draft::from_entry(entry)?);
            row.insert("name".into(), entry["name"].clone());
            row.insert("enabled".into(), entry["enabled"].clone());
            Some(Value::Object(row))
        })
        .collect();
    let accounts = accounts(env);
    let targets: Vec<Value> = accounts
        .iter()
        .filter(|a| can_notify(a))
        .map(|a| json!({"id": a.id, "label": a.label, "type": a.kind}))
        .collect();
    let usable: Vec<&str> = custom_loops::READ_TOOLS
        .into_iter()
        .filter(|t| missing_connector(t, &accounts).is_none())
        .collect();
    Ok(json!({"automations": all, "notify_targets": targets, "usable_tools": usable}))
}

static NO_ARGS: [Arg; 0] = [];
static CREATE_ARGS: [Arg; 7] = [
    Arg::req("label"),
    Arg::req("instructions"),
    Arg::req_json("tools"),
    Arg::opt_json("schedule"),
    Arg::opt_json("notify"),
    Arg::opt_num("budget_usd"),
    Arg::opt("description"),
];
static UPDATE_ARGS: [Arg; 8] = [
    Arg::req("name"),
    Arg::opt("label"),
    Arg::opt("instructions"),
    Arg::opt_json("tools"),
    Arg::opt_json("schedule"),
    Arg::opt_json("notify"),
    Arg::opt_num("budget_usd"),
    Arg::opt("description"),
];

pub(crate) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "automation.list",
            description: "List the automations the user made (name, on or off, instructions, schedule, tools, limit), the places results can be sent to (notify_targets) and the tools a new one can use (usable_tools)",
            args: &NO_ARGS,
            mode: Mode::Local,
            connector_type: None,
            handler: list,
            select: None,
        },
        Tool {
            name: CREATE,
            description: "Make a new automation that follows instructions on a schedule and sends the user the result; it can only read and report (label: a short name; instructions: everything it must do, complete on its own, since each run sees only this text; tools: JSON list of names from usable_tools, only those it needs; schedule: JSON, one of {\"frequency\":\"daily\",\"hour\":9,\"minute\":0}, {\"frequency\":\"weekly\",\"weekdays\":[1,2,3,4,5],\"hour\":9,\"minute\":0} with 1 = Monday, {\"frequency\":\"monthly\",\"day\":1,\"hour\":9,\"minute\":0}, {\"frequency\":\"hourly\",\"interval_hours\":4} or {\"frequency\":\"hourly\",\"interval_minutes\":30}, local time, left out when it should run only by hand; notify: JSON list of ids from notify_targets, left out for the default Slack; budget_usd: the most one run may cost, default 1; description: one line; needs the user's approval)",
            args: &CREATE_ARGS,
            mode: Mode::Write,
            connector_type: None,
            handler: create,
            select: None,
        },
        Tool {
            name: UPDATE,
            description: "Change an automation the user made (name from automation.list; give only what changes, in the same form as automation.create; schedule none removes the schedule; it cannot turn one on or off or delete it; needs the user's approval)",
            args: &UPDATE_ARGS,
            mode: Mode::Write,
            connector_type: None,
            handler: update,
            select: None,
        },
    ]
}

#[cfg(test)]
#[path = "automation_tests.rs"]
mod tests;
