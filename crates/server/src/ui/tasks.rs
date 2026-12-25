//! The task list (`loopx_core::work`) read from this dashboard's own directories,
//! for the Work page and the sidebar's Projects section.

use super::state::UiState;
use loopx_core::work::{self, Group, Sources, Task};
use serde_json::Value;

/// How many projects the sidebar lists.
const SIDEBAR_PROJECTS: usize = 5;

/// The process, or any of its group, still runs.
pub fn alive(pid: i64) -> bool {
    loopx_core::run_control::process_alive(pid)
        || loopx_core::orchestrate::control::group_alive(pid)
}

pub fn projects(state: &UiState) -> Value {
    std::fs::read_to_string(state.home_dir.join("projects.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null)
}

/// `needs`: what Needs you lists now.
pub fn with_sources<T>(state: &UiState, needs: &[Value], f: impl FnOnce(&Sources) -> T) -> T {
    let projects = projects(state);
    f(&Sources {
        events_dir: &state.events_dir,
        status_path: &state.status_path(),
        home: &state.home_dir,
        needs,
        projects: &projects,
        now: state.now(),
        alive: &alive,
    })
}

/// A project with work going on.
pub struct Active {
    pub alias: String,
    pub count: usize,
    pub needs_you: bool,
}

/// The projects with a task in progress or one that needs you, newest activity first.
pub fn active_projects(state: &UiState, needs: &[Value]) -> Vec<Active> {
    let mut tasks: Vec<Task> = with_sources(state, needs, work::active);
    tasks.sort_by(|a, b| {
        let at = |t: &Task| loopx_core::needs_you::parse_time(&t.updated_at);
        at(b).cmp(&at(a))
    });
    let mut out: Vec<Active> = Vec::new();
    for t in &tasks {
        let Some(alias) = &t.project else { continue };
        let needs = t.group == Group::NeedsYou;
        match out.iter_mut().find(|a| a.alias == *alias) {
            Some(a) => {
                a.count += 1;
                a.needs_you |= needs;
            }
            None => out.push(Active {
                alias: alias.clone(),
                count: 1,
                needs_you: needs,
            }),
        }
    }
    out.truncate(SIDEBAR_PROJECTS);
    out
}
