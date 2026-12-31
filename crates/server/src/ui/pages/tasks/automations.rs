//! The automations on the Tasks page: a light row for each one that runs, waits or
//! just failed. A row leads to the page that shows its progress; it has no details here.

use super::super::queue::{Activity, ActivityState};
use super::{age_of, h, Show};
use crate::ui::routes::UiCtx;
use loopx_core::work::{Group, Kind, Task};

const ISSUES: &str = "issue-loop";

/// The activities that get a row. The Issues loop's progress is its issues: it has no
/// row where they are listed (one in progress for a run, or a planned one while it
/// waits), and otherwise one under every filter.
pub fn shown(all: Vec<Activity>, tasks: &[Task], show: Show) -> Vec<Activity> {
    let listed = |groups: &[Group]| {
        show != Show::Automations && tasks.iter().any(|t| t.kind == Kind::Issue && groups.contains(&t.group))
    };
    all.into_iter()
        .filter(|a| match (a.loop_name.as_str(), a.state) {
            (ISSUES, ActivityState::Running) => !listed(&[Group::InProgress]),
            (ISSUES, ActivityState::Waiting) => !listed(&[Group::InProgress, Group::Planned]),
            (ISSUES, ActivityState::Failed) => false,
            _ => show != Show::Issues,
        })
        .collect()
}

pub fn row(ctx: &UiCtx, a: &Activity) -> String {
    let mark = match a.state {
        ActivityState::Running => "active",
        ActivityState::Waiting => "planned",
        ActivityState::Failed => "failed",
    };
    format!(
        "<a class='work-task work-auto' href='{}'><span class='work-mark is-{mark}' aria-hidden='true'></span>\
         <span class='work-line'><span class='work-title'>{}</span><span class='work-age'>{3}</span></span>\
         <span class='work-line work-sub'><span class='work-state is-{mark}' title='{2}'>{2}</span></span></a>",
        h(&a.href),
        h(&a.name),
        h(&a.text),
        h(&a.at.map(|at| age_of(ctx, at)).unwrap_or_default()),
    )
}
