//! CLIs for the accounting/policy/memory slice: `issue risk` (bin/risk.py), `_cost`
//! and `report cost` (bin/cost.py), `report learning` (bin/learning.py), `memory-store`
//! (bin/memory_store.py) and `notify-loop` (bin/notify.py).

use chrono::{Duration, Utc};
use loopx_core::pydumps::{dumps, py_repr_str};
use loopx_core::{cost, learning, memory_store, risk};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn fail(msg: &str) -> ExitCode {
    eprintln!("{msg}");
    ExitCode::from(1)
}

/// Python `_parse_flag`: the value after `name`, `None` if absent or last.
fn parse_flag<'a>(argv: &'a [String], name: &str) -> Option<&'a str> {
    let idx = argv.iter().position(|a| a == name)?;
    argv.get(idx + 1).map(String::as_str)
}

/// `--days N` -> (since, until) UTC dates, like Python.
fn days_window(days: Option<&str>, who: &str) -> Result<(Option<String>, Option<String>), String> {
    let Some(raw) = days else {
        return Ok((None, None));
    };
    let days: i64 = raw
        .trim()
        .parse()
        .map_err(|_| format!("{who}: --days must be an integer, got {}", py_repr_str(raw)))?;
    let until = Utc::now().date_naive();
    let since = until - Duration::days(days - 1);
    Ok((Some(since.to_string()), Some(until.to_string())))
}

/// `--events-dir DIR`: empty means unset; a missing directory is an error.
fn events_dir_flag(raw: Option<&str>, who: &str) -> Result<Option<PathBuf>, String> {
    match raw.filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(raw) if !Path::new(raw).exists() => {
            Err(format!("{who}: --events-dir {raw} does not exist"))
        }
        Some(raw) => Ok(Some(PathBuf::from(raw))),
    }
}

pub fn risk(args: &[String]) -> ExitCode {
    if args.first().map(String::as_str) != Some("score") {
        return fail("Usage: risk.py score --title T --description D");
    }
    let Some(title) = parse_flag(args, "--title") else {
        return fail("risk.py score: --title is required");
    };
    let Some(description) = parse_flag(args, "--description") else {
        return fail("risk.py score: --description is required");
    };
    println!(
        "{}",
        dumps(&risk::score(&format!("{title} {description}")).to_value())
    );
    ExitCode::SUCCESS
}

pub fn cost(args: &[String]) -> ExitCode {
    let Some((command, argv)) = args.split_first() else {
        return fail("Usage: cost.py extract-result-text --cli-output-file F | cost.py usage-json --cli-output-file F | cost.py report [--days N] [--events-dir PATH]");
    };
    match command.as_str() {
        "extract-result-text" => {
            let Some(path) = parse_flag(argv, "--cli-output-file").filter(|s| !s.is_empty()) else {
                return fail("extract-result-text: --cli-output-file is required");
            };
            match cost::read_cli_output_file(Path::new(path)) {
                (None, raw) => println!("{raw}"),
                (Some(parsed), _) => println!("{}", cost::extract_result_text(&parsed)),
            }
            ExitCode::SUCCESS
        }
        "usage-json" => {
            let Some(path) = parse_flag(argv, "--cli-output-file").filter(|s| !s.is_empty()) else {
                return fail("usage-json: --cli-output-file is required");
            };
            let Some(parsed) = cost::read_cli_output_file(Path::new(path)).0 else {
                eprintln!(
                    "usage-json: CLI output is not valid Claude JSON, skipping usage extraction"
                );
                return ExitCode::SUCCESS;
            };
            match cost::extract_claude_usage(&parsed) {
                None => eprintln!(
                    "usage-json: CLI output is missing total_cost_usd/usage, skipping usage extraction"
                ),
                Some(usage) => println!("{}", dumps(&usage)),
            }
            ExitCode::SUCCESS
        }
        "report" => cost_report(parse_flag(argv, "--days"), parse_flag(argv, "--events-dir")),
        other => fail(&format!(
            "Usage: unknown command '{other}' (expected extract-result-text|usage-json|report)"
        )),
    }
}

