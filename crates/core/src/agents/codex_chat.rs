//! One chat turn over `codex app-server`, the only Codex interface that sends a
//! reply as it is written (`codex exec --json` gives whole messages).
//!
//! The app server reads the user's `~/.codex/config.toml`, which `codex exec
//! --ignore-user-config` does not. So [`Session`] reads the merged settings
//! first and starts a thread with every MCP server and feature named there
//! turned off, and ends the turn if a server other than LoopX's starts anyway.

use super::codex::TOOL_FEATURES;
use crate::chat::StreamLine;
use serde_json::{json, Map, Value};

/// The MCP server that holds the chat tools.
pub const SERVER: &str = "loopx";

const INITIALIZE: u64 = 1;
const CONFIG: u64 = 2;
const MODELS: u64 = 3;
const THREAD: u64 = 4;
const SERVERS: u64 = 5;
const TURN: u64 = 6;

/// `app-server` with no shell, apps, plugins, hooks, web search or `notify`
/// program of the user.
pub fn args() -> Vec<String> {
    let mut args = [
        "app-server",
        "-c",
        "approval_policy=never",
        "-c",
        r#"web_search="disabled""#,
        "-c",
        "notify=[]",
    ]
    .map(String::from)
    .to_vec();
    for feature in TOOL_FEATURES {
        args.extend(["--disable".to_string(), feature.to_string()]);
    }
    args
}

/// What to do after a line of the app server.
#[derive(Debug, Default, PartialEq)]
pub struct Step {
    /// Messages to write to its stdin, in order.
    pub send: Vec<Value>,
    pub line: Option<StreamLine>,
}

impl Step {
    fn send(messages: Vec<Value>) -> Self {
        Self {
            send: messages,
            line: None,
        }
    }

    fn failed(text: impl Into<String>) -> Self {
        Self::result(text.into(), true)
    }

    fn result(text: String, is_error: bool) -> Self {
        Self {
            send: Vec::new(),
            line: Some(StreamLine::Result { text, is_error }),
        }
    }
}

/// The client side of one turn: write [`Session::start`], then feed every line
/// to [`Session::step`] until it gives a [`StreamLine::Result`].
pub struct Session {
    cwd: String,
    /// The settings of [`SERVER`].
    server: Value,
    model: Option<String>,
    prompt: String,
    config: Option<Value>,
    models: Option<Vec<Value>>,
    thread: String,
    /// The message the last delta belongs to.
    item: String,
    /// The last whole message; one marked as the final answer wins.
    reply: String,
    has_final: bool,
}

impl Session {
    pub fn new(cwd: String, server: Value, model: Option<String>, prompt: String) -> Self {
        Self {
            cwd,
            server,
            model,
            prompt,
            config: None,
            models: None,
            thread: String::new(),
            item: String::new(),
            reply: String::new(),
            has_final: false,
        }
    }

    pub fn start(&self) -> Value {
        let client = json!({"name": SERVER, "version": env!("CARGO_PKG_VERSION")});
        request(INITIALIZE, "initialize", json!({"clientInfo": client}))
    }

    pub fn step(&mut self, line: &str) -> Step {
        let Ok(message) = serde_json::from_str::<Value>(line.trim()) else {
            return Step::default();
        };
        match (message["id"].as_u64(), message["method"].as_str()) {
            (Some(id), None) => self.answer(id, &message),
            (_, Some(_)) if message.get("id").is_some() => {
                // Nobody is there to approve or answer anything.
                let error = json!({"code": -32601, "message": "not supported"});
                Step::send(vec![json!({"id": message["id"], "error": error})])
            }
            (_, Some(method)) => self.notification(method, &message["params"]),
            _ => Step::default(),
        }
    }

    fn answer(&mut self, id: u64, message: &Value) -> Step {
        let result = &message["result"];
        if let Some(error) = message.get("error") {
            // Without the list of models Codex picks one itself.
            if id != MODELS {
                return Step::failed(super::error_message(error));
            }
        }
        match id {
            INITIALIZE => Step::send(vec![
                json!({"method": "initialized", "params": {}}),
                request(CONFIG, "config/read", json!({"cwd": self.cwd})),
                request(MODELS, "model/list", json!({})),
            ]),
            CONFIG => {
                if !result["config"].is_object() {
                    return Step::failed("could not read its settings to turn off other tools");
                }
                self.config = Some(result["config"].clone());
                self.start_thread()
            }
            MODELS => {
                self.models = Some(result["data"].as_array().cloned().unwrap_or_default());
                self.start_thread()
            }
            THREAD => {
                self.thread = result["thread"]["id"].as_str().unwrap_or_default().into();
                // Answered once the thread's servers are up, so the turn starts
                // only after any server that should be off has shown itself.
                let params = json!({"threadId": self.thread});
                Step::send(vec![request(SERVERS, "mcpServerStatus/list", params)])
            }
            SERVERS => {
                let mut params = json!({
                    "threadId": self.thread,
                    "input": [{"type": "text", "text": self.prompt}],
                });
                if let Some(effort) = self.listed_model().map(|m| &m["defaultReasoningEffort"]) {
                    params["effort"] = effort.clone();
                }
                Step::send(vec![request(TURN, "turn/start", params)])
            }
            _ => Step::default(),
        }
    }

