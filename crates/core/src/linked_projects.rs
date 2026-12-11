//! The `LoopX projects:` line that links other projects to an issue: parsed
//! from the issue description or a trusted comment, resolved against the
//! home project's `related_projects`.

use crate::config::Config;
use serde_json::Value;

pub const KEY: &str = "LoopX projects:";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Note {
    pub id: String,
    pub author: String,
    pub body: String,
}

/// An issue's description, people and human comments (oldest first).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IssueText {
    pub description: String,
    pub author: String,
    pub assignees: Vec<String>,
    pub notes: Vec<Note>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Description,
    Note { id: String, author: String },
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Source::Description => write!(f, "the issue description"),
            Source::Note { id, author } => write!(f, "comment {id} by {author}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declaration {
    pub entries: Vec<String>,
    pub line: String,
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Lookup {
    pub declaration: Option<Declaration>,
    /// Authors whose declaration did not count.
    pub ignored_authors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Linked {
    pub alias: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    #[error("`{0}` is not a project in projects.json")]
    Unknown(String),
    #[error("`{0}` is not in this project's related_projects")]
    NotAllowed(String),
    #[error("`{0}` is tracked for issues only (no checkout)")]
    NoCode(String),
}

/// The declaration a line holds, if it is one: its entries.
fn declared_entries(line: &str) -> Option<Vec<String>> {
    let mut rest = line.trim_start();
    for marker in ["- ", "* ", "+ "] {
        if let Some(r) = rest.strip_prefix(marker) {
            rest = r.trim_start();
            break;
        }
    }
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 {
        if let Some(r) = rest[digits..].strip_prefix(". ") {
            rest = r.trim_start();
        }
    }
    let rest = rest.strip_prefix("**").unwrap_or(rest);
    let head = rest.get(..KEY.len())?;
    if !head.eq_ignore_ascii_case(KEY) {
        return None;
    }
    let mut entries: Vec<String> = Vec::new();
    for e in rest[KEY.len()..]
        .split(|c: char| c == ',' || c.is_whitespace())
        .map(|e| e.trim_matches('*'))
        .filter(|e| !e.is_empty())
    {
        if !entries.iter().any(|x| x == e) {
            entries.push(e.to_string());
        }
    }
    if entries.len() == 1 && entries[0].eq_ignore_ascii_case("none") {
        entries.clear();
    }
    Some(entries)
}

/// `text` split into lines and their terminators (`\r\n`, `\r` or `\n`), as Markdown splits it.
fn lines_of(text: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let end = match bytes[i] {
            b'\r' if bytes.get(i + 1) == Some(&b'\n') => i + 2,
            b'\r' | b'\n' => i + 1,
            _ => {
                i += 1;
                continue;
            }
        };
        out.push((&text[start..i], &text[i..end]));
        start = end;
        i = end;
    }
    out.push((&text[start..], ""));
    out
}

/// Each line of `text` with whether it would declare and its terminator,
/// skipping fenced code and quotes.
fn declaring_lines(text: &str) -> Vec<(bool, &str, &str)> {
    let mut fenced = false;
    lines_of(text)
        .into_iter()
        .map(|(line, end)| {
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                fenced = !fenced;
                return (false, line, end);
            }
            let declares = !fenced && !trimmed.starts_with('>') && declared_entries(line).is_some();
            (declares, line, end)
        })
        .collect()
}

/// The last declaration in one body: its entries (empty for `none`) and the line.
pub fn parse(text: &str) -> Option<(Vec<String>, String)> {
    declaring_lines(text)
        .into_iter()
        .rev()
        .find(|(d, _, _)| *d)
        .and_then(|(_, line, _)| Some((declared_entries(line)?, line.trim().to_string())))
}

pub fn declares(text: &str) -> bool {
    parse(text).is_some()
}

/// `text` with every declaring line put in inline code, so it no longer declares.
pub fn neutralize(text: &str) -> String {
    declaring_lines(text)
        .into_iter()
        .map(|(d, line, end)| {
            if d {
                let indent = &line[..line.len() - line.trim_start().len()];
                format!("{indent}`{}`{end}", line.trim())
            } else {
                format!("{line}{end}")
            }
        })
        .collect()
}

/// The newest declaration by the issue's author, an assignee or `configured_user`.
pub fn latest(issue: &IssueText, configured_user: &str) -> Lookup {
    let trusted = |who: &str| {
        who.eq_ignore_ascii_case(&issue.author)
            || who.eq_ignore_ascii_case(configured_user)
            || issue.assignees.iter().any(|a| a.eq_ignore_ascii_case(who))
    };
    let mut lookup = Lookup::default();
    for n in issue.notes.iter().rev() {
        let Some((entries, line)) = parse(&n.body) else {
            continue;
        };
        if !trusted(&n.author) {
            if !lookup.ignored_authors.contains(&n.author) {
                lookup.ignored_authors.push(n.author.clone());
            }
            continue;
        }
        lookup.declaration = Some(Declaration {
            entries,
            line,
            source: Source::Note {
                id: n.id.clone(),
                author: n.author.clone(),
            },
        });
        return lookup;
    }
    lookup.declaration = parse(&issue.description).map(|(entries, line)| Declaration {
        entries,
        line,
        source: Source::Description,
    });
    lookup
}

