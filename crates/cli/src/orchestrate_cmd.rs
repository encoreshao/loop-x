//! `loopx orchestrate`: hand a large coding task to a planner and parallel worker
//! agents, get one draft merge request back.

use clap::{Args, Subcommand};
use loopx_core::orchestrate::config;
use loopx_core::orchestrate::control::{self, StartRequest};
use loopx_core::orchestrate::record::{self, Phase, Record};
use std::io::{BufRead, IsTerminal, Write};
use std::process::ExitCode;
use std::time::Duration;

#[derive(Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct OrchestrateArgs {
    #[command(subcommand)]
    pub cmd: Option<OrchestrateCmd>,
    /// The task, in your own words
    pub task: Option<String>,
    /// The project alias to work on (projects.json)
    #[arg(long)]
    pub project: Option<String>,
    /// Start the workers without asking, whatever the plan's size
    #[arg(long, conflicts_with = "ask")]
    pub yes: bool,
    /// Always show the plan and ask before any worker starts
    #[arg(long)]
    pub ask: bool,
}

#[derive(Subcommand)]
pub enum OrchestrateCmd {
    /// One run's plan and progress (the newest when no id is given)
    Status {
        id: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Every run, newest first
    List {
        #[arg(long)]
        json: bool,
    },
    /// Approve a plan that is waiting and start its workers
    Approve { id: String },
    /// Stop a run and every agent it started (worktrees are kept)
    Stop { id: String },
    /// Start a stopped, interrupted or failed run again from where it got to
    Resume { id: String },
    /// Remove a finished run's worktrees and local branches
    Clean {
        id: String,
        /// Also remove worktrees with uncommitted changes
        #[arg(long)]
        force: bool,
    },
    /// Internal: the coordinator process
    #[command(hide = true)]
    Run { id: String },
}

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("{msg}");
    ExitCode::from(1)
}

fn exe() -> String {
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "loopx".into())
}

