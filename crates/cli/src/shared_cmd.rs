//! `loopx shared`: one home for every AI tool's instructions, skills, sessions
//! and memory, so switching Claude account or AI tool continues the same work.

use loopx_core::shared_context::{self as sc, Link, State};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "Usage: loopx shared [status|link|unlink|here]\n  status  where each AI tool's instructions, skills, sessions and memory live\n  link    merge them into LoopX's shared folder and point every tool at it (quit running AI sessions first)\n  unlink  give every tool its own copy again\n  here    the task in progress, the session to resume and the memory for the current directory";

pub fn run(args: &[String]) -> ExitCode {
    let root = sc::shared_root();
    let user_home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let ai_cli =
        loopx_core::ai_cli_config::load_config(&loopx_core::ai_cli_config::default_config_path());
    let codex_home = std::env::var_os("CODEX_HOME").map(PathBuf::from);
    let links = sc::links(&ai_cli, &user_home, codex_home, &root);
    match args.first().map(String::as_str).unwrap_or("status") {
        "status" => status(&root, &links),
        "link" => link(&root, &links),
        "unlink" => unlink(&links),
        "here" => here(&root),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn describe(s: &State) -> String {
    match s {
        State::Linked => "shared".into(),
        State::Missing => "not created yet".into(),
        State::Separate => "separate copy".into(),
        State::Elsewhere(to) => format!("links to {} (left alone)", to.display()),
    }
}

fn status(root: &std::path::Path, links: &[Link]) -> ExitCode {
    println!("Shared folder: {}", root.display());
    for l in links {
        println!(
            "  {:<7} {}  {}",
            l.tool,
            l.target.display(),
            describe(&sc::state(l))
        );
    }
    if links
        .iter()
        .any(|l| matches!(sc::state(l), State::Separate | State::Missing))
    {
        println!("Run `loopx shared link` to share them.");
    }
    ExitCode::SUCCESS
}

fn link(root: &std::path::Path, links: &[Link]) -> ExitCode {
    let stamp = chrono::Utc::now().timestamp();
    let backup = root.join(".backup").join(stamp.to_string());
    let mut failed = false;
    for l in links {
        match sc::link(l, &backup) {
            Ok(State::Linked) => {}
            Ok(State::Elsewhere(to)) => {
                println!("skipped {} (links to {})", l.target.display(), to.display())
            }
            Ok(_) => println!("shared  {}", l.target.display()),
            Err(e) => {
                failed = true;
                eprintln!("failed  {}: {e}", l.target.display());
            }
        }
    }
    if let Err(e) = sc::ensure_note(root) {
        failed = true;
        eprintln!("failed  {}: {e}", root.join(sc::INSTRUCTIONS).display());
    }
    if backup.exists() {
        println!(
            "Replaced or merged originals are kept in {}",
            backup.display()
        );
    }
    if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn unlink(links: &[Link]) -> ExitCode {
    let mut failed = false;
    for l in links {
        match sc::unlink(l) {
            Ok(true) => println!("copied  {}", l.target.display()),
            Ok(false) => {}
            Err(e) => {
                failed = true;
                eprintln!("failed  {}: {e}", l.target.display());
            }
        }
    }
    if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn here(root: &std::path::Path) -> ExitCode {
    let cwd = std::env::current_dir().unwrap_or_default();
    print!("{}", sc::here_report(root, &cwd));
    ExitCode::SUCCESS
}
