//! Parking: an assigned issue with nothing new is not worked, or listed, every day.
//!
//! The scheduled batch used to start an agent session on every assigned issue
//! each morning and list the ones with nothing new in the Slack report, so a
//! dormant issue was mentioned every day. An issue is *parked* instead when
//!
//! - it carries a "not now" label (Backlog, To Do, Icebox, On hold; a project's
//!   `park_labels` replaces the list), or
//! - the loop already checked it (`_notes.loop_checked_on`) and nothing has
//!   happened on it since: no note past `loop_last_seen_note_id`.
//!
//! A parked issue gets no agent session. It is brought up once, as a reminder,
//! on its due date, or when it has been idle for [`REMIND_AFTER_DAYS`] when it
//! has none; after a reminder the next one is [`REMIND_AFTER_DAYS`] later.
//! Moving the due date moves the reminder, and changing it does not wake the
//! issue. Any other note wakes it, except on a labelled issue, where only
//! someone else's comment does (a question to answer), and only one written
//! after the loop first saw it: the batch records how far it has seen a parked
//! issue's notes (`loop_parked_note_id`). No model is involved.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde_json::Value;

/// Days of silence before a parked issue with no due date is brought up again.
pub const REMIND_AFTER_DAYS: i64 = 30;

/// The labels that park an issue unless the project sets `park_labels`.
pub const DEFAULT_PARK_LABELS: [&str; 4] = ["Backlog", "To Do", "Icebox", "On hold"];

/// `_notes` key: the day the loop last finished checking the issue.
pub const CHECKED_ON: &str = "loop_checked_on";
/// `_notes` key: the day the loop last reminded about the parked issue.
pub const REMINDED_ON: &str = "loop_reminded_on";
/// `_notes` key: the newest note on the issue when the batch last parked it.
pub const PARKED_NOTE_ID: &str = "loop_parked_note_id";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// It carries this park label (as written on the issue).
    Label(String),
    /// The loop checked it and nothing happened since.
    Idle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Park {
    pub why: Why,
    /// When it will be brought up.
    pub remind_on: NaiveDate,
    /// Bring it up today; the text says why.
    pub remind: Option<String>,
    /// The newest note's id, for the caller to record as [`PARKED_NOTE_ID`].
    pub notes_through: i64,
}

