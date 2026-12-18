//! The commands loops call: `memory`, `event`, `notify`, `topic`, `status`,
//! `message` and `timer`. Typed arguments over the handlers the old
//! `memory-store`, `events`/`ledger`, `notify`/`notify-loop`, `topic`,
//! `status`, `messages` and `timer` ran; each leaf rebuilds the argv (or the
//! request) that handler takes, so what it prints is unchanged.

use super::Rest;
use crate::notify_cmd::Request;
use crate::{
    accounting_cmds, events_cmd, messages_cmd, notify_cmd, status_cmd, timer_cmd, topic_cmd,
};
use clap::{Args, Subcommand, ValueEnum};
use loopx_core::cli_ref::{self, IssueRef, ProjectRef};
use std::process::ExitCode;

fn s(v: &str) -> String {
    v.to_string()
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("{msg}");
    ExitCode::from(1)
}

// ---- memory ----

#[derive(Subcommand)]
pub enum MemoryCmd {
    /// A project's task memories as JSON (those still in use)
    List {
        /// The project alias
        project: String,
    },
    /// One issue's task memory (JSON, `null` when there is none)
    Get {
        /// `<alias>#<iid>`, e.g. `web#42`
        #[arg(value_parser = cli_ref::parse_issue)]
        issue: IssueRef,
    },
    /// Record a lesson learned on an issue
    Add {
        /// `<alias>#<iid>`, e.g. `web#42`
        #[arg(value_parser = cli_ref::parse_issue)]
        issue: IssueRef,
        /// The lesson
        #[arg(allow_hyphen_values = true)]
        lesson: String,
        /// Comma-separated tags
        #[arg(long, value_name = "A,B", allow_hyphen_values = true)]
        tags: Option<String>,
        /// The lesson's category
        #[arg(long, value_name = "NAME", allow_hyphen_values = true)]
        category: Option<String>,
    },
    /// The project's setup knowledge
    Setup {
        /// The project alias
        project: String,
    },
    /// The project's profile (markdown)
    Profile {
        /// The project alias
        project: String,
    },
    /// The memory graph, for one project or (`--all`) every project
    Graph {
        /// The project alias (default: all)
        project: Option<String>,
        /// Include every project
        #[arg(long)]
        all: bool,
    },
    /// A project's guide, or one guide page by its slug
    Guide {
        /// The project alias
        project: String,
        /// One page of the guide
        slug: Option<String>,
    },
}

/// What `memory add` prints for a first argument that is not an issue ref:
/// the 0.24 project-lesson write `memory add <instance> <project_id> <lesson>`,
/// or a task-memory write missing its `#<iid>`. It names both stores.
pub const LESSONS_MOVED: &str = "loopx: 'memory add' takes an issue ref: task memory is 'loopx memory add <alias>#<iid> <lesson>'; project lessons moved to 'loopx project lesson add <project> <lesson>'";

/// `memory add <x> ...` where `<x>` is not a `<project>#<iid>` ref at all (no
/// `#`: the 0.24 `<instance> <project_id>` lesson form). Checked before clap so
/// that form gets the pointer, not a usage error, and nothing is written. A
/// malformed ref (`web#abc`) keeps clap's own error.
pub fn is_moved_lesson_write(argv: &[String]) -> bool {
    match argv {
        [noun, verb, first, ..] if noun == "memory" && verb == "add" => {
            !first.starts_with('-') && !first.contains('#')
        }
        _ => false,
    }
}

/// Task memory is kept per project alias: an `<instance>:<project_id>` reference has none.
fn alias_of(issue: &IssueRef) -> Result<String, String> {
    match &issue.project {
        ProjectRef::Alias(a) => Ok(a.clone()),
        ProjectRef::Id {
            instance,
            project_id,
        } => Err(format!(
            "memory is kept per project alias: use <alias>#{}, not {instance}:{project_id}#{}",
            issue.iid, issue.iid
        )),
    }
}

pub fn run_memory(c: MemoryCmd) -> ExitCode {
    let argv = match c {
        MemoryCmd::List { project } => vec![s("list"), project],
        MemoryCmd::Setup { project } => vec![s("setup"), project],
        MemoryCmd::Profile { project } => vec![s("profile"), project],
        MemoryCmd::Guide { project, slug } => {
            [s("guide"), project].into_iter().chain(slug).collect()
        }
        MemoryCmd::Graph { project, all } => [s("graph")]
            .into_iter()
            .chain(project)
            .chain(all.then(|| s("--all")))
            .collect(),
        MemoryCmd::Get { issue } => match alias_of(&issue) {
            Ok(alias) => vec![s("get"), alias, issue.iid.to_string()],
            Err(e) => return fail(&e),
        },
        MemoryCmd::Add {
            issue,
            lesson,
            tags,
            category,
        } => {
            let alias = match alias_of(&issue) {
                Ok(a) => a,
                Err(e) => return fail(&e),
            };
            let mut argv = vec![s("add"), alias, issue.iid.to_string(), lesson];
            if tags.is_some() || category.is_some() {
                argv.push(tags.unwrap_or_default());
            }
            argv.extend(category);
            argv
        }
    };
    accounting_cmds::memory_store(&argv)
}

