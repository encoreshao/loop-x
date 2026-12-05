//! Signed webhooks from any service (`POST /api/hooks/<name>`). A delivery whose
//! HMAC-SHA256 signature matches the hook's secret becomes a `webhook.received`
//! event in LoopX's event log, so any loop can react to it with
//! `trigger: {type: event, on: webhook.received, where: {hook: <name>}}`. The
//! payload is whatever the sender posted: loops must treat it as untrusted.
//!
//! Hooks live in `<home>/webhooks.json`, their secrets in the Keychain, and per
//! hook `<home>/webhooks/<name>-seen.json` (delivery ids, for de-duplication) and
//! `<home>/webhooks/<name>-deliveries.jsonl` (the last outcomes, never bodies).

use crate::keychain::SecretStore;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub const SECRET_SERVICE: &str = "loop-engineering.webhooks";
pub const PATH_PREFIX: &str = "/api/hooks/";
pub const EVENT_TYPE: &str = "webhook.received";
pub const MAX_BODY_BYTES: usize = 256 * 1024;
const MAX_PAYLOAD_BYTES: usize = 16 * 1024;
const DELIVERIES_KEPT: usize = 100;
const SEEN_CAP: usize = 1000;
pub const DEFAULT_SIGNATURE_HEADER: &str = "x-hub-signature-256";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hook {
    pub name: String,
    pub signature_header: String,
    pub delivery_header: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    UnknownHook,
    TooLarge,
    BadSignature,
    Duplicate,
    Accepted,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::UnknownHook => "unknown hook",
            Outcome::TooLarge => "too large",
            Outcome::BadSignature => "bad signature",
            Outcome::Duplicate => "duplicate",
            Outcome::Accepted => "accepted",
        }
    }
}

pub fn valid_name(name: &str) -> bool {
    (1..=40).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !name.starts_with('-')
}

fn valid_header(h: &str) -> bool {
    (1..=64).contains(&h.len()) && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

pub fn config_path(home: &Path) -> PathBuf {
    home.join("webhooks.json")
}

fn state_dir(home: &Path) -> PathBuf {
    home.join("webhooks")
}

fn read_config(home: &Path) -> Map<String, Value> {
    std::fs::read_to_string(config_path(home))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("hooks").and_then(Value::as_object).cloned())
        .unwrap_or_default()
}

fn write_config(home: &Path, hooks: Map<String, Value>) -> Result<(), String> {
    let text = crate::pyjson::to_string_pretty(&json!({ "hooks": hooks }));
    crate::settings_store::atomic_write(&config_path(home), format!("{text}\n").as_bytes(), None)
        .map_err(|e| format!("cannot write {}: {e}", config_path(home).display()))
}

pub fn list(home: &Path) -> Vec<Hook> {
    read_config(home)
        .into_iter()
        .filter_map(|(name, v)| {
            Some(Hook {
                signature_header: v
                    .get("signature_header")
                    .and_then(Value::as_str)
                    .filter(|h| valid_header(h))?
                    .to_ascii_lowercase(),
                delivery_header: v
                    .get("delivery_header")
                    .and_then(Value::as_str)
                    .filter(|h| valid_header(h))
                    .map(str::to_ascii_lowercase),
                name,
            })
        })
        .filter(|h| valid_name(&h.name))
        .collect()
}

pub fn find(home: &Path, name: &str) -> Option<Hook> {
    list(home).into_iter().find(|h| h.name == name)
}

/// Add (or replace) hook `name` with a fresh random secret, and return the secret.
pub fn add(
    home: &Path,
    secrets: &dyn SecretStore,
    name: &str,
    signature_header: &str,
    delivery_header: Option<&str>,
    now: &str,
) -> Result<String, String> {
    if !valid_name(name) {
        return Err(format!(
            "{name:?} is not a hook name: use 1-40 lowercase letters, digits and dashes"
        ));
    }
    for h in std::iter::once(signature_header).chain(delivery_header) {
        if !valid_header(h) {
            return Err(format!("{h:?} is not a header name"));
        }
    }
    let secret = crate::sha256::hex(&crate::sha256::random_bytes(24));
    secrets
        .set(name, &secret)
        .map_err(|e| format!("cannot save the secret: {e}"))?;
    let mut hooks = read_config(home);
    hooks.insert(
        name.to_string(),
        json!({
            "signature_header": signature_header.to_ascii_lowercase(),
            "delivery_header": delivery_header.map(str::to_ascii_lowercase),
            "created_at": now,
        }),
    );
    write_config(home, hooks)?;
    Ok(secret)
}

