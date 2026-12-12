mod accounting_cmds;
mod app_cmd;
mod approvals_cmd;
mod auth_cmd;
mod chat_tool_cmd;
mod config_cmd;
mod doctor_cmd;
mod events_cmd;
mod git_cmds;
mod gitlab_cmd;
mod inbox_cmd;
mod issues_cmd;
mod loop_cmd;
mod loopkit_cmd;
mod loops_cmd;
mod mcp_cmd;
mod memory_cmd;
mod messages_cmd;
mod metrics_cmd;
mod mr_fix_cmd;
mod notify_cmd;
mod release_mr_cmd;
mod review_cmd;
mod run_cmds;
mod screenshot_check;
mod screenshot_cmd;
mod screenshot_serve;
mod secrets_cmd;
mod serve_cmd;
mod shared_cmd;
mod slack_cmd;
mod status_cmd;
mod timer_cmd;
mod topic_cmd;
mod update_cmd;
mod watch_cmd;
mod webhook_cmd;

use clap::{Parser, Subcommand};
use std::process::ExitCode;

/// LoopX: the loop-engineering CLI, scheduler and dashboard in one binary.
#[derive(Parser)]
#[command(name = "loopx", version = loopx_core::VERSION, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Loop definitions: init, validate, audit, run, status, inspect, replay, cost, doctor, eval
    Loop {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Performance report from the event log
    Metrics {
        /// `[--days N] [--project NAME] [--events-dir DIR]`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Update check: `check|status|notification`
    Update {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// OAuth sign-ins: `<google|linkedin> start|status|refresh|logout`
    Auth {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Secret store: `migrate [--dry-run] [--yes]`, `list`, `set`, `delete`
    Secrets {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// MCP servers: `list`, `test <name>`, `add-playwright`, `remove <name>`, `secret set|delete <account>`
    Mcp {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Run a LoopKit plugin
    Loopkit {
        /// `<plugin> <run_id> [--force]` or `list`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// The loops registry: look up registered loops and their settings
    Loops {
        /// `names` or `<entry-point|timeout-seconds|log-suffix|emit-run-events|bash-env> <name>`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Which AI CLI the loops use
    AiCli {
        /// `get` or `set <claude|codex|gemini|kimi|cursor>`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Headless screenshot of a page (optionally starting its dev server)
    Screenshot {
        /// `--url U --out F.png [--serve CMD] [--cwd DIR] [--selector CSS] [--full-page] [--viewport WxH] [--mock FILE] [--session FILE] [--wait-for CSS] [--timeout-s N]`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Keyword risk score for issue text
    Risk {
        /// `score --title T --description D`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// AI cost extraction and report
    Cost {
        /// `extract-result-text|usage-json --cli-output-file F` or `report [--days N] [--events-dir P]`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Lesson reuse report
    Learning {
        /// `[--days N] [--project P] [--events-dir P]`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// File-based per-issue task memory
    MemoryStore {
        /// `add <alias> <iid> <lesson> [tags] [category]`, `get <alias> <iid>` or `list <alias>`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Review local changes like the MR Review loop (`[--base B|--uncommitted] [--format ndjson] [--gate SEV]`), or check its `config` and `tools`
    Review {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Set up, check or switch off GitLab webhooks
    Webhook {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Set, list or cancel one-off timers (reminders and loop wake-ups)
    Timer {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Route a loop notification to its connectors
    NotifyLoop {
        /// `<loop_name> <text>`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Append to / read the event ledger
    Events {
        /// `emit --type T --run-id R [--data JSON ...]` or `list (--date D | --run-id R) [...]`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Event ledger maintenance
    Ledger {
        /// `backfill [--results-dir DIR] [--events-dir DIR]`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Read the per-machine project config
    Config {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Post a message to the Slack webhook
    #[command(disable_help_flag = true)]
    Notify {
        /// `[--bundle=<name>] [--blocks=<json>] <message text>`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// GitLab REST helpers
    #[command(disable_help_flag = true)]
    Gitlab {
        /// `[--instance=<name>] <command> [args...]`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Terminal view of every loop step: what runs now plus the newest steps (`--follow`, `--lines N`)
    Watch {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Write run status files
    Status {
        /// `write <state> [--loop NAME] ...` or `topic <name> <state> [--current-step TEXT]`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Run one registered loop now
    Run {
        /// `<loop_name> [extra_args...]`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// First-launch checks: AI CLIs, credentials, config files, backend
    Doctor {
        /// `[--json]`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Serve the dashboard backend and the Mac app's API
    Serve {
        /// `[--port N] [--no-legacy]`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// What the LoopX app runs as it quits (`quit`: stop every run, pause the Slack listener) and starts (`launched`)
    App {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// The Slack agent: `listen [--account ID]` (Socket Mode listener), `status`, `test [--account ID]`, `install [--yes]`, `uninstall`, `restart`, `pause`, `resume`, `manifest`
    Slack {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Queue every loop that is due and start the queue worker (what the app runs every minute); `status [--json]` checks it is ticking
    Scheduler {
        /// `[status [--json]]`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Internal: drains the run queue, one loop after another (started by `scheduler`)
    #[command(name = "queue-worker", hide = true)]
    QueueWorker,
    /// Internal: starts an MCP server with its Keychain secrets (written into a run's MCP config)
    #[command(name = "mcp-launch", hide = true)]
    McpLaunch {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Internal: the supervised process behind `loopx run`
    #[command(name = "_entry", hide = true)]
    Entry {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// See and answer the loop's pending approvals
    Approvals {
        /// `list [--all]`, `show <id>`, `approve <id>`, `deny <id>`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Per-project lessons learned
    Memory {
        /// `get <instance> <project_id>` or `add <instance> <project_id> <lesson> [issue_iid] [tags]`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// One home for every AI tool's instructions, skills, sessions and memory: `status`, `link`, `unlink`, `here`
    Shared {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// The dashboard chat inbox: `read` (unseen user messages, marked seen) or `add <user|loop> <text>`
    Messages {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Sign in to LinkedIn for connector `<account_id>` in a visible Chrome window (what Connect LinkedIn runs)
    #[command(name = "linkedin-login")]
    LinkedinLogin { account_id: String },
    /// Offline stand-in for `chat-tool` used only by the chat eval
    #[command(name = "_chat-eval-stub", hide = true)]
    ChatEvalStub {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// What a claude hook runs: `<activity-file> <label>`, the hook's JSON on stdin
    #[command(name = "_agent-hook", hide = true)]
    AgentHook {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// The `acp` AI CLI: drives an Agent Client Protocol agent for one prompt and prints one JSON result
    #[command(name = "_acp", hide = true)]
    Acp {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// What the agent's `node`/`npm`/... shims run: `<shim-dir> <tool> [args]`
    #[command(name = "_node-shim", hide = true)]
    NodeShim {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// The command the dashboard chat assistant runs: `<action> [args]` (status, history-*, run-now, topic-save, call <tool> <json>, ...)
    ChatTool {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Per-issue git worktrees
    Worktree {
        #[command(subcommand)]
        command: WorktreeCommand,
    },
    /// Merge requests
    Mr {
        #[command(subcommand)]
        command: MrCommand,
    },
    /// Fix an open merge request's review feedback (`run <account:project!iid>`, `announce <plan-file>`)
    MrFix {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Create a release merge request from the changes between two branches (`run <job_id>`)
    ReleaseMr {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Inbox Triage loop
    Inbox {
        /// `run <run_id>`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Topic monitor registry and dedup state
    Topic {
        #[command(subcommand)]
        command: TopicCommand,
    },
    /// GitLab issue helpers
    Issues {
        #[command(subcommand)]
        command: IssuesCommand,
    },
}

#[derive(Subcommand)]
enum WorktreeCommand {
    /// Create or sync the worktree for an issue; prints its path
    New {
        /// `<repo_path> <default_branch> <issue_iid> <worktree_root> [--linked <home_alias>]`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}

#[derive(Subcommand)]
enum MrCommand {
    /// Push an issue branch (feature#*, bug#*, loop/issue-*) and open a merge request
    Open {
        /// `<repo_path> <branch> <target_branch> <title>`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Push new commits on an issue branch that already has a merge request
    Push {
        /// `<repo_path> <branch>`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}

#[derive(Subcommand)]
enum TopicCommand {
    /// Run the topic monitor loop now
    Run,
    /// Read topics.json
    Config {
        /// `names` or `topic <name>`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Items already reported per topic
    Seen {
        /// `get <topic>` or `add <topic> <url> <title>`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Save this run's briefing; the loop posts it to Slack when the topic ends
    Report {
        /// `<topic> '<briefing json>'`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}

#[derive(Subcommand)]
enum IssuesCommand {
    /// List open issues assigned to a user
    List {
        /// `[username] [project_alias...]`; defaults come from projects.json
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// New issue notes since the loop last looked
    Comments {
        /// `<instance> <project_id> <issue_iid> [exclude_author]` or `mark-seen <instance> <project_id> <issue_iid>`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Save the images in an issue's description and comments for the agent to look at
    Images {
        /// `<instance> <project_id> <issue_iid>`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}

fn main() -> ExitCode {
    // The real Chrome backend for the LinkedIn connector's Test and the LinkedIn Autopilot loop.
    loopx_core::linkedin_browser::register();
    match Cli::parse().command {
        Command::LinkedinLogin { account_id } => linkedin_login(&account_id),
        Command::Loop { args } => loop_cmd::run(&args),
        Command::Metrics { args } => metrics_cmd::run(&args),
        Command::Update { args } => update_cmd::run(&args),
        Command::Auth { args } => auth_cmd::run(&args),
        Command::Secrets { args } => secrets_cmd::run(&args),
        Command::Mcp { args } => mcp_cmd::run(&args),
        Command::McpLaunch { args } => mcp_cmd::launch(&args),
        Command::Loopkit { args } => loopkit_cmd::run(&args),
        Command::Loops { args } => loops_cmd::loops(&args),
        Command::AiCli { args } => loops_cmd::ai_cli(&args),
        Command::Screenshot { args } => screenshot_cmd::run(&args),
        Command::Risk { args } => accounting_cmds::risk(&args),
        Command::Cost { args } => accounting_cmds::cost(&args),
        Command::Learning { args } => accounting_cmds::learning(&args),
        Command::MemoryStore { args } => accounting_cmds::memory_store(&args),
        Command::NotifyLoop { args } => accounting_cmds::notify_loop(&args),
        Command::Timer { args } => timer_cmd::run(&args),
        Command::Review { args } => review_cmd::run(&args),
        Command::Webhook { args } => webhook_cmd::run(&args),
        Command::Events { args } => events_cmd::run(&args),
        Command::Ledger { args } => events_cmd::ledger(&args),
        Command::Config { args } => config_cmd::run(&args),
        Command::Memory { args } => memory_cmd::run(&args),
        Command::Shared { args } => shared_cmd::run(&args),
        Command::Messages { args } => messages_cmd::run(&args),
        Command::ChatTool { args } => chat_tool_cmd::run(&args),
        Command::ChatEvalStub { args } => chat_tool_cmd::eval_stub(&args),
        Command::AgentHook { args } => {
            loopx_core::agent_activity::hook_main(&args, std::io::stdin());
            ExitCode::SUCCESS
        }
        Command::Acp { args } => ExitCode::from(
            loopx_core::agents::acp::bridge_main(&args, &mut std::io::stdout()).clamp(0, 255) as u8,
        ),
        Command::NodeShim { args } => {
            ExitCode::from(loopx_core::node_env::shim_main(&args).clamp(0, 255) as u8)
        }
        Command::Approvals { args } => approvals_cmd::run(&args),
        Command::Run { args } => run_cmds::run(&args),
        Command::Scheduler { args } => run_cmds::scheduler(&args),
        Command::QueueWorker => run_cmds::queue_worker(&[]),
        Command::Doctor { args } => doctor_cmd::run(&args),
        Command::Serve { args } => serve_cmd::run(&args),
        Command::Slack { args } => slack_cmd::run(&args),
        Command::App { args } => app_cmd::run(&args),
        Command::Entry { args } => run_cmds::entry(&args),
        Command::Status { args } => status_cmd::run(&args),
        Command::Watch { args } => watch_cmd::run(&args),
        Command::Gitlab { args } => gitlab_cmd::run(&args),
        Command::Worktree {
            command: WorktreeCommand::New { args },
        } => git_cmds::worktree_new(&args),
        Command::Mr {
            command: MrCommand::Open { args },
        } => git_cmds::mr_open(&args),
        Command::Mr {
            command: MrCommand::Push { args },
        } => git_cmds::mr_push(&args),
        Command::MrFix { args } => mr_fix_cmd::run(&args),
        Command::ReleaseMr { args } => release_mr_cmd::run(&args),
        Command::Notify { args } => notify_cmd::run(&args),
        Command::Inbox { args } => match args.split_first() {
            Some((sub, rest)) if sub == "run" => inbox_cmd::run(rest),
            _ => {
                eprintln!("Usage: loopx inbox run <run_id>");
                ExitCode::from(2)
            }
        },
        Command::Topic {
            command: TopicCommand::Run,
        } => run_cmds::topic_run(&[]),
        Command::Topic {
            command: TopicCommand::Config { args },
        } => topic_cmd::config(&args),
        Command::Topic {
            command: TopicCommand::Seen { args },
        } => topic_cmd::seen(&args),
        Command::Topic {
            command: TopicCommand::Report { args },
        } => topic_cmd::report(&args),
        Command::Issues {
            command: IssuesCommand::List { args },
        } => issues_cmd::list(&args),
        Command::Issues {
            command: IssuesCommand::Comments { args },
        } => issues_cmd::comments(&args),
        Command::Issues {
            command: IssuesCommand::Images { args },
        } => issues_cmd::images(&args),
    }
}

fn linkedin_login(account_id: &str) -> ExitCode {
    use loopx_core::linkedin_browser::{interactive_login, SIGN_IN_TIMEOUT};
    if !loopx_core::connectors_config::is_valid_id(account_id) {
        eprintln!("invalid connector id: {account_id}");
        return ExitCode::from(2);
    }
    println!("Sign in to LinkedIn in the Chrome window that opened...");
    match interactive_login(account_id, SIGN_IN_TIMEOUT) {
        Ok(()) => {
            println!("LinkedIn connected ({account_id})");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("LinkedIn sign-in did not complete: {}", e.class_name());
            ExitCode::FAILURE
        }
    }
}
