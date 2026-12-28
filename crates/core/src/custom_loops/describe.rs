//! What a custom automation will do, in words. The chat card, the Mac app's
//! approval text and the form all say it from here, so they cannot differ.

use super::{runs_per_week, Draft};
use crate::connectors::Account;
use crate::loops_config::{py_str, py_truthy};
use serde_json::{Map, Value};

/// Translates a text and fills in its `{name}`s.
pub type Tr<'a> = &'a dyn Fn(&str, &[(&str, &str)]) -> String;

/// [`Tr`] for English.
pub fn english(text: &str, vars: &[(&str, &str)]) -> String {
    vars.iter().fold(text.to_string(), |out, (k, v)| {
        out.replace(&format!("{{{k}}}"), v)
    })
}

/// One line of the description; `old` is set when an edit changes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Fact {
    pub name: String,
    pub value: String,
    pub old: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub label: String,
    pub facts: Vec<Fact>,
    /// Things to know before saying yes.
    pub notes: Vec<String>,
}

/// Every text [`facts`] and [`schedule_text`] pass to a [`Tr`].
pub const TEXTS: [&str; 38] = [
    "Name",
    "About",
    "When",
    "Does",
    "Can use",
    "Sends to",
    "Limit",
    "Only when you run it",
    "{tools} (read only)",
    "Slack (default)",
    "This conversation",
    "${cost} per run",
    "${cost} per run, up to ${week} a week",
    "10 minutes per run (Codex does not report its cost); ${cost} per run on Claude",
    "Results may include your mail or calendar",
    "Runs on Claude: {cli} cannot be limited to reading",
    "GitLab",
    "GitHub",
    "Mail",
    "Calendar",
    "Feeds",
    "Web search",
    "Project profiles",
    "Every {minutes} minutes",
    "Every hour",
    "Every {hours} hours",
    "Monthly on day {day} at {time}",
    "Daily at {time}",
    "Weekdays at {time}",
    "No days selected",
    "{days} at {time}",
    "Mon",
    "Tue",
    "Wed",
    "Thu",
    "Fri",
    "Sat",
    "Sun",
];

/// Tool-name prefix and what people call it.
pub const SOURCES: [(&str, &str); 7] = [
    ("gitlab.", "GitLab"),
    ("github.", "GitHub"),
    ("mail.", "Mail"),
    ("calendar.", "Calendar"),
    ("rss.", "Feeds"),
    ("web.", "Web search"),
    ("project_profile.", "Project profiles"),
];

pub fn reads_mail_or_calendar(tools: &[String]) -> bool {
    tools
        .iter()
        .any(|t| t.starts_with("mail.") || t.starts_with("calendar."))
}

