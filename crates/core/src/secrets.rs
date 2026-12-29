//! The config files that name secrets: `~/.gitlab/config.json`, `~/.slack/config.json`
//! and `<home>/mail_oauth.json`. The secrets live in the secret store (the macOS
//! Keychain); the files keep `keychain:<service>/<account>` references.
//!
//! [`load`] is the only way to read one of these files for use. A secret found in plain
//! text (an older LoopX wrote it, or somebody pasted it in) is moved to the store first;
//! when that is not possible the value is refused, never used.

use crate::file_lock::{lock_path_for, FileLock};
use crate::keychain::{self, SecretStore, StoreOpener, SERVICE_CONFIG};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Gitlab,
    Slack,
    /// The Google and LinkedIn OAuth clients (`mail_oauth.json`).
    OauthClients,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Gitlab => "gitlab",
            Kind::Slack => "slack",
            Kind::OauthClients => "oauth",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// A plaintext secret that would be (dry run) or was moved.
    Plain,
    /// Already a `keychain:` reference.
    Reference,
    /// Empty or not a string: nothing to move.
    Empty,
}

/// One secret-bearing field. Never carries the secret itself.
#[derive(Debug, Clone)]
pub struct Item {
    pub kind: Kind,
    /// JSON path, e.g. `["instances", "work", "token"]`.
    pub path: Vec<String>,
    pub account: String,
    pub reference: String,
    pub status: Status,
}

impl Item {
    pub fn display_path(&self) -> String {
        self.path.join(".")
    }
}

struct Field {
    path: Vec<String>,
    account: String,
}

/// The account of a GitLab instance's token.
pub fn instance_account(name: &str) -> String {
    format!("gitlab/instances/{name}/token")
}

/// The account of a GitLab access bundle's token.
pub fn bundle_account(name: &str) -> String {
    format!("gitlab/bundles/{name}/token")
}

/// The account of the default Slack webhook.
pub const SLACK_WEBHOOK_ACCOUNT: &str = "slack/webhook_url";

/// The account of an access bundle's Slack webhook.
pub fn bundle_webhook_account(name: &str) -> String {
    format!("slack/bundle_webhooks/{name}")
}

/// The account of an OAuth client's secret.
pub fn oauth_client_account(provider: &str) -> String {
    format!("oauth-client/{provider}/client_secret")
}

fn fields(kind: Kind, config: &Value) -> Vec<Field> {
    let mut out = Vec::new();
    let mut names = |section: &str, leaf: Option<&str>, account_root: &str| {
        if let Some(obj) = config.get(section).and_then(Value::as_object) {
            for name in obj.keys() {
                let mut path = vec![section.to_string(), name.clone()];
                let mut account = format!("{account_root}/{name}");
                if let Some(leaf) = leaf {
                    path.push(leaf.to_string());
                    account = format!("{account}/{leaf}");
                }
                out.push(Field { path, account });
            }
        }
    };
    match kind {
        Kind::Gitlab => {
            names("instances", Some("token"), "gitlab/instances");
            names("bundles", Some("token"), "gitlab/bundles");
        }
        Kind::Slack => {
            names("bundle_webhooks", None, "slack/bundle_webhooks");
        }
        Kind::OauthClients => {
            for provider in ["google", "linkedin"] {
                if config
                    .pointer(&format!("/{provider}/client_secret"))
                    .is_some()
                {
                    out.push(Field {
                        path: vec![provider.into(), "client_secret".into()],
                        account: oauth_client_account(provider),
                    });
                }
            }
        }
    }
    if kind == Kind::Slack && config.get("webhook_url").is_some() {
        out.insert(
            0,
            Field {
                path: vec!["webhook_url".into()],
                account: SLACK_WEBHOOK_ACCOUNT.into(),
            },
        );
    }
    out
}

fn value_at<'a>(config: &'a Value, path: &[String]) -> Option<&'a Value> {
    path.iter().try_fold(config, |v, k| v.get(k))
}

fn set_at(config: &mut Value, path: &[String], new: Value) {
    let mut cur = config;
    for k in &path[..path.len() - 1] {
        cur = &mut cur[k.as_str()];
    }
    cur[path[path.len() - 1].as_str()] = new;
}

