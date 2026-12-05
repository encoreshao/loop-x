//! An optional OpenAI-compatible chat endpoint (a hosted API or a local model
//! server) for short text: release summaries, title rewrites, memory distilling.
//! When it is not set up or fails, the call goes to the selected AI CLI instead.

use crate::agents::sealed::{sealed_call, SealedCallFailed, SealedHooks, SealedResult};
use crate::ai_cli_config;
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

pub const KEY_ACCOUNT: &str = "utility_model.api_key";
const CONFIG_KEY: &str = "utility_model";

#[derive(Debug, Clone, PartialEq)]
pub struct UtilityModel {
    pub base_url: String,
    pub model: String,
}

pub fn load(path: &Path) -> Option<UtilityModel> {
    let v = ai_cli_config::load_config(path).get(CONFIG_KEY)?.clone();
    let field = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string()
    };
    let (base_url, model) = (field("base_url"), field("model"));
    (endpoint_allowed(&base_url) && !model.is_empty()).then(|| UtilityModel {
        base_url: base_url.trim_end_matches('/').to_string(),
        model,
    })
}

/// https anywhere; plain http only to this Mac, so a key and prompt never cross
/// a network unencrypted.
pub fn endpoint_allowed(url: &str) -> bool {
    let (scheme, rest) = match url.split_once("://") {
        Some(parts) => parts,
        None => return false,
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains(['@', ' ']) {
        return false;
    }
    let host = if let Some(v6) = authority.strip_prefix('[') {
        match v6.split_once(']') {
            Some((h, _)) => h,
            None => return false,
        }
    } else {
        authority.split(':').next().unwrap_or("")
    };
    match scheme {
        "https" => !host.is_empty(),
        "http" => matches!(host, "localhost" | "127.0.0.1" | "::1"),
        _ => false,
    }
}

/// Stores the endpoint; a blank URL or model removes it.
pub fn save(base_url: &str, model: &str, path: &Path) -> Result<String, String> {
    let (base_url, model) = (base_url.trim(), model.trim());
    if base_url.is_empty() || model.is_empty() {
        ai_cli_config::update_config(path, CONFIG_KEY, None)?;
        return Ok("Short text goes to the selected AI CLI".into());
    }
    if !endpoint_allowed(base_url) {
        return Err("The endpoint must use https, or http on localhost".into());
    }
    ai_cli_config::update_config(
        path,
        CONFIG_KEY,
        Some(json!({"base_url": base_url.trim_end_matches('/'), "model": model})),
    )?;
    Ok(format!("Short text goes to {model}"))
}

fn error_message(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    v.pointer("/error/message")?.as_str().map(str::to_string)
}

/// One `POST {base_url}/chat/completions` with a single user message.
pub fn complete(
    m: &UtilityModel,
    key: Option<&str>,
    prompt: &str,
    timeout: Duration,
) -> Result<String, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(timeout)
        .redirects(0)
        .build();
    let mut req = agent
        .post(&format!("{}/chat/completions", m.base_url))
        .set("Content-Type", "application/json");
    if let Some(k) = key.filter(|k| !k.is_empty()) {
        req = req.set("Authorization", &format!("Bearer {k}"));
    }
    let body = json!({"model": m.model, "messages": [{"role": "user", "content": prompt}]});
    match req.send_string(&body.to_string()) {
        Ok(r) => {
            let text = r.into_string().map_err(|e| e.to_string())?;
            let v: Value =
                serde_json::from_str(&text).map_err(|_| "the reply was not JSON".to_string())?;
            v.pointer("/choices/0/message/content")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .ok_or_else(|| "the reply had no text".to_string())
        }
        Err(ureq::Error::Status(code, r)) => {
            let body = r.into_string().unwrap_or_default();
            Err(format!(
                "HTTP {code}: {}",
                error_message(&body).unwrap_or(body)
            ))
        }
        Err(e) => Err(format!("could not reach the endpoint: {e}")),
    }
}

fn try_utility(
    setup: Option<(UtilityModel, Option<String>)>,
    prompt: &str,
    timeout_seconds: f64,
    log: &mut dyn FnMut(&str),
) -> Option<SealedResult> {
    let (m, key) = setup?;
    let started = Instant::now();
    let timeout = Duration::from_secs_f64(timeout_seconds.max(1.0));
    match complete(&m, key.as_deref(), prompt, timeout) {
        Ok(text) => Some(SealedResult {
            text,
            cost_usd: None,
            duration_ms: started.elapsed().as_millis() as i64,
        }),
        Err(e) => {
            log(&format!(
                "utility model {} failed ({e}); using the AI CLI",
                m.model
            ));
            None
        }
    }
}

fn configured() -> Option<(UtilityModel, Option<String>)> {
    let m = load(&ai_cli_config::default_config_path())?;
    let key = crate::keychain::open_store(crate::keychain::SERVICE_CONFIG)
        .ok()
        .and_then(|s| s.get(KEY_ACCOUNT).ok().flatten());
    Some((m, key))
}

