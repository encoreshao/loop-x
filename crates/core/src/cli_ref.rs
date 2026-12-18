//! References typed on the `loopx` command line: `web`, `gitlab:123`,
//! `web#42` (issue), `gitlab:123!7` (merge request).

use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectRef {
    Alias(String),
    Id {
        instance: String,
        project_id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueRef {
    pub project: ProjectRef,
    pub iid: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MrRef {
    pub project: ProjectRef,
    pub iid: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub alias: Option<String>,
    pub instance: String,
    pub project_id: String,
}

pub fn parse_project(s: &str) -> Result<ProjectRef, String> {
    let bad = || format!("invalid project '{s}': expected <alias> or <instance>:<project_id>");
    if s.is_empty() || s.contains(['#', '!']) {
        return Err(bad());
    }
    match s.split_once(':') {
        None => Ok(ProjectRef::Alias(s.to_string())),
        Some((i, p)) if !i.is_empty() && !p.is_empty() => Ok(ProjectRef::Id {
            instance: i.to_string(),
            project_id: p.to_string(),
        }),
        _ => Err(bad()),
    }
}

fn parse_with(s: &str, sep: char) -> Result<(ProjectRef, u64), String> {
    let bad = || format!("invalid reference '{s}': expected <project>{sep}<iid>");
    let (project, iid) = s.rsplit_once(sep).ok_or_else(bad)?;
    let iid = iid.parse::<u64>().map_err(|_| bad())?;
    Ok((parse_project(project).map_err(|_| bad())?, iid))
}

pub fn parse_issue(s: &str) -> Result<IssueRef, String> {
    parse_with(s, '#').map(|(project, iid)| IssueRef { project, iid })
}

pub fn parse_mr(s: &str) -> Result<MrRef, String> {
    parse_with(s, '!').map(|(project, iid)| MrRef { project, iid })
}

fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

impl ProjectRef {
    /// `view` reads an alias the way `loopx project get <alias>` does (GitHub
    /// `code_host` projects and GitLab-config-only aliases included); its
    /// `instance` and `project_id` are what the reference resolves to.
    pub fn resolve(
        &self,
        view: impl FnOnce(&str) -> Result<Value, String>,
    ) -> Result<Resolved, String> {
        match self {
            ProjectRef::Id {
                instance,
                project_id,
            } => Ok(Resolved {
                alias: None,
                instance: instance.clone(),
                project_id: project_id.clone(),
            }),
            ProjectRef::Alias(alias) => {
                let p = view(alias)?;
                let field = |k: &str| {
                    p.get(k)
                        .and_then(text)
                        .ok_or_else(|| format!("project '{alias}' has no {k}"))
                };
                Ok(Resolved {
                    alias: Some(alias.clone()),
                    instance: field("instance")?,
                    project_id: field("project_id")?,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn alias(s: &str) -> ProjectRef {
        ProjectRef::Alias(s.into())
    }

    #[test]
    fn alias_issue_ref() {
        let r = parse_issue("web#42").unwrap();
        assert_eq!(r.project, alias("web"));
        assert_eq!(r.iid, 42);
    }

    #[test]
    fn instance_project_ref_needs_no_alias() {
        let r = parse_issue("gitlab:123#42").unwrap();
        assert_eq!(
            r.project,
            ProjectRef::Id {
                instance: "gitlab".into(),
                project_id: "123".into()
            }
        );
        let res = r.project.resolve(|_| unreachable!()).unwrap();
        assert_eq!(res.alias, None);
        assert_eq!(
            (res.instance.as_str(), res.project_id.as_str()),
            ("gitlab", "123")
        );
    }

    #[test]
    fn mr_ref_uses_bang() {
        let r = parse_mr("web!7").unwrap();
        assert_eq!((r.project, r.iid), (alias("web"), 7));
        assert!(parse_mr("web#7").is_err());
    }

    #[test]
    fn rejects_missing_iid() {
        for s in ["web#", "web", "web#x", "#4", "a:#4"] {
            let e = parse_issue(s).unwrap_err();
            assert!(e.contains("<project>#<iid>"), "{s}: {e}");
        }
    }

    #[test]
    fn alias_resolves_through_the_project_view() {
        let view = |a: &str| match a {
            "web" => Ok(json!({"instance": "gitlab", "project_id": 123})),
            "bare" => Ok(json!({"instance": null, "project_id": "bare"})),
            _ => Err(format!("unknown project '{a}'")),
        };
        let r = alias("web").resolve(view).unwrap();
        assert_eq!(
            r,
            Resolved {
                alias: Some("web".into()),
                instance: "gitlab".into(),
                project_id: "123".into()
            }
        );
        assert!(alias("nope").resolve(view).is_err());
        assert_eq!(
            alias("bare").resolve(view).unwrap_err(),
            "project 'bare' has no instance"
        );
    }
}
