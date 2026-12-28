//! Runs every automation a user made ([`crate::custom_loops`]): their
//! instructions go to an agent session whose only command is
//! `loopx automation-tool <name>`, and its reply is the result. LoopKit does the
//! rest (lock, history, notification).

use crate::bots::{self, routines, turn, Bot, Bots};
use crate::custom_loops::{bot_of, gate, Draft, Store};
use crate::loopkit::{
    terminated, LoopContext, LoopPlugin, ModelAnswer, ModelError, Outcome, PluginError, RunOptions,
    Status, Told, WorkItem,
};
use crate::proc;
use crate::quota;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

/// The reply that means "no message this time".
pub const QUIET: &str = "NOTHING_TO_REPORT";
const QUIET_SUMMARY: &str = "Nothing to report";
const SUMMARY_CHARS: usize = 200;
/// How much of a failed CLI's output is logged (the usage-limit check reads it).
const LOGGED_CHARS: usize = 800;
const COST_LIMIT: &str = "it reached its cost limit";
/// Why a run failed when the CLI says so itself; what it said follows.
const REPORTED: &str = "the AI CLI reported an error";

/// The CLI a custom automation runs on. Only Claude and Codex can be held to one
/// command, so any other choice runs on Claude.
pub fn custom_cli(selected: &str) -> &'static str {
    if selected == "codex" {
        "codex"
    } else {
        "claude"
    }
}

pub struct CustomLoop {
    name: String,
    draft: Draft,
    cli: String,
    exe: String,
    program: Option<PathBuf>,
    /// Where the Bots are, for a Bot's routine.
    bots: Bots,
    /// Whether the run was told to stop; then its Bot hears nothing from it.
    stopped: fn() -> bool,
}

impl CustomLoop {
    pub fn new(name: &str, draft: Draft) -> Self {
        Self {
            name: name.into(),
            draft,
            cli: custom_cli(&crate::ai_cli_config::selected_cli()).into(),
            exe: std::env::current_exe()
                .map_or_else(|_| "loopx".into(), |p| p.display().to_string()),
            program: None,
            bots: Bots::live(),
            stopped: terminated,
        }
    }

    pub fn with_bots(mut self, bots: Bots) -> Self {
        self.bots = bots;
        self
    }

    #[cfg(test)]
    pub(crate) fn with_stopped(mut self, stopped: fn() -> bool) -> Self {
        self.stopped = stopped;
        self
    }

    /// The executable to start instead of the CLI's own (tests).
    pub fn with_program(mut self, program: PathBuf) -> Self {
        self.program = Some(program);
        self
    }

    pub fn with_cli(mut self, cli: &str) -> Self {
        self.cli = cli.into();
        self
    }

    pub fn with_exe(mut self, exe: &str) -> Self {
        self.exe = exe.into();
        self
    }

    /// The command the agent may run, up to the tool call itself.
    fn command(&self) -> String {
        format!(
            "{} automation-tool {}",
            crate::chat::shell_quote(&self.exe),
            self.name
        )
    }

    fn system_prompt(
        &self,
        ctx: &LoopContext,
        tools: &[String],
        bot: Option<&Bot>,
    ) -> Result<String, ModelError> {
        let path = ctx.repo_root.join("loops/custom/prompt.md");
        let template = std::fs::read_to_string(&path).map_err(|e| {
            ModelError::new("FileNotFoundError", format!("{}: {e}", path.display()))
        })?;
        let now = ctx.now.with_timezone(&chrono::Local);
        let mut system = template
            .replace(
                "{{now}}",
                &now.format("%A %Y-%m-%d %H:%M (UTC%:z)").to_string(),
            )
            .replace("{{command}}", &self.command())
            .replace("{{searches}}", &gate::MAX_SEARCHES.to_string())
            .replace("{{tools}}", &gate::describe(tools))
            // Last: the user's text is never searched for placeholders.
            .replace("{{label}}", &self.draft.label);
        if let Some(bot) = bot {
            system += "\n\nThis automation is a routine of the Bot described below, and you do \
                       its work. Every rule above holds, and this run cannot change what the Bot \
                       remembers.\n\n";
            system += &turn::context(&self.bots, bot);
        }
        Ok(system)
    }