fn path_of(project: &Value) -> Option<&str> {
    project
        .get("project_id")
        .and_then(Value::as_str)
        .or_else(|| project.pointer("/code_host/repo").and_then(Value::as_str))
}

/// The projects `home`'s `related_projects` names (by alias or path), unknown ones left out.
pub fn related_projects(cfg: &Config, home: &str) -> Vec<(String, Value)> {
    let Ok(project) = cfg.project(home) else {
        return Vec::new();
    };
    let entries: Vec<String> = project
        .get("related_projects")
        .and_then(Value::as_array)
        .map(|v| {
            v.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let projects: Vec<(String, Value)> = cfg
        .aliases()
        .unwrap_or_default()
        .into_iter()
        .filter(|a| a != home)
        .filter_map(|a| cfg.project(&a).ok().map(|p| (a, p)))
        .collect();
    entries
        .iter()
        .filter_map(|entry| {
            projects
                .iter()
                .find(|(a, p)| {
                    a == entry || path_of(p).is_some_and(|id| id.eq_ignore_ascii_case(entry))
                })
                .cloned()
        })
        .collect()
}

/// The linked projects `entries` name, by alias in entry order, the home project left out.
pub fn resolve(cfg: &Config, home: &str, entries: &[String]) -> Result<Vec<Linked>, LinkError> {
    let aliases = cfg.aliases().unwrap_or_default();
    let projects: Vec<(String, Value)> = aliases
        .into_iter()
        .filter_map(|a| cfg.project(&a).ok().map(|p| (a, p)))
        .collect();
    let allowed: Vec<String> = projects
        .iter()
        .find(|(a, _)| a == home)
        .and_then(|(_, p)| p.get("related_projects"))
        .and_then(Value::as_array)
        .map(|v| {
            v.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let mut out: Vec<Linked> = Vec::new();
    for entry in entries {
        let found = projects.iter().find(|(a, _)| a == entry).or_else(|| {
            projects
                .iter()
                .find(|(_, p)| path_of(p).is_some_and(|id| id.eq_ignore_ascii_case(entry)))
        });
        let Some((alias, project)) = found else {
            return Err(LinkError::Unknown(entry.clone()));
        };
        if alias == home || out.iter().any(|l| &l.alias == alias) {
            continue;
        }
        if !allowed.contains(alias) {
            return Err(LinkError::NotAllowed(alias.clone()));
        }
        if !crate::config::changes_code(project) {
            return Err(LinkError::NoCode(alias.clone()));
        }
        out.push(Linked {
            alias: alias.clone(),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entries(text: &str) -> Option<Vec<String>> {
        parse(text).map(|(e, _)| e)
    }

    #[test]
    fn a_declaration_line_is_read_in_its_plain_and_formatted_forms() {
        let both = Some(vec!["camp".to_string(), "vacuum/http_scraper".to_string()]);
        assert_eq!(entries("LoopX projects: camp, vacuum/http_scraper"), both);
        assert_eq!(
            entries("- **LoopX projects:** camp vacuum/http_scraper"),
            both
        );
        assert_eq!(
            entries("  1. LoopX projects: camp,vacuum/http_scraper"),
            both
        );
        assert_eq!(entries("loopx PROJECTS: camp"), Some(vec!["camp".into()]));
        assert_eq!(
            entries("LoopX projects: camp camp"),
            Some(vec!["camp".into()])
        );
        assert_eq!(entries("LoopX projects: none"), Some(vec![]));
        assert_eq!(
            entries("LoopX projects: camp\nLoopX projects: other"),
            Some(vec!["other".into()])
        );
        assert_eq!(
            parse("intro\n  LoopX projects: camp  \n").unwrap().1,
            "LoopX projects: camp"
        );
    }

    #[test]
    fn code_quotes_and_mid_line_mentions_never_declare() {
        for text in [
            "```\nLoopX projects: camp\n```",
            "```text\nLoopX projects: camp\n```",
            "~~~\nLoopX projects: camp\n~~~",
            "`LoopX projects: camp`",
            "> LoopX projects: camp",
            "Please set LoopX projects: camp",
            "",
        ] {
            assert_eq!(parse(text), None, "{text:?}");
            assert!(!declares(text), "{text:?}");
        }
        assert_eq!(
            entries("```\nx\n```\nLoopX projects: camp"),
            Some(vec!["camp".into()])
        );
    }

    #[test]
    fn a_lone_carriage_return_ends_a_line() {
        assert_eq!(
            entries("Done.\rLoopX projects: camp"),
            Some(vec!["camp".into()])
        );
        assert_eq!(
            entries("Done.\r\nLoopX projects: camp\r\n"),
            Some(vec!["camp".into()])
        );
        assert_eq!(
            neutralize("Done.\rLoopX projects: camp\r\nok"),
            "Done.\r`LoopX projects: camp`\r\nok"
        );
        assert!(!declares(&neutralize("Done.\rLoopX projects: camp")));
    }

    #[test]
    fn neutralizing_wraps_declaring_lines_in_code() {
        assert_eq!(
            neutralize("Done.\nLoopX projects: camp"),
            "Done.\n`LoopX projects: camp`"
        );
        assert_eq!(
            neutralize("Done.\n  LoopX projects: camp"),
            "Done.\n  `LoopX projects: camp`"
        );
        let fenced = "```\nLoopX projects: camp\n```";
        assert_eq!(neutralize(fenced), fenced);
        for text in [
            "LoopX projects: camp",
            "- **LoopX projects:** camp",
            "a\nLoopX projects: none\nb",
        ] {
            assert!(declares(text));
            assert!(!declares(&neutralize(text)), "{text:?}");
        }
    }

    fn note(id: &str, author: &str, body: &str) -> Note {
        Note {
            id: id.into(),
            author: author.into(),
            body: body.into(),
        }
    }

    fn issue(notes: Vec<Note>) -> IssueText {
        IssueText {
            description: "LoopX projects: camp".into(),
            author: "ann".into(),
            assignees: vec!["bob".into()],
            notes,
        }
    }

    #[test]
    fn the_newest_trusted_declaration_wins() {
        let found = latest(&issue(vec![]), "Me");
        let d = found.declaration.unwrap();
        assert_eq!(d.entries, ["camp"]);
        assert_eq!(d.source, Source::Description);

        let found = latest(
            &issue(vec![
                note("n1", "bob", "LoopX projects: camp, scraper"),
                note("n2", "eve", "LoopX projects: evil"),
            ]),
            "Me",
        );
        let d = found.declaration.unwrap();
        assert_eq!(d.entries, ["camp", "scraper"]);
        assert_eq!(
            d.source,
            Source::Note {
                id: "n1".into(),
                author: "bob".into()
            }
        );
        assert_eq!(found.ignored_authors, ["eve"]);

        let found = latest(
            &issue(vec![
                note("n1", "bob", "LoopX projects: camp, scraper"),
                note("n2", "me", "LoopX projects: none"),
            ]),
            "Me",
        );
        assert_eq!(found.declaration.unwrap().entries, Vec::<String>::new());

        let none = IssueText {
            description: "Fix the feed".into(),
            ..issue(vec![note("n1", "ann", "thanks")])
        };
        assert_eq!(latest(&none, "me").declaration, None);
    }

    fn config(d: &std::path::Path, related: serde_json::Value) -> Config {
        let path = d.join("projects.json");
        std::fs::write(
            &path,
            json!({"gitlab_instance": "g", "assignee_username": "me", "worktree_root": "/wt",
                   "projects": {
                       "web": {"project_id": "g/web", "local_path": "/c/web", "related_projects": related},
                       "camp": {"project_id": "g/camp", "local_path": "/c/camp"},
                       "scraper": {"project_id": "Vacuum/HTTP_Scraper", "local_path": "/c/s"},
                       "gh": {"code_host": {"repo": "o/gh", "account": "a"}, "local_path": "/c/gh"},
                       "docs": {"project_id": "g/docs"}}})
            .to_string(),
        )
        .unwrap();
        Config::load(&path).unwrap()
    }

    fn aliases(r: Result<Vec<Linked>, LinkError>) -> Vec<String> {
        r.unwrap().into_iter().map(|l| l.alias).collect()
    }

    fn strs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn entries_resolve_to_allowed_aliases_by_alias_or_path() {
        let d = tempfile::tempdir().unwrap();
        let cfg = config(d.path(), json!(["camp", "scraper"]));
        assert_eq!(
            aliases(resolve(
                &cfg,
                "web",
                &strs(&["camp", "vacuum/http_scraper", "scraper", "web", "g/web"])
            )),
            ["camp", "scraper"]
        );
        assert_eq!(
            resolve(&cfg, "web", &strs(&["nope"])).unwrap_err(),
            LinkError::Unknown("nope".into())
        );
        assert_eq!(
            resolve(&cfg, "web", &strs(&["gh"])).unwrap_err(),
            LinkError::NotAllowed("gh".into())
        );
        let cfg = config(d.path(), json!(["docs", "gh"]));
        assert_eq!(
            resolve(&cfg, "web", &strs(&["docs"])).unwrap_err(),
            LinkError::NoCode("docs".into())
        );
        assert_eq!(aliases(resolve(&cfg, "web", &strs(&["o/gh"]))), ["gh"]);
        let none = config(d.path(), serde_json::Value::Null);
        assert_eq!(
            resolve(&none, "web", &strs(&["camp"])).unwrap_err(),
            LinkError::NotAllowed("camp".into())
        );
        assert_eq!(
            LinkError::NotAllowed("gh".into()).to_string(),
            "`gh` is not in this project's related_projects"
        );
    }
}
