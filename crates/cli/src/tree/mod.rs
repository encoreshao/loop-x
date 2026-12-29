//! The `loopx` command tree: one clap enum per noun, grouped top-level help,
//! hidden plumbing. `main` rewrites old spellings
//! ([`loopx_core::cli_aliases::rewrite`]) before [`parse`] sees argv.
//!
//! clap 4 has one heading for all subcommands, so the top-level help is a
//! custom template whose `{before-help}` block is rendered from
//! [`HELP_GROUPS`] (each name with its `about`). Every other help page puts
//! its `Usage:` line first.

mod agent;
mod gitlab;
mod loops;
mod setup;

use crate::{
    accounting_cmds, app_cmd, automation_tool_cmd, bot_tool_cmd, chat_tool_cmd, inbox_cmd,
    loopkit_cmd, mcp_cmd, mr_fix_cmd, release_mr_cmd, run_cmds,
};
use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use std::process::ExitCode;

/// The visible top-level commands, by help section, in help order.
pub const HELP_GROUPS: &[(&str, &[&str])] = &[
    (
        "Everyday",
        &[
            "serve",
            "doctor",
            "update",
            "watch",
            "run",
            "review",
            "loop",
            "report",
            "config",
            "project",
            "issue",
            "mr",
            "approval",
            "auth",
            "orchestrate",
        ],
    ),
    (
        "Connectors and setup",
        &[
            "secret",
            "mcp",
            "slack",
            "webhook",
            "shared",
            "timer",
            "screenshot",
            "gitlab",
        ],
    ),
    (
        "Used by loops",
        &[
            "worktree", "memory", "event", "notify", "topic", "status", "message",
        ],
    ),
    ("For your agents", &["agent"]),
];

const ROOT_TEMPLATE: &str =
    "{about-with-newline}\n{usage-heading} {usage}\n\n{before-help}Options:\n{options}{after-help}";
const SUB_TEMPLATE: &str =
    "{usage-heading} {usage}\n\n{about-with-newline}\n{all-args}{after-help}";

/// LoopX: the loop-engineering CLI, scheduler and dashboard in one binary.
#[derive(Parser)]
#[command(name = "loopx", version = loopx_core::VERSION, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

/// Arguments a handler still parses itself.
#[derive(Args, Debug)]
pub struct Rest {
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    pub args: Vec<String>,
}

impl Rest {
    /// `verb` followed by the arguments.
    pub fn after(self, verb: &str) -> Vec<String> {
        std::iter::once(verb.to_string()).chain(self.args).collect()
    }
}

#[derive(Subcommand)]
pub enum Command {
    // ---- Everyday ----
    /// Serve the dashboard backend and the Mac app's API (`[--port N]`)
    Serve(setup::ServeArgs),
    /// First-launch checks: AI CLIs, credentials, config files, backend (`[--json]`)
    Doctor(setup::DoctorArgs),
    /// Update check: check|status|notification
    #[command(subcommand)]
    Update(setup::UpdateCmd),
    /// Terminal view of every loop step (`[--follow] [--lines N]`)
    Watch(setup::WatchArgs),
    /// Run one registered loop now: `<loop> [args...]`
    Run(setup::RunArgs),
    /// Review local changes like the MR Review loop (`[--base B|--uncommitted]`), or check its config|tools|skill
    Review(setup::ReviewArgs),
    /// Loop definitions and the loops registry
    #[command(subcommand)]
    Loop(loops::LoopCmd),
    /// Reports from the event log: metrics, cost, learning
    #[command(subcommand)]
    Report(loops::ReportCmd),
    /// Per-machine settings: get, set, list
    #[command(subcommand)]
    Config(loops::ConfigCmd),
    /// Configured projects: list, get, hints, lessons
    #[command(subcommand)]
    Project(loops::ProjectCmd),
    /// Issues: list|assigned|get|comments|images|comment|stats|risk
    Issue(gitlab::IssueArgs),
    /// Merge requests: list|get|diff|comment|create|open|push|fix
    Mr(gitlab::MrArgs),
    /// The loop's pending approvals: list|get|approve|deny|request-changes
    #[command(subcommand)]
    Approval(setup::ApprovalCmd),
    /// OAuth sign-ins: `<google|linkedin> login|status|refresh|logout`
    #[command(subcommand)]
    Auth(setup::AuthCmd),
    /// Split a large coding task across worker agents and get one draft MR: `"<task>" --project P`, or status|list|approve|stop|resume|clean
    Orchestrate(crate::orchestrate_cmd::OrchestrateArgs),

