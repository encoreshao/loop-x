use super::*;
use crate::loopkit::{run_plugin, RunOptions};
use crate::slack_report::Report;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex;

const NAME: &str = "custom-stale-issues";

struct Fx {
    dir: tempfile::TempDir,
    draft: Draft,
    sent: Arc<Mutex<Vec<(String, Report)>>>,
}

fn fx() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    for rel in ["loops/custom/loop.yaml", "loops/custom/prompt.md"] {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, crate::bundled::text(rel).unwrap()).unwrap();
    }
    let draft = Draft {
        label: "Stale issues".into(),
        description: String::new(),
        instructions: "List my stale issues.".into(),
        schedule: None,
        tools: vec!["gitlab.list_issues".into()],
        notify: vec!["my-dm".into()],
        budget_usd: 1.0,
        bot: None,
    };
    Fx {
        dir,
        draft,
        sent: Arc::default(),
    }
}

/// What one run did: LoopKit's exit code and the arguments the CLI got.
struct Ran {
    code: i32,
    argv: Vec<String>,
}

impl Fx {
    fn plugin(&self, reply: &str) -> CustomLoop {
        let script = self.dir.path().join("fake-cli");
        let (argv, out) = (self.dir.path().join("argv"), self.dir.path().join("reply"));
        std::fs::write(&out, reply).unwrap();
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\0' \"$a\"; done > '{}'\nprintf '%s' \"$LOOP_RUN_ID\" > '{}.run'\ncat '{}'\n",
                argv.display(), argv.display(), out.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        CustomLoop::new(NAME, self.draft.clone())
            .with_program(script)
            .with_cli("claude")
            .with_exe("/bin/loopx")
    }

    fn opts(&self) -> RunOptions {
        let sent = self.sent.clone();
        let entry = json!({"name": NAME, "label": self.draft.label, "entry_point": format!("custom:{NAME}")});
        RunOptions {
            repo_root: Some(self.dir.path().into()),
            events_dir: Some(self.dir.path().join("events")),
            state_dir: Some(self.dir.path().join("state")),
            loop_lookup: Some(Arc::new(move |_| Ok(entry.clone()))),
            notifier: Some(Arc::new(move |name: &str, r: &Report| {
                sent.lock().unwrap().push((name.into(), r.clone()));
                vec![("my-dm".into(), true, "sent".into())]
            })),
            ..RunOptions::default()
        }
    }

    fn run_id(&self, reply: &str, id: &str) -> Ran {
        let code = crate::loopkit::main(Arc::new(self.plugin(reply)), &[id.into()], self.opts());
        let argv = std::fs::read_to_string(self.dir.path().join("argv")).unwrap_or_default();
        Ran {
            code,
            argv: argv.split_terminator('\0').map(str::to_string).collect(),
        }
    }

    fn run(&self, reply: &str) -> Ran {
        self.run_id(reply, "run_1")
    }

    fn history(&self) -> String {
        let dir = self
            .dir
            .path()
            .join("outputs/loops")
            .join(NAME)
            .join("history");
        std::fs::read_dir(dir)
            .unwrap()
            .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
            .collect()
    }

    fn sent_text(&self) -> String {
        let sent = self.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, NAME);
        crate::slack_report::plain_text(&sent[0].1)
    }
}

fn reply(text: &str) -> String {
    json!({"result": text, "total_cost_usd": 0.2}).to_string()
}

fn after<'a>(argv: &'a [String], flag: &str) -> &'a str {
    &argv[argv
        .iter()
        .position(|a| a == flag)
        .unwrap_or_else(|| panic!("no {flag}: {argv:?}"))
        + 1]
}

#[test]
fn the_reply_reaches_history_content_and_the_message() {
    let f = fx();
    let ran = f.run(&reply(
        "## 2 stale\n- [Fix **it**](https://gl.test/1)\n- <!channel> second",
    ));
    assert_eq!(ran.code, 0);
    assert!(f
        .history()
        .contains("- [Fix **it**](https://gl.test/1)\n- <!channel> second"));
    let content = std::fs::read_to_string(
        f.dir
            .path()
            .join("outputs/loops")
            .join(NAME)
            .join("content.json"),
    )
    .unwrap();
    assert!(content.contains("second"));
    let text = f.sent_text();
    assert!(
        text.contains("*2 stale*") && text.contains("<https://gl.test/1|"),
        "{text}"
    );
    assert!(
        !text.contains("<!channel>"),
        "a result cannot ping a channel: {text}"
    );
    assert!(text.contains("Stale issues"));
}

