//! Pushing the integration branch and opening the draft merge request on the
//! project's code host. Network code with no seam of its own: the coordinator's tests
//! replace it as a whole.

use super::record::Record;
use crate::config::{default_config_path, Config};
use serde_json::Value;

/// Pushes `r.integration_branch` and opens the draft MR; returns its URL.
/// A connector-bound project (`code_host`) opens it through the provider API with the
/// full description. A legacy GitLab project opens it with push options, which carry
/// no multi-line description, so the description is posted as its first comment.
pub fn deliver(r: &Record, title: &str, body: &str) -> Result<String, String> {
    let config = Config::load(&default_config_path()).map_err(|e| e.to_string())?;
    let project = config.project(&r.project).map_err(|e| e.to_string())?;
    if crate::hosted::is_hosted(&project) {
        let (ok, detail) = crate::issue_runner::push_branch(&r.repo_path, &r.integration_branch);
        if !ok {
            return Err(format!("push failed: {detail}"));
        }
        let resolved = crate::hosted::resolve_project(
            &crate::connectors_config::ConfigConnectors::real(),
            &project,
        )
        .map_err(|e| e.to_string())?;
        let cr = resolved
            .code
            .open_change_request(&r.integration_branch, &r.default_branch, title, body)
            .map_err(|e| e.to_string())?;
        return Ok(cr.web_url);
    }
    let (ok, detail) = crate::issue_runner::open_mr_by_push(
        &r.repo_path,
        &r.integration_branch,
        &r.default_branch,
        title,
    );
    if !ok {
        return Err(format!("push failed: {detail}"));
    }
    let gl = crate::gitlab::load_config();
    let instance = project.get("instance").and_then(Value::as_str);
    let project_id = project
        .get("project_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let client = crate::gitlab::Client::from_config(gl.as_ref(), instance, None)
        .map_err(|e| e.to_string())?;
    let mr = client
        .list_merge_requests(project_id, "opened", None, None)
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|m| {
            m.get("source_branch").and_then(Value::as_str) == Some(r.integration_branch.as_str())
        })
        .ok_or("the merge request was not found after the push")?;
    let iid = mr.get("iid").and_then(Value::as_i64).unwrap_or_default();
    client
        .post_mr_comment(project_id, iid, body)
        .map_err(|e| e.to_string())?;
    Ok(mr
        .get("web_url")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string())
}
