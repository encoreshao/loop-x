//! Minimal GitLab REST client, replacing the external gitlab-config skill's
//! `gitlab_api.py`. Reads `~/.gitlab/config.json` (see docs/contract/json-files.md).

use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Python's `urllib.parse.quote(s, safe='')` leaves only these unreserved chars.
const QUOTE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

const PER_PAGE: usize = 100;
const MAX_PAGES: usize = 50;

#[derive(Debug, thiserror::Error)]
pub enum GitlabError {
    #[error("Error: Instance '{0}' not found in config\nAvailable instances: {1}")]
    UnknownInstance(String, String),
    #[error("Error: Bundle '{0}' not found in config")]
    UnknownBundle(String),
    #[error("Error: Bundle '{bundle}' is for instance '{actual}', not '{wanted}'")]
    BundleInstanceMismatch {
        bundle: String,
        actual: String,
        wanted: String,
    },
    #[error("Error: Bundle '{0}' has no token configured")]
    BundleNoToken(String),
    #[error(
        "GitLab configuration not found.\n\nAdd your GitLab instance and its token in LoopX: \
         Loops > GitLab Issues > Projects. The token is kept in the Keychain."
    )]
    NotConfigured,
    #[error("HTTP Error: {status} for url ({url})\nResponse: {body}")]
    Http {
        status: u16,
        url: String,
        body: String,
    },
    #[error("Error: {0}")]
    Transport(String),
    #[error("Error: invalid JSON from GitLab: {0}")]
    BadJson(String),
    #[error("Error: cannot read the token from the secret store: {0}")]
    Secret(String),
}

/// The first readable, parseable GitLab config file, if any: `./gitlab_config.json`,
/// then `~/.gitlab/config.json`. The one in the current folder may belong to a
/// checkout, so a plain token in it is refused rather than moved.
pub fn load_config() -> Option<Value> {
    use crate::secrets::{load, load_with, Kind};
    let local = std::env::current_dir().ok().and_then(|cwd| {
        let path = cwd.join("gitlab_config.json");
        load_with(Kind::Gitlab, &path, &crate::keychain::open_store, false)
    });
    local.or_else(|| {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        load(Kind::Gitlab, &home.join(".gitlab").join("config.json"))
    })
}

/// Resolve a project alias to `(project_id, instance, bundle)`; an unknown
/// alias is treated as a literal project id.
pub fn resolve_project_alias(
    config: Option<&Value>,
    alias: &str,
    instance: Option<&str>,
) -> (String, Option<String>, Option<String>) {
    let entry = config
        .and_then(|c| c.get("projects"))
        .and_then(|p| p.get(alias));
    let Some(entry) = entry else {
        return (alias.to_string(), instance.map(str::to_owned), None);
    };
    let text = |k: &str| entry.get(k).and_then(Value::as_str).map(str::to_owned);
    (
        text("project_id").unwrap_or_else(|| alias.to_string()),
        instance.map(str::to_owned).or_else(|| text("instance")),
        text("bundle"),
    )
}

pub struct Client {
    api_url: String,
    token: String,
    agent: ureq::Agent,
}

/// How long one GitLab request may wait to connect.
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
/// How long one socket read or write may stall. ureq has no read timeout by
/// default, so a GitLab (or a VPN in between) that accepts the connection and
/// never answers would hang the issue loop forever, showing "Starting up".
const IO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

fn http_agent(io_timeout: std::time::Duration) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(CONNECT_TIMEOUT)
        .timeout_read(io_timeout)
        .timeout_write(io_timeout)
        .build()
}

/// The token behind a config value: see [`crate::secrets::load`].
fn resolve_secret(value: &str) -> Result<String, GitlabError> {
    crate::keychain::resolve_value(value).map_err(|e| GitlabError::Secret(e.to_string()))
}

impl Client {
    /// Build a client for `instance` (config default if `None`), optionally
    /// overriding the token with an access bundle's.
    pub fn from_config(
        config: Option<&Value>,
        instance: Option<&str>,
        bundle: Option<&str>,
    ) -> Result<Self, GitlabError> {
        if let Some(config) = config {
            let name = instance
                .map(str::to_owned)
                .or_else(|| config.get("default")?.as_str().map(str::to_owned));
            if let Some(name) = name.filter(|n| !n.is_empty()) {
                let instances = config.get("instances").and_then(Value::as_object);
                let Some(inst) = instances.and_then(|i| i.get(&name)) else {
                    let available = instances
                        .map(|i| i.keys().cloned().collect::<Vec<_>>().join(", "))
                        .unwrap_or_default();
                    return Err(GitlabError::UnknownInstance(name, available));
                };
                let text = |k: &str| inst.get(k).and_then(Value::as_str).unwrap_or("");
                let url = text("url").trim_end_matches('/').to_string();
                let mut token = resolve_secret(text("token"))?;
                if let Some(b) = bundle {
                    let entry = config
                        .get("bundles")
                        .and_then(|bs| bs.get(b))
                        .ok_or_else(|| GitlabError::UnknownBundle(b.to_string()))?;
                    let actual = entry.get("instance").and_then(Value::as_str).unwrap_or("");
                    if actual != name {
                        return Err(GitlabError::BundleInstanceMismatch {
                            bundle: b.to_string(),
                            actual: actual.to_string(),
                            wanted: name,
                        });
                    }
                    token =
                        resolve_secret(entry.get("token").and_then(Value::as_str).unwrap_or(""))?;
                    if token.is_empty() {
                        return Err(GitlabError::BundleNoToken(b.to_string()));
                    }
                }
                if !url.is_empty() && !token.is_empty() {
                    return Ok(Self::new(&url, token));
                }
            }
        }
        Err(GitlabError::NotConfigured)
    }