    // ---- Connectors and setup ----
    /// Secret store: list|set|remove|migrate
    #[command(subcommand)]
    Secret(setup::SecretCmd),
    /// MCP servers: list|test|add|remove|secret
    #[command(subcommand)]
    Mcp(setup::McpCmd),
    /// The Slack agent: listen|status|test|install|uninstall|restart|pause|resume|manifest
    #[command(subcommand)]
    Slack(setup::SlackCmd),
    /// GitLab webhooks: list|add|remove|deliveries|install|uninstall|status
    #[command(subcommand)]
    Webhook(setup::WebhookCmd),
    /// One home for every AI tool's instructions, skills, sessions and memory: status|link|unlink|here
    Shared(setup::SharedArgs),
    /// One-off timers (reminders and loop wake-ups): add|list|remove
    #[command(subcommand)]
    Timer(agent::TimerCmd),
    /// Headless screenshot of a page: `--url URL --out FILE.png`, or check|serve
    Screenshot(setup::ScreenshotArgs),
    /// GitLab plumbing: whoami|instances|projects|sync|cache
    Gitlab(gitlab::GitlabArgs),

    // ---- Used by loops ----
    /// Per-issue git worktrees: add
    #[command(subcommand)]
    Worktree(gitlab::WorktreeCmd),
    /// Per-issue task memory: list|get|add|setup|profile|graph|guide
    #[command(subcommand)]
    Memory(agent::MemoryCmd),
    /// The event ledger: emit|list|backfill
    #[command(subcommand)]
    Event(agent::EventCmd),
    /// Post a message to the loop's connectors (`<text> [--loop NAME] [--bundle B] [--blocks JSON]`)
    Notify(agent::NotifyArgs),
    /// Topic monitor registry and dedup state: list|get|seen|report
    #[command(subcommand)]
    Topic(agent::TopicCmd),
    /// Write run status files: `set <state> [--loop NAME|--topic NAME]`
    #[command(subcommand)]
    Status(agent::StatusCmd),
    /// The dashboard chat inbox: read|add
    #[command(subcommand)]
    Message(agent::MessageCmd),

    // ---- For your agents ----
    /// What the dashboard chat can do, from a terminal or another agent: tools|call|status|run-issue|...
    #[command(disable_help_flag = true)]
    Agent(Rest),

    // ---- Hidden plumbing ----
    /// Queue every loop that is due and start the queue worker (`[status [--json]]`)
    #[command(hide = true)]
    Scheduler(Rest),
    /// Internal: drains the run queue, one loop after another (started by `scheduler`)
    #[command(name = "queue-worker", hide = true)]
    QueueWorker,
    /// Internal: starts an MCP server with its Keychain secrets (written into a run's MCP config)
    #[command(name = "mcp-launch", hide = true)]
    McpLaunch(Rest),
    /// Internal: the supervised process behind `loopx run`
    #[command(name = "_entry", hide = true)]
    Entry(Rest),
    /// What the LoopX app runs as it quits (`quit`) and starts (`launched`)
    #[command(hide = true)]
    App(Rest),
    /// The command the dashboard chat assistant runs: `<action> [args]`
    #[command(name = "chat-tool", hide = true)]
    ChatTool(Rest),
    /// The one command a custom automation's agent runs: `<name> call <tool> '<json>'`
    #[command(name = "automation-tool", hide = true)]
    AutomationTool(Rest),
    /// The one command a replying Bot runs: `<id> call <tool> '<json>'`
    #[command(name = "bot-tool", hide = true)]
    BotTool(Rest),
    /// Offline stand-in for `chat-tool` used only by the chat eval
    #[command(name = "_chat-eval-stub", hide = true)]
    ChatEvalStub(Rest),
    /// What a claude hook runs: `<activity-file> <label>`, the hook's JSON on stdin
    #[command(name = "_agent-hook", hide = true)]
    AgentHook(Rest),
    /// The `acp` AI CLI: drives an Agent Client Protocol agent for one prompt
    #[command(name = "_acp", hide = true)]
    Acp(Rest),
    /// What the agent's `node`/`npm`/... shims run: `<shim-dir> <tool> [args]`
    #[command(name = "_node-shim", hide = true)]
    NodeShim(Rest),
    /// The cells of an Excel file as text: `<source> <target>`
    #[command(name = "_sheet-text", hide = true)]
    SheetText {
        source: std::path::PathBuf,
        target: std::path::PathBuf,
    },
    /// Runner-only AI cost extraction: `extract-result-text|usage-json --cli-output-file F`
    #[command(name = "_cost", hide = true)]
    Cost(Rest),
    /// Runner entry points
    #[command(name = "_job", hide = true, subcommand)]
    Job(JobCmd),
    /// Fix now: the agent's start-note callback
    #[command(name = "_mr-fix", hide = true, subcommand)]
    MrFix(MrFixCmd),
}

