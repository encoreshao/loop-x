//! `loopx automation-tool <name> call <tool> '<json>'`: the one command a custom
//! automation's agent may run (`loopx_core::custom_loops::gate`), and
//! `automation-tool <name> mcp`, the same thing as an MCP server for Codex.

use crate::gated_tool;
use loopx_core::bots::{routines, Bots};
use loopx_core::chat_tools::{web, Env};
use loopx_core::custom_loops::{gate, Store};
use loopx_core::loop_plugins::custom::custom_cli;
use loopx_core::{ai_cli_config, config, runner_util};
use serde_json::Value;
use std::process::ExitCode;

const USAGE: &str = "Usage: loopx automation-tool <name> call <tool> '<json>'";

fn act(name: &str, action: &str, args: &[String]) -> Result<Value, String> {
    let (Some(tool), true) = (args.first(), action == "call" && args.len() <= 2) else {
        return Err(USAGE.into());
    };
    let entry = Store::live()
        .get(name)
        .ok_or_else(|| format!("There is no custom automation named {name}"))?;
    let env = Env::new(runner_util::repo_root(), config::home_dir());
    let run_id = std::env::var("LOOP_RUN_ID").unwrap_or_default();
    let cli = custom_cli(&ai_cli_config::selected_cli());
    let args_json = args.get(1).map_or("{}", String::as_str);
    // Read for every call: a tool taken from the Bot is gone from its routine at once.
    let bot_tools = routines::tools(&Bots::live(), &entry);
    Ok(gate::call(
        &env,
        &entry,
        &run_id,
        tool,
        args_json,
        &|a, cap| web::search_capped(cli, a, cap),
        bot_tools.as_deref(),
    ))
}

pub fn run(args: &[String]) -> ExitCode {
    gated_tool::run(args, USAGE, act)
}
