//! `acp`: any agent that speaks the Agent Client Protocol (JSON-RPC 2.0, one
//! message per line over stdio), started from the command in `ai_cli.json`'s
//! `acp_agent_command`. One session per run: `initialize`, `session/new`, one
//! `session/prompt`. The runners start `loopx _acp`, which drives the agent and
//! prints one JSON result, so the agent runs inside the same live sandbox as the
//! other experimental CLIs.
//!
//! The agent decides which tool calls it asks about; many ask about none. The
//! requests that do arrive are answered by [`permission_outcome`], which is not
//! a tool allowlist, so `acp` declares none.

use super::{non_empty_reply, run_text_cli, Agent, AgentResult, RunOptions};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

pub const PROTOCOL_VERSION: u64 = 1;
pub const BRIDGE_COMMAND: &str = "_acp";
/// How long a cancelled turn gets to answer before the agent is stopped.
pub const CANCEL_GRACE: Duration = Duration::from_secs(5);
const METHOD_NOT_FOUND: i64 = -32601;
const AUTH_REQUIRED: i64 = -32000;

const ID_INITIALIZE: u64 = 0;
const ID_SESSION: u64 = 1;
const ID_PROMPT: u64 = 2;

pub enum Recv {
    Line(String),
    Closed,
    TimedOut,
}

pub trait Transport {
    fn send(&mut self, line: &str) -> std::io::Result<()>;
    /// The next line, waiting at most until `deadline`.
    fn recv(&mut self, deadline: Option<Instant>) -> Recv;
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Outcome {
    pub session_id: Option<String>,
    pub stop_reason: Option<String>,
    pub reply: String,
    pub cost_usd: Option<f64>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub error: Option<String>,
    pub timed_out: bool,
}

/// Where file tool calls may go: the run's cwd first, then its extra roots.
pub struct Policy {
    pub roots: Vec<PathBuf>,
}

/// `..` and `.` removed without touching the disk, then resolved like the
/// sandbox does (`/tmp` is `/private/tmp`).
fn resolved(path: &Path, cwd: &Path) -> PathBuf {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    };
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    crate::agent_sandbox::real(&out)
}

impl Policy {
    fn cwd(&self) -> &Path {
        self.roots
            .first()
            .map(PathBuf::as_path)
            .unwrap_or(Path::new("/"))
    }

    fn inside(&self, path: &str) -> bool {
        let p = resolved(Path::new(path), self.cwd());
        self.roots
            .iter()
            .any(|r| p.starts_with(resolved(r, self.cwd())))
    }

