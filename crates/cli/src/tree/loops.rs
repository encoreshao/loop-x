//! `loopx loop`, `report`, `config` and `project`: typed arguments over the
//! handlers the old `loop`/`loops`/`loopkit list`, `metrics`/`cost report`/
//! `learning`, `config`/`ai-cli` and `memory get|add` (project lessons) ran.

use super::Rest;
use crate::{
    accounting_cmds, config_cmd, loop_cmd, loopkit_cmd, loops_cmd, memory_cmd, metrics_cmd,
};
use clap::{Subcommand, ValueEnum};
use loopx_core::cli_ref::{self, Resolved};
use serde_json::Value;
use std::process::ExitCode;

fn name(v: &impl ValueEnum) -> String {
    v.to_possible_value()
        .map(|p| p.get_name().to_string())
        .unwrap_or_default()
}

#[derive(Subcommand)]
pub enum LoopCmd {
    /// Registered loop names, one per line (`--kit`: LoopKit plugins and their loops)
    List {
        /// List LoopKit plugins (`<plugin>\t<loop>`) instead
        #[arg(long)]
        kit: bool,
    },
    /// Print one registry field of a registered loop
    Get {
        /// A registered loop (see `loop list`)
        name: String,
        field: LoopField,
    },
    /// Create `.loop/loop.yaml` from a template: `[--template T] [--dir D] [--force]`
    Init(Rest),
    /// Check a loop definition: `<loop.yaml>`
    Validate(Rest),
    /// Audit a loop definition's guardrails: `<loop.yaml>`
    Audit(Rest),
    /// Show a stored run: `<run_id>`
    Inspect(Rest),
    /// Replay a stored run
    Replay(Rest),
    /// The latest run's status
    Status(Rest),
    /// Check a loop definition and its environment: `<loop.yaml>`
    Doctor(Rest),
    /// Runs and estimated AI cost from the run ledger: `[--events-dir DIR]`
    Cost(Rest),
    /// Run the eval suites (`--golden`, `--chat`, `--review`) or eval cases
    Eval(Rest),
    /// Execute a loop definition: `<loop.yaml> [--prompt-file F] ...`
    Exec(Rest),
    /// Internal: the golden suite's agent child
    #[command(name = "eval-agent", hide = true)]
    EvalAgent(Rest),
    /// Internal: the golden suite's Fix now child
    #[command(name = "eval-mr-fix", hide = true)]
    EvalMrFix(Rest),
    /// Old home of `event backfill`
    #[command(hide = true)]
    Ledger(Rest),
}

#[derive(Clone, Copy, ValueEnum)]
pub enum LoopField {
    /// The runner module
    EntryPoint,
    /// The run's time limit
    TimeoutSeconds,
    /// The log file suffix
    LogSuffix,
    /// Whether the run writes run events (`true`/`false`)
    EmitRunEvents,
    /// All of the above as shell assignments
    BashEnv,
}

pub fn run_loop(c: LoopCmd) -> ExitCode {
    let fwd = |verb: &str, r: Rest| loop_cmd::run(&r.after(verb));
    match c {
        LoopCmd::List { kit: true } => loopkit_cmd::run(&["list".to_string()]),
        LoopCmd::List { kit: false } => loops_cmd::loops(&["names".to_string()]),
        LoopCmd::Get {
            name: loop_name,
            field,
        } => loops_cmd::loops(&[name(&field), loop_name]),
        LoopCmd::Init(r) => fwd("init", r),
        LoopCmd::Validate(r) => fwd("validate", r),
        LoopCmd::Audit(r) => fwd("audit", r),
        LoopCmd::Inspect(r) => fwd("inspect", r),
        LoopCmd::Replay(r) => fwd("replay", r),
        LoopCmd::Status(r) => fwd("status", r),
        LoopCmd::Doctor(r) => fwd("doctor", r),
        LoopCmd::Cost(r) => fwd("cost", r),
        LoopCmd::Eval(r) => fwd("eval", r),
        // `loop_cmd` still calls it `run`.
        LoopCmd::Exec(r) => fwd("run", r),
        LoopCmd::EvalAgent(r) => fwd("eval-agent", r),
        LoopCmd::EvalMrFix(r) => fwd("eval-mr-fix", r),
        LoopCmd::Ledger(r) => fwd("ledger", r),
    }
}

#[derive(Subcommand)]
pub enum ReportCmd {
    /// The loop's performance from the event log
    Metrics {
        /// The last N days
        #[arg(long, value_name = "N")]
        days: Option<String>,
        /// One project
        #[arg(long, value_name = "NAME")]
        project: Option<String>,
        /// Read events from DIR
        #[arg(long, value_name = "DIR")]
        events_dir: Option<String>,
    },
    /// AI cost from the event log
    Cost {
        /// The last N days
        #[arg(long, value_name = "N")]
        days: Option<String>,
        /// Read events from DIR
        #[arg(long, value_name = "DIR")]
        events_dir: Option<String>,
    },
    /// Lesson reuse from the event log
    Learning {
        /// The last N days
        #[arg(long, value_name = "N")]
        days: Option<String>,
        /// One project
        #[arg(long, value_name = "NAME")]
        project: Option<String>,
        /// Read events from DIR
        #[arg(long, value_name = "DIR")]
        events_dir: Option<String>,
    },
}