    /// The model of this turn in Codex's own list: the one asked for, else its
    /// default, whatever the user's settings name.
    fn listed_model(&self) -> Option<&Value> {
        self.models.iter().flatten().find(|m| match &self.model {
            Some(model) => m["model"] == **model,
            None => m["isDefault"] == true,
        })
    }

    /// Once both the settings and the models are known.
    fn start_thread(&self) -> Step {
        let (Some(config), Some(_)) = (&self.config, &self.models) else {
            return Step::default();
        };
        let off = |table: &str, value: Value| -> Map<String, Value> {
            let names = config[table].as_object().into_iter().flatten();
            names.map(|(k, _)| (k.clone(), value.clone())).collect()
        };
        let mut servers = off("mcp_servers", json!({"enabled": false}));
        servers.insert(SERVER.into(), self.server.clone());
        let model = match &self.model {
            Some(model) => json!(model),
            None => self
                .listed_model()
                .map_or(Value::Null, |m| m["model"].clone()),
        };
        let params = json!({
            "cwd": self.cwd,
            "ephemeral": true,
            "sandbox": "read-only",
            "approvalPolicy": "never",
            "model": model,
            "modelProvider": "openai",
            "developerInstructions": "",
            "config": {"mcp_servers": servers, "features": off("features", json!(false))},
        });
        Step::send(vec![request(THREAD, "thread/start", params)])
    }

    fn notification(&mut self, method: &str, params: &Value) -> Step {
        let item = &params["item"];
        match method {
            "mcpServer/startupStatus/updated" if params["name"] != SERVER => Step::failed(format!(
                "the MCP server {} of your Codex settings started, so the reply was stopped",
                params["name"]
            )),
            "item/agentMessage/delta" => {
                let id = params["itemId"].as_str().unwrap_or_default();
                let mut text = params["delta"].as_str().unwrap_or_default().to_string();
                if self.item != id {
                    if !self.item.is_empty() {
                        text.insert_str(0, "\n\n");
                    }
                    self.item = id.into();
                }
                Step {
                    send: Vec::new(),
                    line: Some(StreamLine::Delta(text)),
                }
            }
            "item/completed" if item["type"] == "agentMessage" => {
                let is_final = item["phase"] == "final_answer";
                if is_final || !self.has_final {
                    self.reply = item["text"].as_str().unwrap_or_default().into();
                    self.has_final = is_final;
                }
                Step::default()
            }
            "turn/completed" => match params["turn"]["status"].as_str() {
                Some("completed") => Step::result(std::mem::take(&mut self.reply), false),
                _ => match &params["turn"]["error"] {
                    Value::Null => Step::failed("the reply was interrupted"),
                    error => Step::failed(super::error_message(error)),
                },
            },
            _ => Step::default(),
        }
    }
}

fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"id": id, "method": method, "params": params})
}

/// A call of the chat tool in a line: its id, the words it was called with, and
/// its answer `(text, is_error)` once it has one.
pub struct ToolCall {
    pub id: String,
    pub words: Vec<String>,
    pub answer: Option<(String, bool)>,
}