#[test]
fn nothing_to_report_sends_nothing_and_history_says_so() {
    for quiet in ["NOTHING_TO_REPORT", " `NOTHING_TO_REPORT`\n"] {
        let f = fx();
        assert_eq!(f.run(&reply(quiet)).code, 0);
        assert!(f.sent.lock().unwrap().is_empty());
        assert!(f.history().contains("Nothing to report"));
    }
    let f = fx();
    f.run(&reply("I almost said NOTHING_TO_REPORT but found one"));
    assert!(f.sent_text().contains("found one"));
}

#[test]
fn the_agent_may_run_only_its_own_tool_command() {
    let f = fx();
    let argv = f.run(&reply("ok")).argv;
    assert_eq!(
        after(&argv, "--allowedTools"),
        format!("Bash(/bin/loopx automation-tool {NAME} *)")
    );
    let denied = after(&argv, "--disallowedTools");
    for tool in [
        "Read",
        "Write",
        "Edit",
        "WebFetch",
        "WebSearch",
        "Bash(curl*)",
    ] {
        assert!(denied.contains(tool), "{denied}");
    }
    assert!(argv.contains(&"--safe-mode".to_string()));
    let run = std::fs::read_to_string(f.dir.path().join("argv.run")).unwrap();
    assert_eq!(run, "run_1", "the gate needs the run id");
}

/// Also what it does not have: only a Bot's session leaves no transcript.
#[test]
fn an_ordinary_automation_keeps_its_exact_arguments() {
    let f = fx();
    let argv = f.run(&reply("ok")).argv;
    let allowed = format!("Bash(/bin/loopx automation-tool {NAME} *)");
    let mut want: Vec<String> = [
        "-p",
        "--output-format",
        "json",
        "--safe-mode",
        "--setting-sources",
        "",
        "--permission-mode",
        "dontAsk",
        "--tools",
        "Bash",
        "--allowedTools",
        &allowed,
        "--disallowedTools",
        crate::chat::DISALLOWED_TOOLS,
    ]
    .map(String::from)
    .into();
    want.extend(crate::models::args(crate::models::GENERAL));
    want.extend(["--max-budget-usd", "1.00", "--append-system-prompt"].map(String::from));
    want.push(after(&argv, "--append-system-prompt").into());
    want.extend(["--", "List my stale issues."].map(String::from));
    assert_eq!(argv, want);
}

#[test]
fn instructions_reach_the_agent_unchanged() {
    let mut f = fx();
    f.draft.instructions = "- say \"it's\"\n{{item_json}} {{tools}} $(ls) `x`".into();
    let argv = f.run(&reply("ok")).argv;
    assert_eq!(
        argv[argv.len() - 2..],
        ["--".to_string(), f.draft.instructions.clone()]
    );
}

#[test]
fn the_system_prompt_is_filled_in() {
    let f = fx();
    let argv = f.run(&reply("ok")).argv;
    let system = after(&argv, "--append-system-prompt");
    assert!(!system.contains("{{"), "{system}");
    for part in [
        "Stale issues",
        "gitlab.list_issues (read)",
        "/bin/loopx automation-tool custom-stale-issues call",
        "UTC",
    ] {
        assert!(system.contains(part), "{part}: {system}");
    }
    assert!(
        !system.contains("mail.search ("),
        "only its own tools are described"
    );
}

#[test]
fn the_session_gets_half_the_budget_with_search_and_all_without() {
    let mut f = fx();
    assert_eq!(after(&f.run(&reply("ok")).argv, "--max-budget-usd"), "1.00");
    f.draft.tools.push("web.search".into());
    assert_eq!(after(&f.run(&reply("ok")).argv, "--max-budget-usd"), "0.50");
}

