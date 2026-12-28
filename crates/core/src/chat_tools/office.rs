//! `office.rename_colleague`: the user renames a colleague in the Office. The
//! names live in `<home_dir>/office_names.json` (`{"E1": "Alice Wong", ...}`),
//! which `/office/state` sends to the page; a missing id keeps its default. A
//! colleague who is a Bot shares its name with it.

use super::{req_str, Arg, Env, Mode, Tool, ToolError, ToolResult};
use crate::bots::Bots;
use crate::connectors::Connector;
use crate::settings_store::{atomic_write_json, read_object};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// Mirrors `assets/office/persona.js`: the fixed ids and their default names.
pub const DEFAULT_NAMES: [(&str, &str); 5] = [
    ("E1", "Maya Chen"),
    ("E2", "Daniel Okafor"),
    ("E3", "Sofia Martins"),
    ("E4", "Kenji Watanabe"),
    ("E5", "Priya Nair"),
];

fn path(home_dir: &Path) -> PathBuf {
    home_dir.join("office_names.json")
}

/// The current name of every colleague, by id.
pub fn names(home_dir: &Path) -> Map<String, Value> {
    let saved = read_object(&path(home_dir));
    DEFAULT_NAMES
        .iter()
        .map(|(id, default)| {
            let name = saved
                .get(*id)
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(default);
            (id.to_string(), Value::String(name.to_string()))
        })
        .collect()
}

/// The longest name of a colleague, and so of a Bot.
pub const MAX_NAME_CHARS: usize = 40;

/// The one rule for such a name; gives it back trimmed.
pub fn checked_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > MAX_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return Err(format!(
            "The name must be one line of 1-{MAX_NAME_CHARS} characters"
        ));
    }
    Ok(name)
}

/// The name the colleague `id` has until renamed.
pub(crate) fn default_name(id: &str) -> Option<&'static str> {
    DEFAULT_NAMES
        .iter()
        .find_map(|(known, name)| (*known == id).then_some(*name))
}

/// Gives the colleague `id` (`E1`-`E5`) a new name. A Bot's seat is renamed
/// through [`crate::bots::Bots`], which keeps the Bot's name the same.
pub fn set_name(home: &Path, id: &str, name: &str) -> Result<(), String> {
    set_names(home, &[(id, name)])
}

/// Several `(id, name)` at once, in one write: all of them or none.
pub(crate) fn set_names(home: &Path, changes: &[(&str, &str)]) -> Result<(), String> {
    if changes.is_empty() {
        return Ok(());
    }
    let mut checked = Vec::new();
    for (id, name) in changes {
        default_name(id).ok_or_else(|| format!("there is no colleague {id}"))?;
        checked.push((*id, checked_name(name)?));
    }
    crate::file_lock::with_lock(&path(home), || {
        let mut current = names(home);
        for (id, name) in checked {
            current.insert(id.to_string(), Value::String(name.to_string()));
        }
        atomic_write_json(&Value::Object(current), &path(home))
    })
    .and_then(|written| written)
    .map_err(|e| e.to_string())
}

/// The id `who` means: an id, or a default, current or first name (case
/// ignored). When several colleagues answer to a name, one who is a Bot
/// (`bot_seats`) is meant; several of those need the id.
fn pick(
    current: &Map<String, Value>,
    who: &str,
    bot_seats: &[String],
) -> Result<&'static str, String> {
    let who = who.trim().to_lowercase();
    if let Some((id, _)) = DEFAULT_NAMES
        .iter()
        .find(|(id, _)| id.to_lowercase() == who)
    {
        return Ok(id);
    }
    let first = |n: &str| n.split_whitespace().next().unwrap_or("").to_lowercase();
    let hits: Vec<&'static str> = DEFAULT_NAMES
        .iter()
        .filter(|(id, default)| {
            let now = current[*id].as_str().unwrap_or(default);
            [now, default].iter().any(|n| n.to_lowercase() == who) || first(now) == who
        })
        .map(|(id, _)| *id)
        .collect();
    let bots: Vec<&'static str> = hits
        .iter()
        .copied()
        .filter(|id| bot_seats.iter().any(|seat| seat == id))
        .collect();
    match (bots.as_slice(), hits.first()) {
        ([bot], _) => Ok(bot),
        ([], Some(id)) => Ok(id),
        ([], None) => Err("no colleague has that name; pass E1-E5 or their current name".into()),
        _ => Err(format!(
            "{} all answer to that name; pass one of the ids E1-E5",
            bots.join(", ")
        )),
    }
}

fn rename(env: &Env, _c: Option<&dyn Connector>, args: &Map<String, Value>) -> ToolResult {
    let who = req_str(args, "colleague")?;
    let name = req_str(args, "name")?;
    let bots = Bots {
        home: env.home_dir.clone(),
        repo_root: env.repo_root.clone(),
    };
    let pick_seat = |seats: &[String]| pick(&names(&env.home_dir), &who, seats);
    let id = bots
        .rename_seat(pick_seat, &name)
        .map_err(ToolError::Input)?;
    Ok(json!({"renamed": id, "colleagues": names(&env.home_dir)}))
}

static RENAME_ARGS: [Arg; 2] = [Arg::req("colleague"), Arg::req("name")];

pub(crate) fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "office.rename_colleague",
        description: "Rename a colleague in the Office for good (colleague: their id or current name; by default E1 Maya Chen, E2 Daniel Okafor, E3 Sofia Martins, E4 Kenji Watanabe, E5 Priya Nair; name: the new full name). Returns everyone's current names",
        args: &RENAME_ARGS,
        mode: Mode::Local,
        connector_type: None,
        handler: rename,
        select: None,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(env: &Env, args: Value) -> ToolResult {
        rename(env, None, args.as_object().unwrap())
    }

    #[test]
    fn a_rename_sticks_and_can_be_renamed_again_by_its_new_name() {
        let d = tempfile::tempdir().unwrap();
        let env = Env::new(d.path().join("repo"), d.path().join("home"));
        assert_eq!(names(&env.home_dir)["E1"], "Maya Chen");

        let r = call(&env, json!({"colleague": "maya", "name": "Alice Wong"})).unwrap();
        assert_eq!(r["renamed"], "E1");
        assert_eq!(names(&env.home_dir)["E1"], "Alice Wong");
        assert_eq!(names(&env.home_dir)["E2"], "Daniel Okafor");

        call(&env, json!({"colleague": "Alice", "name": "Bea Lin"})).unwrap();
        assert_eq!(names(&env.home_dir)["E1"], "Bea Lin");
        call(&env, json!({"colleague": "e5", "name": "Ravi"})).unwrap();
        assert_eq!(names(&env.home_dir)["E5"], "Ravi");

        assert!(call(&env, json!({"colleague": "nobody", "name": "X"})).is_err());
        assert!(call(&env, json!({"colleague": "E2", "name": "  "})).is_err());
    }
}