    /// The CLI's arguments for one run.
    fn argv(&self, instructions: &str, system: &str, budget_usd: f64) -> Vec<String> {
        let subcommand = ["automation-tool", self.name.as_str()];
        locked_argv(
            &self.cli,
            &self.exe,
            subcommand,
            system,
            instructions,
            budget_usd,
            Session {
                stream: false,
                transcript: self.draft.bot.is_none(),
                model: None,
                images: &[],
            },
        )
    }
}

/// How [`locked_argv`] runs the CLI; Codex can neither stream nor leaves a transcript.
#[derive(Clone, Copy)]
pub struct Session<'a> {
    /// It prints its reply as it writes it.
    pub stream: bool,
    /// It may keep a transcript under `~/.claude/projects`. Not for a Bot: deleting its
    /// conversation would leave the text there.
    pub transcript: bool,
    /// `None` is Claude's [`crate::models::GENERAL`], or Codex's own default.
    pub model: Option<&'a str>,
    /// The images of the prompt. Claude then reads both from its stdin, as one
    /// `stream-json` message, and the prompt is not among its arguments.
    pub images: &'a [PathBuf],
}

/// The arguments, after the program, of a [`custom_cli`] session whose only
/// command is `<exe> <subcommand>`.
pub fn locked_argv(
    cli: &str,
    exe: &str,
    subcommand: [&str; 2],
    system: &str,
    prompt: &str,
    budget_usd: f64,
    session: Session,
) -> Vec<String> {
    let [action, name] = subcommand;
    if cli == "codex" {
        let mut args = crate::chat::codex_tool_args(
            &format!("{exe} {action} {name}"),
            &[exe, action, name],
            &codex_env(),
            None,
            &format!("{system}\n\n{prompt}"),
        );
        if let Some(model) = session.model {
            // After `exec`: the prompt has to stay last.
            args.splice(1..1, crate::models::args(model));
        }
        // Before another option, because `--image` takes all that follows.
        let images = session
            .images
            .iter()
            .flat_map(|i| ["--image".into(), i.display().to_string()]);
        args.splice(1..1, images);
        return args;
    }
    let output: &[&str] = if session.stream {
        &["stream-json", "--include-partial-messages", "--verbose"]
    } else {
        &["json"]
    };
    let mut args: Vec<String> = ["-p", "--output-format"]
        .iter()
        .chain(output)
        .map(|a| a.to_string())
        .collect();
    args.extend(
        [
            "--safe-mode",
            // Nobody is watching: the user's own permission rules, or a bypass
            // mode, must not widen the one command below. Anything else is denied.
            "--setting-sources",
            "",
            "--permission-mode",
            "dontAsk",
            "--tools",
            "Bash",
            "--allowedTools",
            &format!("Bash({} {action} {name} *)", crate::chat::shell_quote(exe)),
            "--disallowedTools",
            crate::chat::DISALLOWED_TOOLS,
        ]
        .map(String::from),
    );
    if !session.transcript {
        args.push("--no-session-persistence".into());
    }
    args.extend(crate::models::args(
        session.model.unwrap_or(crate::models::GENERAL),
    ));
    args.extend(crate::cost::budget_args(Some(budget_usd)));
    args.extend(["--append-system-prompt", system].map(String::from));
    args.extend(match session.images {
        [] => ["--", prompt].map(String::from),
        _ => ["--input-format", "stream-json"].map(String::from),
    });
    args
}