#[test]
fn search_cost_is_added_to_the_run() {
    let f = fx();
    let usage = f
        .dir
        .path()
        .join("outputs/loops")
        .join(NAME)
        .join("usage/run_1.json");
    std::fs::create_dir_all(usage.parent().unwrap()).unwrap();
    std::fs::write(&usage, r#"{"searches": 1, "search_cost_usd": 0.05}"#).unwrap();
    f.run(&reply("ok"));
    let runs = std::fs::read_dir(f.dir.path().join("outputs/loop-runs")).unwrap();
    let text: String = runs
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .flat_map(|p| std::fs::read_dir(p).unwrap())
        .filter_map(|e| std::fs::read_to_string(e.unwrap().path()).ok())
        .collect();
    assert!(text.contains("0.25"), "{text}");
}

#[test]
fn it_runs_again_every_time() {
    let f = fx();
    for id in ["run_1", "run_2"] {
        assert_eq!(f.run_id(&reply("ok"), id).code, 0);
    }
    assert_eq!(f.sent.lock().unwrap().len(), 2);
}

#[test]
fn a_failed_run_reports_once_and_exits_non_zero() {
    for bad in [
        String::new(),
        reply("  "),
        json!({"is_error": true, "subtype": "error_max_budget_usd", "total_cost_usd": 1.1})
            .to_string(),
    ] {
        let f = fx();
        assert_eq!(f.run(&bad).code, 1, "{bad}");
        assert!(f.sent_text().contains("Stale issues"));
    }
    let f = fx();
    f.run(&json!({"is_error": true, "subtype": "error_max_budget_usd"}).to_string());
    assert!(f.sent_text().contains("limit"), "{}", f.sent_text());
}

#[test]
fn a_missing_cli_says_so() {
    let f = fx();
    let plugin = f.plugin("").with_program("/nope/claude".into());
    let (outcomes, _) = run_plugin(Arc::new(plugin), "run_1", f.opts()).unwrap();
    assert!(
        outcomes[0].summary.contains("claude"),
        "{}",
        outcomes[0].summary
    );
}

#[test]
fn only_claude_and_codex_run_custom_automations() {
    assert_eq!(custom_cli("codex"), "codex");
    for cli in ["claude", "kimi", "gemini", "cursor", "grok", "acp", "?"] {
        assert_eq!(custom_cli(cli), "claude");
    }
}

#[test]
fn codex_gets_no_shell_and_the_same_tool_over_mcp() {
    let f = fx();
    let argv = f
        .plugin("")
        .with_cli("codex")
        .argv("instructions", "system", 1.0);
    let all = argv.join(" ");
    assert!(
        all.contains("--sandbox read-only") && all.contains("--web-search disabled"),
        "{all}"
    );
    assert!(
        all.contains(r#"mcp_servers.loopx.command="/bin/loopx""#),
        "{all}"
    );
    assert!(
        all.contains(r#"mcp_servers.loopx.args=["automation-tool","custom-stale-issues","mcp"]"#),
        "{all}"
    );
    assert!(all.contains("LOOP_RUN_ID"), "{all}");
    let prompt = argv.last().unwrap();
    assert!(
        prompt.contains("chat_tool") && prompt.ends_with("system\n\ninstructions"),
        "{prompt}"
    );
}

#[test]
fn the_users_own_claude_permissions_do_not_apply() {
    let argv = fx().run(&reply("ok")).argv;
    assert_eq!(after(&argv, "--setting-sources"), "");
    assert_eq!(after(&argv, "--permission-mode"), "dontAsk");
    assert_eq!(after(&argv, "--tools"), "Bash");
}

#[test]
fn an_image_in_the_answer_becomes_a_link() {
    let f = fx();
    f.run(&reply(
        "Done !![a](https://x.example/p.png?d=secret) ![b][r]",
    ));
    for text in [f.history(), f.sent_text()] {
        assert!(!text.contains("!["), "{text}");
    }
    assert!(f
        .history()
        .contains("[a](https://x.example/p.png?d=secret)"));
}
