//! The task list (`loopx_core::work`) read from this dashboard's own directories,
//! for the Tasks page and the sidebar.

use super::state::UiState;
use loopx_core::work::{self, Group, Sources, Task};
use serde_json::Value;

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

/// The tasks under way, for the sidebar.
#[derive(Default)]
pub struct ActiveTasks {
    pub count: usize,
    pub needs_you: bool,
    /// Newest activity first. In each, what needs you comes first, then the newest.
    /// The tasks of no project come last, under `None`.
    pub projects: Vec<(Option<String>, Vec<Task>)>,
}

/// The tasks among `all` that are in progress or need you.
pub fn group(all: &[Task]) -> ActiveTasks {
    let mut tasks: Vec<&Task> = all
        .iter()
        .filter(|t| matches!(t.group, Group::NeedsYou | Group::InProgress))
        .collect();
    let at = |t: &Task| loopx_core::needs_you::parse_time(&t.updated_at);
    tasks.sort_by_key(|t| std::cmp::Reverse(at(t)));
    let mut out = ActiveTasks {
        count: tasks.len(),
        needs_you: tasks.iter().any(|t| t.group == Group::NeedsYou),
        projects: Vec::new(),
    };
    for t in tasks {
        match out
            .projects
            .iter_mut()
            .find(|(alias, _)| *alias == t.project)
        {
            Some((_, list)) => list.push(t.clone()),
            None => out.projects.push((t.project.clone(), vec![t.clone()])),
        }
    }
    for (_, list) in &mut out.projects {
        list.sort_by_key(|t| t.group != Group::NeedsYou);
    }
    out.projects.sort_by_key(|(alias, _)| alias.is_none());
    out
}

/// `needs`: what Needs you lists now.
pub fn active(state: &UiState, needs: &[Value]) -> ActiveTasks {
    group(&with_sources(state, needs, work::active))
}
