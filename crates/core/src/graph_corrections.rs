//! What a person said about wrong links in the project graph. The graph itself is
//! derived on every read, so a correction is a *rule* applied while deriving, kept
//! in one file beside the profiles (`<memory>/graph-corrections.json`): rebuilding
//! or refreshing a profile can neither lose it nor bring the wrong link back.
//!
//! Two rules teach more than the one link they were made on: a name that is not
//! really shared ([`Rule::NotShared`]) is ignored for every pair of projects, and a
//! full repository path that means another project ([`Rule::Reference`] without
//! `from`) is understood that way wherever it is written.

use crate::profile_graph::EdgeKind;
use crate::project_profile::contains_secret;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FILE: &str = "graph-corrections.json";
/// More than anyone makes by hand; a bound on what every graph read checks.
const MAX_RULES: usize = 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Rule {
    /// The two projects have nothing to do with each other: no link of any kind.
    Unrelated { a: String, b: String },
    /// This kind of link between the two is wrong; other kinds stay.
    NotLinked {
        from: String,
        to: String,
        kind: String,
    },
    /// A secret or service name that does not mean two projects share anything.
    NotShared { kind: String, name: String },
    /// `reference` means `project`, or no known project when `None`. A bare name
    /// means different things in different repositories, so it is tied to the
    /// project it was read in (`from`); a full path is not.
    Reference {
        from: Option<String>,
        reference: String,
        project: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Correction {
    pub id: String,
    pub at: String,
    pub rule: Rule,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Corrections {
    #[serde(default)]
    pub items: Vec<Correction>,
}

fn norm(reference: &str) -> String {
    reference.trim().trim_matches('/').to_lowercase()
}

impl Rule {
    pub fn unrelated(x: &str, y: &str) -> Self {
        let (a, b) = if x <= y { (x, y) } else { (y, x) };
        Rule::Unrelated {
            a: a.into(),
            b: b.into(),
        }
    }

    pub fn not_linked(from: &str, to: &str, kind: EdgeKind) -> Self {
        Rule::NotLinked {
            from: from.into(),
            to: to.into(),
            kind: kind.as_str().into(),
        }
    }

    pub fn not_shared(kind: EdgeKind, name: &str) -> Self {
        Rule::NotShared {
            kind: kind.as_str().into(),
            name: name.into(),
        }
    }

    pub fn reference(from: &str, reference: &str, project: Option<&str>) -> Self {
        let reference = norm(reference);
        Rule::Reference {
            from: (!reference.contains('/')).then(|| from.to_string()),
            reference,
            project: project.map(str::to_string),
        }
    }

    /// Two rules about the same thing: the newer one replaces the older.
    fn same_subject(&self, other: &Rule) -> bool {
        match (self, other) {
            (
                Rule::Reference {
                    from: f1,
                    reference: r1,
                    ..
                },
                Rule::Reference {
                    from: f2,
                    reference: r2,
                    ..
                },
            ) => f1 == f2 && r1 == r2,
            _ => self == other,
        }
    }
}

impl Corrections {
    /// No link of `kind` may be drawn between the two.
    pub fn hides(&self, from: &str, to: &str, kind: EdgeKind) -> bool {
        self.items.iter().any(|c| match &c.rule {
            Rule::Unrelated { a, b } => (a == from && b == to) || (a == to && b == from),
            Rule::NotLinked {
                from: f,
                to: t,
                kind: k,
            } => f == from && t == to && k == kind.as_str(),
            _ => false,
        })
    }

    pub fn ignores_name(&self, kind: EdgeKind, name: &str) -> bool {
        self.items.iter().any(|c| {
            matches!(&c.rule, Rule::NotShared { kind: k, name: n } if k == kind.as_str() && n == name)
        })
    }

    /// `None`: nothing was said about this reference. `Some(None)`: it is not one
    /// of the known projects. `Some(Some(alias))`: it means that project.
    pub fn target(&self, from: &str, reference: &str) -> Option<Option<&str>> {
        let wanted = norm(reference);
        self.items.iter().find_map(|c| match &c.rule {
            Rule::Reference {
                from: f,
                reference: r,
                project,
            } if *r == wanted && f.as_deref().is_none_or(|f| f == from) => Some(project.as_deref()),
            _ => None,
        })
    }
}

pub fn path(root: Option<&Path>) -> PathBuf {
    crate::memory_store::resolve_root(root).join(FILE)
}

/// Empty when there is no file; an error (never the file's text) when it cannot be read.
pub fn load(root: Option<&Path>) -> Result<Corrections, String> {
    match std::fs::read_to_string(path(root)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Corrections::default()),
        Err(e) => Err(format!("{FILE} could not be read: {}", e.kind())),
        Ok(text) => serde_json::from_str(&text).map_err(|_| format!("{FILE} is not valid")),
    }
}

/// Read, change, save under the file's lock. An unreadable file is left untouched.
fn update<T>(root: Option<&Path>, f: impl FnOnce(&mut Corrections) -> T) -> Result<T, String> {
    let path = path(root);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    crate::file_lock::with_lock(&path, || {
        let mut all = load(root)?;
        let out = f(&mut all);
        let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
        crate::file_lock::write_atomic(&path, text.as_bytes()).map_err(|e| e.to_string())?;
        Ok(out)
    })
    .map_err(|e| e.to_string())?
}

/// Remember a rule. Saying the same thing again changes nothing; a new answer about
/// the same reference replaces the old one.
pub fn add(
    rule: Rule,
    now: chrono::DateTime<chrono::Utc>,
    root: Option<&Path>,
) -> Result<(), String> {
    let text = serde_json::to_string(&rule).map_err(|e| e.to_string())?;
    if contains_secret(&text).is_some() {
        return Err("the correction looks like it contains a secret".into());
    }
    update(root, |all| {
        if all.items.iter().any(|c| c.rule == rule) {
            return Ok(());
        }
        all.items.retain(|c| !c.rule.same_subject(&rule));
        if all.items.len() >= MAX_RULES {
            return Err("too many corrections".to_string());
        }
        all.items.push(Correction {
            id: uuid::Uuid::new_v4().simple().to_string(),
            at: now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            rule,
        });
        Ok(())
    })?
}

/// Forget one correction; `false` when it was already gone.
pub fn remove(id: &str, root: Option<&Path>) -> Result<bool, String> {
    update(root, |all| {
        let before = all.items.len();
        all.items.retain(|c| c.id != id);
        all.items.len() != before
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::from_timestamp(1_800_000_000, 0).unwrap()
    }

    #[test]
    fn rules_round_trip_and_can_be_undone() {
        let d = tempfile::tempdir().unwrap();
        let root = Some(d.path());
        assert_eq!(load(root).unwrap(), Corrections::default());
        add(Rule::unrelated("b", "a"), now(), root).unwrap();
        add(Rule::unrelated("a", "b"), now(), root).unwrap();
        let all = load(root).unwrap();
        assert_eq!(all.items.len(), 1, "the same pair either way round");
        assert!(
            all.hides("b", "a", EdgeKind::Calls) && all.hides("a", "b", EdgeKind::SharesSecret)
        );
        assert!(remove(&all.items[0].id, root).unwrap());
        assert!(!remove(&all.items[0].id, root).unwrap());
        assert!(load(root).unwrap().items.is_empty());
    }

    #[test]
    fn a_new_answer_about_a_reference_replaces_the_old_one() {
        let d = tempfile::tempdir().unwrap();
        let root = Some(d.path());
        add(Rule::reference("web", "Grp/API", None), now(), root).unwrap();
        add(Rule::reference("ops", "grp/api", Some("core")), now(), root).unwrap();
        let all = load(root).unwrap();
        assert_eq!(all.items.len(), 1);
        assert_eq!(all.target("anyone", "GRP/api"), Some(Some("core")));
    }

    #[test]
    fn a_bare_name_is_corrected_only_where_it_was_read() {
        let d = tempfile::tempdir().unwrap();
        let root = Some(d.path());
        add(Rule::reference("web", "api", None), now(), root).unwrap();
        let all = load(root).unwrap();
        assert_eq!(all.target("web", "api"), Some(None));
        assert_eq!(all.target("ops", "api"), None);
    }

    #[test]
    fn an_unreadable_file_is_an_error_and_is_never_overwritten() {
        let d = tempfile::tempdir().unwrap();
        let root = Some(d.path());
        std::fs::write(path(root), "{broken").unwrap();
        assert!(load(root).is_err());
        assert!(add(Rule::unrelated("a", "b"), now(), root).is_err());
        assert_eq!(std::fs::read_to_string(path(root)).unwrap(), "{broken");
    }

    #[test]
    fn a_secret_is_never_stored() {
        let d = tempfile::tempdir().unwrap();
        let root = Some(d.path());
        let r = Rule::reference("web", "glpat-abcdefghij1234567890", None);
        assert!(add(r, now(), root).is_err());
        assert!(!path(root).exists());
    }
}