pub fn run_report(c: ReportCmd) -> ExitCode {
    match c {
        ReportCmd::Metrics {
            days,
            project,
            events_dir,
        } => metrics_cmd::run(days.as_deref(), project.as_deref(), events_dir.as_deref()),
        ReportCmd::Cost { days, events_dir } => {
            accounting_cmds::cost_report(days.as_deref(), events_dir.as_deref())
        }
        ReportCmd::Learning {
            days,
            project,
            events_dir,
        } => accounting_cmds::learning(days.as_deref(), project.as_deref(), events_dir.as_deref()),
    }
}

#[derive(Subcommand)]
pub enum ConfigCmd {
    /// Print one setting
    Get { key: ConfigKey },
    /// Change a setting (only `ai-cli` is writable here)
    Set {
        key: ConfigKey,
        /// The new value
        value: String,
    },
    /// Print every setting as `<key>\t<value>` lines
    List,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum ConfigKey {
    /// Every project's checkout, one per line (projects.json)
    LocalPaths,
    /// Where issue worktrees go (projects.json)
    WorktreeRoot,
    /// The GitLab user whose issues the loop works (projects.json)
    Assignee,
    /// The default GitLab instance (projects.json)
    Instance,
    /// The AI CLI the loops use: claude, codex, gemini, kimi or cursor
    AiCli,
}

const KEYS: [ConfigKey; 5] = [
    ConfigKey::LocalPaths,
    ConfigKey::WorktreeRoot,
    ConfigKey::Assignee,
    ConfigKey::Instance,
    ConfigKey::AiCli,
];

/// `config_cmd`'s name for a `projects.json` key; `None` for `ai-cli` (ai_cli.json).
fn projects_key(key: ConfigKey) -> Option<&'static str> {
    match key {
        ConfigKey::LocalPaths => Some("local-paths"),
        ConfigKey::WorktreeRoot => Some("worktree-root"),
        ConfigKey::Assignee => Some("assignee"),
        ConfigKey::Instance => Some("instance"),
        ConfigKey::AiCli => None,
    }
}

pub fn run_config(c: ConfigCmd) -> ExitCode {
    match c {
        ConfigCmd::Get { key } => match projects_key(key) {
            Some(k) => config_cmd::run(k, &[]),
            None => loops_cmd::ai_cli(&["get".to_string()]),
        },
        ConfigCmd::Set {
            key: ConfigKey::AiCli,
            value,
        } => loops_cmd::ai_cli(&["set".to_string(), value]),
        ConfigCmd::Set { key, .. } => {
            eprintln!(
                "loopx config set: {} is read-only here (edit it in Settings or projects.json)",
                name(&key)
            );
            ExitCode::from(2)
        }
        ConfigCmd::List => list_config(),
    }
}

fn list_config() -> ExitCode {
    let mut ok = true;
    for key in KEYS {
        let value = match projects_key(key) {
            Some(k) => config_cmd::value(k),
            None => Ok(loopx_core::ai_cli_config::get_selected_cli(
                &loopx_core::ai_cli_config::default_config_path(),
            )),
        };
        match value {
            Ok(v) => {
                for line in v.lines() {
                    println!("{}\t{line}", name(&key));
                }
            }
            Err(e) => {
                eprintln!("{}: {e}", name(&key));
                ok = false;
            }
        }
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

#[derive(Subcommand)]
pub enum ProjectCmd {
    /// Project aliases from projects.json, one per line
    List,
    /// A project's settings as the agent sees them (JSON)
    Get {
        /// A project alias from projects.json
        project: String,
    },
    /// Where to look for a project's install, lint and test commands (JSON)
    Hints {
        /// A project alias from projects.json
        project: String,
    },
    /// Lessons learned per project
    #[command(subcommand)]
    Lesson(LessonCmd),
}

#[derive(Subcommand)]
pub enum LessonCmd {
    /// A project's lessons (JSON array)
    List {
        /// `<alias>` or `<instance>:<project_id>`
        project: String,
    },
    /// Record a lesson for a project
    Add {
        /// `<alias>` or `<instance>:<project_id>`
        project: String,
        /// The lesson, one sentence
        lesson: String,
        /// The issue the lesson came from
        #[arg(long, value_name = "IID")]
        from_issue: Option<u64>,
        /// Comma-separated tags
        #[arg(long, value_name = "A,B")]
        tags: Option<String>,
    },
}

/// `<alias>` through projects.json, `<instance>:<project_id>` as written.
fn resolve_str(project: &str) -> Result<Resolved, String> {
    resolve(&cli_ref::parse_project(project)?)
}

/// The same for a reference already parsed.
pub(super) fn resolve(r: &cli_ref::ProjectRef) -> Result<Resolved, String> {
    let projects = std::fs::read_to_string(loopx_core::config::default_config_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or(Value::Null);
    r.resolve(&projects)
}

pub fn run_project(c: ProjectCmd) -> ExitCode {
    match c {
        ProjectCmd::List => config_cmd::run("aliases", &[]),
        ProjectCmd::Get { project } => config_cmd::run("project", &[project]),
        ProjectCmd::Hints { project } => config_cmd::run("command-hints", &[project]),
        ProjectCmd::Lesson(c) => {
            let project = match &c {
                LessonCmd::List { project } | LessonCmd::Add { project, .. } => project,
            };
            let r = match resolve_str(project) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(1);
                }
            };
            match c {
                LessonCmd::List { .. } => memory_cmd::list(&r.instance, &r.project_id),
                LessonCmd::Add {
                    lesson,
                    from_issue,
                    tags,
                    ..
                } => memory_cmd::add(
                    &r.instance,
                    &r.project_id,
                    &lesson,
                    from_issue,
                    tags.as_deref(),
                ),
            }
        }
    }
}