#[derive(Subcommand)]
pub enum JobCmd {
    /// Inbox Triage loop: `<run_id>`
    Inbox(Rest),
    /// Release merge request job: `<job_id>`
    #[command(name = "release-mr")]
    ReleaseMr(Rest),
    /// A LoopKit plugin: `<plugin> <run_id> [--force]`
    Loopkit(Rest),
}

#[derive(Subcommand)]
pub enum MrFixCmd {
    /// Validate the agent's plan and post the start note: `<plan-file>`
    Announce(Rest),
}

/// The top-level help's grouped command list.
fn render_groups(cmd: &clap::Command) -> String {
    let width = HELP_GROUPS
        .iter()
        .flat_map(|(_, names)| names.iter())
        .map(|n| n.len())
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    for (title, names) in HELP_GROUPS {
        out.push_str(&format!("{title}:\n"));
        for name in *names {
            let about = cmd
                .find_subcommand(name)
                .and_then(|s| s.get_about())
                .map(|a| a.to_string())
                .unwrap_or_default();
            out.push_str(&format!("  {name:<width$}  {about}\n"));
        }
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// No `help` subcommand anywhere; `Usage:` first below the top level.
fn finish(cmd: clap::Command, root: bool) -> clap::Command {
    let names: Vec<String> = cmd
        .get_subcommands()
        .map(|s| s.get_name().to_string())
        .collect();
    let mut cmd = cmd.disable_help_subcommand(true);
    if !root {
        cmd = cmd.help_template(SUB_TEMPLATE);
    }
    for name in names {
        cmd = cmd.mut_subcommand(name, |s| finish(s, false));
    }
    cmd
}

pub fn command() -> clap::Command {
    let cmd = finish(Cli::command(), true);
    let groups = render_groups(&cmd);
    cmd.before_help(groups).help_template(ROOT_TEMPLATE)
}

pub fn parse(argv: impl IntoIterator<Item = String>) -> Cli {
    let argv: Vec<String> = argv.into_iter().collect();
    if agent::is_moved_lesson_write(argv.get(1..).unwrap_or_default()) {
        eprintln!("{}", agent::LESSONS_MOVED);
        std::process::exit(1);
    }
    let mut cmd = command();
    let matches = match cmd.try_get_matches_from_mut(&argv) {
        Ok(m) => m,
        Err(e) => fail_with_usage(&cmd, &argv, e),
    };
    Cli::from_arg_matches(&matches).unwrap_or_else(|e| e.exit())
}

/// Exit like clap does, but keep a `Usage: loopx <noun> <verb> ...` line on
/// errors clap words without one (a missing option value), as the old
/// hand-parsed usage errors did. The line names the deepest subcommand typed.
fn fail_with_usage(cmd: &clap::Command, argv: &[String], e: clap::Error) -> ! {
    use clap::error::ErrorKind;
    let text = e.to_string();
    if e.use_stderr() && !text.contains("Usage:") && e.kind() != ErrorKind::DisplayHelp {
        let mut sub = cmd.clone();
        for word in argv.iter().skip(1).filter(|a| !a.starts_with('-')) {
            match sub.find_subcommand(word) {
                Some(next) => sub = next.clone(),
                None => break,
            }
        }
        let usage = sub.render_usage().to_string();
        eprint!(
            "{}",
            text.replacen("\n\nFor more", &format!("\n\n{usage}\n\nFor more"), 1)
        );
        std::process::exit(2);
    }
    e.exit()
}

fn code(c: i32) -> ExitCode {
    ExitCode::from(c.clamp(0, 255) as u8)
}

pub fn run(cli: Cli) -> ExitCode {
    match cli.command {
        Command::Loop(c) => loops::run_loop(c),
        Command::Report(c) => loops::run_report(c),
        Command::Config(c) => loops::run_config(c),
        Command::Project(c) => loops::run_project(c),
        Command::Issue(a) => gitlab::run_issue(a),
        Command::Mr(a) => gitlab::run_mr(a),
        Command::Gitlab(a) => gitlab::run_gitlab(a),
        Command::Worktree(c) => gitlab::run_worktree(c),
        Command::Serve(a) => setup::run_serve(a),
        Command::Doctor(a) => setup::run_doctor(a),
        Command::Update(a) => setup::run_update(a),
        Command::Watch(a) => setup::run_watch(a),
        Command::Run(a) => setup::run_run(a),
        Command::Review(a) => setup::run_review(a),
        Command::Approval(a) => setup::run_approval(a),
        Command::Auth(a) => setup::run_auth(a),
        Command::Orchestrate(a) => crate::orchestrate_cmd::run(a),
        Command::Secret(a) => setup::run_secret(a),
        Command::Mcp(a) => setup::run_mcp(a),
        Command::Slack(a) => setup::run_slack(a),
        Command::Webhook(a) => setup::run_webhook(a),
        Command::Shared(a) => setup::run_shared(a),
        Command::Timer(c) => agent::run_timer(c),
        Command::Screenshot(a) => setup::run_screenshot(a),
        Command::Memory(c) => agent::run_memory(c),
        Command::Event(c) => agent::run_event(c),
        Command::Notify(c) => agent::run_notify(c),
        Command::Topic(c) => agent::run_topic(c),
        Command::Status(c) => agent::run_status(c),
        Command::Message(c) => agent::run_message(c),
        Command::Scheduler(r) => run_cmds::scheduler(&r.args),
        Command::QueueWorker => run_cmds::queue_worker(&[]),
        Command::McpLaunch(r) => mcp_cmd::launch(&r.args),
        Command::Entry(r) => run_cmds::entry(&r.args),
        Command::App(r) => app_cmd::run(&r.args),
        Command::ChatTool(r) => chat_tool_cmd::run(&r.args),
        Command::AutomationTool(r) => automation_tool_cmd::run(&r.args),
        Command::BotTool(r) => bot_tool_cmd::run(&r.args),
        Command::Agent(r) => chat_tool_cmd::agent(&r.args),
        Command::ChatEvalStub(r) => chat_tool_cmd::eval_stub(&r.args),
        Command::AgentHook(r) => {
            loopx_core::agent_activity::hook_main(&r.args, std::io::stdin());
            ExitCode::SUCCESS
        }
        Command::Acp(r) => code(loopx_core::agents::acp::bridge_main(
            &r.args,
            &mut std::io::stdout(),
        )),
        Command::NodeShim(r) => code(loopx_core::node_env::shim_main(&r.args)),
        Command::SheetText { source, target } => {
            match loopx_core::bots::extract::sheet_text(&source, &target) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("loopx: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Command::Cost(r) => accounting_cmds::cost(&r.args),
        Command::Job(JobCmd::Inbox(r)) => inbox_cmd::run(&r.args),
        Command::Job(JobCmd::ReleaseMr(r)) => release_mr_cmd::run(&r.after("run")),
        Command::Job(JobCmd::Loopkit(r)) => loopkit_cmd::run(&r.args),
        Command::MrFix(MrFixCmd::Announce(r)) => mr_fix_cmd::run(&r.after("announce")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn help_groups_cover_every_visible_subcommand() {
        let cmd = command();
        let visible: BTreeSet<&str> = cmd
            .get_subcommands()
            .filter(|s| !s.is_hide_set())
            .map(|s| s.get_name())
            .collect();
        let grouped: Vec<&str> = HELP_GROUPS
            .iter()
            .flat_map(|(_, names)| names.iter().copied())
            .collect();
        let unique: BTreeSet<&str> = grouped.iter().copied().collect();
        assert_eq!(unique.len(), grouped.len(), "a name is in two groups");
        assert_eq!(visible, unique);
    }

    #[test]
    fn the_tree_is_consistent() {
        command().debug_assert();
    }
}