pub fn run(a: OrchestrateArgs) -> ExitCode {
    let dir = control::runs_dir();
    let alive = control::group_alive;
    let launch = control::real_launch(&dir, &exe());
    match a.cmd {
        None => start(&dir, a, &launch),
        Some(OrchestrateCmd::Run { id }) => {
            let phase = control::run_coordinator(&dir, &id, |project| {
                control::real_env(dir.clone(), project)
            });
            println!("{id}: {}", phase.as_str());
            if phase == Phase::Failed {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Some(OrchestrateCmd::Status { id, json }) => {
            let r = match id {
                Some(id) => record::load(&dir, &id).map_err(|e| e.to_string()),
                None => record::list(&dir)
                    .into_iter()
                    .next()
                    .ok_or("no orchestration yet".to_string()),
            };
            match r {
                Ok(r) if json => {
                    println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
                    ExitCode::SUCCESS
                }
                Ok(r) => {
                    print!("{}", render(&r));
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        Some(OrchestrateCmd::List { json }) => {
            let all = record::list(&dir);
            if json {
                println!("{}", serde_json::to_string_pretty(&all).unwrap_or_default());
            } else if all.is_empty() {
                println!("No orchestration yet.");
            } else {
                for r in all {
                    println!("{}", headline(&r));
                }
            }
            ExitCode::SUCCESS
        }
        Some(OrchestrateCmd::Approve { id }) => {
            match control::approve(&dir, &id).and_then(|_| control::launch(&dir, &id, &launch)) {
                Ok(_) => {
                    println!("Approved; workers are starting. Follow it with: loopx orchestrate status {id}");
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        Some(OrchestrateCmd::Stop { id }) => {
            match control::stop(&dir, &id, &alive, &control::kill_group) {
                Ok(_) => {
                    println!("Stopped {id}. Its worktrees are kept: loopx orchestrate resume {id} or clean {id}");
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        Some(OrchestrateCmd::Resume { id }) => {
            match control::resume(&dir, &id, &alive)
                .and_then(|_| control::launch(&dir, &id, &launch))
            {
                Ok(_) => {
                    println!("Resumed {id}.");
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        Some(OrchestrateCmd::Clean { id, force }) => match control::clean(&dir, &id, force, &alive)
        {
            Ok(kept) if kept.is_empty() => {
                println!("Removed the worktrees and local branches of {id}.");
                ExitCode::SUCCESS
            }
            Ok(kept) => {
                for k in kept {
                    eprintln!("kept: {k}");
                }
                ExitCode::from(1)
            }
            Err(e) => fail(e),
        },
    }
}

fn start(
    dir: &std::path::Path,
    a: OrchestrateArgs,
    launch: &dyn Fn(&str) -> Result<i64, String>,
) -> ExitCode {
    let (Some(task), Some(project)) = (a.task.as_deref(), a.project.as_deref()) else {
        return fail("Usage: loopx orchestrate \"<task>\" --project <alias> [--yes|--ask]");
    };
    let cfg = match loopx_core::config::Config::load(&loopx_core::config::default_config_path()) {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    let req = StartRequest {
        task,
        project,
        ask: a.ask,
        yes: a.yes,
    };
    let cli = loopx_core::ai_cli_config::selected_cli();
    let r = match control::create(dir, &cfg, &req, &cli)
        .and_then(|r| control::launch(dir, &r.id, launch))
    {
        Ok(r) => r,
        Err(e) => return fail(e),
    };
    let s = config::current();
    println!(
        "Started {} on {project}: planning with {cli}. {}",
        r.id,
        control::spend_limit(&cli, s.worker_budget_usd)
    );
    let stdin = std::io::stdin();
    if a.yes || !stdin.is_terminal() {
        println!("Follow it with: loopx orchestrate status {}", r.id);
        return ExitCode::SUCCESS;
    }
    // Interactive: wait for the plan, and ask here when it needs approval.
    let r = loop {
        std::thread::sleep(Duration::from_secs(2));
        match record::load(dir, &r.id) {
            Ok(r) if r.phase != Phase::Planning => break r,
            Ok(r) if r.pid.is_some_and(|p| !control::group_alive(p)) => {
                return fail(format!(
                    "The coordinator of {} stopped while planning. See: loopx orchestrate status {}",
                    r.id, r.id
                ));
            }
            Ok(_) => {}
            Err(e) => return fail(e),
        }
    };
    print!("{}", render(&r));
    if r.phase != Phase::AwaitingApproval {
        println!("Follow it with: loopx orchestrate status {}", r.id);
        return ExitCode::SUCCESS;
    }
    print!(
        "Start {} workers (up to ${:.2})? [y/N] ",
        r.plan.len(),
        r.plan.len() as f64 * s.worker_budget_usd
    );
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = stdin.lock().read_line(&mut line);
    if matches!(line.trim(), "y" | "Y" | "yes") {
        match control::approve(dir, &r.id).and_then(|_| control::launch(dir, &r.id, launch)) {
            Ok(_) => {
                println!(
                    "Workers are starting. Follow it with: loopx orchestrate status {}",
                    r.id
                );
                ExitCode::SUCCESS
            }
            Err(e) => fail(e),
        }
    } else {
        println!(
            "Not started. Approve later with: loopx orchestrate approve {}",
            r.id
        );
        ExitCode::SUCCESS
    }
}

fn headline(r: &Record) -> String {
    let mr = r
        .mr_url
        .as_deref()
        .map(|u| format!("  {u}"))
        .unwrap_or_default();
    format!(
        "{}  {}  {}  ${:.2}{mr}",
        r.id,
        r.project,
        r.phase.as_str(),
        r.cost_usd
    )
}

pub fn render(r: &Record) -> String {
    let mut out = format!("{}\n", headline(r));
    for s in &r.plan {
        let Some(st) = r.subtasks.get(&s.id) else {
            continue;
        };
        let status = serde_json::to_value(st.status)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        let deps = if s.depends_on.is_empty() {
            String::new()
        } else {
            format!(" (after {})", s.depends_on.join(", "))
        };
        out.push_str(&format!(
            "  {:<14} {:<12} {}{deps}\n",
            s.id, status, s.title
        ));
        if let Some(note) = &st.note {
            out.push_str(&format!("  {:<14} {note}\n", ""));
        }
    }
    if let Some(e) = &r.error {
        out.push_str(&format!("Error: {e}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use loopx_core::orchestrate::record::{SubState, SubStatus, Subtask};

    #[test]
    fn status_shows_each_subtask_and_the_merge_request() {
        let mut r: Record = serde_json::from_value(serde_json::json!({
            "id": "20261220-141503-a3f9", "task": "t", "project": "demo", "repo_path": "/r",
            "default_branch": "main", "cli": "claude", "phase": "delivered",
            "integration_branch": "loopx/orch-20261220-141503-a3f9", "cost_usd": 1.5,
            "mr_url": "https://git.example/mr/1",
            "created_at": "x", "updated_at": "x"
        }))
        .unwrap();
        r.plan = vec![Subtask {
            id: "ui".into(),
            title: "The page".into(),
            prompt: "p".into(),
            may_edit: vec![],
            done_when: "d".into(),
            depends_on: vec!["api".into()],
        }];
        r.subtasks.insert(
            "ui".into(),
            SubState {
                status: SubStatus::Skipped,
                attempts: 0,
                pid: None,
                branch: "b".into(),
                worktree: None,
                cost_usd: 0.0,
                report: None,
                session: None,
                out_of_scope: vec![],
                note: Some("depends on `api`, which did not merge".into()),
            },
        );
        let text = render(&r);
        assert!(
            text.starts_with(
                "20261220-141503-a3f9  demo  delivered  $1.50  https://git.example/mr/1\n"
            ),
            "{text}"
        );
        assert!(
            text.contains("ui             skipped      The page (after api)"),
            "{text}"
        );
        assert!(text.contains("which did not merge"));
    }
}
