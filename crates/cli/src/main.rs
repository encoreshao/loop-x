mod accounting_cmds;
mod app_cmd;
mod approvals_cmd;
mod auth_cmd;
mod automation_tool_cmd;
mod bot_tool_cmd;
mod chat_tool_cmd;
mod config_cmd;
mod doctor_cmd;
mod events_cmd;
mod gated_tool;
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
mod orchestrate_cmd;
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
mod tree;
mod update_cmd;
mod watch_cmd;
mod webhook_cmd;

use std::process::ExitCode;

fn main() -> ExitCode {
    // The real Chrome backend for the LinkedIn connector's Test and the LinkedIn Autopilot loop.
    loopx_core::linkedin_browser::register();
    let mut argv = std::env::args_os().map(|a| a.to_string_lossy().into_owned());
    let prog = argv.next().unwrap_or_else(|| "loopx".to_string());
    let typed: Vec<String> = argv.collect();
    let rw = loopx_core::cli_aliases::rewrite(&typed);
    if let Some(notice) = &rw.notice {
        eprintln!("{notice}");
    }
    let cli = tree::parse(std::iter::once(prog).chain(rw.argv));
    tree::run(cli)
}
