//! `loopx bot-tool <id> call <tool> '<json>'`: the one command a replying Bot may
//! run (`loopx_core::bots::gate`), and `bot-tool <id> mcp`, the same thing as an
//! MCP server for Codex. The turn it belongs to comes only from `LOOP_BOT_TURN`.

use crate::gated_tool;
use loopx_core::ai_cli_config;
use loopx_core::bots::{gate, Bots};
use loopx_core::chat_tools::{web, Env};
use loopx_core::loop_plugins::custom::custom_cli;
use serde_json::Value;
use std::process::ExitCode;

const USAGE: &str = "Usage: loopx bot-tool <id> call <tool> '<json>'";

fn act(id: &str, action: &str, args: &[String]) -> Result<Value, String> {
    let (Some(tool), true) = (args.first(), action == "call" && args.len() <= 2) else {
        return Err(USAGE.into());
    };
    let bots = Bots::live();
    let bot = bots
        .get(id)
        .ok_or_else(|| format!("There is no Bot {id}"))?;
    let env = Env::new(&bots.repo_root, &bots.home);
    let turn = std::env::var("LOOP_BOT_TURN").unwrap_or_default();
    let cli = custom_cli(&ai_cli_config::selected_cli());
    let args_json = args.get(1).map_or("{}", String::as_str);
    Ok(gate::call(
        &env,
        &bots,
        &bot,
        &turn,
        tool,
        args_json,
        &|a, cap| web::search_capped(cli, a, cap),
    ))
}

pub fn run(args: &[String]) -> ExitCode {
    gated_tool::run(args, USAGE, act)
}