/// `loopx report cost [--days N] [--events-dir DIR]`.
pub fn cost_report(days: Option<&str>, events_dir: Option<&str>) -> ExitCode {
    let (since, until) = match days_window(days, "report") {
        Ok(w) => w,
        Err(m) => return fail(&m),
    };
    let dir = match events_dir_flag(events_dir, "report") {
        Ok(d) => d,
        Err(m) => return fail(&m),
    };
    let report = cost::build_cost_report(dir.as_deref(), since.as_deref(), until.as_deref(), None);
    println!("{}", cost::format_cost_report(&report));
    ExitCode::SUCCESS
}

/// `loopx report learning [--days N] [--project P] [--events-dir DIR]`.
pub fn learning(days: Option<&str>, project: Option<&str>, events_dir: Option<&str>) -> ExitCode {
    let (since, until) = match days_window(days, "learning") {
        Ok(w) => w,
        Err(m) => return fail(&m),
    };
    let dir = match events_dir_flag(events_dir, "learning") {
        Ok(d) => d,
        Err(m) => return fail(&m),
    };
    let report = learning::build_learning_report(
        dir.as_deref(),
        since.as_deref(),
        until.as_deref(),
        project,
        None,
    );
    println!("{}", learning::format_learning_report(&report));
    ExitCode::SUCCESS
}

const MEMORY_USAGE: &str = "Usage: memory_store.py add <alias> <issue_iid> <lesson> [tags_comma_separated] [category]\n       memory_store.py get <alias> <issue_iid>\n       memory_store.py list <alias>\n       memory_store.py setup <alias>\n       memory_store.py profile <alias>\n       memory_store.py graph [alias] [--all]\n       memory_store.py guide <alias> [slug]";

fn setup_text(alias: &str, root: Option<&std::path::Path>) -> String {
    memory_store::read_setup_knowledge(alias, root)
        .unwrap_or_else(|| "(no setup knowledge yet)".to_string())
}