    /// Reads and searches when every named location is inside the roots, edits
    /// only with at least one location and all of them inside, commands always
    /// (the live sandbox contains them, as for the other experimental CLIs);
    /// mode switches and anything unnamed are refused.
    fn allows(&self, call: &Value) -> bool {
        let locations: Vec<&str> = call
            .get("locations")
            .and_then(Value::as_array)
            .map(|ls| {
                ls.iter()
                    .filter_map(|l| l.get("path").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        let all_inside = locations.iter().all(|p| self.inside(p));
        match call.get("kind").and_then(Value::as_str).unwrap_or("other") {
            "read" | "search" | "think" | "fetch" => all_inside,
            "edit" | "delete" | "move" => !locations.is_empty() && all_inside,
            "execute" => true,
            _ => false,
        }
    }
}

/// The answer to `session/request_permission`: the agent's own allow or
/// reject option for what [`Policy`] decides, preferring the one-time choice;
/// `cancelled` when the agent offers no such option.
pub fn permission_outcome(params: &Value, known: Option<&Value>, policy: &Policy) -> Value {
    let mut call = known.cloned().unwrap_or_else(|| json!({}));
    merge(&mut call, params.get("toolCall").unwrap_or(&Value::Null));
    let wanted: [&str; 2] = if policy.allows(&call) {
        ["allow_once", "allow_always"]
    } else {
        ["reject_once", "reject_always"]
    };
    let options = params
        .get("options")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let pick = wanted.iter().find_map(|kind| {
        options
            .iter()
            .find(|o| o.get("kind").and_then(Value::as_str) == Some(kind))
            .and_then(|o| o.get("optionId").cloned())
    });
    match pick {
        Some(id) => json!({"outcome": {"outcome": "selected", "optionId": id}}),
        None => json!({"outcome": {"outcome": "cancelled"}}),
    }
}

/// Copies the non-null fields of `update` into `into`.
fn merge(into: &mut Value, update: &Value) {
    if let (Some(into), Some(update)) = (into.as_object_mut(), update.as_object()) {
        for (k, v) in update {
            if !v.is_null() {
                into.insert(k.clone(), v.clone());
            }
        }
    }
}

#[derive(Default)]
struct Turn {
    all_text: String,
    since_tool: String,
    tools: HashMap<String, Value>,
    cost_usd: Option<f64>,
}

impl Turn {
    fn apply(&mut self, update: &Value) {
        let text = update
            .get("content")
            .filter(|c| c.get("type").and_then(Value::as_str) == Some("text"))
            .and_then(|c| c.get("text"))
            .and_then(Value::as_str);
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("agent_message_chunk") => {
                if let Some(t) = text {
                    self.all_text.push_str(t);
                    self.since_tool.push_str(t);
                }
            }
            Some(kind @ ("tool_call" | "tool_call_update")) => {
                if kind == "tool_call" {
                    self.since_tool.clear();
                }
                if let Some(id) = update.get("toolCallId").and_then(Value::as_str) {
                    let entry = self.tools.entry(id.to_string()).or_insert(json!({}));
                    merge(entry, update);
                }
            }
            Some("usage_update") => {
                let cost = update.get("cost");
                if cost.and_then(|c| c.get("currency")).and_then(Value::as_str) == Some("USD") {
                    if let Some(a) = cost.and_then(|c| c.get("amount")).and_then(Value::as_f64) {
                        self.cost_usd = Some(a);
                    }
                }
            }
            _ => {}
        }
    }

    /// The text after the last tool call: the agent's final message.
    fn reply(&self) -> String {
        let text = if self.since_tool.trim().is_empty() {
            &self.all_text
        } else {
            &self.since_tool
        };
        text.trim().to_string()
    }
}

enum Waited {
    Result(Value),
    Error(String),
    Closed,
    TimedOut,
}

struct Driver<'a> {
    t: &'a mut dyn Transport,
    policy: &'a Policy,
    session_id: Option<String>,
    turn: Turn,
}

impl Driver<'_> {
    fn send(&mut self, msg: Value) {
        let _ = self.t.send(&msg.to_string());
    }

    fn request(&mut self, id: u64, method: &str, params: Value) {
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
    }

    fn answer(&mut self, msg: &Value) {
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        if method == "session/request_permission" {
            let known = params
                .pointer("/toolCall/toolCallId")
                .and_then(Value::as_str)
                .and_then(|id| self.turn.tools.get(id));
            let result = permission_outcome(&params, known, self.policy);
            self.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
        } else {
            self.send(json!({"jsonrpc": "2.0", "id": id, "error": {
                "code": METHOD_NOT_FOUND, "message": format!("Method not found: {method}")}}));
        }
    }

    fn handle(&mut self, msg: &Value) {
        if msg.get("method").and_then(Value::as_str) == Some("session/update") {
            let ours = msg.pointer("/params/sessionId").and_then(Value::as_str);
            if ours.is_none() || ours == self.session_id.as_deref() {
                if let Some(u) = msg.pointer("/params/update") {
                    self.turn.apply(u);
                }
            }
        }
    }

    fn wait(&mut self, id: u64, deadline: Option<Instant>) -> Waited {
        loop {
            let line = match self.t.recv(deadline) {
                Recv::Line(l) => l,
                Recv::Closed => return Waited::Closed,
                Recv::TimedOut => return Waited::TimedOut,
            };
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let has_method = msg.get("method").is_some();
            match (has_method, msg.get("id")) {
                (true, Some(_)) => self.answer(&msg),
                (true, None) => self.handle(&msg),
                (false, Some(got)) if got.as_u64() == Some(id) => {
                    if let Some(e) = msg.get("error") {
                        return Waited::Error(error_text(e));
                    }
                    return Waited::Result(msg.get("result").cloned().unwrap_or(Value::Null));
                }
                _ => {}
            }
        }
    }
}

fn error_text(e: &Value) -> String {
    let message = super::error_message(e);
    match e.get("code").and_then(Value::as_i64) {
        Some(AUTH_REQUIRED) => format!("the ACP agent needs a sign-in first: {message}"),
        Some(code) => format!("the ACP agent refused ({code}): {message}"),
        None => format!("the ACP agent refused: {message}"),
    }
}

fn stage_failure(w: Waited, stage: &str) -> Outcome {
    let error = match w {
        Waited::Error(e) => e,
        Waited::Closed => format!("the ACP agent exited during {stage}"),
        Waited::TimedOut => format!("the ACP agent did not answer {stage} in time"),
        Waited::Result(_) => format!("the ACP agent gave no usable answer to {stage}"),
    };
    Outcome {
        error: Some(error),
        ..Outcome::default()
    }
}