/// `status::Backlog`, `to-do` and `To Do` all compare as `todo`/`backlog`.
fn label_key(label: &str) -> String {
    label
        .rsplit("::")
        .next()
        .unwrap_or(label)
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// The labels that park this project's issues: its `park_labels`, else the defaults.
pub fn park_labels(project: &Value) -> Vec<String> {
    match project.get("park_labels").and_then(Value::as_array) {
        Some(list) => list
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        None => DEFAULT_PARK_LABELS.map(String::from).to_vec(),
    }
}

fn id_of(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

fn date(v: Option<&Value>) -> Option<NaiveDate> {
    let text = v?.as_str()?.trim();
    NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .ok()
        .or_else(|| {
            DateTime::parse_from_rfc3339(text)
                .ok()
                .map(|d| d.with_timezone(&Utc).date_naive())
        })
}

/// A due-date change is how a person snoozes an issue: it moves the reminder
/// and is not news. (GitLab writes it as a system note.)
fn due_date_note(note: &Value) -> bool {
    note.get("body")
        .and_then(Value::as_str)
        .is_some_and(|b| b.to_ascii_lowercase().contains("due date"))
}

fn notes(issue: &Value) -> impl Iterator<Item = &Value> {
    issue
        .get("notes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// Notes past `since` that are news: on a labelled issue only someone else's
/// comment, otherwise anything but a due-date change.
fn has_news(issue: &Value, since: i64, assignee: &str, labelled: bool) -> bool {
    notes(issue)
        .filter(|n| id_of(n.get("id")) > since)
        .any(|n| {
            let system = n.get("system").and_then(Value::as_bool) == Some(true);
            if labelled {
                !system && n.pointer("/author/username").and_then(Value::as_str) != Some(assignee)
            } else {
                !(system && due_date_note(n))
            }
        })
}

/// Whether the loop sent the one review reminder its own procedure owes: until
/// then the issue keeps running, so that reminder still goes out after a week.
fn review_reminder_pending(issue: &Value) -> bool {
    issue.pointer("/_notes/awaiting_review_since").is_some()
        && issue
            .pointer("/_notes/awaiting_review_reminded")
            .is_none_or(|v| !crate::slack::is_truthy(v))
}

/// `issue` is the synced issue cache (`labels`, `due_date`, `updated_at`,
/// `notes`, `_notes`). `None` means work it as usual.
pub fn decide(issue: &Value, assignee: &str, labels: &[String], today: NaiveDate) -> Option<Park> {
    if issue.get("state").and_then(Value::as_str) == Some("closed")
        || review_reminder_pending(issue)
    {
        return None;
    }
    let wanted: Vec<String> = labels.iter().map(|l| label_key(l)).collect();
    let label = issue
        .get("labels")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .find(|l| wanted.contains(&label_key(l)));
    let checked = date(issue.pointer("/_notes/loop_checked_on")).is_some();
    let why = match label {
        Some(l) => Why::Label(l.to_string()),
        None if checked => Why::Idle,
        None => return None,
    };
    let seen = id_of(issue.pointer("/_notes/loop_last_seen_note_id"));
    let news = match why {
        Why::Idle => has_news(issue, seen, assignee, false),
        Why::Label(_) => {
            let parked = issue.pointer("/_notes/loop_parked_note_id");
            // Never checked nor parked before: no baseline, so what is
            // already on the issue is not news.
            (checked || parked.is_some())
                && has_news(issue, seen.max(id_of(parked)), assignee, true)
        }
    };
    if news {
        return None;
    }
    let last_activity = date(issue.get("updated_at"))
        .or_else(|| date(issue.get("created_at")))
        .unwrap_or(today);
    let due = date(issue.get("due_date"));
    let mut remind_on = due.unwrap_or(last_activity + Duration::days(REMIND_AFTER_DAYS));
    if let Some(reminded) = date(issue.pointer("/_notes/loop_reminded_on")) {
        if reminded >= remind_on {
            remind_on = reminded + Duration::days(REMIND_AFTER_DAYS);
        }
    }
    let remind = (today >= remind_on).then(|| {
        let idle = (today - last_activity).num_days();
        let quiet = format!("no activity for {idle} days");
        match due {
            Some(d) if d == today => format!("due today, {quiet}"),
            Some(d) if d < today => format!("overdue since {d}, {quiet}"),
            _ => quiet,
        }
    });
    Some(Park {
        why,
        remind_on,
        remind,
        notes_through: notes(issue).map(|n| id_of(n.get("id"))).max().unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn defaults() -> Vec<String> {
        DEFAULT_PARK_LABELS.map(String::from).to_vec()
    }

    /// Checked on 12-01, last touched 12-01, one note already seen.
    fn checked() -> Value {
        json!({
            "state": "opened",
            "labels": [],
            "due_date": null,
            "updated_at": "2026-12-01T09:00:00Z",
            "notes": [{"id": 5, "system": false, "author": {"username": "alice"}, "body": "hi"}],
            "_notes": {"loop_checked_on": "2026-12-01", "loop_last_seen_note_id": "5"},
        })
    }

    fn note(id: i64, user: &str, system: bool, body: &str) -> Value {
        json!({"id": id, "system": system, "author": {"username": user}, "body": body})
    }

    fn decide_on(issue: &Value, today: &str) -> Option<Park> {
        decide(issue, "me", &defaults(), day(today))
    }

    #[test]
    fn a_never_checked_issue_runs() {
        let mut i = checked();
        i["_notes"] = json!({});
        assert_eq!(decide_on(&i, "2026-12-21"), None);
    }

    #[test]
    fn a_checked_issue_with_nothing_new_is_parked_until_a_month_of_silence() {
        let p = decide_on(&checked(), "2026-12-21").unwrap();
        assert_eq!(p.why, Why::Idle);
        assert_eq!(p.remind_on, day("2026-12-31"));
        assert_eq!(p.remind, None);
        let p = decide_on(&checked(), "2026-12-31").unwrap();
        assert_eq!(p.remind.as_deref(), Some("no activity for 30 days"));
    }

    #[test]
    fn any_new_note_wakes_a_checked_issue() {
        for n in [
            note(6, "alice", false, "any news?"),
            note(6, "me", false, "please also do X"),
            note(6, "me", true, "changed the description"),
        ] {
            let mut i = checked();
            i["notes"].as_array_mut().unwrap().push(n);
            assert_eq!(decide_on(&i, "2026-12-21"), None);
        }
    }

    #[test]
    fn moving_the_due_date_snoozes_instead_of_waking() {
        let mut i = checked();
        i["notes"].as_array_mut().unwrap().push(note(
            6,
            "me",
            true,
            "changed due date to January 15, 2027",
        ));
        i["due_date"] = json!("2027-01-15");
        let p = decide_on(&i, "2026-12-21").unwrap();
        assert_eq!(p.remind_on, day("2027-01-15"));
        assert_eq!(p.remind, None);
        assert_eq!(
            decide_on(&i, "2027-01-15").unwrap().remind.as_deref(),
            Some("due today, no activity for 45 days")
        );
    }

    #[test]
    fn a_far_due_date_waits_for_the_due_date_not_a_month() {
        let mut i = checked();
        i["due_date"] = json!("2027-03-01");
        assert_eq!(decide_on(&i, "2027-02-01").unwrap().remind, None);
        assert!(decide_on(&i, "2027-03-02")
            .unwrap()
            .remind
            .unwrap()
            .starts_with("overdue since 2027-03-01"));
    }

    #[test]
    fn a_reminder_is_sent_once_then_again_a_month_later() {
        let mut i = checked();
        i["_notes"]["loop_reminded_on"] = json!("2026-12-31");
        let p = decide_on(&i, "2027-01-05").unwrap();
        assert_eq!(p.remind, None);
        assert_eq!(p.remind_on, day("2027-01-30"));
        assert!(decide_on(&i, "2027-01-30").unwrap().remind.is_some());
    }

    #[test]
    fn a_due_date_moved_past_the_last_reminder_is_honoured() {
        let mut i = checked();
        i["due_date"] = json!("2027-01-02");
        i["_notes"]["loop_reminded_on"] = json!("2026-12-20");
        assert_eq!(
            decide_on(&i, "2026-12-21").unwrap().remind_on,
            day("2027-01-02")
        );
    }

    #[test]
    fn park_labels_park_even_a_new_issue_in_any_spelling() {
        for label in [
            "Backlog",
            "status::backlog",
            "To-Do",
            "TODO",
            "to do",
            "On Hold",
        ] {
            let mut i = checked();
            i["_notes"] = json!({});
            i["labels"] = json!(["bug", label]);
            let p = decide_on(&i, "2026-12-21").expect(label);
            assert_eq!(p.why, Why::Label(label.to_string()));
        }
    }

    #[test]
    fn a_labelled_issue_wakes_only_for_someone_elses_comment() {
        let mut i = checked();
        i["labels"] = json!(["Backlog"]);
        i["notes"].as_array_mut().unwrap().extend([
            note(6, "me", false, "note to self"),
            note(7, "bot", true, "changed title"),
        ]);
        assert!(decide_on(&i, "2026-12-21").is_some());
        i["notes"]
            .as_array_mut()
            .unwrap()
            .push(note(8, "alice", false, "when will this land?"));
        assert_eq!(decide_on(&i, "2026-12-21"), None);
    }

    #[test]
    fn a_new_labelled_issue_wakes_for_a_question_asked_after_it_was_parked() {
        let mut i = checked();
        i["_notes"] = json!({});
        i["labels"] = json!(["Backlog"]);
        let p = decide_on(&i, "2026-12-21").unwrap();
        assert_eq!(p.notes_through, 5);
        i["_notes"]["loop_parked_note_id"] = json!(p.notes_through);
        assert!(decide_on(&i, "2026-12-22").is_some());
        i["notes"]
            .as_array_mut()
            .unwrap()
            .push(note(9, "alice", false, "can you look at this?"));
        assert_eq!(decide_on(&i, "2026-12-22"), None);
    }

    #[test]
    fn a_project_can_replace_the_labels() {
        let project = json!({"park_labels": ["Later"]});
        let mut i = checked();
        i["_notes"] = json!({});
        i["labels"] = json!(["Backlog"]);
        assert_eq!(
            decide(&i, "me", &park_labels(&project), day("2026-12-21")),
            None
        );
        i["labels"] = json!(["later"]);
        assert!(decide(&i, "me", &park_labels(&project), day("2026-12-21")).is_some());
        assert_eq!(park_labels(&json!({})), defaults());
    }

    #[test]
    fn a_pending_review_reminder_keeps_the_issue_running() {
        let mut i = checked();
        i["_notes"]["awaiting_review_since"] = json!("2026-12-18");
        assert_eq!(decide_on(&i, "2026-12-21"), None);
        i["_notes"]["awaiting_review_reminded"] = json!(true);
        assert!(decide_on(&i, "2026-12-21").is_some());
    }

    #[test]
    fn a_closed_issue_is_never_parked() {
        let mut i = checked();
        i["state"] = json!("closed");
        assert_eq!(decide_on(&i, "2026-12-21"), None);
    }
}
