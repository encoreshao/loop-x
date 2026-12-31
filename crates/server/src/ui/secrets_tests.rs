//! The forms that take a token, a webhook or a client secret, against real config files:
//! the secret goes to the store, the file gets a reference, and no page shows it.

use crate::ui::routes::UiRequest;
use crate::ui::state::UiState;
use axum::http::Method;
use loopx_core::keychain::{MemoryStore, SecretError, SecretStore, SERVICE_CONFIG};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

const SECRET: &str = "glpat-secret-9f3k";

struct FailingStore;

impl SecretStore for FailingStore {
    fn service(&self) -> String {
        SERVICE_CONFIG.into()
    }
    fn list(&self) -> Result<Vec<String>, SecretError> {
        Err(SecretError::Failed("locked".into()))
    }
    fn get(&self, _: &str) -> Result<Option<String>, SecretError> {
        Err(SecretError::Failed("locked".into()))
    }
    fn set(&self, _: &str, _: &str) -> Result<(), SecretError> {
        Err(SecretError::Failed("locked".into()))
    }
    fn delete(&self, _: &str) -> Result<(), SecretError> {
        Err(SecretError::Failed("locked".into()))
    }
}

struct Fx {
    _dir: tempfile::TempDir,
    state: UiState,
    store: Arc<dyn SecretStore>,
}

/// One default GitLab instance `main`, so a second one can be deleted.
fn fx() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let (home, loopx) = (dir.path().join("home"), dir.path().join("loopx"));
    for d in [home.join(".gitlab"), home.join(".slack"), loopx.clone()] {
        std::fs::create_dir_all(d).unwrap();
    }
    let store: Arc<dyn SecretStore> = Arc::new(MemoryStore::new(SERVICE_CONFIG));
    let mut state = UiState::explicit(dir.path(), &loopx, &home, dir.path(), "tok", None);
    state.voice_store = Some(store.clone());
    let f = Fx {
        _dir: dir,
        state,
        store,
    };
    std::fs::write(
        f.gitlab(),
        json!({"default": "main", "instances": {"main": {"url": "https://m.example"}}}).to_string(),
    )
    .unwrap();
    f
}

impl Fx {
    fn gitlab(&self) -> PathBuf {
        self.state.user_home.join(".gitlab/config.json")
    }
    fn slack(&self) -> PathBuf {
        self.state.user_home.join(".slack/config.json")
    }
    fn oauth(&self) -> PathBuf {
        self.state.home_dir.join("mail_oauth.json")
    }
    fn text(&self) -> String {
        [self.gitlab(), self.slack(), self.oauth()]
            .iter()
            .map(|p| std::fs::read_to_string(p).unwrap_or_default())
            .collect()
    }
    fn at(&self, path: PathBuf, pointer: &str) -> Value {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        v.pointer(pointer).cloned().unwrap_or(Value::Null)
    }
    fn stored(&self, account: &str) -> Option<String> {
        self.store.get(account).unwrap()
    }
    /// The `Location` of a form post.
    fn post(&self, path: &str, fields: &[(&str, &str)]) -> String {
        let mut body = "csrf_token=tok".to_string();
        for (k, v) in fields {
            body.push_str(&format!("&{k}={}", crate::ui::pyfmt::quote(v, "")));
        }
        let req = UiRequest::new(Method::POST, path).with_body(body.as_str());
        let r = self.state.registry.dispatch(&self.state, &req).unwrap();
        r.header("Location")
            .unwrap_or_else(|| panic!("{path}: {}", r.status))
            .to_string()
    }
    fn page(&self, path: &str) -> String {
        let r = self
            .state
            .registry
            .dispatch(&self.state, &UiRequest::get(path))
            .unwrap();
        assert_eq!(r.status, 200, "{path}");
        r.body_text()
    }
    fn save_all(&self, secret: &str) -> Vec<String> {
        FORMS
            .iter()
            .map(|(path, fields, name, _, _)| self.post(path, &with(fields, name, secret)))
            .collect()
    }
}

fn with<'a>(
    fields: &[(&'a str, &'a str)],
    name: &'a str,
    secret: &'a str,
) -> Vec<(&'a str, &'a str)> {
    let mut all = fields.to_vec();
    if !name.is_empty() {
        all.push((name, secret));
    }
    all
}

