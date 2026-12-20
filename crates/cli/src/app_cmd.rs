//! `loopx app quit|launched`: what the LoopX app runs as it quits and as it
//! starts, so nothing it started keeps running while it is closed.

use crate::slack_cmd;
use loopx_core::{config, run_control, run_queue};
use std::process::ExitCode;

const USAGE: &str =
    "Usage: loopx app <quit | launched> [--launch-agents-dir DIR --launchd-dir DIR]";

pub fn run(args: &[String]) -> ExitCode {
    match args.split_first() {
        Some((sub, rest)) if sub == "quit" => {
            use loopx_core::orchestrate::control;
            let stopped =
                run_control::stop_all_runs(&config::home_dir(), &run_queue::default_queue_path())
                    + control::stop_all(
                        &control::runs_dir(),
                        &control::process_alive,
                        &control::kill_group,
                    );
            if stopped > 0 {
                println!("Stopped {stopped} run(s)");
            }
            slack_cmd::set_paused(rest, true)
        }
        Some((sub, rest)) if sub == "launched" => slack_cmd::set_paused(rest, false),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}
