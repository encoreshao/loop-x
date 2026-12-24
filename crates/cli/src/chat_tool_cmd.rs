//! `loopx chat-tool <action> [args]`: see `loopx_server::chat_tool`.

use loopx_core::runner_util::repo_root;
use loopx_server::chat_tool;
use loopx_server::ui::state::UiState;
use std::process::ExitCode;

pub fn run(args: &[String]) -> ExitCode {
    let Some((action, rest)) = args.split_first() else {
        eprintln!("Usage: loopx chat-tool <action> [args]");
        return ExitCode::from(1);
    };
    let state = state();
    let session = std::env::var("LOOP_CHAT_SESSION").unwrap_or_default();
    if action == "mcp" {
        let served = loopx_server::chat_tool_mcp::serve(
            std::io::stdin().lock(),
            std::io::stdout().lock(),
            &|action, rest| chat_tool::run(&state, action, rest, &session),
        );
        return ExitCode::from(u8::from(served.is_err()));
    }
    match chat_tool::run(&state, action, rest, &session) {
        Ok(result) => {
            println!("{}", chat_tool::render(&result));
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::from(1)
        }
    }
}

const AGENT_USAGE: &str = "\
Usage: loopx agent <action> [args]

What the dashboard chat can do, for a terminal or another agent. Prints JSON.

  tools                               The connector tools `call` runs, with their arguments
  call <tool> [json]                  Run one, e.g. call mail.search '{\"query\":\"invoice\"}'
  status | progress | memory          Loop status, PROGRESS.md, project memory
  run-now <gitlab|topic-monitor|inbox-triage>
  run-issue <issue url>               Start a worker on a GitLab or GitHub issue
  loop-list | loop-enable <name> | loop-disable <name>
  topic-list | topic-enable <name> | topic-disable <name> | topic-save key=value ...
  project-list | project-save key=value ...
  issue-enable|issue-disable <project alias> <iid>
  inbox-status | inbox-enable <name> | inbox-disable <name>
  daemon-list | daemon-enable <file> | daemon-disable <file>
  connector-list | history-list | history-read <name> | history-delete <name>

Write tools (mail.send, gitlab.comment, ...) wait for approval in the dashboard chat,
so outside a chat session they run only when review is off for them in Settings.";

/// `loopx agent`: `chat-tool` with a usage page and the tool catalog.
pub fn agent(args: &[String]) -> ExitCode {
    match agent_text(args) {
        Some(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        None => run(args),
    }
}

fn agent_text(args: &[String]) -> Option<String> {
    match args.first().map(String::as_str) {
        None | Some("-h" | "--help" | "help") => Some(AGENT_USAGE.to_string()),
        Some("tools") => Some(loopx_core::chat_tools::describe_all()),
        _ => None,
    }
}

/// The state `loopx chat-tool` runs with: rooted at [`repo_root`]. The Slack
/// listener builds its chat runtime from this too, so both see one root.
pub(crate) fn state() -> UiState {
    UiState::from_env(&repo_root())
}

/// `loopx _chat-eval-stub`: the chat eval's offline stand-in (see `chat_eval::stub_main`).
pub fn eval_stub(args: &[String]) -> ExitCode {
    match loopx_core::chat_eval::stub_main(args) {
        Ok(result) => {
            println!("{}", chat_tool::render(&result));
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_prints_usage_and_the_tool_catalog_and_passes_the_rest_through() {
        assert!(agent_text(&[]).unwrap().starts_with("Usage: loopx agent"));
        assert!(agent_text(&["--help".into()])
            .unwrap()
            .contains("run-issue"));
        assert!(agent_text(&["tools".into()])
            .unwrap()
            .contains("mail.search"));
        assert!(agent_text(&["status".into()]).is_none());
    }
}