/// A tool-less short-text call: the utility model when one is set up, else (or
/// when it fails) a sealed call on the selected CLI. Injected hooks mean a test
/// drives the CLI path, so they skip the endpoint.
pub fn short_text_call(
    prompt: &str,
    timeout_seconds: f64,
    log: &mut dyn FnMut(&str),
    max_budget_usd: Option<f64>,
    hooks: &SealedHooks<'_>,
) -> Result<SealedResult, SealedCallFailed> {
    let injected = hooks.runner.is_some() || hooks.command_fn.is_some() || hooks.cli_fn.is_some();
    let setup = if injected { None } else { configured() };
    if let Some(r) = try_utility(setup, prompt, timeout_seconds, log) {
        return Ok(r);
    }
    sealed_call(prompt, timeout_seconds, log, max_budget_usd, hooks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// Serves one HTTP response and hands back the raw request it got.
    fn serve_once(status: &str, body: &str) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://127.0.0.1:{}/v1",
            listener.local_addr().unwrap().port()
        );
        let (tx, rx) = mpsc::channel();
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = s.read(&mut chunk).unwrap_or(0);
                buf.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buf).to_string();
                if let Some(head_end) = text.find("\r\n\r\n") {
                    let len: usize = text[..head_end]
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse().ok())
                        })
                        .unwrap_or(0);
                    if buf.len() >= head_end + 4 + len {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let _ = s.write_all(response.as_bytes());
            let _ = tx.send(String::from_utf8_lossy(&buf).to_string());
        });
        (url, rx)
    }

    fn model(url: &str) -> UtilityModel {
        UtilityModel {
            base_url: url.into(),
            model: "small-model".into(),
        }
    }

    #[test]
    fn only_https_or_loopback_http_endpoints_are_allowed() {
        assert!(endpoint_allowed("https://api.example.com/v1"));
        assert!(endpoint_allowed("http://localhost:11434/v1"));
        assert!(endpoint_allowed("http://127.0.0.1:1234/v1"));
        assert!(endpoint_allowed("http://[::1]:8080/v1"));
        assert!(!endpoint_allowed("http://192.168.1.5:11434/v1"));
        assert!(!endpoint_allowed("http://example.com/v1"));
        assert!(!endpoint_allowed("http://localhost@example.com/v1"));
        assert!(!endpoint_allowed("http://localhost.example.com/v1"));
        assert!(!endpoint_allowed("file:///etc/passwd"));
        assert!(!endpoint_allowed("not a url"));
    }

    #[test]
    fn the_endpoint_is_saved_loaded_and_removed_when_blank() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("ai_cli.json");
        std::fs::write(&p, r#"{"cli": "claude"}"#).unwrap();
        assert_eq!(load(&p), None);
        assert!(save("http://example.com/v1", "m", &p).is_err());
        assert_eq!(load(&p), None);
        save(" http://localhost:11434/v1/ ", " small-model ", &p).unwrap();
        assert_eq!(load(&p), Some(model("http://localhost:11434/v1")));
        save("", "small-model", &p).unwrap();
        assert_eq!(load(&p), None);
        assert!(std::fs::read_to_string(&p).unwrap().contains("\"cli\""));
    }

    #[test]
    fn complete_posts_one_user_message_and_reads_the_reply() {
        let (url, rx) = serve_once(
            "200 OK",
            r#"{"choices":[{"message":{"role":"assistant","content":"  short title \n"}}]}"#,
        );
        let text = complete(
            &model(&url),
            Some("sk-test"),
            "Write a title",
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(text, "short title");
        let req = rx.recv().unwrap();
        assert!(req.starts_with("POST /v1/chat/completions "), "{req}");
        assert!(
            req.to_ascii_lowercase()
                .contains("authorization: bearer sk-test"),
            "{req}"
        );
        let body: Value = serde_json::from_str(&req[req.find("\r\n\r\n").unwrap() + 4..]).unwrap();
        assert_eq!(
            body,
            json!({"model": "small-model", "messages": [{"role": "user", "content": "Write a title"}]})
        );
    }

    #[test]
    fn complete_sends_no_authorization_without_a_key_and_reports_errors() {
        let (url, rx) = serve_once("401 Unauthorized", r#"{"error":{"message":"bad key"}}"#);
        let err = complete(&model(&url), None, "x", Duration::from_secs(5)).unwrap_err();
        assert_eq!(err, "HTTP 401: bad key");
        assert!(!rx
            .recv()
            .unwrap()
            .to_ascii_lowercase()
            .contains("authorization:"));
        let (url, _rx) = serve_once("200 OK", r#"{"choices":[]}"#);
        assert_eq!(
            complete(&model(&url), None, "x", Duration::from_secs(5)).unwrap_err(),
            "the reply had no text"
        );
    }

    #[test]
    fn a_failing_endpoint_logs_and_hands_over_to_the_cli() {
        let (url, _rx) = serve_once("500 Internal Server Error", "{}");
        let mut lines = Vec::new();
        let got = try_utility(Some((model(&url), None)), "x", 5.0, &mut |l| {
            lines.push(l.to_string())
        });
        assert_eq!(got, None);
        assert!(
            lines[0].contains("small-model") && lines[0].contains("using the AI CLI"),
            "{lines:?}"
        );
        assert_eq!(try_utility(None, "x", 5.0, &mut |_| panic!("no log")), None);
    }

    #[test]
    fn a_working_endpoint_answers_without_the_cli() {
        let (url, _rx) = serve_once("200 OK", r#"{"choices":[{"message":{"content":"done"}}]}"#);
        let got = try_utility(Some((model(&url), None)), "x", 5.0, &mut |_| {}).unwrap();
        assert_eq!((got.text.as_str(), got.cost_usd), ("done", None));
    }
}