// ---- event ----

#[derive(Subcommand)]
pub enum EventCmd {
    /// Append an event: `--type T --run-id R [--issue-run-id I] [--project P] [--issue-iid N] [--data JSON] [--events-dir D]`
    Emit(Rest),
    /// Print events: `(--date D | --run-id R) [--events-dir D]`
    List(Rest),
    /// Rebuild the ledger from stored results: `[--results-dir D] [--events-dir D]`
    Backfill(Rest),
}

pub fn run_event(c: EventCmd) -> ExitCode {
    match c {
        EventCmd::Emit(r) => events_cmd::run(&r.after("emit")),
        EventCmd::List(r) => events_cmd::run(&r.after("list")),
        EventCmd::Backfill(r) => events_cmd::ledger(&r.after("backfill")),
    }
}

// ---- notify ----

/// Post a message to the loop's connectors.
///
/// A message that starts with `-` goes after `--`: `loopx notify -- "-1 failing"`.
#[derive(Args)]
#[command(
    after_help = "A message that starts with `-` goes after `--`: loopx notify -- \"-1 failing\"",
    override_usage = "loopx notify [OPTIONS] [--] <TEXT>\n       loopx notify --loop <NAME> [--] <TEXT>"
)]
pub struct NotifyArgs {
    /// Post to this loop's connectors instead of the Slack webhook
    #[arg(
        long = "loop",
        value_name = "NAME",
        conflicts_with_all = ["bundle", "blocks", "urgent", "about"]
    )]
    loop_name: Option<String>,
    /// Name the message's bundle
    #[arg(long, value_name = "NAME")]
    bundle: Option<String>,
    /// Slack blocks (a JSON array)
    #[arg(long, value_name = "JSON")]
    blocks: Option<String>,
    /// Send now, even in quiet hours
    #[arg(long)]
    urgent: bool,
    /// Dedupe key: the same key is sent once a day
    #[arg(long, value_name = "KEY")]
    about: Option<String>,
    /// The message
    #[arg(value_name = "TEXT", allow_hyphen_values = true)]
    text: Vec<String>,
}

pub fn run_notify(a: NotifyArgs) -> ExitCode {
    if let Some(loop_name) = a.loop_name {
        let argv: Vec<String> = std::iter::once(loop_name).chain(a.text).collect();
        return accounting_cmds::notify_loop(&argv);
    }
    notify_cmd::run(Request {
        bundle: a.bundle,
        blocks: a.blocks,
        urgent: a.urgent,
        about: a.about.filter(|k| !k.is_empty()),
        text: a.text.into_iter().next(),
    })
}

// ---- topic ----

#[derive(Subcommand)]
pub enum TopicCmd {
    /// The configured topic names, one per line
    List,
    /// One topic's configuration (JSON)
    Get {
        /// The topic name
        name: String,
    },
    /// The URLs already reported for a topic (JSON), or `--add` one
    Seen {
        /// The topic name
        topic: String,
        /// Record this URL as reported, with its `--title`
        #[arg(long, value_name = "URL", allow_hyphen_values = true)]
        add: Option<String>,
        /// The reported item's title
        #[arg(
            long,
            value_name = "TEXT",
            requires = "add",
            allow_hyphen_values = true
        )]
        title: Option<String>,
    },
    /// Old home of `run topic-loop`
    #[command(hide = true, disable_help_flag = true)]
    Run(Rest),
    /// Save a topic's briefing: `<topic> '{"summary": "...", "items": [...]}'`
    Report {
        /// The topic name
        topic: String,
        /// The briefing JSON
        #[arg(allow_hyphen_values = true)]
        json: String,
    },
}

pub fn run_topic(c: TopicCmd) -> ExitCode {
    match c {
        TopicCmd::List => topic_cmd::config(&[s("names")]),
        TopicCmd::Get { name } => topic_cmd::config(&[s("topic"), name]),
        TopicCmd::Seen {
            topic,
            add: Some(url),
            title,
        } => topic_cmd::seen(
            &[s("add"), topic, url]
                .into_iter()
                .chain(title)
                .collect::<Vec<_>>(),
        ),
        TopicCmd::Seen { topic, .. } => topic_cmd::seen(&[s("get"), topic]),
        // Bare `topic run` is rewritten to `run topic-loop` before it gets here; what
        // reaches this arm is `--help` or extra arguments, answered as they always were.
        TopicCmd::Run(r) if r.args.iter().any(|a| a == "--help" || a == "-h") => {
            println!("Usage: loopx run topic-loop");
            ExitCode::SUCCESS
        }
        TopicCmd::Run(_) => {
            eprintln!("Usage: loopx topic <list|get|seen|report> ...");
            ExitCode::from(2)
        }
        TopicCmd::Report { topic, json } => topic_cmd::report(&[topic, json]),
    }
}