    /// A client for `base_url` with an explicit token (a connector account's).
    pub fn with_token(base_url: &str, token: String) -> Self {
        Self::new(base_url.trim_end_matches('/'), token)
    }

    /// Whether this client holds `token` (tests only: the token is never exposed).
    #[cfg(test)]
    pub(crate) fn token_is(&self, token: &str) -> bool {
        self.token == token
    }

    fn new(base_url: &str, token: String) -> Self {
        Self {
            api_url: format!("{base_url}/api/v4"),
            token,
            agent: http_agent(IO_TIMEOUT),
        }
    }

    #[cfg(test)]
    fn with_io_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.agent = http_agent(timeout);
        self
    }

    fn get(&self, endpoint: &str, params: &[(String, String)]) -> Result<Value, GitlabError> {
        let url = format!("{}/{endpoint}", self.api_url);
        let mut req = self.agent.get(&url).set("PRIVATE-TOKEN", &self.token);
        for (k, v) in params {
            req = req.query(k, v);
        }
        match req.call() {
            Ok(resp) => {
                let text = resp
                    .into_string()
                    .map_err(|e| GitlabError::Transport(e.to_string()))?;
                if text.is_empty() {
                    return Ok(Value::Null);
                }
                serde_json::from_str(&text).map_err(|e| GitlabError::BadJson(e.to_string()))
            }
            Err(ureq::Error::Status(status, resp)) => Err(GitlabError::Http {
                status,
                url,
                body: resp.into_string().unwrap_or_default(),
            }),
            Err(e) => Err(GitlabError::Transport(e.to_string())),
        }
    }

    /// The raw bytes of `url` (at most `limit`, `None` when it is longer), with this
    /// client's token. Only the instance's own host is ever contacted.
    pub fn download(&self, url: &str, limit: usize) -> Result<Option<Vec<u8>>, GitlabError> {
        let base = self.api_url.trim_end_matches("/api/v4");
        let own = url
            .strip_prefix(base)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
        if !own {
            return Err(GitlabError::Transport(format!(
                "{url} is not on the GitLab instance"
            )));
        }
        match self.agent.get(url).set("PRIVATE-TOKEN", &self.token).call() {
            Ok(resp) => {
                use std::io::Read;
                let mut bytes = Vec::new();
                resp.into_reader()
                    .take(limit as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|e| GitlabError::Transport(e.to_string()))?;
                Ok((bytes.len() <= limit).then_some(bytes))
            }
            Err(ureq::Error::Status(status, resp)) => Err(GitlabError::Http {
                status,
                url: url.to_string(),
                body: resp.into_string().unwrap_or_default(),
            }),
            Err(e) => Err(GitlabError::Transport(e.to_string())),
        }
    }

    /// Environment that lets `git` authenticate to this instance over HTTP without
    /// the token touching argv, the remote URL or `.git/config`.
    pub fn git_auth_env(&self) -> Vec<(String, String)> {
        use base64::Engine;
        let basic =
            base64::engine::general_purpose::STANDARD.encode(format!("oauth2:{}", self.token));
        vec![
            ("GIT_CONFIG_COUNT".into(), "1".into()),
            ("GIT_CONFIG_KEY_0".into(), "http.extraHeader".into()),
            (
                "GIT_CONFIG_VALUE_0".into(),
                format!("Authorization: Basic {basic}"),
            ),
            ("GIT_TERMINAL_PROMPT".into(), "0".into()),
            ("GIT_ASKPASS".into(), "true".into()),
        ]
    }

    /// The API base (`https://host/api/v4`) of this client.
    pub fn api_base(&self) -> &str {
        &self.api_url
    }

    /// GET every page of a list endpoint (GitLab silently caps one page at 20).
    pub fn get_all(
        &self,
        endpoint: &str,
        params: &[(&str, &str)],
    ) -> Result<Vec<Value>, GitlabError> {
        let mut results = Vec::new();
        for page in 1..=MAX_PAGES {
            let mut query: Vec<(String, String)> = params
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            query.push(("per_page".into(), PER_PAGE.to_string()));
            query.push(("page".into(), page.to_string()));
            let batch = match self.get(endpoint, &query)? {
                Value::Array(items) if !items.is_empty() => items,
                _ => break,
            };
            let short = batch.len() < PER_PAGE;
            results.extend(batch);
            if short {
                break;
            }
        }
        Ok(results)
    }

    /// Open (or `state`) issues of a project, optionally filtered server-side.
    pub fn list_issues(&self, project_id: &str, state: &str) -> Result<Vec<Value>, GitlabError> {
        self.list_issues_filtered(project_id, state, &[], None, None)
    }

    pub fn list_issues_filtered(
        &self,
        project_id: &str,
        state: &str,
        labels: &[String],
        assignee: Option<&str>,
        author: Option<&str>,
    ) -> Result<Vec<Value>, GitlabError> {
        let endpoint = format!("projects/{}/issues", quote(project_id));
        let joined = labels.join(",");
        let mut params = vec![("state", state)];
        if !labels.is_empty() {
            params.push(("labels", &joined));
        }
        if let Some(a) = assignee.filter(|a| !a.is_empty()) {
            params.push(("assignee_username", a));
        }
        if let Some(a) = author.filter(|a| !a.is_empty()) {
            params.push(("author_username", a));
        }
        self.get_all(&endpoint, &params)
    }

    pub fn list_merge_requests(
        &self,
        project_id: &str,
        state: &str,
        assignee: Option<&str>,
        author: Option<&str>,
    ) -> Result<Vec<Value>, GitlabError> {
        let endpoint = format!("projects/{}/merge_requests", quote(project_id));
        let mut params = vec![("state", state)];
        if let Some(a) = assignee.filter(|a| !a.is_empty()) {
            params.push(("assignee_username", a));
        }
        if let Some(a) = author.filter(|a| !a.is_empty()) {
            params.push(("author_username", a));
        }
        self.get_all(&endpoint, &params)
    }

    /// The user's todos in `state` (`pending` or `done`), every page.
    pub fn list_todos(&self, state: &str) -> Result<Vec<Value>, GitlabError> {
        self.get_all("todos", &[("state", state)])
    }

    /// Mark one todo done in GitLab.
    pub fn mark_todo_done(&self, id: i64) -> Result<Value, GitlabError> {
        self.post_json(&format!("todos/{id}/mark_as_done"), &serde_json::json!({}))
    }

    /// GET a single resource (no pagination).
    pub fn get_json(&self, endpoint: &str) -> Result<Value, GitlabError> {
        self.get(endpoint, &[])
    }

    /// POST a JSON body and return the parsed response (`null` when empty).
    pub fn post_json(&self, endpoint: &str, body: &Value) -> Result<Value, GitlabError> {
        let url = format!("{}/{endpoint}", self.api_url);
        let result = self
            .agent
            .post(&url)
            .set("PRIVATE-TOKEN", &self.token)
            .set("Content-Type", "application/json")
            .send_string(&body.to_string());
        match result {
            Ok(resp) => {
                let text = resp
                    .into_string()
                    .map_err(|e| GitlabError::Transport(e.to_string()))?;
                if text.is_empty() {
                    return Ok(Value::Null);
                }
                serde_json::from_str(&text).map_err(|e| GitlabError::BadJson(e.to_string()))
            }
            Err(ureq::Error::Status(status, resp)) => Err(GitlabError::Http {
                status,
                url,
                body: resp.into_string().unwrap_or_default(),
            }),
            Err(e) => Err(GitlabError::Transport(e.to_string())),
        }
    }

    /// Upload a file to a project (`projects/:id/uploads`); the response
    /// carries the `url` and `markdown` to embed it with.
    pub fn upload_file(&self, project_id: &str, path: &Path) -> Result<Value, GitlabError> {
        let bytes = std::fs::read(path).map_err(|e| GitlabError::Transport(e.to_string()))?;
        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("screenshot.png");
        let boundary = format!("loopx-{}", uuid::Uuid::new_v4().simple());
        let body = multipart_body(&boundary, filename, &bytes);
        let url = format!("{}/projects/{}/uploads", self.api_url, quote(project_id));
        let result = self
            .agent
            .post(&url)
            .set("PRIVATE-TOKEN", &self.token)
            .set(
                "Content-Type",
                &format!("multipart/form-data; boundary={boundary}"),
            )
            .send_bytes(&body);
        match result {
            Ok(resp) => {
                let text = resp
                    .into_string()
                    .map_err(|e| GitlabError::Transport(e.to_string()))?;
                serde_json::from_str(&text).map_err(|e| GitlabError::BadJson(e.to_string()))
            }
            Err(ureq::Error::Status(status, resp)) => Err(GitlabError::Http {
                status,
                url,
                body: resp.into_string().unwrap_or_default(),
            }),
            Err(e) => Err(GitlabError::Transport(e.to_string())),
        }
    }

    /// PUT a JSON body (e.g. `{"add_labels": "..."}` on an issue).
    pub fn put_json(&self, endpoint: &str, body: &Value) -> Result<Value, GitlabError> {
        let url = format!("{}/{endpoint}", self.api_url);
        let result = self
            .agent
            .put(&url)
            .set("PRIVATE-TOKEN", &self.token)
            .set("Content-Type", "application/json")
            .send_string(&body.to_string());
        match result {
            Ok(resp) => {
                let text = resp
                    .into_string()
                    .map_err(|e| GitlabError::Transport(e.to_string()))?;
                if text.is_empty() {
                    return Ok(Value::Null);
                }
                serde_json::from_str(&text).map_err(|e| GitlabError::BadJson(e.to_string()))
            }
            Err(ureq::Error::Status(status, resp)) => Err(GitlabError::Http {
                status,
                url,
                body: resp.into_string().unwrap_or_default(),
            }),
            Err(e) => Err(GitlabError::Transport(e.to_string())),
        }
    }

    pub fn current_user(&self) -> Result<Value, GitlabError> {
        self.get_json("user")
    }

    pub fn get_project(&self, project_id: &str) -> Result<Value, GitlabError> {
        self.get_json(&format!("projects/{}", quote(project_id)))
    }

    pub fn get_project_members(&self, project_id: &str) -> Result<Value, GitlabError> {
        self.get_json(&format!("projects/{}/members/all", quote(project_id)))
    }

    pub fn get_group(&self, group_id: &str) -> Result<Value, GitlabError> {
        self.get_json(&format!("groups/{}", quote(group_id)))
    }

    pub fn get_group_members(&self, group_id: &str) -> Result<Value, GitlabError> {
        self.get_json(&format!("groups/{}/members/all", quote(group_id)))
    }

    /// The issue plus all of its notes (as `notes`).
    pub fn get_issue(&self, project_id: &str, iid: i64) -> Result<Value, GitlabError> {
        let base = format!("projects/{}/issues/{iid}", quote(project_id));
        let mut issue = self.get_json(&base)?;
        let notes = self.get_all(&format!("{base}/notes"), &[])?;
        if let Some(obj) = issue.as_object_mut() {
            obj.insert("notes".into(), Value::Array(notes));
        }
        Ok(issue)
    }

    /// Is the loop done with this issue for good: closed, or the MR from its
    /// local loop branch `branch` merged? Decides when that branch is deleted.
    pub fn issue_finished(
        &self,
        project_id: &str,
        iid: i64,
        branch: &str,
    ) -> Result<bool, GitlabError> {
        let base = format!("projects/{}", quote(project_id));
        let issue = self.get_json(&format!("{base}/issues/{iid}"))?;
        if issue.get("state").and_then(Value::as_str) == Some("closed") {
            return Ok(true);
        }
        let merged = self.get_all(
            &format!("{base}/merge_requests"),
            &[("source_branch", branch), ("state", "merged")],
        )?;
        Ok(!merged.is_empty())
    }

    /// The loop's branches for issue `iid` on the remote: any `feature#<iid>…`
    /// or `bug#<iid>…` branch (whatever slug it was created with), then the
    /// legacy `loop/issue-<iid>`, which is always included because it may only
    /// survive as a merged or closed MR's source branch.
    pub fn loop_branches(
        &self,
        project_id: &str,
        iid: i64,
        skip: &std::collections::BTreeSet<String>,
    ) -> Result<Vec<String>, GitlabError> {
        let n = u64::try_from(iid).unwrap_or(0);
        let found = self.get_all(
            &format!("projects/{}/repository/branches", quote(project_id)),
            &[("search", &format!("#{iid}"))],
        )?;
        let mut out: Vec<String> = found
            .iter()
            .filter_map(|b| b.get("name").and_then(Value::as_str))
            .filter(|b| crate::providers::branch::is_loop_branch(b, n) && !skip.contains(*b))
            .map(str::to_string)
            .collect();
        out.push(crate::providers::branch::legacy_branch_name(n));
        Ok(out)
    }

    /// The open merge request from one of the loop's branches for issue `iid`
    /// ([`Self::loop_branches`]), as `{iid, web_url, created_at}`, or `None`.
    pub fn loop_merge_request(
        &self,
        project_id: &str,
        iid: i64,
        skip: &std::collections::BTreeSet<String>,
    ) -> Result<Option<Value>, GitlabError> {
        let base = format!("projects/{}/merge_requests", quote(project_id));
        let mut mr = None;
        for branch in self.loop_branches(project_id, iid, skip)? {
            let open = self.get_all(&base, &[("source_branch", &branch), ("state", "opened")])?;
            if let Some(found) = open.into_iter().next() {
                mr = Some(found);
                break;
            }
        }
        let Some(mr) = mr else {
            return Ok(None);
        };
        let mr_iid = mr.get("iid").cloned().unwrap_or(Value::Null);
        Ok(Some(serde_json::json!({
            "iid": mr_iid,
            "web_url": mr.get("web_url").cloned().unwrap_or(Value::Null),
            "created_at": mr.get("created_at").cloned().unwrap_or(Value::Null),
        })))
    }

    /// The merge request plus its `changes` and `notes`.
    pub fn get_merge_request(&self, project_id: &str, iid: i64) -> Result<Value, GitlabError> {
        let base = format!("projects/{}/merge_requests/{iid}", quote(project_id));
        let mut mr = self.get_json(&base)?;
        let changes = self.get_json(&format!("{base}/changes"))?;
        let notes = self.get_all(&format!("{base}/notes"), &[])?;
        if let Some(obj) = mr.as_object_mut() {
            obj.insert(
                "changes".into(),
                changes
                    .get("changes")
                    .cloned()
                    .unwrap_or(Value::Array(vec![])),
            );
            obj.insert("notes".into(), Value::Array(notes));
        }
        Ok(mr)
    }

    pub fn post_issue_comment(
        &self,
        project_id: &str,
        iid: i64,
        body: &str,
    ) -> Result<Value, GitlabError> {
        self.post_json(
            &format!("projects/{}/issues/{iid}/notes", quote(project_id)),
            &serde_json::json!({ "body": body }),
        )
    }

    pub fn post_mr_comment(
        &self,
        project_id: &str,
        iid: i64,
        body: &str,
    ) -> Result<Value, GitlabError> {
        self.post_json(
            &format!("projects/{}/merge_requests/{iid}/notes", quote(project_id)),
            &serde_json::json!({ "body": body }),
        )
    }

    /// Open a merge request; its source branch goes when it is merged.
    pub fn create_merge_request(
        &self,
        project_id: &str,
        source: &str,
        target: &str,
        title: &str,
        description: &str,
    ) -> Result<Value, GitlabError> {
        self.post_json(
            &format!("projects/{}/merge_requests", quote(project_id)),
            &serde_json::json!({
                "source_branch": source,
                "target_branch": target,
                "title": title,
                "description": description,
                "remove_source_branch": true,
            }),
        )
    }

    /// Rewrite the body of one of the token's own merge request notes.
    pub fn update_mr_comment(
        &self,
        project_id: &str,
        iid: i64,
        note_id: i64,
        body: &str,
    ) -> Result<Value, GitlabError> {
        self.put_json(
            &format!(
                "projects/{}/merge_requests/{iid}/notes/{note_id}",
                quote(project_id)
            ),
            &serde_json::json!({ "body": body }),
        )
    }

    /// Every discussion thread on a merge request, all pages.
    pub fn list_mr_discussions(
        &self,
        project_id: &str,
        mr_iid: i64,
    ) -> Result<Vec<Value>, GitlabError> {
        self.get_all(
            &format!(
                "projects/{}/merge_requests/{mr_iid}/discussions",
                quote(project_id)
            ),
            &[],
        )
    }

    /// Reply inside an existing merge request discussion thread.
    pub fn reply_to_mr_discussion(
        &self,
        project_id: &str,
        mr_iid: i64,
        discussion_id: &str,
        body: &str,
    ) -> Result<Value, GitlabError> {
        self.post_json(
            &format!(
                "projects/{}/merge_requests/{mr_iid}/discussions/{}/notes",
                quote(project_id),
                quote(discussion_id)
            ),
            &serde_json::json!({ "body": body }),
        )
    }

    /// A merge request's `state`: `opened`, `merged` or `closed`.
    pub fn mr_state(&self, project_id: &str, mr_iid: i64) -> Result<String, GitlabError> {
        let mr = self.get_json(&format!(
            "projects/{}/merge_requests/{mr_iid}",
            quote(project_id)
        ))?;
        Ok(mr
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string())
    }

    /// Unified-diff-ish text for a merge request, like `gitlab_api.py get-diff`.
    pub fn get_diff_content(&self, project_id: &str, iid: i64) -> Result<String, GitlabError> {
        let changes = self.get_json(&format!(
            "projects/{}/merge_requests/{iid}/changes",
            quote(project_id)
        ))?;
        let mut parts: Vec<String> = Vec::new();
        for c in changes
            .get("changes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let field = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            parts.push(format!(
                "File: {} -> {}",
                field("old_path"),
                field("new_path")
            ));
            parts.push(field("diff"));
            parts.push("\n".to_string());
        }
        Ok(parts.join("\n"))
    }

    /// Issue statistics from the first page (up to 100) of a project's issues.
    pub fn aggregate_issues(&self, project_id: &str) -> Result<Value, GitlabError> {
        let all = self.get(
            &format!("projects/{}/issues", quote(project_id)),
            &[("per_page".into(), "100".into())],
        )?;
        let all = all.as_array().cloned().unwrap_or_default();
        let count = |state: &str| {
            all.iter()
                .filter(|i| i.get("state").and_then(Value::as_str) == Some(state))
                .count()
        };
        let mut by_label = serde_json::Map::new();
        for issue in &all {
            for label in issue
                .get("labels")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(l) = label.as_str() {
                    let n = by_label.get(l).and_then(Value::as_i64).unwrap_or(0);
                    by_label.insert(l.to_string(), Value::from(n + 1));
                }
            }
        }
        let mut sorted = all.clone();
        sorted.sort_by(|a, b| updated(b).cmp(updated(a)));
        let recent: Vec<Value> = sorted.into_iter().take(10).collect();
        Ok(serde_json::json!({
            "total": all.len(),
            "opened": count("opened"),
            "closed": count("closed"),
            "by_label": by_label,
            "recent": recent,
        }))
    }
}

