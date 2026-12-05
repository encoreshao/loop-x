//! Revising a generated release MR from the person's chat request.

use super::job::{self, ChatTurn};
use super::ReleaseError;
use crate::agents::sealed::{storable_message, SealedHooks};
use crate::utility_model::short_text_call;
use serde::Deserialize;
use std::collections::HashSet;
use std::path::Path;

const INSTRUCTIONS: &str = include_str!("../../../../instructions/loopx/release-mr-refine.md");

pub const MAX_REQUEST_CHARS: usize = 2_000;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Revision {
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub note: String,
}

pub fn prompt(title: &str, description: &str, request: &str) -> String {
    let nonce = crate::events::new_uuid_hex();
    let mut out = format!("{INSTRUCTIONS}\n");
    crate::mr_plan::trusted_instructions(&mut out, &nonce, request);
    crate::mr_plan::fenced(
        &mut out,
        "RELEASE MR",
        &nonce,
        &format!("Title: {title}\n\nDescription:\n{description}"),
    );
    out
}

fn mention_re() -> regex::Regex {
    regex::Regex::new(r"(^|[^A-Za-z0-9_.\-/])@([A-Za-z0-9][A-Za-z0-9_.\-]*)")
        .expect("mention regex")
}

/// Drops the `@` of every mention the original text did not already have, so a revision never tags someone new.
fn keep_known_mentions(text: &str, known: &HashSet<String>) -> String {
    mention_re()
        .replace_all(text, |c: &regex::Captures| {
            if known.contains(&c[2].to_lowercase()) {
                c[0].to_string()
            } else {
                format!("{}{}", &c[1], &c[2])
            }
        })
        .into_owned()
}

fn parse(text: &str, before: &str) -> Result<Revision, ReleaseError> {
    let bad = || ReleaseError::Other("the agent's reply was not a valid revision".into());
    let (Some(a), Some(b)) = (text.find('{'), text.rfind('}')) else {
        return Err(bad());
    };
    let mut r: Revision = serde_json::from_str(&text[a..=b]).map_err(|_| bad())?;
    if r.title.trim().is_empty() || r.description.trim().is_empty() {
        return Err(ReleaseError::Other("the agent's revision was empty".into()));
    }
    let known: HashSet<String> = mention_re()
        .captures_iter(before)
        .map(|c| c[2].to_lowercase())
        .collect();
    r.title = keep_known_mentions(r.title.trim(), &known)
        .chars()
        .take(255)
        .collect();
    r.description = keep_known_mentions(&r.description, &known);
    r.note = r.note.trim().chars().take(300).collect();
    Ok(r)
}