/// What Codex hands on to the tool server besides its basic environment.
fn codex_env() -> Vec<String> {
    std::env::vars_os()
        .filter_map(|(k, _)| k.into_string().ok())
        .filter(|k| k.starts_with("LOOP"))
        .chain(
            [
                "LOOP_RUN_ID",
                "LOOP_BOT_TURN",
                "LOOPX_ROOT",
                "CODEX_HOME",
                "CLAUDE_CONFIG_DIR",
            ]
            .map(String::from),
        )
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// `text` with its images as links: showing an image fetches it, which would send
/// out whatever an injected answer put in the address.
pub(crate) fn without_images(text: &str) -> String {
    let mut text = text.to_string();
    // Again until none is left: "!![" leaves one behind.
    while text.contains("![") {
        text = text.replace("![", "[");
    }
    text
}

/// The reply and its cost from the CLI's stdout, or why there is none.
fn read_reply(cli: &str, stdout: &str) -> Result<(String, Option<f64>), (String, Option<f64>)> {
    if cli == "codex" {
        return Ok((without_images(stdout), None));
    }
    let Ok(reply) = serde_json::from_str::<Value>(stdout) else {
        return Err(("the AI CLI returned nothing readable".into(), None));
    };
    let cost = reply.get("total_cost_usd").and_then(Value::as_f64);
    if reply.get("subtype").and_then(Value::as_str) == Some("error_max_budget_usd") {
        return Err((
            format!("{COST_LIMIT} before finishing; raise the limit or ask for less"),
            cost,
        ));
    }
    match reply.get("result").and_then(Value::as_str) {
        Some(text) if reply.get("is_error") != Some(&Value::Bool(true)) => {
            Ok((without_images(text), cost))
        }
        other => Err((
            format!(
                "{REPORTED}: {}",
                other
                    .unwrap_or("no details")
                    .chars()
                    .take(200)
                    .collect::<String>()
            ),
            cost,
        )),
    }
}

impl LoopPlugin for CustomLoop {
    fn loop_name(&self) -> &str {
        &self.name
    }

    fn definition_dir(&self) -> &str {
        "custom"
    }

    fn discover(&self, _ctx: &LoopContext) -> Result<Vec<WorkItem>, PluginError> {
        // Forced: "already seen" must never skip a scheduled run.
        Ok(vec![WorkItem::new(
            &self.draft.label,
            &self.draft.label,
            Value::Null,
        )
        .with_force()])
    }

    fn build_prompt(&self, _item: &WorkItem, _ctx: &LoopContext) -> Result<String, PluginError> {
        Ok(self.draft.instructions.clone())
    }

    fn call_model(&self, prompt: &str, ctx: &LoopContext) -> Result<ModelAnswer, ModelError> {
        let bot = match &self.draft.bot {
            Some(id) => {
                let bot = self.bots.get(id);
                Some(bot.ok_or_else(|| ModelError::new("RunFailed", bots::gone(id)))?)
            }
            None => None,
        };
        let mut tools = self.draft.tools.clone();
        if let Some(bot) = &bot {
            // The gate refuses the others.
            tools.retain(|t| bot.tools.contains(t));
            if tools.is_empty() {
                return Err(ModelError::new("RunFailed", routines::NO_TOOLS));
            }
        }
        let system = self.system_prompt(ctx, &tools, bot.as_ref())?;
        let budget = gate::session_budget(&tools, self.draft.budget_usd);
        let program = self
            .program
            .clone()
            .or_else(|| crate::runner_util::agent_program_off_path(&self.cli))
            .unwrap_or_else(|| self.cli.clone().into());
        let failed = |message: String, cost: Option<f64>| {
            // A Bot's routine says it in its own words, wherever this text goes.
            let message = match &bot {
                Some(_) => routines::plain(&message).into(),
                None => message,
            };
            let mut e = ModelError::new("RunFailed", message);
            e.cost_usd = cost.map(|c| c + self.search_cost(ctx));
            e
        };
        // Outside any project, so no CLAUDE.md or memory of one is read.
        let scratch =
            std::env::temp_dir().join(format!("loopx-custom-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&scratch)
            .map_err(|e| failed(format!("no scratch folder: {e}"), None))?;
        let mut command = Command::new(&program);
        command
            .args(self.argv(prompt, &system, budget))
            .current_dir(&scratch)
            .env("LOOP_RUN_ID", &ctx.run_id)
            .env("LOOPX_ROOT", &ctx.repo_root);
        let minutes = ctx.definition.stop_conditions.max_runtime_minutes;
        let out = proc::run(
            &mut command,
            None,
            Some(Duration::from_secs_f64(minutes * 60.0)),
        );
        let _ = std::fs::remove_dir_all(&scratch);
        let out = out.map_err(|e| {
            let program = program.display().to_string();
            let why = crate::runner_util::could_not_start(&self.cli, &program, &e);
            if bot.is_some() {
                eprintln!("loopx: {}: {why}", self.name);
            }
            failed(why, None)
        })?;
        if out.timed_out {
            let why = format!("it did not finish within {minutes} minutes");
            if bot.is_some() {
                eprintln!("loopx: {}: {why}", self.name);
                return Err(failed(routines::TIME_LIMIT.into(), None));
            }
            return Err(failed(why, None));
        }
        match read_reply(&self.cli, &out.stdout) {
            Ok((text, cost)) if out.success() => Ok(ModelAnswer {
                text,
                cost_usd: cost.map(|c| c + self.search_cost(ctx)),
            }),
            reply => {
                // The run's log: this is how a usage limit or a lapsed sign-in is noticed.
                let said = if out.stderr.trim().is_empty() {
                    &out.stdout
                } else {
                    &out.stderr
                };
                let said = crate::runner_util::tail(said.trim(), LOGGED_CHARS);
                let exited = format!("the AI CLI exited {}", out.code.unwrap_or(-1));
                let (why, cost) = reply.err().unwrap_or_else(|| (exited.clone(), None));
                if bot.is_none() {
                    eprintln!("{said}");
                    return Err(failed(why, cost));
                }
                // The CLI's own words can hold what the routine read, and the log
                // outlives the conversation.
                let (kind, told) = failure_kind(&said, &why);
                eprintln!("loopx: {}: {kind} ({exited})", self.name);
                Err(failed(told.into(), cost))
            }
        }
    }

    fn after_item(
        &self,
        item: &WorkItem,
        answer: &Value,
        _ctx: &LoopContext,
    ) -> Result<Outcome, PluginError> {
        let text = answer.as_str().unwrap_or_default().trim();
        if text.is_empty() {
            return Err(PluginError::new(
                "EmptyReply",
                "it finished without a result",
            ));
        }
        if text.trim_matches('`').trim() == QUIET {
            return Ok(Outcome::new(&item.key, Status::Done, QUIET_SUMMARY));
        }
        let first = text
            .lines()
            .next()
            .unwrap_or_default()
            .trim_start_matches(['#', ' ']);
        let summary: String = first.chars().take(SUMMARY_CHARS).collect();
        Ok(Outcome::new(&item.key, Status::Done, summary).with_data(json!({"markdown": text})))
    }

    fn digest(&self, outcomes: &[Outcome], _ctx: &LoopContext) -> Option<String> {
        markdown(outcomes).map(crate::slack_agent::executor::to_slack_text)
    }

    fn tell_bot(&self, outcomes: &[Outcome], ctx: &LoopContext) -> Told {
        let failed = outcomes.iter().find(|o| o.status == Status::Failed);
        let result = match failed {
            Some(failed) => {
                if self.draft.bot.is_some() {
                    eprintln!("loopx: {}: {}", self.name, failed.summary);
                }
                Err(failed.summary.as_str())
            }
            None => Ok(markdown(outcomes).unwrap_or_default()),
        };
        self.tell(&ctx.repo_root, &ctx.run_id, result)
    }

    fn report_body(&self, outcomes: &[Outcome]) -> Option<String> {
        markdown(outcomes).map(str::to_string)
    }
}

impl CustomLoop {
    fn search_cost(&self, ctx: &LoopContext) -> f64 {
        gate::read_usage(&ctx.repo_root, &self.name, &ctx.run_id).search_cost_usd
    }

    /// Puts the result of a Bot's routine, or why it failed, into the Bot's
    /// conversation; nothing when the run was told to stop: the user did that, or the
    /// scheduler, which then tells the Bot with [`tell_failure`].
    fn tell(&self, repo_root: &Path, run_id: &str, result: Result<&str, &str>) -> Told {
        let Some(bot) = self.draft.bot.as_deref() else {
            return Told::NoBot;
        };
        if (self.stopped)() {
            return Told::Nobody;
        }
        let private = gate::was_private(repo_root, &self.name, run_id);
        let (name, label) = (&self.name, &self.draft.label);
        match routines::deliver(&self.bots, bot, name, label, result, private) {
            Ok(true) => {
                gate::mark_told(repo_root, name, run_id);
                Told::Yes
            }
            Ok(false) => Told::Nobody,
            Err(why) => {
                eprintln!("loopx: {name} could not report to its Bot: {why}");
                Told::Failed
            }
        }
    }
}

/// What the log says of a failed run of a Bot's routine, and what its Bot is told.
/// `said` is the CLI's output, `why` the reason in LoopX's words.
fn failure_kind<'a>(said: &str, why: &'a str) -> (&'a str, &'static str) {
    // The first two lines are what `run_loop` looks for in the log.
    if quota::limit_hit(said) {
        ("usage limit reached", routines::USAGE_LIMIT)
    } else if quota::sign_in_lapsed(said) {
        ("authentication required", routines::SIGN_IN)
    } else if why.starts_with(COST_LIMIT) {
        (COST_LIMIT, routines::COST_LIMIT)
    } else if why.starts_with(REPORTED) {
        (REPORTED, routines::FAILED)
    } else {
        (why, routines::FAILED)
    }
}

fn markdown(outcomes: &[Outcome]) -> Option<&str> {
    outcomes.first()?.data.get("markdown")?.as_str()
}

/// Whether the run has a result that its Bot's conversation did not take. LoopKit
/// writes the history before the record this reads, so the result is there.
fn result_not_added(repo_root: &Path, name: &str, run_id: &str) -> bool {
    let path = repo_root
        .join("outputs/loops")
        .join(name)
        .join("last-run.json");
    let last: Option<Value> = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    last.is_some_and(|last| {
        last["run_id"] == run_id
            && last["counts"]["done"] == 1
            && (last["delivery"] == "failed" || last["delivery"] == "partly sent")
    })
}

/// Tells the Bot whose routine `name` is `why` its run failed, or that its result is
/// only in the history, unless the run had told it how it ended. `false`, and nothing
/// done, when `name` is no Bot's routine.
pub(crate) fn tell_failure(
    bots: &Bots,
    store: &Store,
    name: &str,
    run_id: &str,
    why: &str,
) -> bool {
    let Some(entry) = store.get(name) else {
        return false;
    };
    let Some(bot) = bot_of(&entry) else {
        return false;
    };
    if !gate::was_told(&bots.repo_root, name, run_id) {
        let label = crate::loops_config::label_or_display_name(name, Some(&entry));
        let why = match result_not_added(&bots.repo_root, name, run_id) {
            true => routines::RESULT_NOT_ADDED,
            false => why,
        };
        // Never private: it says nothing the run read.
        if let Err(e) = routines::deliver(bots, bot, name, &label, Err(why), false) {
            eprintln!("loopx: {name} could not report to its Bot: {e}");
        }
    }
    true
}

/// Runs the custom automation behind `custom:<name>`; `None` for another entry point.
pub fn run_entry(entry_point: &str, argv: &[String]) -> Option<i32> {
    let name = entry_point.strip_prefix(crate::custom_loops::ENTRY_PREFIX)?;
    let store = Store::live();
    let Some(draft) = store.get(name).as_ref().and_then(Draft::from_entry) else {
        eprintln!("loopx: there is no custom automation named {name}; it may have been deleted");
        return Some(1);
    };
    if let Err(why) = draft.validate() {
        eprintln!("loopx: {name} cannot run: {why}");
        let root = crate::runner_util::repo_root();
        CustomLoop::new(name, draft).tell(&root, run_id(argv), Err(routines::FAILED));
        return Some(1);
    }
    let plugin = CustomLoop::new(name, draft);
    Some(crate::loopkit::main(
        Arc::new(plugin),
        argv,
        RunOptions::default(),
    ))
}

fn run_id(argv: &[String]) -> &str {
    argv.iter()
        .find(|a| *a != "--force")
        .map_or("", String::as_str)
}

#[cfg(test)]
#[path = "custom_tests.rs"]
mod tests;