/// Whether any field of `config` holds the reference `value`.
pub fn uses(kind: Kind, config: &Value, value: &str) -> bool {
    fields(kind, config)
        .iter()
        .any(|f| value_at(config, &f.path).and_then(Value::as_str) == Some(value))
}

/// The account to store the secret of the field at `path` under: the one it uses now,
/// else `standard`. Never one another field refers to, as after a block was copied or
/// renamed by hand: writing there would change that field's secret too.
pub fn account_for(kind: Kind, config: &Value, path: &[&str], standard: &str) -> String {
    let (mut own, mut others) = (None, Vec::new());
    for f in fields(kind, config) {
        let value = value_at(config, &f.path).and_then(Value::as_str);
        if let Some((service, account)) = value.and_then(keychain::parse_ref) {
            if f.path != path {
                others.push(account);
            } else if service == SERVICE_CONFIG {
                own = Some(account);
            }
        }
    }
    let numbered = (2..).map(|n| format!("{standard}-{n}"));
    own.map(str::to_string)
        .into_iter()
        .chain([standard.to_string()])
        .chain(numbered)
        .find(|a| !others.contains(&a.as_str()))
        .expect("the numbers do not end")
}

/// What a migration of `config` would touch, without values.
pub fn plan(kind: Kind, config: &Value) -> Vec<Item> {
    fields(kind, config)
        .into_iter()
        .map(|f| {
            let value = value_at(config, &f.path).and_then(Value::as_str);
            let status = match value {
                Some(s) if keychain::is_ref(s) => Status::Reference,
                Some(s) if !s.is_empty() => Status::Plain,
                _ => Status::Empty,
            };
            let path: Vec<&str> = f.path.iter().map(String::as_str).collect();
            let account = match value.and_then(keychain::parse_ref) {
                Some((_, account)) => account.to_string(),
                None => account_for(kind, config, &path, &f.account),
            };
            Item {
                kind,
                reference: match value {
                    Some(s) if status == Status::Reference => s.to_string(),
                    _ => keychain::format_ref(SERVICE_CONFIG, &account),
                },
                account,
                path: f.path,
                status,
            }
        })
        .collect()
}