fn to_int(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::Bool(b) => Some(i64::from(*b)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// When a (non-empty) schedule runs, e.g. "Weekdays at 09:00".
pub fn schedule_text(schedule: &Map<String, Value>, tr: Tr) -> String {
    let frequency = match schedule.get("frequency").and_then(Value::as_str) {
        Some(f @ ("daily" | "weekly" | "monthly" | "hourly")) => f,
        _ if schedule.get("weekdays").and_then(Value::as_str) == Some("all") => "daily",
        _ => "weekly",
    };
    let part = |key: &str, default: i64| match schedule.get(key) {
        None => Some(default),
        v => to_int(v),
    };
    let time = match (part("hour", 9), part("minute", 0)) {
        (Some(h), Some(m)) => format!("{h:02}:{m:02}"),
        _ => "09:00".to_string(),
    };
    let set = |k: &str| schedule.get(k).filter(|v| py_truthy(v)).map(py_str);
    if frequency == "hourly" {
        if let Some(minutes) = set("interval_minutes") {
            return tr("Every {minutes} minutes", &[("minutes", &minutes)]);
        }
        let hours = set("interval_hours").unwrap_or_else(|| "4".into());
        if hours == "1" {
            return tr("Every hour", &[]);
        }
        return tr("Every {hours} hours", &[("hours", &hours)]);
    }
    if frequency == "monthly" {
        let day = set("day").unwrap_or_else(|| "1".into());
        return tr(
            "Monthly on day {day} at {time}",
            &[("day", &day), ("time", &time)],
        );
    }
    let daily = || tr("Daily at {time}", &[("time", &time)]);
    let Some(Value::Array(weekdays)) = schedule.get("weekdays") else {
        return daily();
    };
    let days: Option<Vec<i64>> = weekdays.iter().map(|d| to_int(Some(d))).collect();
    let (Some(mut days), "weekly") = (days, frequency) else {
        return daily();
    };
    days.sort_unstable();
    days.dedup();
    if days == [1, 2, 3, 4, 5, 6, 7] {
        return daily();
    }
    if days == [1, 2, 3, 4, 5] {
        return tr("Weekdays at {time}", &[("time", &time)]);
    }
    if days.is_empty() {
        return tr("No days selected", &[]);
    }
    let names = ["", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let labels = days
        .iter()
        .filter(|d| (1..=7).contains(*d))
        .map(|d| tr(names[*d as usize], &[]))
        .collect::<Vec<_>>()
        .join(", ");
    tr("{days} at {time}", &[("days", &labels), ("time", &time)])
}

pub(crate) fn when(draft: &Draft, tr: Tr) -> String {
    match draft.schedule.as_ref().and_then(Value::as_object) {
        Some(s) if !s.is_empty() => schedule_text(s, tr),
        _ => tr("Only when you run it", &[]),
    }
}

fn sources(draft: &Draft, tr: Tr) -> String {
    let names: Vec<String> = SOURCES
        .iter()
        .filter(|(prefix, _)| draft.tools.iter().any(|t| t.starts_with(prefix)))
        .map(|(_, name)| tr(name, &[]))
        .collect();
    tr("{tools} (read only)", &[("tools", &names.join(", "))])
}

fn targets(draft: &Draft, accounts: &[Account], tr: Tr) -> String {
    if draft.notify.is_empty() {
        let place = match draft.bot {
            Some(_) => "This conversation",
            None => "Slack (default)",
        };
        return tr(place, &[]);
    }
    let names: Vec<String> = draft
        .notify
        .iter()
        .map(|id| match accounts.iter().find(|a| &a.id == id) {
            Some(a) if !a.label.is_empty() && a.label != *id => format!("{} ({id})", a.label),
            _ => id.clone(),
        })
        .collect();
    names.join(", ")
}

/// The most one run, and one week of its schedule, can cost.
pub fn limit(draft: &Draft, cli: &str, tr: Tr) -> String {
    let cost = format!("{:.2}", draft.budget_usd);
    if cli == "codex" {
        // Said although Codex ignores it: it applies once the CLI is changed.
        return tr(
            "10 minutes per run (Codex does not report its cost); ${cost} per run on Claude",
            &[("cost", &cost)],
        );
    }
    match runs_per_week(draft.schedule.as_ref()) {
        Some(runs) => {
            let week = format!("{:.2}", draft.budget_usd * f64::from(runs));
            tr(
                "${cost} per run, up to ${week} a week",
                &[("cost", &cost), ("week", &week)],
            )
        }
        None => tr("${cost} per run", &[("cost", &cost)]),
    }
}

/// Said when the chosen CLI is not the one custom automations run on.
pub fn cli_note(cli: &str, tr: Tr) -> Option<String> {
    (crate::loop_plugins::custom::custom_cli(cli) != cli).then(|| {
        tr(
            "Runs on Claude: {cli} cannot be limited to reading",
            &[("cli", crate::chat::chat_cli_name(cli))],
        )
    })
}

/// Everything `draft` will do. With `old`, only what differs from it.
pub fn facts(draft: &Draft, old: Option<&Draft>, accounts: &[Account], cli: &str, tr: Tr) -> Facts {
    let lines = |d: &Draft| {
        [
            ("Name", d.label.clone()),
            ("When", when(d, tr)),
            ("Does", d.instructions.clone()),
            ("Can use", sources(d, tr)),
            ("Sends to", targets(d, accounts, tr)),
            ("Limit", limit(d, cli, tr)),
            ("About", d.description.clone()),
        ]
    };
    let before = old.map(&lines);
    let facts = lines(draft)
        .into_iter()
        .enumerate()
        .filter_map(|(i, (name, value))| {
            let fact = |old| Fact {
                name: tr(name, &[]),
                value: value.clone(),
                old,
            };
            match &before {
                // The name is the card's title, and an empty line says nothing.
                None => (name != "Name" && !value.is_empty()).then(|| fact(None)),
                Some(b) if b[i].1 != value => Some(fact(Some(b[i].1.clone()))),
                // Two lists of tools can read the same: a change is never hidden.
                Some(_) if name == "Can use" && old.is_some_and(|o| o.tools != draft.tools) => {
                    Some(Fact {
                        name: tr(name, &[]),
                        value: draft.tools.join(", "),
                        old: old.map(|o| o.tools.join(", ")),
                    })
                }
                Some(_) => None,
            }
        })
        .collect();
    let mut notes = Vec::new();
    if reads_mail_or_calendar(&draft.tools) {
        notes.push(tr("Results may include your mail or calendar", &[]));
    }
    notes.extend(cli_note(cli, tr));
    Facts {
        label: old.unwrap_or(draft).label.clone(),
        facts,
        notes,
    }
}

impl Facts {
    /// As plain text, one fact per line.
    pub fn text(&self) -> String {
        let mut out = vec![self.label.clone()];
        out.extend(self.facts.iter().map(|f| match &f.old {
            Some(old) => format!("{}: {old} \u{2192} {}", f.name, f.value),
            None => format!("{}: {}", f.name, f.value),
        }));
        out.extend(self.notes.iter().cloned());
        out.join("\n")
    }
}