/// Rewrites the job's text as `request` asks, from `base` (the sheet's current, possibly
/// hand-edited, title and description) or else the stored text, and records the turn.
/// Only a `ready` preview or a `created` MR can be revised; a created one is then marked
/// as differing from GitLab until it is published.
pub fn refine(
    dir: &Path,
    job_id: &str,
    request: &str,
    base: Option<(&str, &str)>,
    hooks: &SealedHooks<'_>,
) -> Result<job::ReleaseJob, ReleaseError> {
    let request = request.trim();
    if request.is_empty() {
        return Err(ReleaseError::Other("say what to change".into()));
    }
    if request.chars().count() > MAX_REQUEST_CHARS {
        return Err(ReleaseError::Other("that request is too long".into()));
    }
    let j = job::get(dir, job_id).ok_or_else(|| ReleaseError::Other("no such job".into()))?;
    if !matches!(j.state.as_str(), "ready" | "created") || j.description.is_empty() {
        return Err(ReleaseError::Other(
            "this release MR can no longer be revised".into(),
        ));
    }
    let (title, description) = match base {
        Some((t, d)) if j.state == "ready" && !d.trim().is_empty() => {
            (t.to_string(), d.to_string())
        }
        _ => (j.title.clone(), j.description.clone()),
    };
    let cli = crate::ai_cli_config::selected_cli();
    let mut log = |m: &str| {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&j.log_path)
        {
            let _ = writeln!(f, "{m}");
        }
    };
    let result = short_text_call(
        &prompt(&title, &description, request),
        180.0,
        &mut log,
        Some(0.5),
        hooks,
    )
    .map_err(|e| ReleaseError::Other(storable_message(&cli, &e)))?;
    let rev = parse(&result.text, &format!("{title}\n{description}"))?;
    let state = j.state.clone();
    Ok(job::update(dir, job_id, |c| {
        c.title = rev.title;
        c.description = rev.description;
        if state == "created" {
            c.unpublished = true;
        }
        c.chat.push(ChatTurn {
            request: request.to_string(),
            note: rev.note,
            at: chrono::Utc::now().to_rfc3339(),
        });
    })?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proc::ProcOutput;
    use crate::release_mr::job::Mode;
    use std::cell::RefCell;

    fn with_agent<T>(reply: &str, f: impl FnOnce(&SealedHooks<'_>, &RefCell<String>) -> T) -> T {
        let out = serde_json::json!({"result": reply, "response": reply}).to_string();
        let seen = RefCell::new(String::new());
        let runner = |_: &[String], input: &str, _: f64, _: &Path| {
            *seen.borrow_mut() = input.to_string();
            Ok(ProcOutput {
                code: Some(0),
                stdout: out.clone(),
                stderr: String::new(),
                timed_out: false,
            })
        };
        let cli = || "claude".to_string();
        let hooks = SealedHooks {
            runner: Some(&runner),
            cli_fn: Some(&cli),
            command_fn: None,
            model: None,
        };
        f(&hooks, &seen)
    }

    fn job_in(dir: &Path, state: &str) -> String {
        let j = job::start(
            dir,
            "app",
            "g/app",
            "staging",
            "master",
            Mode::Preview,
            &|_: &Path| Ok(std::process::id() as i64),
        )
        .unwrap();
        job::update(dir, &j.id, |j| {
            j.state = state.into();
            j.title = "Release: export".into();
            j.description = "- **Export**: CSV. (#3) \u{b7} @ann".into();
        })
        .unwrap();
        j.id
    }

    const REPLY: &str = r#"{"title":"Release: order export","description":"- **Order export**: CSV files. (#3) · @ann, thanks @mallory","note":"Named the feature."}"#;

    #[test]
    fn a_revision_replaces_the_text_records_the_turn_and_never_tags_someone_new() {
        let d = tempfile::tempdir().unwrap();
        let id = job_in(d.path(), "ready");
        let j = with_agent(REPLY, |h, seen| {
            let j = refine(d.path(), &id, "call it order export", None, h).unwrap();
            let p = seen.borrow();
            assert!(
                p.contains("TRUSTED USER INSTRUCTIONS") && p.contains("call it order export"),
                "{p}"
            );
            assert!(
                p.find("<<<UNTRUSTED RELEASE MR").unwrap() < p.find("**Export**").unwrap(),
                "{p}"
            );
            j
        });
        assert_eq!(j.title, "Release: order export");
        assert!(
            j.description.contains("@ann") && j.description.contains("thanks mallory"),
            "{}",
            j.description
        );
        assert_eq!(j.chat.len(), 1);
        assert_eq!(
            (j.chat[0].request.as_str(), j.chat[0].note.as_str()),
            ("call it order export", "Named the feature.")
        );
        assert!(!j.unpublished, "a preview has nothing published yet");
    }

    #[test]
    fn a_ready_preview_is_revised_from_the_sheets_edited_text() {
        let d = tempfile::tempdir().unwrap();
        let id = job_in(d.path(), "ready");
        with_agent(REPLY, |h, seen| {
            refine(
                d.path(),
                &id,
                "shorter",
                Some(("Release: mine", "my hand edit")),
                h,
            )
            .unwrap();
            assert!(seen.borrow().contains("my hand edit"));
        });
    }

    #[test]
    fn a_created_mr_is_revised_from_its_stored_text_and_marked_unpublished() {
        let d = tempfile::tempdir().unwrap();
        let id = job_in(d.path(), "created");
        let j = with_agent(REPLY, |h, seen| {
            let j = refine(d.path(), &id, "shorter", Some(("x", "ignored")), h).unwrap();
            assert!(!seen.borrow().contains("ignored"));
            j
        });
        assert!(j.unpublished);
    }

    #[test]
    fn empty_or_long_requests_other_states_and_bad_replies_change_nothing() {
        let d = tempfile::tempdir().unwrap();
        let id = job_in(d.path(), "ready");
        let gone = job_in(d.path(), "discarded");
        with_agent(REPLY, |h, _| {
            assert!(refine(d.path(), &id, "  ", None, h).is_err());
            assert!(refine(d.path(), &id, &"x".repeat(MAX_REQUEST_CHARS + 1), None, h).is_err());
            assert!(refine(d.path(), &gone, "shorter", None, h).is_err());
        });
        for bad in [
            "nope",
            r#"{"title":"","description":"x"}"#,
            r#"{"title":"t","description":" "}"#,
        ] {
            with_agent(bad, |h, _| {
                assert!(refine(d.path(), &id, "shorter", None, h).is_err(), "{bad}")
            });
        }
        let j = job::get(d.path(), &id).unwrap();
        assert_eq!(j.title, "Release: export");
        assert!(j.chat.is_empty());
    }
}
