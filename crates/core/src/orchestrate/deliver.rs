//! Pushing the integration branch and opening the draft merge request on the
//! project's code host. Safe to retry: a second delivery updates the MR the first one
//! opened. The coordinator's tests replace it as a whole.

use super::record::Record;
use crate::config::{default_config_path, Config};
use serde_json::Value;

/// Pushes `r.integration_branch` and opens the draft MR; returns its URL.
/// A connector-bound project (`code_host`) opens it through the provider API. A legacy
/// GitLab project opens it with push options, which carry no multi-line description,
/// so the description is set through the API afterwards.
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
        return open_or_update(
            &*resolved.code,
            &r.integration_branch,
            &r.default_branch,
            title,
            body,
        );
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
        .put_json(
            &format!(
                "projects/{}/merge_requests/{iid}",
                crate::gitlab::quote(project_id)
            ),
            &serde_json::json!({"description": body}),
        )
        .map_err(|e| e.to_string())?;
    Ok(mr
        .get("web_url")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string())
}

/// Opens the draft MR for `branch`, or, when an earlier attempt already opened one,
/// brings its description up to date: a retried delivery never opens a second MR.
pub(crate) fn open_or_update(
    host: &dyn crate::providers::CodeHost,
    branch: &str,
    target: &str,
    title: &str,
    body: &str,
) -> Result<String, String> {
    let open = host
        .find_by_source_branch(branch, Some(crate::providers::CrState::Open))
        .map_err(|e| e.to_string())?;
    if let Some(cr) = open {
        host.update_description(cr.number, body)
            .map_err(|e| e.to_string())?;
        return Ok(cr.web_url);
    }
    host.open_change_request(branch, target, title, body)
        .map(|cr| cr.web_url)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connectors::gitlab::GitLabConnector;
    use crate::connectors::http::HttpRequest;
    use crate::connectors::testutil::FakeHttp;
    use crate::connectors::Account;
    use serde_json::json;
    use std::sync::Arc;

    fn host(http: Arc<FakeHttp>) -> crate::providers::gitlab::GitLab {
        let acct = Account::new("work", "gitlab").with_setting("url", "https://gl.example.com/");
        crate::providers::gitlab::GitLab::new(
            Box::new(GitLabConnector::new(acct, Some("tok".into()), http)),
            "g/p",
        )
    }

    fn mr(iid: u64) -> Value {
        json!({"iid": iid, "title": "Draft: T", "description": "old", "source_branch": "loopx/orch-x",
               "target_branch": "main", "state": "opened", "author": {"username": "a"},
               "reviewers": [], "assignees": [], "web_url": format!("https://gl.example.com/g/p/-/merge_requests/{iid}"),
               "sha": "s"})
    }

    #[test]
    fn a_retried_delivery_updates_the_open_merge_request_instead_of_opening_another() {
        let http = FakeHttp::new(|r: &HttpRequest| {
            Ok(if r.method == "GET" {
                json!([mr(5)])
            } else {
                mr(5)
            })
        });
        let url = open_or_update(
            &host(http.clone()),
            "loopx/orch-x",
            "main",
            "Draft: T",
            "body",
        )
        .unwrap();
        assert!(url.ends_with("/merge_requests/5"), "{url}");
        let calls = http.calls.lock().unwrap();
        assert!(!calls.iter().any(|c| c.method == "POST"), "no second MR");
        let put = calls
            .iter()
            .find(|c| c.method == "PUT")
            .expect("description updated");
        assert_eq!(put.json_body, Some(json!({"description": "body"})));
    }

    #[test]
    fn a_first_delivery_opens_the_merge_request() {
        let http =
            FakeHttp::new(|r: &HttpRequest| Ok(if r.method == "GET" { json!([]) } else { mr(6) }));
        let url = open_or_update(
            &host(http.clone()),
            "loopx/orch-x",
            "main",
            "Draft: T",
            "body",
        )
        .unwrap();
        assert!(url.ends_with("/merge_requests/6"), "{url}");
        let calls = http.calls.lock().unwrap();
        let post = calls.iter().find(|c| c.method == "POST").expect("opened");
        assert_eq!(post.json_body.as_ref().unwrap()["description"], "body");
    }
}