fn updated(issue: &Value) -> &str {
    issue
        .get("updated_at")
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// `{alias: [issue, ...]}` of open issues assigned to `username`, in alias order.
pub fn list_assigned_issues(
    config: Option<&Value>,
    aliases: &[String],
    username: &str,
) -> Result<Vec<(String, Vec<Value>)>, GitlabError> {
    let mut out = Vec::new();
    for alias in aliases {
        let (project_id, instance, bundle) = resolve_project_alias(config, alias, None);
        let client = Client::from_config(config, instance.as_deref(), bundle.as_deref())?;
        let issues = client.list_issues(&project_id, "opened")?;
        out.push((alias.clone(), filter_assigned_to(issues, username)));
    }
    Ok(out)
}

/// Keep only issues where `username` appears in the `assignees` list.
pub fn filter_assigned_to(issues: Vec<Value>, username: &str) -> Vec<Value> {
    issues
        .into_iter()
        .filter(|issue| {
            issue
                .get("assignees")
                .and_then(Value::as_array)
                .is_some_and(|a| {
                    a.iter()
                        .any(|u| u.get("username").and_then(Value::as_str) == Some(username))
                })
        })
        .collect()
}

/// A `multipart/form-data` body with one PNG `file` part.
pub fn multipart_body(boundary: &str, filename: &str, bytes: &[u8]) -> Vec<u8> {
    let filename = filename.replace(['"', '\r', '\n'], "_");
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: image/png\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// `urllib.parse.quote(s, safe='')`.
pub fn quote(s: &str) -> String {
    utf8_percent_encode(s, QUOTE).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn multipart_body_has_one_png_file_part() {
        let body = multipart_body("B", "1-after.png", b"PNGDATA");
        let text = String::from_utf8_lossy(&body);
        assert!(text.starts_with("--B\r\n"), "{text}");
        assert!(text.contains(
            "Content-Disposition: form-data; name=\"file\"; filename=\"1-after.png\"\r\n"
        ));
        assert!(text.contains("Content-Type: image/png\r\n\r\nPNGDATA"));
        assert!(text.ends_with("\r\n--B--\r\n"), "{text}");
        assert_eq!(text.matches("--B").count(), 2);
    }

    #[test]
    fn create_merge_request_posts_every_field() {
        let served = crate::connectors::testutil::serve(vec![(
            201,
            "Content-Type: application/json\r\n",
            json!({"iid": 9, "web_url": "https://g.test/mr/9"}).to_string(),
        )]);
        let cfg = json!({"default": "g", "instances": {"g": {"url": served.url, "token": "t"}}});
        let client = Client::from_config(Some(&cfg), None, None).unwrap();
        let mr = client
            .create_merge_request(
                "g/web",
                "feat",
                "main",
                "A \"title\"",
                "Line 1\nLine 2 \u{1f389}",
            )
            .unwrap();
        assert_eq!(mr["iid"], 9);
        let requests = served.requests.lock().unwrap();
        let (head, body) = requests[0].split_once("\r\n\r\n").unwrap();
        assert!(
            head.starts_with("POST /api/v4/projects/g%2Fweb/merge_requests "),
            "{head}"
        );
        assert!(head.to_lowercase().contains("private-token: t"), "{head}");
        assert_eq!(
            serde_json::from_str::<Value>(body).unwrap(),
            json!({
                "source_branch": "feat", "target_branch": "main", "title": "A \"title\"",
                "description": "Line 1\nLine 2 \u{1f389}", "remove_source_branch": true
            })
        );
    }

    #[test]
    fn the_loops_open_merge_request_comes_without_its_notes() {
        let served = crate::connectors::testutil::serve(vec![
            (
                200,
                "Content-Type: application/json\r\n",
                json!([{"name": "feature#70-other"}, {"name": "bug#7-login-crash"}]).to_string(),
            ),
            (
                200,
                "Content-Type: application/json\r\n",
                json!([{"iid": 5, "web_url": "https://g.test/mr/5", "state": "opened", "created_at": "2026-11-06T09:00:00Z"}])
                    .to_string(),
            ),
            (200, "Content-Type: application/json\r\n", "[]".to_string()),
        ]);
        let cfg = json!({"default": "g", "instances": {"g": {"url": served.url, "token": "t"}}});
        let client = Client::from_config(Some(&cfg), None, None).unwrap();
        let mr = client
            .loop_merge_request("g/web", 7, &Default::default())
            .unwrap()
            .unwrap();
        assert_eq!(mr["iid"], 5);
        assert_eq!(mr["web_url"], "https://g.test/mr/5");
        assert_eq!(mr["created_at"], "2026-11-06T09:00:00Z");
        assert!(mr.get("notes").is_none());
        let requests = served.requests.lock().unwrap();
        assert!(
            requests[0].contains("/repository/branches") && requests[0].contains("search=%237"),
            "{}",
            requests[0]
        );
        assert!(
            requests[1].contains("source_branch=bug%237-login-crash")
                && requests[1].contains("state=opened"),
            "{}",
            requests[1]
        );
        assert_eq!(requests.len(), 2, "branches, then the MR; no notes request");
    }

    #[test]
    fn a_legacy_loop_branch_still_finds_its_merge_request() {
        let url = stub(|path| {
            if path.contains("/repository/branches") {
                "[]"
            } else if path.contains("source_branch=loop%2Fissue-7") {
                r#"[{"iid": 3, "web_url": "u", "state": "opened"}]"#
            } else {
                "[]"
            }
        });
        let client = Client::new(&url, "t".into());
        assert_eq!(
            client
                .loop_merge_request("g/web", 7, &Default::default())
                .unwrap()
                .unwrap()["iid"],
            3
        );
        assert!(client
            .loop_merge_request("g/web", 8, &Default::default())
            .unwrap()
            .is_none());
        assert_eq!(
            client
                .loop_branches("g/web", 8, &Default::default())
                .unwrap(),
            ["loop/issue-8"]
        );
    }

    #[test]
    fn claimed_branches_are_not_the_issues_own() {
        let url = stub(|path| {
            if path.contains("/repository/branches") {
                r#"[{"name": "feature#7-linked"}, {"name": "feature#7-own"}]"#
            } else if path.contains("source_branch=feature%237-linked") {
                r#"[{"iid": 9, "web_url": "u9", "state": "opened"}]"#
            } else if path.contains("source_branch=feature%237-own") {
                r#"[{"iid": 4, "web_url": "u4", "state": "opened"}]"#
            } else {
                "[]"
            }
        });
        let client = Client::new(&url, "t".into());
        let skip: std::collections::BTreeSet<String> = ["feature#7-linked".to_string()].into();
        assert_eq!(
            client.loop_branches("g/web", 7, &skip).unwrap(),
            ["feature#7-own", "loop/issue-7"]
        );
        assert_eq!(
            client
                .loop_merge_request("g/web", 7, &skip)
                .unwrap()
                .unwrap()["iid"],
            4
        );
    }

    #[test]
    fn list_todos_requests_the_state_filter_and_mark_done_posts() {
        let served = crate::connectors::testutil::serve(vec![
            (
                200,
                "Content-Type: application/json\r\n",
                json!([{"id": 1}]).to_string(),
            ),
            (
                200,
                "Content-Type: application/json\r\n",
                json!({"id": 1, "state": "done"}).to_string(),
            ),
        ]);
        let cfg = json!({"default": "g", "instances": {"g": {"url": served.url, "token": "t"}}});
        let client = Client::from_config(Some(&cfg), None, None).unwrap();
        assert_eq!(client.list_todos("pending").unwrap().len(), 1);
        assert_eq!(client.mark_todo_done(1).unwrap()["state"], "done");
        let requests = served.requests.lock().unwrap();
        assert!(
            requests[0].contains("/todos") && requests[0].contains("state=pending"),
            "{}",
            requests[0]
        );
        assert!(
            requests[1].starts_with("POST") && requests[1].contains("/todos/1/mark_as_done"),
            "{}",
            requests[1]
        );
    }

    #[test]
    fn git_auth_env_has_header_and_no_prompt() {
        use base64::Engine;
        let c = Client::with_token("https://gl.example.com", "glpat-abc".into());
        let env: std::collections::HashMap<_, _> = c.git_auth_env().into_iter().collect();
        assert_eq!(env["GIT_CONFIG_COUNT"], "1");
        assert_eq!(env["GIT_CONFIG_KEY_0"], "http.extraHeader");
        let want = base64::engine::general_purpose::STANDARD.encode("oauth2:glpat-abc");
        assert_eq!(
            env["GIT_CONFIG_VALUE_0"],
            format!("Authorization: Basic {want}")
        );
        assert_eq!(env["GIT_TERMINAL_PROMPT"], "0");
        assert_eq!(env["GIT_ASKPASS"], "true");
    }

    #[test]
    fn quote_matches_python_safe_empty() {
        assert_eq!(quote("grp/sub/proj"), "grp%2Fsub%2Fproj");
        assert_eq!(quote("a-b_c.d~e"), "a-b_c.d~e");
        assert_eq!(quote("é 1"), "%C3%A9%201");
    }

    #[test]
    fn alias_resolves_id_instance_and_bundle() {
        let cfg =
            json!({"projects": {"web": {"project_id": "g/web", "instance": "i", "bundle": "b"}}});
        assert_eq!(
            resolve_project_alias(Some(&cfg), "web", None),
            ("g/web".into(), Some("i".into()), Some("b".into()))
        );
    }

    #[test]
    fn explicit_instance_overrides_alias_instance() {
        let cfg = json!({"projects": {"web": {"project_id": "g/web", "instance": "i"}}});
        let (_, inst, _) = resolve_project_alias(Some(&cfg), "web", Some("x"));
        assert_eq!(inst.as_deref(), Some("x"));
    }

    #[test]
    fn unknown_alias_is_a_literal_project_id() {
        assert_eq!(
            resolve_project_alias(None, "g/raw", None),
            ("g/raw".into(), None, None)
        );
    }

    #[test]
    fn unknown_instance_lists_available() {
        let cfg = json!({"default": "nope", "instances": {"a": {"url": "http://x", "token": "t"}}});
        let err = Client::from_config(Some(&cfg), None, None).err().unwrap();
        assert!(err.to_string().contains("Available instances: a"));
    }

    #[test]
    fn a_malformed_token_reference_is_a_secret_error_not_a_token() {
        let cfg = json!({"default": "a", "instances": {"a": {"url": "http://x", "token": "keychain:oops"}}});
        let err = Client::from_config(Some(&cfg), None, None).err().unwrap();
        assert!(matches!(err, GitlabError::Secret(_)), "{err}");
    }

    #[test]
    fn bundle_must_match_instance() {
        let cfg = json!({"default": "a",
            "instances": {"a": {"url": "http://x", "token": "t"}},
            "bundles": {"bd": {"instance": "other", "token": "bt"}}});
        let err = Client::from_config(Some(&cfg), None, Some("bd"))
            .err()
            .unwrap();
        assert!(matches!(err, GitlabError::BundleInstanceMismatch { .. }));
    }
    /// Answers each request from `reply(path_and_query)` until dropped.
    #[test]
    fn a_gitlab_that_never_answers_fails_the_request_instead_of_hanging() {
        // Accepts the connection, reads the request, never replies.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            let held: Vec<_> = l.incoming().flatten().collect();
            drop(held);
        });
        let client =
            Client::new(&url, "t".into()).with_io_timeout(std::time::Duration::from_millis(300));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send((
                client.get_json("user").is_err(),
                client.post_json("x", &serde_json::json!({})).is_err(),
                client.put_json("x", &serde_json::json!({})).is_err(),
                client.download(&format!("{url}/f"), 10).is_err(),
            ));
        });
        let got = rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("a GitLab request hung on a server that never answers");
        assert_eq!(got, (true, true, true, true));
    }

    fn stub(reply: fn(&str) -> &'static str) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            use std::io::{BufRead, BufReader, Write};
            for s in l.incoming().flatten() {
                let mut line = String::new();
                let mut r = BufReader::new(&s);
                r.read_line(&mut line).unwrap();
                while {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap() > 2
                } {}
                let path = line.split(' ').nth(1).unwrap_or("").to_string();
                let body = reply(&path);
                let _ = write!(&s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        url
    }

    #[test]
    fn an_issue_is_finished_when_closed_or_its_loop_mr_merged() {
        let url = stub(|path| {
            if path.contains("/issues/1") {
                r#"{"iid": 1, "state": "closed"}"#
            } else if path.contains("/issues/") {
                r#"{"state": "opened"}"#
            } else if path.contains("source_branch=bug%232-x") && path.contains("state=merged") {
                r#"[{"iid": 9, "state": "merged"}]"#
            } else {
                "[]"
            }
        });
        let client = Client::new(&url, "t".into());
        assert!(client.issue_finished("g/app", 1, "feature#1").unwrap());
        assert!(client.issue_finished("g/app", 2, "bug#2-x").unwrap());
        assert!(!client.issue_finished("g/app", 3, "feature#3").unwrap());
    }

    #[test]
    fn lists_mr_discussions_across_pages() {
        let url = stub(|path| {
            if path.ends_with("&page=1") {
                let items: Vec<String> = (0..100).map(|i| format!(r#"{{"id": "d{i}"}}"#)).collect();
                Box::leak(format!("[{}]", items.join(",")).into_boxed_str())
            } else if path.ends_with("&page=2") {
                r#"[{"id": "last"}]"#
            } else {
                "[]"
            }
        });
        let client = Client::new(&url, "t".into());
        let all = client.list_mr_discussions("g/app", 7).unwrap();
        assert_eq!(all.len(), 101);
        assert_eq!(all[100]["id"], "last");
    }

    #[test]
    fn reply_posts_to_the_discussion_notes_endpoint() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use std::io::{BufRead, BufReader, Read, Write};
            if let Some(s) = l.incoming().flatten().next() {
                let mut r = BufReader::new(&s);
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0u8; len];
                r.read_exact(&mut body).unwrap();
                tx.send((line, String::from_utf8(body).unwrap())).unwrap();
                let reply = r#"{"id": 5}"#;
                let _ = write!(&s, "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
            }
        });
        let client = Client::new(&url, "t".into());
        let out = client
            .reply_to_mr_discussion("g/app", 7, "abc123", "Fixed in the next commit")
            .unwrap();
        assert_eq!(out["id"], 5);
        let (line, body) = rx.recv().unwrap();
        assert!(
            line.starts_with(
                "POST /api/v4/projects/g%2Fapp/merge_requests/7/discussions/abc123/notes "
            ),
            "{line}"
        );
        let body: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            body,
            serde_json::json!({"body": "Fixed in the next commit"})
        );
    }

    #[test]
    fn mr_state_reads_the_state_field() {
        let url = stub(|path| {
            if path.contains("/merge_requests/1") {
                r#"{"iid": 1, "state": "merged"}"#
            } else {
                r#"{"iid": 2, "state": "opened"}"#
            }
        });
        let client = Client::new(&url, "t".into());
        assert_eq!(client.mr_state("g/app", 1).unwrap(), "merged");
        assert_eq!(client.mr_state("g/app", 2).unwrap(), "opened");
    }
}