/// One session, one prompt. At `deadline` the turn is cancelled and given
/// `grace` to finish.
pub fn drive(
    t: &mut dyn Transport,
    prompt: &str,
    policy: &Policy,
    deadline: Option<Instant>,
    grace: Duration,
) -> Outcome {
    let mut d = Driver {
        t,
        policy,
        session_id: None,
        turn: Turn::default(),
    };
    d.request(
        ID_INITIALIZE,
        "initialize",
        json!({
            "protocolVersion": PROTOCOL_VERSION,
            "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
            "clientInfo": {"name": "loopx", "version": env!("CARGO_PKG_VERSION")},
        }),
    );
    match d.wait(ID_INITIALIZE, deadline) {
        Waited::Result(_) => {}
        w => return stage_failure(w, "initialize"),
    }
    d.request(
        ID_SESSION,
        "session/new",
        json!({"cwd": policy.cwd().display().to_string(), "mcpServers": []}),
    );
    let session_id = match d.wait(ID_SESSION, deadline) {
        Waited::Result(r) => r.get("sessionId").and_then(Value::as_str).map(String::from),
        w => return stage_failure(w, "session/new"),
    };
    let Some(session_id) = session_id else {
        return stage_failure(Waited::Result(Value::Null), "session/new");
    };
    d.session_id = Some(session_id.clone());
    d.request(
        ID_PROMPT,
        "session/prompt",
        json!({"sessionId": session_id, "prompt": [{"type": "text", "text": prompt}]}),
    );
    let mut timed_out = false;
    let mut waited = d.wait(ID_PROMPT, deadline);
    if matches!(waited, Waited::TimedOut) {
        timed_out = true;
        d.send(json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session_id}}));
        waited = d.wait(ID_PROMPT, Some(Instant::now() + grace));
    }
    let mut out = Outcome {
        session_id: Some(session_id),
        reply: d.turn.reply(),
        cost_usd: d.turn.cost_usd,
        timed_out,
        ..Outcome::default()
    };
    match waited {
        Waited::Result(r) => {
            out.stop_reason = r
                .get("stopReason")
                .and_then(Value::as_str)
                .map(String::from);
            let tokens = |k: &str| r.pointer(&format!("/usage/{k}")).and_then(Value::as_i64);
            out.input_tokens = tokens("inputTokens");
            out.output_tokens = tokens("outputTokens");
            if out.stop_reason.as_deref() != Some("end_turn") {
                out.error = Some(format!(
                    "the ACP agent stopped: {}",
                    out.stop_reason.as_deref().unwrap_or("no reason given")
                ));
            }
        }
        Waited::Error(e) => out.error = Some(e),
        Waited::Closed => out.error = Some("the ACP agent exited before finishing the turn".into()),
        Waited::TimedOut => {}
    }
    if timed_out {
        out.error = Some("timed out".into());
    }
    out
}

/// The agent as a child process. It stays in this process's group, so a
/// runner that stops the bridge's group on a timeout stops the agent too.
pub struct ChildTransport {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
    rx: std::sync::mpsc::Receiver<String>,
}

impl ChildTransport {
    pub fn spawn(argv: &[String], cwd: &Path) -> std::io::Result<Self> {
        let (program, args) = argv.split_first().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "empty agent command")
        })?;
        let mut cmd = std::process::Command::new(program);
        cmd.args(args)
            .current_dir(cwd)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::inherit());
        let mut child = cmd.spawn()?;
        let stdout = child.stdout.take().expect("piped");
        let stdin = child.stdin.take();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout).lines() {
                let Ok(l) = line else { break };
                if tx.send(l).is_err() {
                    break;
                }
            }
        });
        Ok(Self { child, stdin, rx })
    }
}

impl Transport for ChildTransport {
    fn send(&mut self, line: &str) -> std::io::Result<()> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
        stdin.write_all(line.as_bytes())?;
        stdin.write_all(b"\n")?;
        stdin.flush()
    }

    fn recv(&mut self, deadline: Option<Instant>) -> Recv {
        use std::sync::mpsc::RecvTimeoutError;
        let got = match deadline {
            None => self.rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(d) => self
                .rx
                .recv_timeout(d.saturating_duration_since(Instant::now())),
        };
        match got {
            Ok(l) => Recv::Line(l),
            Err(RecvTimeoutError::Timeout) => Recv::TimedOut,
            Err(RecvTimeoutError::Disconnected) => Recv::Closed,
        }
    }
}