// ---- status ----

#[derive(Subcommand)]
pub enum StatusCmd {
    /// Write a loop's (or, with `--topic`, a topic's) run status
    Set {
        /// idle, running, done, failed, ...
        state: String,
        /// The loop (default: issue-loop)
        #[arg(long = "loop", value_name = "NAME", conflicts_with = "topic")]
        loop_name: Option<String>,
        /// Write this topic's status instead (uses only `--current-step`)
        #[arg(long, value_name = "NAME")]
        topic: Option<String>,
        /// The run's exit code
        #[arg(long, value_name = "N", allow_hyphen_values = true)]
        exit_code: Option<String>,
        /// The issue being worked on
        #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
        current_issue: Option<String>,
        /// What the run is doing now
        #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
        current_step: Option<String>,
        /// The run's process id
        #[arg(long, value_name = "N", allow_hyphen_values = true)]
        pid: Option<String>,
    },
}

pub fn run_status(c: StatusCmd) -> ExitCode {
    let StatusCmd::Set {
        state,
        loop_name,
        topic,
        exit_code,
        current_issue,
        current_step,
        pid,
    } = c;
    let flag = |name: &str, v: Option<String>| -> Vec<String> {
        v.map(|v| vec![s(name), v]).unwrap_or_default()
    };
    if let Some(topic) = topic {
        let mut argv = vec![s("topic"), topic, state];
        argv.extend(flag("--current-step", current_step));
        return status_cmd::run(&argv);
    }
    let mut argv = vec![s("write"), state];
    argv.extend(flag("--loop", loop_name));
    argv.extend(flag("--exit-code", exit_code));
    argv.extend(flag("--current-issue", current_issue));
    argv.extend(flag("--current-step", current_step));
    argv.extend(flag("--pid", pid));
    status_cmd::run(&argv)
}

// ---- message ----

#[derive(Clone, Copy, ValueEnum)]
pub enum Who {
    /// A message from the user
    User,
    /// A message from the loop
    Loop,
}

#[derive(Subcommand)]
pub enum MessageCmd {
    /// The chat messages from the user the loop has not read yet (JSON)
    Read,
    /// Add a chat message
    Add {
        /// Who says it
        who: Who,
        /// The message
        #[arg(allow_hyphen_values = true)]
        text: String,
    },
}

pub fn run_message(c: MessageCmd) -> ExitCode {
    match c {
        MessageCmd::Read => messages_cmd::run(&[s("read")]),
        MessageCmd::Add { who, text } => {
            let who = match who {
                Who::User => "user",
                Who::Loop => "loop",
            };
            messages_cmd::run(&[s("add"), s(who), text])
        }
    }
}

// ---- timer ----

#[derive(Subcommand)]
pub enum TimerCmd {
    /// Set a timer: a reminder to you, or (`--run`) a loop's wake-up
    #[command(
        after_help = "<WHEN>: 30m, 2h, 1d, 1h30m, 09:00, 2026-12-01 09:00 or an RFC 3339 time.\nWithout --run the note is sent to you as a reminder when it is due; with --run\nthe loop runs then (one issue's run with --issue) and its agent sees the note."
    )]
    Add {
        /// When it is due
        when: String,
        /// What it is for
        #[arg(allow_hyphen_values = true)]
        note: Vec<String>,
        /// Send the reminder as urgent
        #[arg(long)]
        urgent: bool,
        /// Run this loop when due instead of sending a reminder
        #[arg(long, value_name = "LOOP")]
        run: Option<String>,
        /// With `--run issue-loop`: only this issue's run (`<alias>#<iid>`)
        #[arg(long, value_name = "REF")]
        issue: Option<String>,
    },
    /// The timers that are waiting
    List {
        /// As JSON
        #[arg(long)]
        json: bool,
    },
    /// Cancel a waiting timer
    Remove {
        /// The timer's id (see `timer list`)
        id: String,
    },
}

pub fn run_timer(c: TimerCmd) -> ExitCode {
    match c {
        TimerCmd::Add {
            when,
            note,
            urgent,
            run,
            issue,
        } => {
            let mut argv = vec![s("add"), when];
            argv.extend(note);
            if urgent {
                argv.push(s("--urgent"));
            }
            if let Some(r) = run {
                argv.extend([s("--run"), r]);
            }
            if let Some(i) = issue {
                argv.extend([s("--issue"), i]);
            }
            timer_cmd::run(&argv)
        }
        TimerCmd::List { json } => timer_cmd::run(
            &[s("list")]
                .into_iter()
                .chain(json.then(|| s("--json")))
                .collect::<Vec<_>>(),
        ),
        TimerCmd::Remove { id } => timer_cmd::run(&[s("remove"), id]),
    }
}