/// Where `path` really is: a linked config is changed at its target, so no plain
/// text stays behind there and the link survives.
fn real_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Replaces `path` atomically with `config`, readable by the user only.
fn write_config(path: &Path, config: &Value) -> Result<(), String> {
    crate::settings_store::atomic_write_json(config, path)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn lock(path: &Path) -> Result<FileLock, String> {
    FileLock::exclusive(&lock_path_for(path)).map_err(|e| format!("{}: {e}", path.display()))
}

fn parse(path: &Path, text: &str) -> Result<Value, String> {
    match serde_json::from_str(text) {
        Ok(v @ Value::Object(_)) => Ok(v),
        Ok(_) => Err(format!("{}: not a JSON object", path.display())),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Stores `secret` and reads it back; returns the reference to keep in the config.
pub fn put(store: &dyn SecretStore, account: &str, secret: &str) -> Result<String, String> {
    store.set(account, secret).map_err(|e| e.to_string())?;
    if store.get(account).map_err(|e| e.to_string())?.as_deref() != Some(secret) {
        return Err("the secret store did not return what was just written".into());
    }
    Ok(keychain::format_ref(SERVICE_CONFIG, account))
}

/// Deletes the secret `value` refers to; any other text is left alone.
pub fn forget(store: &dyn SecretStore, value: &str) -> Result<(), String> {
    match keychain::parse_ref(value) {
        Some((SERVICE_CONFIG, account)) => store.delete(account).map_err(|e| e.to_string()),
        _ => Ok(()),
    }
}

/// Changes a config file under its lock: `f` gets the current object (`{}` when the
/// file is missing). Nothing is written when `f` fails or the file is not valid JSON.
/// Never give it a value from [`load`], which may hold refusals.
pub fn update_file<T>(
    path: &Path,
    f: impl FnOnce(&mut Value) -> Result<T, String>,
) -> Result<T, String> {
    update_file_with(path, may_move(path), f)
}

fn update_file_with<T>(
    path: &Path,
    allowed: bool,
    f: impl FnOnce(&mut Value) -> Result<T, String>,
) -> Result<T, String> {
    if !allowed {
        return Err(format!(
            "{}: a development build may not change this file",
            path.display()
        ));
    }
    let path = real_path(path);
    let _lock = lock(&path)?;
    let mut config = match std::fs::read_to_string(&path) {
        Ok(text) if text.trim().is_empty() => Value::Object(Default::default()),
        Ok(text) => parse(&path, &text)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Object(Default::default()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let out = f(&mut config)?;
    write_config(&path, &config)?;
    Ok(out)
}

/// The config at `path` for use, `None` when it is missing or not a JSON object. No
/// plain secret is ever in it: one is moved to the secret store, and one that cannot be
/// moved is replaced by a refusal that [`keychain::resolve_value`] turns into an error.
pub fn load(kind: Kind, path: &Path) -> Option<Value> {
    let service = keychain::service_for_file(SERVICE_CONFIG, path);
    load_as(&service, kind, path, &keychain::open_store, may_move(path))
}

/// Loads each file once, so its plain secrets move now rather than at first use.
/// Returns why one could not, never a value.
pub fn move_all(files: &[(Kind, PathBuf)]) -> Vec<String> {
    let mut failed = Vec::new();
    for (kind, path) in files {
        let Some(config) = load(*kind, path) else {
            continue;
        };
        for item in plan(*kind, &config) {
            let value = value_at(&config, &item.path).and_then(Value::as_str);
            if let Some(why) = value.and_then(|v| v.strip_prefix(keychain::REFUSED_PREFIX)) {
                failed.push(why.to_string());
            }
        }
    }
    failed
}

/// Whether this process may move secrets out of `path`; see [`keychain::may_rewrite`].
pub fn may_move(path: &Path) -> bool {
    let home = crate::launchd::passwd_home();
    keychain::may_rewrite(path, home.as_deref(), keychain::sandboxed_process())
}

/// [`load`] with the store and the permission to rewrite the file given.
pub fn load_with(kind: Kind, path: &Path, open: &StoreOpener, may_rewrite: bool) -> Option<Value> {
    load_as(SERVICE_CONFIG, kind, path, open, may_rewrite)
}

fn load_as(
    service: &str,
    kind: Kind,
    path: &Path,
    open: &StoreOpener,
    may_rewrite: bool,
) -> Option<Value> {
    let read = || parse(path, &std::fs::read_to_string(path).ok()?).ok();
    let config = read()?;
    let has_plain = |c: &Value| plan(kind, c).iter().any(|i| i.status == Status::Plain);
    if !has_plain(&config) {
        return Some(config);
    }
    let moved = if may_rewrite {
        open(service)
            .map_err(|e| e.to_string())
            .and_then(|store| migrate_as(service, kind, path, store.as_ref(), false))
            .map(|_| ())
    } else {
        Err("LoopX may not change this file from here".to_string())
    };
    // Read again: another process may have changed or moved it meanwhile.
    let mut config = read()?;
    let reason = moved.err().unwrap_or_else(|| "it changed meanwhile".into());
    for item in plan(kind, &config) {
        if item.status == Status::Plain {
            let refusal = format!(
                "{}{}: {} is plain text and could not be moved to the Keychain ({reason})",
                keychain::REFUSED_PREFIX,
                path.display(),
                item.display_path()
            );
            set_at(&mut config, &item.path, Value::String(refusal));
        }
    }
    Some(config)
}

#[derive(Debug)]
pub struct Outcome {
    pub items: Vec<Item>,
    pub applied: bool,
}

/// Move one config file's plain secrets. With `dry_run` nothing is written anywhere.
/// Otherwise, under the file's lock: store each secret and read it back, then replace
/// the file atomically. No copy of the old file is kept. Idempotent: references and
/// empty fields are left alone.
pub fn migrate_file(
    kind: Kind,
    path: &Path,
    store: &dyn SecretStore,
    dry_run: bool,
) -> Result<Outcome, String> {
    migrate_as(SERVICE_CONFIG, kind, path, store, dry_run)
}

fn migrate_as(
    service: &str,
    kind: Kind,
    path: &Path,
    store: &dyn SecretStore,
    dry_run: bool,
) -> Result<Outcome, String> {
    let path = real_path(path);
    let _lock = if dry_run { None } else { Some(lock(&path)?) };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut config = parse(&path, &text)?;
    let items = plan(kind, &config);
    let todo: Vec<&Item> = items.iter().filter(|i| i.status == Status::Plain).collect();
    let applied = !dry_run && !todo.is_empty();
    if applied {
        for item in todo {
            let secret = value_at(&config, &item.path)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            put(store, &item.account, &secret)
                .map_err(|e| format!("{}: {e}", item.display_path()))?;
            let reference = keychain::format_ref(service, &item.account);
            set_at(&mut config, &item.path, Value::String(reference));
        }
        write_config(&path, &config)?;
    }
    Ok(Outcome { items, applied })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keychain::{MemoryStore, SecretError};
    use serde_json::json;
    use std::sync::Arc;

    fn write(dir: &Path, name: &str, v: &Value) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, serde_json::to_string_pretty(v).unwrap()).unwrap();
        p
    }

    #[test]
    fn gitlab_tokens_move_and_leave_references() {
        let d = tempfile::tempdir().unwrap();
        let p = write(
            d.path(),
            "g.json",
            &json!({"default":"work","instances":{"work":{"url":"https://gl","token":"glpat-AAA"}},
                    "bundles":{"ops":{"instance":"work","token":"glpat-BBB"}},"projects":{"a":{"id":"1"}}}),
        );
        let store = MemoryStore::new("svc");
        let out = migrate_file(Kind::Gitlab, &p, &store, false).unwrap();
        assert!(out.applied);
        let after = std::fs::read_to_string(&p).unwrap();
        assert!(!after.contains("glpat-"), "{after}");
        assert!(after.contains("keychain:loop-engineering.config/gitlab/instances/work/token"));
        assert_eq!(
            store.get("gitlab/bundles/ops/token").unwrap().unwrap(),
            "glpat-BBB"
        );
        assert!(texts(d.path()).iter().all(|t| !t.contains("glpat-")));
        let v: Value = serde_json::from_str(&after).unwrap();
        assert_eq!(v["instances"]["work"]["url"], "https://gl");
        assert_eq!(v["projects"]["a"]["id"], "1");
    }

    #[cfg(unix)]
    #[test]
    fn the_rewritten_file_is_0600() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let p = write(
            d.path(),
            "s.json",
            &json!({"webhook_url":"https://hooks/x"}),
        );
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
        let out = migrate_file(Kind::Slack, &p, &MemoryStore::new("s"), false).unwrap();
        assert!(out.applied);
        assert_eq!(
            std::fs::metadata(p).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn migration_is_idempotent_and_dry_run_writes_nothing() {
        let d = tempfile::tempdir().unwrap();
        let p = write(
            d.path(),
            "s.json",
            &json!({"webhook_url":"https://hooks/default","bundle_webhooks":{"a/b":"https://hooks/b","e":""}}),
        );
        let store = MemoryStore::new("s");
        let before = std::fs::read_to_string(&p).unwrap();
        let dry = migrate_file(Kind::Slack, &p, &store, true).unwrap();
        assert!(!dry.applied);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), before);
        assert!(store.list().unwrap().is_empty());
        assert_eq!(
            dry.items
                .iter()
                .filter(|i| i.status == Status::Plain)
                .count(),
            2
        );
        migrate_file(Kind::Slack, &p, &store, false).unwrap();
        let once = std::fs::read_to_string(&p).unwrap();
        let again = migrate_file(Kind::Slack, &p, &store, false).unwrap();
        assert!(!again.applied);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), once);
        assert_eq!(
            store.get("slack/bundle_webhooks/a/b").unwrap().unwrap(),
            "https://hooks/b"
        );
        assert!(once.contains(r#""e": """#));
    }

    #[test]
    fn a_store_that_loses_the_value_leaves_the_config_untouched() {
        struct Lossy;
        impl SecretStore for Lossy {
            fn service(&self) -> String {
                "x".into()
            }
            fn get(&self, _: &str) -> Result<Option<String>, keychain::SecretError> {
                Ok(None)
            }
            fn set(&self, _: &str, _: &str) -> Result<(), keychain::SecretError> {
                Ok(())
            }
            fn delete(&self, _: &str) -> Result<(), keychain::SecretError> {
                Ok(())
            }
            fn list(&self) -> Result<Vec<String>, keychain::SecretError> {
                Ok(vec![])
            }
        }
        let d = tempfile::tempdir().unwrap();
        let p = write(
            d.path(),
            "s.json",
            &json!({"webhook_url":"https://hooks/x"}),
        );
        let before = std::fs::read_to_string(&p).unwrap();
        assert!(migrate_file(Kind::Slack, &p, &Lossy, false).is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), before);
    }

    const PLAIN: &str =
        r#"{"default":"work","instances":{"work":{"url":"https://gl","token":"glpat-AAA"}}}"#;
    const REF: &str = "keychain:loop-engineering.config/gitlab/instances/work/token";

    /// The text of every file in `dir`.
    fn texts(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
            .collect()
    }

    struct Shared(Arc<MemoryStore>);
    impl SecretStore for Shared {
        fn service(&self) -> String {
            self.0.service()
        }
        fn get(&self, a: &str) -> Result<Option<String>, SecretError> {
            self.0.get(a)
        }
        fn set(&self, a: &str, s: &str) -> Result<(), SecretError> {
            self.0.set(a, s)
        }
        fn delete(&self, a: &str) -> Result<(), SecretError> {
            self.0.delete(a)
        }
        fn list(&self) -> Result<Vec<String>, SecretError> {
            self.0.list()
        }
    }

    fn opener(
        store: &Arc<MemoryStore>,
    ) -> impl Fn(&str) -> Result<Box<dyn SecretStore>, SecretError> + '_ {
        move |_| Ok(Box::new(Shared(store.clone())) as Box<dyn SecretStore>)
    }

    fn token(v: &Value) -> &str {
        v["instances"]["work"]["token"].as_str().unwrap()
    }

    #[test]
    fn loading_moves_plain_text_and_leaves_no_copy() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("g.json");
        std::fs::write(&p, PLAIN).unwrap();
        let store = Arc::new(MemoryStore::new("m"));
        let v = load_with(Kind::Gitlab, &p, &opener(&store), true).unwrap();
        assert_eq!(token(&v), REF);
        assert_eq!(
            store.get("gitlab/instances/work/token").unwrap().unwrap(),
            "glpat-AAA"
        );
        assert!(texts(d.path()).iter().all(|t| !t.contains("glpat-")));
        assert!(std::fs::read_to_string(&p).unwrap().contains(REF));
    }

    #[test]
    fn a_failing_store_leaves_the_file_and_refuses_the_value() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("g.json");
        std::fs::write(&p, PLAIN).unwrap();
        let locked = |_: &str| Err(SecretError::Unavailable("is it locked?".into()));
        let v = load_with(Kind::Gitlab, &p, &locked, true).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), PLAIN);
        let e = keychain::resolve_value(token(&v)).unwrap_err().to_string();
        assert!(
            e.contains("g.json")
                && e.contains("instances.work.token")
                && e.contains("is it locked?")
                && !e.contains("glpat-"),
            "{e}"
        );
        // The next load tries again.
        let store = Arc::new(MemoryStore::new("m"));
        let again = load_with(Kind::Gitlab, &p, &opener(&store), true).unwrap();
        assert_eq!(token(&again), REF);
    }

    #[test]
    fn a_file_that_may_not_be_rewritten_is_refused_unchanged() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("g.json");
        std::fs::write(&p, PLAIN).unwrap();
        let store = Arc::new(MemoryStore::new("m"));
        let v = load_with(Kind::Gitlab, &p, &opener(&store), false).unwrap();
        assert!(token(&v).starts_with(keychain::REFUSED_PREFIX));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), PLAIN);
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn a_missing_or_broken_file_loads_as_nothing() {
        let d = tempfile::tempdir().unwrap();
        let store = Arc::new(MemoryStore::new("m"));
        let p = d.path().join("g.json");
        assert!(load_with(Kind::Gitlab, &p, &opener(&store), true).is_none());
        std::fs::write(&p, "{ not json").unwrap();
        assert!(load_with(Kind::Gitlab, &p, &opener(&store), true).is_none());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{ not json");
        assert!(update_file(&p, |_| Ok(())).is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{ not json");
    }

    #[test]
    fn a_save_during_a_move_loses_neither() {
        for _ in 0..20 {
            let d = tempfile::tempdir().unwrap();
            let p = d.path().join("g.json");
            std::fs::write(&p, PLAIN).unwrap();
            let store = Arc::new(MemoryStore::new("m"));
            let gate = std::sync::Barrier::new(2);
            std::thread::scope(|s| {
                s.spawn(|| {
                    gate.wait();
                    load_with(Kind::Gitlab, &p, &opener(&store), true).unwrap();
                });
                s.spawn(|| {
                    gate.wait();
                    update_file(&p, |v| {
                        v["projects"] = json!({"a": {"project_id": "1"}});
                        Ok(())
                    })
                    .unwrap();
                });
            });
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
            assert_eq!(token(&v), REF);
            assert_eq!(v["projects"]["a"]["project_id"], "1");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_config_is_cleaned_where_it_really_is() {
        let d = tempfile::tempdir().unwrap();
        let (dots, home) = (d.path().join("dotfiles"), d.path().join("home"));
        std::fs::create_dir_all(&dots).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(dots.join("g.json"), PLAIN).unwrap();
        std::os::unix::fs::symlink(dots.join("g.json"), home.join("config.json")).unwrap();
        let store = Arc::new(MemoryStore::new("m"));
        load_with(
            Kind::Gitlab,
            &home.join("config.json"),
            &opener(&store),
            true,
        )
        .unwrap();
        assert!(std::fs::read_to_string(dots.join("g.json"))
            .unwrap()
            .contains(REF));
        assert!(home.join("config.json").is_symlink());
    }

    #[test]
    fn oauth_client_secrets_move_and_client_ids_stay() {
        let d = tempfile::tempdir().unwrap();
        let p = write(
            d.path(),
            "o.json",
            &json!({"google":{"client_id":"gid","client_secret":"gs"},"microsoft":{"client_id":"mid"}}),
        );
        let store = Arc::new(MemoryStore::new("m"));
        let v = load_with(Kind::OauthClients, &p, &opener(&store), true).unwrap();
        assert_eq!(
            v["google"]["client_secret"],
            "keychain:loop-engineering.config/oauth-client/google/client_secret"
        );
        assert_eq!(v["google"]["client_id"], "gid");
        assert_eq!(v["microsoft"], json!({"client_id": "mid"}));
    }

    #[test]
    fn put_returns_a_reference_and_forget_removes_only_our_items() {
        let store = MemoryStore::new("m");
        let r = put(&store, "gitlab/bundles/ops/token", "s3").unwrap();
        assert_eq!(
            r,
            "keychain:loop-engineering.config/gitlab/bundles/ops/token"
        );
        assert_eq!(
            store.get("gitlab/bundles/ops/token").unwrap().unwrap(),
            "s3"
        );
        for other in [
            "",
            "plain",
            "keychain:loop-engineering.mail/gitlab/bundles/ops/token",
        ] {
            forget(&store, other).unwrap();
        }
        assert_eq!(store.list().unwrap().len(), 1);
        forget(&store, &r).unwrap();
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn a_failed_change_writes_nothing() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("g.json");
        let r: Result<(), String> = update_file(&p, |v| {
            v["a"] = json!(1);
            Err("no".into())
        });
        assert_eq!(r, Err("no".into()));
        assert!(!p.exists());
    }

    #[test]
    fn a_moved_secret_never_lands_on_an_account_another_entry_uses() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.json");
        let store = crate::keychain::MemoryStore::new(SERVICE_CONFIG);
        let old = put(&store, &instance_account("work"), "the first").unwrap();
        // `work` was renamed to `office` by hand, then a new `work` was pasted in.
        std::fs::write(
            &p,
            json!({"instances": {"office": {"token": old}, "work": {"token": "the second"}}})
                .to_string(),
        )
        .unwrap();
        migrate_file(Kind::Gitlab, &p, &store, false).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        let secret = |name: &str| {
            let (_, account) =
                keychain::parse_ref(v["instances"][name]["token"].as_str().unwrap()).unwrap();
            store.get(account).unwrap().unwrap()
        };
        assert_eq!(
            (secret("office").as_str(), secret("work").as_str()),
            ("the first", "the second")
        );
    }

    #[test]
    fn a_process_that_may_not_change_the_file_saves_nothing() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.json");
        let e = update_file_with(&p, false, |_| Ok(())).unwrap_err();
        assert!(
            e.contains("config.json") && e.contains("development build"),
            "{e}"
        );
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
        update_file_with(&p, true, |_| Ok(())).unwrap();
        assert!(p.exists());
    }
}
