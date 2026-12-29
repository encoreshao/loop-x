//! The Google sign-in plumbing shared by the Google connectors (Calendar,
//! Slides): the saved OAuth client, refresh-token -> access-token exchange, and
//! scrubbing of tokens out of anything shown. No message built here ever
//! contains the refresh token or an access token.

use super::http::{HttpClient, HttpError, HttpRequest, REDACTED};
use super::{describe_http_error, ConnectorError};
use serde_json::{json, Value};
use std::sync::Arc;

/// What a connector's Test says when Google rejected its refresh token: the
/// sign-in is dead until the person reconnects (`auth_health` alerts at once).
pub const REAUTH_MESSAGE: &str = "Google sign-in expired or was revoked - click Reconnect";

pub const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

/// Why a refresh failed.
#[derive(Debug, Clone, PartialEq)]
pub enum RefreshError {
    /// The grant is gone: the user must sign in again (`ReauthRequired`).
    Reauth,
    Http(HttpError),
    /// Anything else; only the class name is ever shown.
    Other(String),
}

/// The OAuth client (`{client_id, client_secret}`) saved on the Inbox Triage page.
pub type ClientFn = Arc<dyn Fn() -> Value + Send + Sync>;
/// `(refresh_token, client)` -> access token.
pub type RefreshFn = Arc<dyn Fn(&str, &Value) -> Result<String, RefreshError> + Send + Sync>;

/// The Google client from `mail_oauth.json`, with its real secret. `{"error": why}`
/// when that secret cannot be read.
pub fn default_client() -> Value {
    let path = crate::inbox_config::default_oauth_path();
    match crate::inbox_config::oauth_client("google", &path) {
        Ok(client) if client.is_object() => client,
        Ok(_) => json!({}),
        Err(e) => json!({ "error": e }),
    }
}

/// `mail_auth.google_refresh`: exchange the refresh token for an access token.
pub fn google_refresh(
    http: &dyn HttpClient,
    refresh_token: &str,
    client: &Value,
) -> Result<String, RefreshError> {
    let get = |k: &str| {
        client
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let mut req = HttpRequest::new("POST", GOOGLE_TOKEN_URL);
    req.form = Some(vec![
        ("refresh_token".into(), refresh_token.to_string()),
        ("client_id".into(), get("client_id")),
        ("client_secret".into(), get("client_secret")),
        ("grant_type".into(), "refresh_token".into()),
    ]);
    match http.request_json(&req) {
        Ok(tokens) => tokens
            .get("access_token")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| RefreshError::Other("KeyError".into())),
        Err(e) if matches!(e.status, Some(400) | Some(401)) => Err(RefreshError::Reauth),
        Err(e) => Err(RefreshError::Http(e)),
    }
}

/// What a failed call on one file says when the account was never given access to it.
pub const NO_FILE_ACCESS_MESSAGE: &str = "This Google account can't open that file. Ask the file's owner to share it with this account, or use a file this account can open";
/// What a failed call on one file says when Google has no such file for this account.
pub const FILE_NOT_FOUND_MESSAGE: &str = "Google could not find that file. Check the link: the file may have been deleted, or not shared with this Google account";

/// A 403 body that is about the sign-in's granted scopes, which reconnecting
/// (and granting access again) fixes, rather than about one file's sharing.
pub fn is_scope_problem(body: &str) -> bool {
    let lower = body.to_lowercase();
    lower.contains("access_token_scope_insufficient")
        || lower.contains("\"insufficientpermissions\"")
        || lower.contains("insufficient authentication scopes")
}

/// A 403 that is neither about scopes nor about one file: a rate limit, a
/// quota, or the API being disabled for the OAuth client's project.
fn is_service_problem(body: &str) -> bool {
    let lower = body.to_lowercase();
    [
        "ratelimitexceeded",
        "rate_limit_exceeded",
        "quota",
        "accessnotconfigured",
        "service_disabled",
    ]
    .iter()
    .any(|m| lower.contains(m))
}

/// One Google account's credentials: its refresh token plus the seams that
/// resolve the OAuth client and exchange the token.
pub struct GoogleAuth {
    pub secret: Option<String>,
    pub client_fn: ClientFn,
    pub refresh_fn: RefreshFn,
}

