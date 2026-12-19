//! `office.rename_colleague`: the user renames a colleague in the Office. The
//! names live in `<home_dir>/office_names.json` (`{"E1": "Alice Wong", ...}`),
//! which `/office/state` sends to the page; a missing id keeps its default.

use super::{req_str, Arg, Env, Mode, Tool, ToolError, ToolResult};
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

/// The id of `who`: an id, or a default, current or first name (case ignored).
fn id_of(current: &Map<String, Value>, who: &str) -> Option<&'static str> {
    let who = who.trim().to_lowercase();
    let first = |n: &str| n.split_whitespace().next().unwrap_or("").to_lowercase();
    DEFAULT_NAMES.iter().find_map(|(id, default)| {
        let now = current[*id].as_str().unwrap_or(default);
        let hit = [id, now, default].iter().any(|n| n.to_lowercase() == who) || first(now) == who;
        hit.then_some(*id)
    })
}

fn rename(env: &Env, _c: Option<&dyn Connector>, args: &Map<String, Value>) -> ToolResult {
    let mut current = names(&env.home_dir);
    let who = req_str(args, "colleague")?;
    let name = req_str(args, "name")?.trim().to_string();
    if name.is_empty() || name.chars().count() > 40 {
        return Err(ToolError::input("the new name must be 1-40 characters"));
    }
    let id = id_of(&current, &who).ok_or_else(|| {
        ToolError::input("no colleague has that name; pass E1-E5 or their current name")
    })?;
    current.insert(id.to_string(), Value::String(name));
    atomic_write_json(&Value::Object(current.clone()), &path(&env.home_dir))
        .map_err(|e| ToolError::Input(e.to_string()))?;
    Ok(json!({"renamed": id, "colleagues": current}))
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
