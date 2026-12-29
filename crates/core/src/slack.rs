//! Slack incoming-webhook posting. Mirrors `bin/slack_notify.py`; the config is
//! `~/.slack/config.json` (see docs/contract/json-files.md).

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub fn default_config_path() -> PathBuf {
    let home = std::env::var_os("HOME").unwrap_or_default();
    PathBuf::from(home).join(".slack").join("config.json")
}

fn read_config(path: &Path) -> Result<Value, String> {
    if let Some(config) = crate::secrets::load(crate::secrets::Kind::Slack, path) {
        return Ok(config);
    }
    // Only for the reason it could not be read.
    match std::fs::read_to_string(path).map(|t| serde_json::from_str::<Value>(&t)) {
        Err(e) => Err(format!("{}: {e}", path.display())),
        Ok(Err(e)) => Err(format!("{}: {e}", path.display())),
        Ok(Ok(_)) => Err(format!("{}: not a JSON object", path.display())),
    }
}

/// The webhook for `bundle` if it has a non-empty override, else the default.
pub fn load_webhook_url(path: &Path, bundle: Option<&str>) -> Result<String, String> {
    let config = read_config(path)?;
    if let Some(url) = bundle
        .filter(|b| !b.is_empty())
        .and_then(|b| config.pointer(&format!("/bundle_webhooks/{}", escape_pointer(b))))
        .and_then(Value::as_str)
        .filter(|u| !u.is_empty())
    {
        return resolve(url);
    }
    let url = config
        .get("webhook_url")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{}: missing \"webhook_url\"", path.display()))?;
    resolve(url)
}

/// The webhook URL behind a config value: see [`crate::secrets::load`].
fn resolve(value: &str) -> Result<String, String> {
    crate::keychain::resolve_value(value).map_err(|e| e.to_string())
}

fn escape_pointer(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

/// Replace every literal `{{message}}` in any string within `node`.
pub fn substitute_message(node: &Value, message: &str) -> Value {
    match node {
        Value::String(s) => Value::String(s.replace("{{message}}", message)),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|i| substitute_message(i, message))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), substitute_message(v, message)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Python truthiness of a JSON value (`if blocks:`).
pub fn is_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// How long [`post_message`] waits for Slack before giving up: ureq has no
/// timeout by default, and a webhook that never answers would hang the loop.
const POST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// POST `{text, blocks?}` to the webhook; returns the HTTP status.
pub fn post_message(webhook_url: &str, text: &str, blocks: Option<&Value>) -> Result<u16, String> {
    post_message_bounded(webhook_url, text, blocks, POST_TIMEOUT)
}

/// [`post_message`] given up after `timeout` (connect, send and answer together).
pub fn post_message_bounded(
    webhook_url: &str,
    text: &str,
    blocks: Option<&Value>,
    timeout: std::time::Duration,
) -> Result<u16, String> {
    let agent = ureq::AgentBuilder::new().timeout(timeout).build();
    post_with(agent.post(webhook_url), text, blocks)
}

fn post_with(req: ureq::Request, text: &str, blocks: Option<&Value>) -> Result<u16, String> {
    let mut body = json!({ "text": text });
    if let Some(blocks) = blocks.filter(|b| is_truthy(b)) {
        body["blocks"] = blocks.clone();
    }
    match req
        .set("Content-Type", "application/json")
        .send_string(&body.to_string())
    {
        Ok(resp) => Ok(resp.status()),
        Err(ureq::Error::Status(code, _)) => Err(format!("HTTP Error {code}")),
        Err(ureq::Error::Transport(t)) => Err(transport_description(&t)),
    }
}

/// A transport failure described without ureq's `Display`, which embeds the
/// request URL (the secret webhook). Never starts with "HTTP Error ", so
/// callers can tell "Slack answered with a status" from "outcome unknown".
fn transport_description(t: &ureq::Transport) -> String {
    use std::error::Error as _;
    let timed_out = t
        .source()
        .and_then(|s| s.downcast_ref::<std::io::Error>())
        .is_some_and(|io| {
            matches!(
                io.kind(),
                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
            )
        });
    if timed_out {
        return "timeout".into();
    }
    match t.kind() {
        ureq::ErrorKind::Dns => "connection failed (dns)".into(),
        ureq::ErrorKind::ConnectionFailed => "connection failed".into(),
        ureq::ErrorKind::InvalidUrl | ureq::ErrorKind::UnknownScheme => {
            "invalid webhook URL".into()
        }
        ureq::ErrorKind::Io => "io error".into(),
        _ => "transport error".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(body: &str) -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.json");
        std::fs::write(&p, body).unwrap();
        (d, p)
    }

    const SECRET_URL_PATH: &str = "/services/T000/B000/SECRETTOKEN";

    fn assert_no_url(err: &str) {
        for needle in ["127.0.0.1", "SECRETTOKEN", "/services", "http://"] {
            assert!(!err.contains(needle), "leaked {needle}: {err}");
        }
    }

    #[test]
    fn a_plain_webhook_is_moved_then_used() {
        let (_d, p) = config(r#"{"bundle_webhooks":{"moved-b":"https://hooks/moved"}}"#);
        assert_eq!(
            load_webhook_url(&p, Some("moved-b")).unwrap(),
            "https://hooks/moved"
        );
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(!text.contains("https://hooks/moved"), "{text}");
    }

    #[test]
    fn a_refused_connection_error_never_contains_the_webhook_url() {
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let url = format!("http://127.0.0.1:{port}{SECRET_URL_PATH}");
        let err = post_message(&url, "hi", None).unwrap_err();
        assert_no_url(&err);
        assert!(!err.starts_with("HTTP Error "), "{err}");
    }

    #[test]
    fn a_timeout_error_says_timeout_and_never_contains_the_webhook_url() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}{SECRET_URL_PATH}", l.local_addr().unwrap());
        let err = post_message_bounded(&url, "hi", None, std::time::Duration::from_millis(300))
            .unwrap_err();
        assert_eq!(err, "timeout");
        assert_no_url(&err);
        drop(l);
    }

    #[test]
    fn bundle_override_then_fallback() {
        let (_d, p) = config(r#"{"webhook_url":"D","bundle_webhooks":{"a/b":"X","blank":""}}"#);
        assert_eq!(load_webhook_url(&p, Some("a/b")).unwrap(), "X");
        assert_eq!(load_webhook_url(&p, Some("blank")).unwrap(), "D");
        assert_eq!(load_webhook_url(&p, Some("none")).unwrap(), "D");
        assert_eq!(load_webhook_url(&p, None).unwrap(), "D");
    }

    #[test]
    fn malformed_references_are_an_error_not_a_url() {
        let (_d, p) = config(r#"{"webhook_url":"keychain:not-a-valid-ref"}"#);
        assert!(load_webhook_url(&p, None)
            .unwrap_err()
            .contains("malformed"));
    }

    #[test]
    fn substitutes_nested_strings() {
        let v = json!([{"text": {"text": "alert: {{message}}"}, "n": 1}]);
        assert_eq!(
            substitute_message(&v, "boom"),
            json!([{"text": {"text": "alert: boom"}, "n": 1}])
        );
    }

    #[test]
    fn truthiness_matches_python() {
        for falsy in [
            json!(null),
            json!(false),
            json!(0),
            json!(""),
            json!([]),
            json!({}),
        ] {
            assert!(!is_truthy(&falsy), "{falsy}");
        }
        assert!(is_truthy(&json!([1])));
    }
}