/// `memory-store profile <alias>`: the profile markdown, or the placeholder.
fn profile_output(alias: &str, root: Option<&std::path::Path>) -> Result<String, String> {
    match loopx_core::profile_read::profile_text(alias, root) {
        Ok(Some(text)) => Ok(text),
        Ok(None) => Ok(loopx_core::profile_read::NO_PROFILE.to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// `memory-store guide <alias> [slug]`: the index of approved pages, or one approved page.
fn guide_output(
    alias: &str,
    slug: Option<&str>,
    root: Option<&std::path::Path>,
) -> Result<String, String> {
    use loopx_core::guide_read;
    match slug {
        None => match guide_read::index_json(alias, root) {
            Ok(Some(t)) => Ok(t),
            Ok(None) => Ok(guide_read::NO_GUIDE.to_string()),
            Err(e) => Err(e.to_string()),
        },
        Some(s) => match guide_read::page_text(alias, s, root) {
            Ok(Some(t)) => Ok(t),
            Ok(None) => Ok(guide_read::NO_PAGE.to_string()),
            Err(e) => Err(e.to_string()),
        },
    }
}

/// `memory-store graph [alias] [--all]`, over the code-changing projects.
fn graph_output(alias: Option<&str>, all: bool) -> Result<String, String> {
    let tracked = loopx_core::profile_sync::tracked_projects();
    let digests = tracked
        .iter()
        .map(|t| {
            (
                t.alias.clone(),
                loopx_core::profile_scan::digest_issues(&t.instance, &t.project_id, &t.alias),
            )
        })
        .collect();
    let paths = tracked
        .iter()
        .map(|t| (t.alias.clone(), t.project_id.clone()))
        .collect();
    let aliases: Vec<String> = tracked.into_iter().map(|t| t.alias).collect();
    loopx_core::profile_read::graph_json(alias, all, &aliases, &digests, &paths, None)
        .map_err(|e| e.to_string())
}

fn print_or_fail(out: Result<String, String>) -> ExitCode {
    match out {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

pub fn memory_store(args: &[String]) -> ExitCode {
    let Some(command) = args.first() else {
        return fail(MEMORY_USAGE);
    };
    let iid = |s: &String| s.trim().parse::<i64>();
    match (command.as_str(), &args[1..]) {
        ("add", [alias, issue_iid, lesson, rest @ ..]) => {
            let Ok(issue_iid) = iid(issue_iid) else {
                return fail(&format!(
                    "invalid literal for int() with base 10: {}",
                    py_repr_str(&args[2])
                ));
            };
            let tags: Vec<String> = rest
                .first()
                .filter(|t| !t.is_empty())
                .map(|t| t.split(',').map(str::to_string).collect())
                .unwrap_or_default();
            let category = rest.get(1).filter(|c| !c.is_empty()).map(String::as_str);
            match memory_store::add_task_memory(alias, issue_iid, lesson, &tags, category, None) {
                Ok(r) => {
                    if r.created {
                        // Queue-only and best-effort: never fails the command.
                        let from = u64::try_from(issue_iid)
                            .ok()
                            .map(|n| loopx_core::profile_sync::Trigger::issue(alias, n, None));
                        loopx_core::profile_sync::on_memory_added(alias, None, from.as_ref());
                    }
                    println!(
                        "{}",
                        dumps(&serde_json::json!({
                            "action": if r.created { "created" } else { "updated" },
                            "lesson_id": r.lesson_id,
                            "path": r.path.to_string_lossy(),
                        }))
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => fail(&e.to_string()),
            }
        }
        ("get", [alias, issue_iid, ..]) => match iid(issue_iid) {
            Ok(n) => {
                let entry = memory_store::get_task_memory(alias, n, None);
                println!("{}", memory_store::task_memory_json(entry.as_ref()));
                ExitCode::SUCCESS
            }
            Err(_) => fail(&format!(
                "invalid literal for int() with base 10: {}",
                py_repr_str(issue_iid)
            )),
        },
        ("list", [alias, ..]) => {
            let all: Vec<Value> = memory_store::list_task_memories(alias, None)
                .iter()
                .filter(|m| memory_store::in_use(m))
                .map(|m| m.to_value())
                .collect();
            println!(
                "{}",
                loopx_core::pyjson::to_string_pretty(&Value::Array(all))
            );
            ExitCode::SUCCESS
        }
        ("setup", [alias, ..]) => {
            println!("{}", setup_text(alias, None));
            ExitCode::SUCCESS
        }
        ("profile", [alias, ..]) => print_or_fail(profile_output(alias, None)),
        ("guide", [alias]) => print_or_fail(guide_output(alias, None, None)),
        ("guide", [alias, slug]) => print_or_fail(guide_output(alias, Some(slug), None)),
        ("graph", rest) => {
            let all = rest.iter().any(|a| a == "--all");
            let alias = rest
                .iter()
                .find(|a| !a.starts_with("--"))
                .map(String::as_str);
            print_or_fail(graph_output(alias, all))
        }
        ("add" | "get" | "list" | "setup" | "profile" | "guide", _) => fail(MEMORY_USAGE),
        (other, _) => fail(&format!("Unknown command: {other}")),
    }
}

pub fn notify_loop(args: &[String]) -> ExitCode {
    let [loop_name, text] = args else {
        return fail("Usage: notify.py <loop_name> <text>");
    };
    let results = loopx_core::connectors_config::notify_loop(loop_name, text, None);
    for (id, ok, message) in &results {
        println!("{id}: {}: {message}", if *ok { "ok" } else { "FAILED" });
    }
    if results.iter().any(|r| r.1) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_without_a_file_says_so() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(
            setup_text("web", Some(root.path())),
            "(no setup knowledge yet)"
        );
        memory_store::save_setup_knowledge("web", "# Setup\n", Some(root.path())).unwrap();
        assert_eq!(setup_text("web", Some(root.path())), "# Setup\n");
    }

    #[test]
    fn profile_errors_on_stderr_never_quote_the_file() {
        let root = tempfile::tempdir().unwrap();
        let token = ["glpat-", "abcDEF123456ghiJKL78"].concat();
        let path = loopx_core::project_profile::profile_path("web", Some(root.path()));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            format!("---\nalias: web\n---\n<!-- links -->\n- `{token}\n"),
        )
        .unwrap();
        let err = profile_output("web", Some(root.path())).unwrap_err();
        assert!(!err.contains("glpat") && !err.contains("abcDEF"), "{err}");
        assert!(err.contains("line 5"), "{err}");
    }
}