type FormCase = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static str,
    &'static str,
    &'static str,
);

/// Path, other fields, the secret's field, its account, and where the reference is.
const FORMS: &[FormCase] = &[
    (
        "/settings/gitlab/instances",
        &[("alias", "work"), ("url", "https://w.example")],
        "token",
        "gitlab/instances/work/token",
        "/instances/work/token",
    ),
    (
        "/settings/access-bundles",
        &[("name", "b"), ("instance", "main")],
        "token",
        "gitlab/bundles/b/token",
        "/bundles/b/token",
    ),
    (
        "/settings/access-bundles",
        &[("name", "b"), ("instance", "main")],
        "webhook_url",
        "slack/bundle_webhooks/b",
        "/bundle_webhooks/b",
    ),
    (
        "/notifications/webhook",
        &[],
        "webhook_url",
        "slack/webhook_url",
        "/webhook_url",
    ),
    (
        "/inbox/oauth-client",
        &[("provider", "google"), ("client_id", "cid")],
        "client_secret",
        "oauth-client/google/client_secret",
        "/google/client_secret",
    ),
];

fn file_of(f: &Fx, account: &str) -> PathBuf {
    match account.split('/').next().unwrap() {
        "gitlab" => f.gitlab(),
        "slack" => f.slack(),
        _ => f.oauth(),
    }
}

const PAGES: &[&str] = &[
    "/projects?view=setup",
    "/connectors",
    "/connectors?view=add&gitlab=instance&name=work",
    "/connectors?view=add&gitlab=bundle&name=b",
    "/settings?tab=notifications",
    "/loops/inbox-triage-loop?view=setup&tab=gmail",
];

#[test]
fn saving_stores_the_secret_and_writes_a_reference() {
    let f = fx();
    for loc in f.save_all(SECRET) {
        assert!(loc.contains("ok=1"), "{loc}");
        assert!(!loc.contains(SECRET), "{loc}");
    }
    for (_, _, _, account, pointer) in FORMS {
        assert_eq!(f.stored(account).as_deref(), Some(SECRET), "{account}");
        let reference = format!("keychain:{SERVICE_CONFIG}/{account}");
        assert_eq!(f.at(file_of(&f, account), pointer), json!(reference));
    }
    assert!(!f.text().contains(SECRET));
}

#[test]
fn a_blank_field_keeps_the_current_secret() {
    let f = fx();
    f.save_all(SECRET);
    let before = f.text();
    for (path, fields, name, account, _) in FORMS.iter().filter(|c| c.0 != "/notifications/webhook")
    {
        let loc = f.post(path, &with(fields, name, "  "));
        assert!(loc.contains("ok=1"), "{loc}");
        assert_eq!(f.stored(account).as_deref(), Some(SECRET));
    }
    assert!(f
        .post("/notifications/webhook", &[("webhook_url", " ")])
        .contains("ok=0"));
    assert_eq!(f.text(), before);
}

#[test]
fn a_failing_store_saves_nothing() {
    let mut f = fx();
    f.save_all("the first secret");
    f.state.voice_store = Some(Arc::new(FailingStore));
    let before = f.text();
    for loc in f.save_all(SECRET) {
        assert!(loc.contains("ok=0") && !loc.contains(SECRET), "{loc}");
        assert!(loc.contains("locked"), "says why: {loc}");
    }
    assert_eq!(f.text(), before);
}

#[test]
fn deleting_removes_the_entry_and_the_stored_secret() {
    let f = fx();
    f.save_all(SECRET);
    assert!(f
        .post("/settings/gitlab/instances/work/delete", &[])
        .contains("ok=1"));
    assert_eq!(f.stored("gitlab/instances/work/token"), None);
    assert!(f
        .post("/settings/access-bundles/b/clear-webhook", &[])
        .contains("ok=1"));
    assert_eq!(f.stored("slack/bundle_webhooks/b"), None);
    assert_eq!(f.stored("gitlab/bundles/b/token").as_deref(), Some(SECRET));
    f.save_all(SECRET);
    assert!(f
        .post("/settings/access-bundles/b/delete", &[])
        .contains("ok=1"));
    assert_eq!(
        (
            f.stored("slack/bundle_webhooks/b"),
            f.stored("gitlab/bundles/b/token")
        ),
        (None, None)
    );
    assert_eq!(f.at(f.gitlab(), "/bundles/b"), Value::Null);
    assert_eq!(f.at(f.slack(), "/bundle_webhooks/b"), Value::Null);
}

