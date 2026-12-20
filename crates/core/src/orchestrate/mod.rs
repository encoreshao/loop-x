//! Orchestration: one large coding task on a linked project, planned into subtasks that
//! worker agents do in their own worktrees, merged into one integration branch and
//! delivered as one draft MR. Spec: `docs/tasks/orchestration.md`.

pub mod agent;
pub mod config;
pub mod control;
pub mod coordinator;
pub mod deliver;
pub mod mr_body;
pub mod plan;
pub mod record;
pub mod report;
