//! `loopx chat-tool mcp`: the chat-tool actions as one MCP tool over stdio, for
//! an AI CLI that can run without a shell but not be held to one command (Codex).

use serde_json::{json, Value};
use std::io::{BufRead, Write};

const PROTOCOL_VERSION: &str = "2025-06-18";

type Call<'a> = &'a dyn Fn(&str, &[String]) -> Result<Value, String>;

/// Answers newline-delimited JSON-RPC requests until `input` closes.
pub fn serve(input: impl BufRead, mut output: impl Write, call: Call<'_>) -> std::io::Result<()> {
    for line in input.lines() {
        let Ok(request) = serde_json::from_str::<Value>(&line?) else {
            continue;
        };
        // Notifications carry no id and get no answer.
        let Some(id) = request.get("id") else {
            continue;
        };
        let mut reply = json!({"jsonrpc": "2.0", "id": id});
        match answer(&request, call) {
            Ok(result) => reply["result"] = result,
            Err((code, message)) => reply["error"] = json!({"code": code, "message": message}),
        }
        writeln!(output, "{reply}")?;
        output.flush()?;
    }
    Ok(())
}

fn answer(request: &Value, call: Call<'_>) -> Result<Value, (i64, String)> {
    let params = &request["params"];
    match request["method"].as_str().unwrap_or_default() {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "loopx", "version": env!("CARGO_PKG_VERSION")},
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": [{
            "name": "chat_tool",
            "description": "Run one loopx chat-tool action. `args` holds the action and its arguments, one item per word and unquoted, e.g. [\"status\"] or [\"call\", \"web.search\", \"{\\\"query\\\": \\\"...\\\"}\"].",
            "inputSchema": {
                "type": "object",
                "properties": {"args": {"type": "array", "items": {"type": "string"}, "minItems": 1}},
                "required": ["args"],
                "additionalProperties": false,
            },
        }]})),
        "tools/call" if params["name"] == "chat_tool" => {
            let args: Vec<String> = serde_json::from_value(params["arguments"]["args"].clone())
                .map_err(|e| (-32602, format!("args must be a list of strings: {e}")))?;
            let (action, rest) = args
                .split_first()
                .ok_or((-32602, "args is empty".to_string()))?;
            let result = call(action, rest);
            let is_error = result.is_err();
            let text = result.map_or_else(|e| e, |v| crate::chat_tool::render(&v));
            Ok(json!({"content": [{"type": "text", "text": text}], "isError": is_error}))
        }
        "tools/call" => Err((-32602, "unknown tool".into())),
        other => Err((-32601, format!("method not found: {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replies(requests: &[Value]) -> Vec<Value> {
        let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
        let mut out = Vec::new();
        serve(input.as_bytes(), &mut out, &|action, rest| match action {
            "status" => Ok(json!({"state": "idle", "rest": rest})),
            other => Err(format!("Unknown chat-tool action: {other}")),
        })
        .unwrap();
        String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn tool_call(name: &str, arguments: Value) -> Value {
        json!({"id": 1, "method": "tools/call", "params": {"name": name, "arguments": arguments}})
    }

    #[test]
    fn the_handshake_lists_one_tool_and_notifications_get_no_reply() {
        let r = replies(&[
            json!({"id": 0, "method": "initialize", "params": {}}),
            json!({"method": "notifications/initialized"}),
            json!({"id": 1, "method": "tools/list"}),
            json!({"id": 2, "method": "server/discover"}),
        ]);
        assert_eq!(r.len(), 3);
        assert_eq!(r[1]["result"]["tools"].as_array().unwrap().len(), 1);
        assert_eq!(r[2]["error"]["code"], -32601);
    }

    #[test]
    fn a_call_runs_the_action_and_a_refused_one_is_an_error_result() {
        let r = replies(&[
            tool_call("chat_tool", json!({"args": ["status", "it's"]})),
            tool_call("chat_tool", json!({"args": ["rm"]})),
            tool_call("chat_tool", json!({"args": []})),
            tool_call("chat_tool", json!({"args": "status"})),
            tool_call("shell", json!({"args": ["status"]})),
        ]);
        let text = r[0]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("it's"), "{text}");
        assert_eq!(r[0]["result"]["isError"], false);
        assert_eq!(r[1]["result"]["isError"], true);
        for bad in &r[2..] {
            assert_eq!(bad["error"]["code"], -32602, "{bad}");
        }
    }
}
