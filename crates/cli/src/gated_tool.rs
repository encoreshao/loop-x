//! What `automation-tool` and `bot-tool` share: `<name> call <tool> '<json>'`
//! prints one answer, `<name> mcp` serves the same over MCP for Codex.

use loopx_server::{chat_tool, chat_tool_mcp};
use serde_json::Value;
use std::process::ExitCode;

/// `act(name, action, rest)` checks and runs one call.
pub fn run(
    args: &[String],
    usage: &str,
    act: impl Fn(&str, &str, &[String]) -> Result<Value, String>,
) -> ExitCode {
    let [name, action, rest @ ..] = args else {
        eprintln!("{usage}");
        return ExitCode::from(1);
    };
    if action == "mcp" && rest.is_empty() {
        let served = chat_tool_mcp::serve(
            std::io::stdin().lock(),
            std::io::stdout().lock(),
            &|action, rest| act(name, action, rest),
        );
        return ExitCode::from(u8::from(served.is_err()));
    }
    match act(name, action, rest) {
        Ok(v) => {
            println!("{}", chat_tool::render(&v));
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(1)
        }
    }
}