#[test]
fn a_keychain_that_cannot_delete_is_reported_and_the_entry_is_gone() {
    let mut f = fx();
    f.save_all(SECRET);
    f.state.voice_store = Some(Arc::new(FailingStore));
    let loc = f.post("/settings/gitlab/instances/work/delete", &[]);
    assert!(
        loc.contains("ok=0") && loc.contains("Deleted%20instance%20work") && loc.contains("locked"),
        "{loc}"
    );
    assert_eq!(f.at(f.gitlab(), "/instances/work"), Value::Null);
}

#[test]
fn pages_never_contain_a_secret_or_its_last_four() {
    let f = fx();
    f.save_all(SECRET);
    f.post(
        "/settings/voice",
        &[
            ("engine", "openai"),
            ("model", "small"),
            ("openai_api_key", SECRET),
        ],
    );
    for page in PAGES
        .iter()
        .chain(&["/settings/voice/status", "/settings?tab=ai-cli"])
    {
        assert!(!f.page(page).contains("9f3k"), "{page}");
    }
    assert!(f
        .page("/settings?tab=notifications")
        .contains("In Keychain"));
    assert!(f
        .page("/connectors?view=add&gitlab=instance&name=work")
        .contains("In Keychain"));
}

#[test]
fn a_missing_keychain_item_asks_for_the_secret_again() {
    let f = fx();
    f.save_all(SECRET);
    for (_, _, _, account, _) in FORMS {
        f.store.delete(account).unwrap();
    }
    // The first two show no secret of their own.
    for page in &PAGES[2..] {
        assert!(f.page(page).contains("Enter it again"), "{page}");
    }
}

#[test]
fn a_file_that_is_not_json_is_left_alone() {
    let f = fx();
    for p in [f.gitlab(), f.slack(), f.oauth()] {
        std::fs::write(p, "{broken").unwrap();
    }
    for loc in f.save_all(SECRET) {
        assert!(loc.contains("ok=0"), "{loc}");
    }
    assert_eq!(f.text(), "{broken{broken{broken");
}

/// `work` was copied by hand to `twin`, reference included.
fn with_a_copy() -> Fx {
    let f = fx();
    f.save_all(SECRET);
    let mut v = f.at(f.gitlab(), "");
    v["instances"]["twin"] = v["instances"]["work"].clone();
    std::fs::write(f.gitlab(), v.to_string()).unwrap();
    f
}

#[test]
fn deleting_an_entry_keeps_a_secret_another_entry_uses() {
    let f = with_a_copy();
    assert!(f
        .post("/settings/gitlab/instances/work/delete", &[])
        .contains("ok=1"));
    assert_eq!(
        f.stored("gitlab/instances/work/token").as_deref(),
        Some(SECRET)
    );
    assert!(f
        .post("/settings/gitlab/instances/twin/delete", &[])
        .contains("ok=1"));
    assert_eq!(
        f.stored("gitlab/instances/work/token"),
        None,
        "the last one takes it along"
    );
}

#[test]
fn saving_an_entry_never_changes_a_secret_another_entry_uses() {
    let f = with_a_copy();
    let form = [
        ("alias", "work"),
        ("url", "https://w.example"),
        ("token", "glpat-new"),
    ];
    assert!(f.post("/settings/gitlab/instances", &form).contains("ok=1"));
    let token = |name: &str| {
        let value = f.at(f.gitlab(), &format!("/instances/{name}/token"));
        let account = value
            .as_str()
            .unwrap()
            .rsplit_once("config/")
            .unwrap()
            .1
            .to_string();
        f.stored(&account).unwrap()
    };
    assert_eq!(
        (token("work").as_str(), token("twin").as_str()),
        ("glpat-new", SECRET)
    );
}