/// Remove hook `name`, its secret and its delivery records.
pub fn remove(home: &Path, secrets: &dyn SecretStore, name: &str) -> Result<(), String> {
    let mut hooks = read_config(home);
    if hooks.remove(name).is_none() {
        return Err(format!("no hook named {name:?}"));
    }
    write_config(home, hooks)?;
    let _ = secrets.delete(name);
    for p in [seen_path(home, name), deliveries_path(home, name)] {
        let _ = std::fs::remove_file(p);
    }
    Ok(())
}

fn seen_path(home: &Path, name: &str) -> PathBuf {
    state_dir(home).join(format!("{name}-seen.json"))
}

pub fn deliveries_path(home: &Path, name: &str) -> PathBuf {
    state_dir(home).join(format!("{name}-deliveries.jsonl"))
}

/// The hook's recorded deliveries, newest last.
pub fn deliveries(home: &Path, name: &str) -> Vec<Value> {
    std::fs::read_to_string(deliveries_path(home, name))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn record(home: &Path, name: &str, outcome: Outcome, delivery: &str, now: &str) {
    let path = deliveries_path(home, name);
    let _ = std::fs::create_dir_all(state_dir(home));
    let Ok(_lock) = crate::file_lock::FileLock::exclusive(&path.with_extension("lock")) else {
        return;
    };
    let mut lines: Vec<String> = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect();
    lines.push(json!({"at": now, "outcome": outcome.as_str(), "delivery": delivery}).to_string());
    let start = lines.len().saturating_sub(DELIVERIES_KEPT);
    let _ = crate::settings_store::atomic_write(
        &path,
        format!("{}\n", lines[start..].join("\n")).as_bytes(),
        Some(0o600),
    );
}

/// Whether `id` is new for this hook; records it when it is.
fn first_delivery(path: &Path, id: &str) -> bool {
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
    let Ok(_lock) = crate::file_lock::FileLock::exclusive(&path.with_extension("lock")) else {
        return true;
    };
    let mut seen: Vec<String> = std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if seen.iter().any(|s| s == id) {
        return false;
    }
    seen.push(id.to_string());
    let start = seen.len().saturating_sub(SEEN_CAP);
    if let Ok(bytes) = serde_json::to_vec(&seen[start..]) {
        let _ = crate::settings_store::atomic_write(path, &bytes, Some(0o600));
    }
    true
}

fn signature_ok(secret: &str, body: &[u8], header: &str) -> bool {
    let given = header.trim();
    let given = given
        .strip_prefix("sha256=")
        .unwrap_or(given)
        .to_ascii_lowercase();
    let expected = crate::sha256::hex(&crate::sha256::hmac_sha256(secret.as_bytes(), body));
    !secret.is_empty()
        && given.len() == expected.len()
        && given
            .bytes()
            .zip(expected.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

/// What reaches the event: the JSON body, or its text, cut to 16 KB.
fn payload_of(body: &[u8]) -> Value {
    match serde_json::from_slice::<Value>(body) {
        Ok(v) if v.to_string().len() <= MAX_PAYLOAD_BYTES => v,
        Ok(_) => json!({"truncated": true}),
        Err(_) => {
            let text = String::from_utf8_lossy(body);
            let cut: String = text.chars().take(MAX_PAYLOAD_BYTES).collect();
            json!({"text": cut, "truncated": cut.len() < text.len()})
        }
    }
}

/// Handle one delivery to hook `name`; `header` reads a request header by its
/// lowercase name.
pub fn handle(
    home: &Path,
    secrets: &dyn SecretStore,
    events_dir: Option<&Path>,
    name: &str,
    header: &dyn Fn(&str) -> Option<String>,
    body: &[u8],
    now: &str,
) -> Outcome {
    let Some(hook) = find(home, name) else {
        return Outcome::UnknownHook;
    };
    let delivery = hook
        .delivery_header
        .as_deref()
        .and_then(header)
        .filter(|d| !d.is_empty() && d.len() <= 200)
        .unwrap_or_else(|| crate::sha256::hex(&crate::sha256::sha256(body)));
    let outcome = if body.len() > MAX_BODY_BYTES {
        Outcome::TooLarge
    } else if !header(&hook.signature_header).is_some_and(|sig| {
        let secret = secrets.get(name).ok().flatten().unwrap_or_default();
        signature_ok(&secret, body, &sig)
    }) {
        Outcome::BadSignature
    } else if !first_delivery(&seen_path(home, name), &delivery) {
        Outcome::Duplicate
    } else {
        let emitted = crate::events::emit(
            EVENT_TYPE,
            "webhook",
            crate::events::EventFields {
                data: Some(
                    json!({"hook": name, "delivery": delivery, "payload": payload_of(body)}),
                ),
                ..Default::default()
            },
            events_dir,
        );
        if let Err(e) = emitted {
            eprintln!("webhook {name}: cannot record the delivery: {e}");
        }
        Outcome::Accepted
    };
    record(home, name, outcome, &delivery, now);
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keychain::MemoryStore;

    const NOW: &str = "2026-12-05T09:00:00+00:00";

    struct Fx {
        dir: tempfile::TempDir,
        secrets: MemoryStore,
    }

    impl Fx {
        fn new() -> Self {
            Self {
                dir: tempfile::tempdir().unwrap(),
                secrets: MemoryStore::new(SECRET_SERVICE),
            }
        }
        fn home(&self) -> PathBuf {
            self.dir.path().join("home")
        }
        fn events(&self) -> PathBuf {
            self.dir.path().join("events")
        }
        fn add(&self, name: &str, sig: &str, delivery: Option<&str>) -> String {
            add(&self.home(), &self.secrets, name, sig, delivery, NOW).unwrap()
        }
        fn deliver(&self, name: &str, headers: &[(&str, String)], body: &[u8]) -> Outcome {
            let header = |k: &str| {
                headers
                    .iter()
                    .find(|(h, _)| *h == k)
                    .map(|(_, v)| v.clone())
            };
            let events = self.events();
            handle(
                &self.home(),
                &self.secrets,
                Some(&events),
                name,
                &header,
                body,
                NOW,
            )
        }
        fn received(&self) -> Vec<Value> {
            crate::events::iter_events(Some(&self.events()), None, None)
                .into_iter()
                .filter(|e| e["event_type"] == EVENT_TYPE)
                .collect()
        }
    }

    fn sign(secret: &str, body: &[u8]) -> String {
        let mac = crate::sha256::hmac_sha256(secret.as_bytes(), body);
        format!("sha256={}", crate::sha256::hex(&mac))
    }

    #[test]
    fn a_signed_delivery_becomes_a_webhook_event_once() {
        let f = Fx::new();
        let secret = f.add("sentry", DEFAULT_SIGNATURE_HEADER, Some("X-Delivery"));
        let body = br#"{"issue": {"title": "<boom>"}}"#;
        let headers = [
            ("x-hub-signature-256", sign(&secret, body)),
            ("x-delivery", "d-1".to_string()),
        ];
        assert_eq!(f.deliver("sentry", &headers, body), Outcome::Accepted);
        assert_eq!(f.deliver("sentry", &headers, body), Outcome::Duplicate);
        let events = f.received();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["data"]["hook"], "sentry");
        assert_eq!(events[0]["data"]["delivery"], "d-1");
        assert_eq!(events[0]["data"]["payload"]["issue"]["title"], "<boom>");
        let log = deliveries(&f.home(), "sentry");
        let outcomes: Vec<&str> = log.iter().map(|d| d["outcome"].as_str().unwrap()).collect();
        assert_eq!(outcomes, ["accepted", "duplicate"]);
        let raw = std::fs::read_to_string(deliveries_path(&f.home(), "sentry")).unwrap();
        assert!(!raw.contains("boom"), "{raw}");
    }

    #[test]
    fn a_wrong_or_missing_signature_is_refused_and_emits_nothing() {
        let f = Fx::new();
        f.add("ci", DEFAULT_SIGNATURE_HEADER, None);
        let body = b"{}";
        assert_eq!(f.deliver("ci", &[], body), Outcome::BadSignature);
        let forged = [("x-hub-signature-256", sign("guess", body))];
        assert_eq!(f.deliver("ci", &forged, body), Outcome::BadSignature);
        assert!(f.received().is_empty());
        assert_eq!(deliveries(&f.home(), "ci").len(), 2);
    }

    #[test]
    fn an_unknown_hook_or_an_oversized_body_is_refused() {
        let f = Fx::new();
        let secret = f.add("ci", DEFAULT_SIGNATURE_HEADER, None);
        assert_eq!(f.deliver("nope", &[], b"{}"), Outcome::UnknownHook);
        let big = vec![b'x'; MAX_BODY_BYTES + 1];
        let headers = [("x-hub-signature-256", sign(&secret, &big))];
        assert_eq!(f.deliver("ci", &headers, &big), Outcome::TooLarge);
        assert!(f.received().is_empty());
    }

    #[test]
    fn without_a_delivery_header_the_same_body_is_a_duplicate() {
        let f = Fx::new();
        let secret = f.add("form", "X-Signature", None);
        let body = b"plain text, not json";
        let headers = [("x-signature", sign(&secret, body))];
        assert_eq!(f.deliver("form", &headers, body), Outcome::Accepted);
        assert_eq!(f.deliver("form", &headers, body), Outcome::Duplicate);
        assert_eq!(
            f.received()[0]["data"]["payload"]["text"],
            "plain text, not json"
        );
    }

    #[test]
    fn a_large_json_payload_is_replaced_by_a_marker() {
        let f = Fx::new();
        let secret = f.add("ci", DEFAULT_SIGNATURE_HEADER, None);
        let body = json!({"blob": "y".repeat(MAX_PAYLOAD_BYTES)}).to_string();
        let headers = [("x-hub-signature-256", sign(&secret, body.as_bytes()))];
        assert_eq!(
            f.deliver("ci", &headers, body.as_bytes()),
            Outcome::Accepted
        );
        assert_eq!(
            f.received()[0]["data"]["payload"],
            json!({"truncated": true})
        );
    }

    #[test]
    fn names_and_headers_are_checked_and_remove_forgets_everything() {
        let f = Fx::new();
        let home = f.home();
        assert!(add(
            &home,
            &f.secrets,
            "Bad Name",
            DEFAULT_SIGNATURE_HEADER,
            None,
            NOW
        )
        .is_err());
        assert!(add(&home, &f.secrets, "ok", "x:y", None, NOW).is_err());
        let secret = f.add("ok", DEFAULT_SIGNATURE_HEADER, None);
        assert_eq!(
            f.secrets.get("ok").unwrap().as_deref(),
            Some(secret.as_str())
        );
        assert_eq!(list(&home).len(), 1);
        f.deliver("ok", &[], b"{}");
        remove(&home, &f.secrets, "ok").unwrap();
        assert!(list(&home).is_empty());
        assert_eq!(f.secrets.get("ok").unwrap(), None);
        assert!(deliveries(&home, "ok").is_empty());
        assert!(remove(&home, &f.secrets, "ok").is_err());
    }

    #[test]
    fn the_deliveries_log_keeps_only_the_newest() {
        let f = Fx::new();
        f.add("ci", DEFAULT_SIGNATURE_HEADER, None);
        for _ in 0..DELIVERIES_KEPT + 5 {
            f.deliver("ci", &[], b"{}");
        }
        assert_eq!(deliveries(&f.home(), "ci").len(), DELIVERIES_KEPT);
    }

    #[test]
    fn an_event_loop_can_subscribe_to_one_hook() {
        let sub = crate::event_triggers::Subscription {
            loop_name: "triage".into(),
            on: EVENT_TYPE.into(),
            filter: json!({"hook": "sentry"}).as_object().unwrap().clone(),
        };
        let event = |hook: &str| json!({"event_type": EVENT_TYPE, "data": {"hook": hook}});
        assert!(crate::event_triggers::matches(&sub, &event("sentry")));
        assert!(!crate::event_triggers::matches(&sub, &event("ci")));
    }
}