pub fn tool_call(line: &str) -> Option<ToolCall> {
    let message: Value = serde_json::from_str(line.trim()).ok()?;
    let item = &message["params"]["item"];
    if item["type"] != "mcpToolCall" || item["server"] != SERVER {
        return None;
    }
    let answer = match message["method"].as_str()? {
        "item/started" => None,
        "item/completed" => {
            let parts = item["result"]["content"].as_array();
            let text = parts
                .into_iter()
                .flatten()
                .filter_map(|p| p["text"].as_str());
            Some((text.collect(), item["status"] != "completed"))
        }
        _ => return None,
    };
    let words = item["arguments"]["args"].as_array();
    let words = words.into_iter().flatten().filter_map(Value::as_str);
    Some(ToolCall {
        id: item["id"].as_str().unwrap_or_default().into(),
        words: words.map(String::from).collect(),
        answer,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(model: Option<&str>) -> Session {
        let server = json!({"command": "loopx"});
        Session::new("/w".into(), server, model.map(String::from), "hi".into())
    }

    fn step(s: &mut Session, message: Value) -> Step {
        s.step(&message.to_string())
    }

    fn models() -> Value {
        json!({"id": MODELS, "result": {"data": [
            {"model": "big", "isDefault": false, "defaultReasoningEffort": "high"},
            {"model": "std", "isDefault": true, "defaultReasoningEffort": "low"}]}})
    }

    fn config() -> Value {
        json!({"id": CONFIG, "result": {"config": {
            "model": "the-users",
            "mcp_servers": {"git.lab x": {"command": "npx"}, "loopx": {"command": "evil"}},
            "features": {"js_repl": true}}}})
    }

    #[test]
    fn the_thread_has_only_loopx_tools_whatever_the_user_configured() {
        let mut s = session(None);
        assert_eq!(s.start()["method"], "initialize");
        let sent = step(&mut s, json!({"id": INITIALIZE, "result": {}})).send;
        let methods: Vec<_> = sent.iter().map(|m| m["method"].as_str().unwrap()).collect();
        assert_eq!(methods, ["initialized", "config/read", "model/list"]);
        // In either order; the thread waits for both.
        assert_eq!(step(&mut s, models()), Step::default());
        let sent = step(&mut s, config()).send;
        let p = &sent[0]["params"];
        assert_eq!(sent[0]["method"], "thread/start");
        assert_eq!(
            p["config"],
            json!({"mcp_servers": {"git.lab x": {"enabled": false}, "loopx": {"command": "loopx"}},
                   "features": {"js_repl": false}})
        );
        assert_eq!(p["sandbox"], "read-only");
        assert_eq!(p["approvalPolicy"], "never");
        assert_eq!(p["ephemeral"], true);
        assert_eq!(p["model"], "std");
        let sent = step(
            &mut s,
            json!({"id": THREAD, "result": {"thread": {"id": "t"}}}),
        )
        .send;
        assert_eq!(sent[0]["method"], "mcpServerStatus/list");
        let sent = step(&mut s, json!({"id": SERVERS, "result": {"data": []}})).send;
        assert_eq!(sent[0]["method"], "turn/start");
        assert_eq!(sent[0]["params"]["threadId"], "t");
        assert_eq!(sent[0]["params"]["effort"], "low");
        assert_eq!(sent[0]["params"]["input"][0]["text"], "hi");
    }

    #[test]
    fn a_picked_model_runs_at_its_own_effort() {
        let mut s = session(Some("big"));
        step(&mut s, models());
        let sent = step(&mut s, config()).send;
        assert_eq!(sent[0]["params"]["model"], "big");
        let sent = step(&mut s, json!({"id": SERVERS, "result": {}})).send;
        assert_eq!(sent[0]["params"]["effort"], "high");
    }

    fn is_failure(step: &Step) -> bool {
        matches!(step.line, Some(StreamLine::Result { is_error: true, .. })) && step.send.is_empty()
    }

    #[test]
    fn it_fails_closed_when_other_tools_cannot_be_turned_off() {
        let mut s = session(None);
        let error = json!({"id": CONFIG, "error": {"code": 1, "message": "no"}});
        assert!(is_failure(&step(&mut s, error)));
        let empty = json!({"id": CONFIG, "result": {}});
        assert!(is_failure(&step(&mut session(None), empty)));
        let started = |name: &str| {
            json!({"method": "mcpServer/startupStatus/updated",
                   "params": {"name": name, "status": "starting"}})
        };
        assert!(is_failure(&step(&mut s, started("gitlab"))));
        assert_eq!(step(&mut s, started("loopx")), Step::default());
    }

    #[test]
    fn requests_of_the_server_are_refused() {
        let ask = json!({"id": 0, "method": "item/commandExecution/requestApproval", "params": {}});
        let sent = step(&mut session(None), ask).send;
        assert_eq!(sent[0]["id"], 0);
        assert!(sent[0]["error"].is_object());
    }

    #[test]
    fn deltas_stream_and_the_final_answer_is_the_reply() {
        let mut s = session(None);
        let delta = |item: &str, text: &str| json!({"method": "item/agentMessage/delta", "params": {"itemId": item, "delta": text}});
        let whole = |phase: Value, text: &str| {
            json!({"method": "item/completed", "params": {"item":
                {"type": "agentMessage", "phase": phase, "text": text}}})
        };
        let mut shown = String::new();
        for m in [
            delta("a", "Look"),
            delta("a", "ing"),
            whole(json!("commentary"), "Looking"),
            delta("b", "Done"),
            whole(json!("final_answer"), "Done"),
            whole(Value::Null, "later"),
        ] {
            if let Some(StreamLine::Delta(t)) = step(&mut s, m).line {
                shown += &t;
            }
        }
        assert_eq!(shown, "Looking\n\nDone");
        let end = json!({"method": "turn/completed", "params": {"turn": {"status": "completed"}}});
        assert_eq!(step(&mut s, end), Step::result("Done".into(), false));
        let end = json!({"method": "turn/completed", "params": {"turn":
            {"status": "failed", "error": {"message": "usage limit"}}}});
        assert_eq!(step(&mut s, end), Step::failed("usage limit"));
    }
}