impl GoogleAuth {
    pub fn new(secret: Option<String>, http: Arc<dyn HttpClient>) -> Self {
        Self {
            secret,
            client_fn: Arc::new(default_client),
            refresh_fn: Arc::new(move |rt, client| google_refresh(http.as_ref(), rt, client)),
        }
    }

    /// Replace each token, then any >=8-char prefix or suffix fragment of one
    /// (what is left when a cut lands inside a token).
    pub fn scrub(&self, text: &str, access_token: Option<&str>) -> String {
        let mut tokens: Vec<String> = [self.secret.as_deref(), access_token]
            .into_iter()
            .flatten()
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect();
        tokens.sort_by_key(|t| std::cmp::Reverse(t.chars().count()));
        let mut out = text.to_string();
        for token in tokens {
            out = out.replace(&token, REDACTED);
            let chars: Vec<char> = token.chars().collect();
            for n in (8..chars.len()).rev() {
                let prefix: String = chars[..n].iter().collect();
                let suffix: String = chars[chars.len() - n..].iter().collect();
                out = out.replace(&prefix, REDACTED).replace(&suffix, REDACTED);
            }
        }
        out
    }

    /// `describe_http_error` with the tokens scrubbed from the body BEFORE its
    /// 200-char truncation, so a token straddling the cut can't survive.
    pub fn describe(&self, err: &ConnectorError, access_token: Option<&str>) -> String {
        let err = match err {
            ConnectorError::Http(e) if !e.auth_expired => ConnectorError::Http(HttpError::new(
                e.status,
                self.scrub(&e.body, access_token),
                &e.url,
            )),
            other => other.clone(),
        };
        self.scrub(&describe_http_error(&err), access_token)
    }

    /// The message for a failed call on one file: `reconnect` for a dead or
    /// under-scoped sign-in (401, or a 403 about scopes), a sharing message
    /// for any other 403 that is about the file, a not-found message for 404,
    /// and otherwise the scrubbed [`Self::describe`].
    pub fn file_failure(&self, e: HttpError, token: &str, reconnect: &str) -> String {
        match e.status {
            Some(401) => reconnect.to_string(),
            Some(403) if is_scope_problem(&e.body) => reconnect.to_string(),
            Some(403) if !is_service_problem(&e.body) => NO_FILE_ACCESS_MESSAGE.to_string(),
            Some(404) => FILE_NOT_FOUND_MESSAGE.to_string(),
            _ => self.describe(&super::ConnectorError::Http(e), Some(token)),
        }
    }

    /// The message for a failed connection Test (a Drive listing, not one
    /// file): `reconnect` for a sign-in problem, otherwise the scrubbed reason.
    pub fn probe_failure(&self, e: HttpError, token: &str, reconnect: &str) -> String {
        match e.status {
            Some(401) => reconnect.to_string(),
            Some(403) if is_scope_problem(&e.body) => reconnect.to_string(),
            _ => self.describe(&super::ConnectorError::Http(e), Some(token)),
        }
    }

    /// `(token, None)` or `(None, failure message)`.
    pub fn access_token(&self) -> Result<String, String> {
        let Some(secret) = self.secret.as_deref().filter(|s| !s.is_empty()) else {
            return Err("Not connected - click Connect with Google".to_string());
        };
        let client = (self.client_fn)();
        if let Some(why) = client.get("error").and_then(Value::as_str) {
            return Err(why.to_string());
        }
        let has = |k: &str| {
            client
                .get(k)
                .and_then(Value::as_str)
                .is_some_and(|v| !v.is_empty())
        };
        if !has("client_id") || !has("client_secret") {
            return Err(
                "Add a Google OAuth client on the Inbox Triage setup page first".to_string(),
            );
        }
        match (self.refresh_fn)(secret, &client) {
            Err(RefreshError::Reauth) => Err(REAUTH_MESSAGE.to_string()),
            Err(RefreshError::Http(e)) => Err(self.describe(&ConnectorError::Http(e), None)),
            Err(RefreshError::Other(class)) => Err(self.describe(
                &ConnectorError::Other {
                    class,
                    detail: String::new(),
                },
                None,
            )),
            Ok(t) if t.is_empty() => {
                Err("Google returned no access token - click Reconnect".to_string())
            }
            Ok(t) => Ok(t),
        }
    }
}
