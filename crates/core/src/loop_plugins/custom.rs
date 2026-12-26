//! Runs every automation a user made ([`crate::custom_loops`]): their
//! instructions go to an agent session whose only command is
//! `loopx automation-tool <name>`, and its reply is the result. LoopKit does the
//! rest (lock, history, notification).

use crate::custom_loops::{gate, Draft};
use crate::loopkit::{
    LoopContext, LoopPlugin, ModelAnswer, ModelError, Outcome, PluginError, Status, WorkItem,
};
use crate::proc;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

/// The reply that means "no message this time".
pub const QUIET: &str = "NOTHING_TO_REPORT";
const QUIET_SUMMARY: &str = "Nothing to report";
const SUMMARY_CHARS: usize = 200;
/// How much of a failed CLI's output is logged (the usage-limit check reads it).
const LOGGED_CHARS: usize = 800;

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
        }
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

    fn system_prompt(&self, ctx: &LoopContext) -> Result<String, ModelError> {
        let path = ctx.repo_root.join("loops/custom/prompt.md");
        let template = std::fs::read_to_string(&path).map_err(|e| {
            ModelError::new("FileNotFoundError", format!("{}: {e}", path.display()))
        })?;
        let now = ctx.now.with_timezone(&chrono::Local);
        Ok(template
            .replace(
                "{{now}}",
                &now.format("%A %Y-%m-%d %H:%M (UTC%:z)").to_string(),
            )
            .replace("{{command}}", &self.command())
            .replace("{{searches}}", &gate::MAX_SEARCHES.to_string())
            .replace("{{tools}}", &gate::describe(&self.draft.tools))
            // Last: the user's text is never searched for placeholders.
            .replace("{{label}}", &self.draft.label))
    }

    /// The CLI's arguments for one run.
    fn argv(&self, instructions: &str, system: &str, budget_usd: f64) -> Vec<String> {
        if self.cli == "codex" {
            return crate::chat::codex_tool_args(
                &format!("{} automation-tool {}", self.exe, self.name),
                &[self.exe.as_str(), "automation-tool", &self.name],
                &codex_env(),
                None,
                &format!("{system}\n\n{instructions}"),
            );
        }
        let mut args: Vec<String> = [
            "-p",
            "--output-format",
            "json",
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
            &format!("Bash({} *)", self.command()),
            "--disallowedTools",
            crate::chat::DISALLOWED_TOOLS,
        ]
        .map(String::from)
        .to_vec();
        args.extend(crate::models::args(crate::models::GENERAL));
        args.extend(crate::cost::budget_args(Some(budget_usd)));
        args.extend(["--append-system-prompt", system, "--", instructions].map(String::from));
        args
    }
}

/// What Codex hands on to the tool server besides its basic environment.
fn codex_env() -> Vec<String> {
    std::env::vars_os()
        .filter_map(|(k, _)| k.into_string().ok())
        .filter(|k| k.starts_with("LOOP"))
        .chain(
            [
                "LOOP_RUN_ID",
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
fn without_images(text: &str) -> String {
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
            "it reached its cost limit before finishing; raise the limit or ask for less".into(),
            cost,
        ));
    }
    match reply.get("result").and_then(Value::as_str) {
        Some(text) if reply.get("is_error") != Some(&Value::Bool(true)) => {
            Ok((without_images(text), cost))
        }
        other => Err((
            format!(
                "the AI CLI reported an error: {}",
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
        let system = self.system_prompt(ctx)?;
        let budget = gate::session_budget(&self.draft);
        let program = self
            .program
            .clone()
            .or_else(|| crate::runner_util::agent_program_off_path(&self.cli))
            .unwrap_or_else(|| self.cli.clone().into());
        let failed = |message: String, cost: Option<f64>| {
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
            failed(
                crate::runner_util::could_not_start(&self.cli, &program.display().to_string(), &e),
                None,
            )
        })?;
        if out.timed_out {
            return Err(failed(
                format!("it did not finish within {minutes} minutes"),
                None,
            ));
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
                eprintln!("{}", crate::runner_util::tail(said.trim(), LOGGED_CHARS));
                let (why, cost) = reply.err().unwrap_or_else(|| {
                    (
                        format!("the AI CLI exited {}", out.code.unwrap_or(-1)),
                        None,
                    )
                });
                Err(failed(why, cost))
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

    fn report_body(&self, outcomes: &[Outcome]) -> Option<String> {
        markdown(outcomes).map(str::to_string)
    }
}

impl CustomLoop {
    fn search_cost(&self, ctx: &LoopContext) -> f64 {
        gate::read_usage(&ctx.repo_root, &self.name, &ctx.run_id).search_cost_usd
    }
}

fn markdown(outcomes: &[Outcome]) -> Option<&str> {
    outcomes.first()?.data.get("markdown")?.as_str()
}

/// Runs the custom automation behind `custom:<name>`; `None` for another entry point.
pub fn run_entry(entry_point: &str, argv: &[String]) -> Option<i32> {
    let name = entry_point.strip_prefix(crate::custom_loops::ENTRY_PREFIX)?;
    let store = crate::custom_loops::Store::live();
    let Some(draft) = store.get(name).as_ref().and_then(Draft::from_entry) else {
        eprintln!("loopx: there is no custom automation named {name}; it may have been deleted");
        return Some(1);
    };
    if let Err(why) = draft.validate() {
        eprintln!("loopx: {name} cannot run: {why}");
        return Some(1);
    }
    let plugin = Arc::new(CustomLoop::new(name, draft));
    Some(crate::loopkit::main(plugin, argv, Default::default()))
}

#[cfg(test)]
#[path = "custom_tests.rs"]
mod tests;