impl Drop for ChildTransport {
    fn drop(&mut self) {
        self.stdin.take();
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until {
            if let Ok(Some(_)) = self.child.try_wait() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        // An agent started through a launcher such as `npx` is a grandchild; it
        // sees its stdin close.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The JSON line `loopx _acp` prints.
pub fn result_json(o: &Outcome) -> Value {
    json!({
        "type": "result",
        "is_error": o.error.is_some(),
        "result": o.reply,
        "error": o.error,
        "stop_reason": o.stop_reason,
        "timed_out": o.timed_out,
        "session_id": o.session_id,
        "total_cost_usd": o.cost_usd,
        "input_tokens": o.input_tokens,
        "output_tokens": o.output_tokens,
    })
}

fn last_result(stdout: &str) -> Option<Value> {
    stdout.lines().rev().find_map(|l| {
        serde_json::from_str::<Value>(l.trim())
            .ok()
            .filter(|v| v.get("type").and_then(Value::as_str) == Some("result"))
    })
}

/// The reply in what `loopx _acp` printed, or the failure message.
pub fn acp_reply(stdout: &str) -> Result<String, String> {
    let Some(v) = last_result(stdout) else {
        return Err(crate::runner_util::unreadable_output("acp", stdout));
    };
    if let Some(e) = v.get("error").and_then(Value::as_str) {
        return Err(e.to_string());
    }
    non_empty_reply(
        "acp",
        v.get("result")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    )
}

/// The turn's cost in US dollars, when the agent reported one.
pub fn acp_cost_usd(stdout: &str) -> Option<f64> {
    last_result(stdout)?.get("total_cost_usd")?.as_f64()
}

/// The argv after the program (`loopx`): the bridge with the configured agent
/// command, the run's roots and its timeout.
pub fn acp_args(prompt: &str, opts: &RunOptions) -> Vec<String> {
    let agent =
        crate::ai_cli_config::acp_agent_command(&crate::ai_cli_config::default_config_path());
    bridge_args(&agent, prompt, opts)
}

pub fn bridge_args(agent: &[String], prompt: &str, opts: &RunOptions) -> Vec<String> {
    let mut args = vec![
        BRIDGE_COMMAND.to_string(),
        "--cwd".into(),
        opts.cwd.display().to_string(),
    ];
    for d in &opts.add_dirs {
        args.push("--add-dir".into());
        args.push(d.display().to_string());
    }
    if opts.timeout_seconds > 0.0 {
        args.push("--timeout-seconds".into());
        args.push(super::fmt_seconds(opts.timeout_seconds));
    }
    args.push("--agent".into());
    args.push(serde_json::to_string(agent).unwrap_or_default());
    args.push("--".into());
    args.push(prompt.to_string());
    args
}

struct BridgeArgs {
    cwd: PathBuf,
    add_dirs: Vec<PathBuf>,
    timeout_seconds: Option<f64>,
    agent: Vec<String>,
    prompt: String,
}

fn parse_bridge_args(args: &[String]) -> Result<BridgeArgs, String> {
    let mut cwd = None;
    let mut add_dirs = Vec::new();
    let mut timeout_seconds = None;
    let mut agent = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--" {
            let prompt: Vec<String> = it.cloned().collect();
            return Ok(BridgeArgs {
                cwd: cwd.ok_or("--cwd is required")?,
                add_dirs,
                timeout_seconds,
                agent: agent.unwrap_or_default(),
                prompt: prompt.join(" "),
            });
        }
        let value = it.next().cloned().ok_or(format!("{a} needs a value"))?;
        match a.as_str() {
            "--cwd" => cwd = Some(PathBuf::from(value)),
            "--add-dir" => add_dirs.push(PathBuf::from(value)),
            "--timeout-seconds" => {
                timeout_seconds = Some(value.parse::<f64>().map_err(|e| e.to_string())?)
            }
            "--agent" => {
                agent =
                    Some(serde_json::from_str::<Vec<String>>(&value).map_err(|e| e.to_string())?)
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Err("the prompt goes after --".into())
}

/// Stops the turn a little before the runner's own timeout kills this process.
fn turn_deadline(timeout_seconds: f64) -> Instant {
    let margin = (timeout_seconds * 0.1).clamp(1.0, 30.0);
    Instant::now() + Duration::from_secs_f64((timeout_seconds - margin).max(0.0))
}

/// Runs one turn and prints its [`result_json`]. Exit 2 only for arguments it
/// cannot read; an agent failure is a printed result with `is_error`.
pub fn bridge_main(args: &[String], out: &mut dyn Write) -> i32 {
    let a = match parse_bridge_args(args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("loopx {BRIDGE_COMMAND}: {e}");
            return 2;
        }
    };
    let outcome = if a.agent.is_empty() {
        Outcome {
            error: Some("No ACP agent command is set. Add one in Settings -> AI CLI.".into()),
            ..Outcome::default()
        }
    } else {
        match ChildTransport::spawn(&a.agent, &a.cwd) {
            Ok(mut t) => {
                let mut roots = vec![a.cwd.clone()];
                roots.extend(a.add_dirs);
                drive(
                    &mut t,
                    &a.prompt,
                    &Policy { roots },
                    a.timeout_seconds.map(turn_deadline),
                    CANCEL_GRACE,
                )
            }
            Err(e) => Outcome {
                error: Some(format!("could not start the ACP agent {}: {e}", a.agent[0])),
                ..Outcome::default()
            },
        }
    };
    let _ = writeln!(out, "{}", result_json(&outcome));
    0
}

#[derive(Default)]
pub struct AcpAgent;

impl Agent for AcpAgent {
    fn run(&self, prompt: &str, opts: &RunOptions) -> AgentResult {
        let program = crate::runner_util::resolved_program("acp");
        run_text_cli(&program, acp_args(prompt, opts), opts, &|stdout| {
            acp_reply(stdout)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    struct Script {
        incoming: VecDeque<Recv>,
        sent: Vec<Value>,
    }

    impl Script {
        fn lines(lines: Vec<String>) -> Self {
            Self {
                incoming: lines.into_iter().map(Recv::Line).collect(),
                sent: Vec::new(),
            }
        }
        fn methods(&self) -> Vec<String> {
            self.sent
                .iter()
                .map(|m| {
                    m.get("method")
                        .and_then(Value::as_str)
                        .map(String::from)
                        .unwrap_or_else(|| format!("reply:{}", m["id"]))
                })
                .collect()
        }
    }

    impl Transport for Script {
        fn send(&mut self, line: &str) -> std::io::Result<()> {
            self.sent.push(serde_json::from_str(line).unwrap());
            Ok(())
        }
        fn recv(&mut self, _deadline: Option<Instant>) -> Recv {
            self.incoming.pop_front().unwrap_or(Recv::Closed)
        }
    }

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/acp");

    /// What the agent sent in a recorded session, minus replies to requests
    /// this client does not make.
    fn recorded(name: &str, skip_ids: &[u64]) -> Vec<String> {
        std::fs::read_to_string(format!("{FIXTURES}/{name}"))
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter(|f| f["dir"] == "in")
            .map(|f| f["msg"].clone())
            .filter(|m| {
                m.get("method").is_some()
                    || !m["id"].as_u64().is_some_and(|id| skip_ids.contains(&id))
            })
            .map(|m| m.to_string())
            .collect()
    }

    fn policy(root: &str) -> Policy {
        Policy {
            roots: vec![PathBuf::from(root)],
        }
    }

    #[test]
    fn a_recorded_auto_mode_session_gives_the_final_message_and_its_cost() {
        let mut t = Script::lines(recorded("claude-agent-acp-auto.jsonl", &[]));
        let o = drive(
            &mut t,
            "make hello.txt",
            &policy("/tmp/acp-demo"),
            None,
            CANCEL_GRACE,
        );
        assert_eq!(o.error, None);
        assert_eq!(o.stop_reason.as_deref(), Some("end_turn"));
        assert_eq!(
            o.reply,
            "The file `hello.txt` contains just the word \"hi\", with no trailing newline."
        );
        assert_eq!(o.cost_usd, Some(0.4170296));
        assert_eq!((o.input_tokens, o.output_tokens), (Some(4), Some(165)));
        assert_eq!(
            o.session_id.as_deref(),
            Some("12d7d932-f639-4516-a4e1-51b186d16764")
        );
        assert_eq!(t.methods(), ["initialize", "session/new", "session/prompt"]);
        let init = &t.sent[0]["params"];
        assert_eq!(init["protocolVersion"], 1);
        assert_eq!(init["clientCapabilities"]["terminal"], false);
        assert_eq!(init["clientCapabilities"]["fs"]["writeTextFile"], false);
        assert_eq!(t.sent[1]["params"]["mcpServers"], json!([]));
        assert_eq!(t.sent[2]["params"]["prompt"][0]["text"], "make hello.txt");
        assert_eq!(
            t.sent[2]["params"]["sessionId"],
            "12d7d932-f639-4516-a4e1-51b186d16764"
        );
    }

    #[test]
    fn a_recorded_session_with_a_failed_tool_call_and_thoughts_keeps_only_the_last_message() {
        let mut t = Script::lines(recorded("claude-agent-acp-default.jsonl", &[5]));
        let o = drive(&mut t, "p", &policy("/tmp/acp-demo"), None, CANCEL_GRACE);
        assert_eq!(o.error, None);
        assert!(
            o.reply
                .starts_with("A safety hook blocked my first attempt"),
            "{}",
            o.reply
        );
        assert!(
            o.reply.ends_with("`hello.txt` and `README.md`."),
            "{}",
            o.reply
        );
        assert!(!o.reply.contains("Remote Control"), "{}", o.reply);
        assert_eq!(o.cost_usd, Some(0.3587036));
        assert_eq!(o.output_tokens, Some(744));
    }

    fn rpc(v: Value) -> String {
        v.to_string()
    }

    fn opening() -> Vec<String> {
        vec![
            rpc(json!({"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}})),
            rpc(json!({"jsonrpc":"2.0","id":1,"result":{"sessionId":"s1"}})),
        ]
    }

    fn ask(id: u64, call: Value) -> String {
        rpc(
            json!({"jsonrpc":"2.0","id":id,"method":"session/request_permission","params":{
            "sessionId":"s1","toolCall":call,"options":[
                {"optionId":"yes","name":"Allow","kind":"allow_once"},
                {"optionId":"always","name":"Always","kind":"allow_always"},
                {"optionId":"no","name":"Reject","kind":"reject_once"}]}}),
        )
    }

    fn end() -> String {
        rpc(json!({"jsonrpc":"2.0","id":2,"result":{"stopReason":"end_turn"}}))
    }

    fn answers(t: &Script) -> HashMap<u64, Value> {
        t.sent
            .iter()
            .filter(|m| m.get("method").is_none())
            .map(|m| (m["id"].as_u64().unwrap(), m.clone()))
            .collect()
    }

    fn chosen(t: &Script, id: u64) -> Value {
        answers(t)[&id]["result"]["outcome"].clone()
    }

    #[test]
    fn permission_requests_are_answered_from_the_kind_and_the_roots() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("work");
        std::fs::create_dir_all(&root).unwrap();
        let inside = root.join("new.txt").display().to_string();
        let mut lines = opening();
        lines.push(ask(
            10,
            json!({"toolCallId":"a","kind":"edit","locations":[{"path":inside}]}),
        ));
        lines.push(ask(
            11,
            json!({"toolCallId":"b","kind":"edit","locations":[{"path":"/etc/hosts"}]}),
        ));
        lines.push(ask(
            12,
            json!({"toolCallId":"c","kind":"edit","locations":[{"path":"../escape.txt"}]}),
        ));
        lines.push(ask(13, json!({"toolCallId":"d","kind":"edit"})));
        lines.push(ask(
            14,
            json!({"toolCallId":"e","kind":"execute","title":"ls"}),
        ));
        lines.push(ask(15, json!({"toolCallId":"f","kind":"switch_mode"})));
        lines.push(ask(
            16,
            json!({"toolCallId":"g","kind":"read","locations":[{"path":"sub/a.rs"}]}),
        ));
        lines.push(ask(17, json!({"toolCallId":"h"})));
        lines.push(end());
        let mut t = Script::lines(lines);
        let o = drive(
            &mut t,
            "p",
            &policy(root.to_str().unwrap()),
            None,
            CANCEL_GRACE,
        );
        assert_eq!(o.error, None);
        let yes = json!({"outcome":"selected","optionId":"yes"});
        let no = json!({"outcome":"selected","optionId":"no"});
        assert_eq!(chosen(&t, 10), yes, "edit inside the root");
        assert_eq!(chosen(&t, 11), no, "edit outside");
        assert_eq!(chosen(&t, 12), no, "relative path climbing out");
        assert_eq!(chosen(&t, 13), no, "edit with no location");
        assert_eq!(chosen(&t, 14), yes, "command");
        assert_eq!(chosen(&t, 15), no, "mode switch");
        assert_eq!(chosen(&t, 16), yes, "relative read inside");
        assert_eq!(chosen(&t, 17), no, "no kind at all");
    }

    #[test]
    fn a_request_naming_an_earlier_tool_call_is_judged_on_what_that_call_said() {
        let mut lines = opening();
        lines.push(rpc(
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1",
            "update":{"sessionUpdate":"tool_call","toolCallId":"t1","kind":"delete",
                      "locations":[{"path":"/etc/passwd"}]}}}),
        ));
        lines.push(ask(20, json!({"toolCallId":"t1","title":"rm"})));
        lines.push(end());
        let mut t = Script::lines(lines);
        drive(&mut t, "p", &policy("/tmp/acp-demo"), None, CANCEL_GRACE);
        assert_eq!(
            chosen(&t, 20),
            json!({"outcome":"selected","optionId":"no"})
        );
    }

    #[test]
    fn without_a_matching_option_the_request_is_cancelled() {
        let params = json!({"toolCall":{"kind":"execute"},"options":[
            {"optionId":"no","name":"Reject","kind":"reject_once"}]});
        assert_eq!(
            permission_outcome(&params, None, &policy("/w")),
            json!({"outcome":{"outcome":"cancelled"}})
        );
        let params = json!({"toolCall":{"kind":"switch_mode"},"options":[
            {"optionId":"y","name":"Allow","kind":"allow_always"}]});
        assert_eq!(
            permission_outcome(&params, None, &policy("/w")),
            json!({"outcome":{"outcome":"cancelled"}})
        );
    }

    #[test]
    fn file_and_terminal_requests_are_refused_as_not_offered() {
        let mut lines = opening();
        lines.push(rpc(
            json!({"jsonrpc":"2.0","id":30,"method":"fs/read_text_file",
            "params":{"sessionId":"s1","path":"/etc/hosts"}}),
        ));
        lines.push(end());
        let mut t = Script::lines(lines);
        drive(&mut t, "p", &policy("/w"), None, CANCEL_GRACE);
        assert_eq!(answers(&t)[&30]["error"]["code"], METHOD_NOT_FOUND);
    }

    #[test]
    fn a_sign_in_error_and_an_early_exit_are_reported() {
        let mut t = Script::lines(vec![
            rpc(json!({"jsonrpc":"2.0","id":0,"result":{}})),
            rpc(
                json!({"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"Authentication required"}}),
            ),
        ]);
        let o = drive(&mut t, "p", &policy("/w"), None, CANCEL_GRACE);
        assert_eq!(
            o.error.as_deref(),
            Some("the ACP agent needs a sign-in first: Authentication required")
        );
        let mut t = Script::lines(opening());
        let o = drive(&mut t, "p", &policy("/w"), None, CANCEL_GRACE);
        assert_eq!(
            o.error.as_deref(),
            Some("the ACP agent exited before finishing the turn")
        );
    }

    #[test]
    fn a_stop_other_than_end_turn_is_a_failure_that_keeps_the_text() {
        let mut lines = opening();
        lines.push(rpc(
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1",
            "update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"partial"}}}}),
        ));
        lines.push(rpc(
            json!({"jsonrpc":"2.0","id":2,"result":{"stopReason":"max_turn_requests"}}),
        ));
        let mut t = Script::lines(lines);
        let o = drive(&mut t, "p", &policy("/w"), None, CANCEL_GRACE);
        assert_eq!(
            o.error.as_deref(),
            Some("the ACP agent stopped: max_turn_requests")
        );
        assert_eq!(o.reply, "partial");
    }

    #[test]
    fn updates_for_another_session_are_ignored() {
        let mut lines = opening();
        lines.push(rpc(
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"other",
            "update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"not ours"}}}}),
        ));
        lines.push(rpc(
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1",
            "update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"ours"}}}}),
        ));
        lines.push(end());
        let mut t = Script::lines(lines);
        assert_eq!(
            drive(&mut t, "p", &policy("/w"), None, CANCEL_GRACE).reply,
            "ours"
        );
    }

    #[test]
    fn at_the_deadline_the_turn_is_cancelled_and_reported_as_a_timeout() {
        let mut t = Script::lines(opening());
        t.incoming.push_back(Recv::TimedOut);
        t.incoming.push_back(Recv::Line(rpc(
            json!({"jsonrpc":"2.0","id":2,"result":{"stopReason":"cancelled"}}),
        )));
        let o = drive(
            &mut t,
            "p",
            &policy("/w"),
            Some(Instant::now()),
            CANCEL_GRACE,
        );
        assert!(o.timed_out);
        assert_eq!(o.error.as_deref(), Some("timed out"));
        assert_eq!(
            t.methods().last().map(String::as_str),
            Some("session/cancel")
        );
    }

    #[test]
    fn the_printed_result_round_trips_through_the_runner_parsers() {
        let ok = Outcome {
            reply: "done".into(),
            cost_usd: Some(0.5),
            stop_reason: Some("end_turn".into()),
            ..Outcome::default()
        };
        let line = format!("noise\n{}\n", result_json(&ok));
        assert_eq!(acp_reply(&line), Ok("done".into()));
        assert_eq!(acp_cost_usd(&line), Some(0.5));
        let bad = Outcome {
            error: Some("the ACP agent stopped: refusal".into()),
            ..Outcome::default()
        };
        assert_eq!(
            acp_reply(&result_json(&bad).to_string()),
            Err("the ACP agent stopped: refusal".into())
        );
        assert!(acp_reply("garbage")
            .unwrap_err()
            .starts_with("unreadable output from acp"));
        assert!(acp_reply(&result_json(&Outcome::default()).to_string()).is_err());
    }

    #[test]
    fn bridge_args_parse_back() {
        let mut o = RunOptions::new(Path::new("/w"), 120.0);
        o.add_dirs = vec![PathBuf::from("/x")];
        let agent = vec!["npx".to_string(), "some-agent".into()];
        let args = bridge_args(&agent, "--do it", &o);
        assert_eq!(args[0], BRIDGE_COMMAND);
        let a = parse_bridge_args(&args[1..]).unwrap();
        assert_eq!(a.cwd, PathBuf::from("/w"));
        assert_eq!(a.add_dirs, [PathBuf::from("/x")]);
        assert_eq!(a.timeout_seconds, Some(120.0));
        assert_eq!(a.agent, agent);
        assert_eq!(a.prompt, "--do it");
        assert!(parse_bridge_args(&["--cwd".into(), "/w".into()]).is_err());
    }

    fn agent_script(dir: &Path, cases: &str) -> PathBuf {
        let frames = recorded("claude-agent-acp-auto.jsonl", &[]);
        std::fs::write(dir.join("init.json"), format!("{}\n", frames[0])).unwrap();
        std::fs::write(dir.join("session.json"), format!("{}\n", frames[1])).unwrap();
        std::fs::write(dir.join("turn.jsonl"), frames[2..].join("\n") + "\n").unwrap();
        super::super::testutil::script(
            dir,
            "agent.sh",
            &format!(
                r#"d=$(dirname "$0")
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*) cat "$d/init.json" ;;
    *'"method":"session/new"'*) cat "$d/session.json" ;;
{cases}
  esac
done"#
            ),
        )
    }

    #[test]
    fn the_bridge_drives_a_real_child_and_prints_one_result() {
        let d = tempfile::tempdir().unwrap();
        let agent = agent_script(
            d.path(),
            r#"    *'"method":"session/prompt"'*) cat "$d/turn.jsonl" ;;"#,
        );
        let o = RunOptions::new(d.path(), 60.0);
        let args = bridge_args(&[agent.display().to_string()], "make hello.txt", &o);
        let mut out = Vec::new();
        assert_eq!(bridge_main(&args[1..], &mut out), 0);
        let printed = String::from_utf8(out).unwrap();
        assert_eq!(
            acp_reply(&printed),
            Ok(
                "The file `hello.txt` contains just the word \"hi\", with no trailing newline."
                    .into()
            )
        );
        assert_eq!(acp_cost_usd(&printed), Some(0.4170296));
    }

    #[test]
    fn a_silent_agent_is_cancelled_then_stopped() {
        let d = tempfile::tempdir().unwrap();
        let agent = agent_script(
            d.path(),
            r#"    *'"method":"session/cancel"'*) echo "$line" > "$d/cancelled" ;;"#,
        );
        let mut t = ChildTransport::spawn(&[agent.display().to_string()], d.path()).unwrap();
        let start = Instant::now();
        let o = drive(
            &mut t,
            "p",
            &policy(d.path().to_str().unwrap()),
            Some(Instant::now() + Duration::from_secs(2)),
            Duration::from_millis(300),
        );
        drop(t);
        assert!(o.timed_out, "{o:?}");
        assert!(start.elapsed() < Duration::from_secs(8));
        assert!(d.path().join("cancelled").exists());
    }

    #[test]
    fn an_empty_agent_command_is_a_printed_failure() {
        let o = RunOptions::new(Path::new("/tmp"), 0.0);
        let args = bridge_args(&[], "p", &o);
        let mut out = Vec::new();
        assert_eq!(bridge_main(&args[1..], &mut out), 0);
        let err = acp_reply(&String::from_utf8(out).unwrap()).unwrap_err();
        assert!(err.contains("Settings -> AI CLI"), "{err}");
    }
}
