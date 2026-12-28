//! Bots: named AI teammates, each with a job, the read-only tools it may use
//! and its own memory. A Bot is `<home>/bots/<id>/bot.json`; this module owns
//! what it may hold and every write to it, [`memory`] what it remembers,
//! [`conversation`] its messages, [`files`] what the user attached to them, [`turn`] the prompt and command of a reply,
//! [`gate`] what it may do while it replies and [`routines`] what it does on a
//! schedule.

pub mod conversation;
pub mod extract;
pub mod files;
pub mod gate;
pub mod memory;
pub mod routines;
pub mod turn;

pub use crate::chat_tools::office::MAX_NAME_CHARS;

use crate::chat_tools::office;
use crate::custom_loops::READ_TOOLS;
use crate::file_lock::FileLock;
use crate::settings_store::atomic_write_json;
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MAX_BOTS: usize = 20;
pub const MAX_JOB_CHARS: usize = 4000;
pub const MAX_TOOLS: usize = 12;
pub const MIN_BUDGET_USD: f64 = 0.10;
pub const MAX_BUDGET_USD: f64 = 5.0;
pub const DEFAULT_BUDGET_USD: f64 = 0.50;

/// The colors of a Bot's icon, which is white: name and value.
pub const COLORS: [(&str, &str); 8] = [
    ("violet", "#5B4BC4"),
    ("blue", "#0A6FE0"),
    ("teal", "#0B7F86"),
    ("green", "#26803B"),
    ("orange", "#B35300"),
    ("red", "#C4314F"),
    ("magenta", "#A23BA8"),
    ("gray", "#5E6472"),
];

const ID_PREFIX: &str = "bot-";

/// The model the user picked for a Bot's replies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Model {
    /// `claude` or `codex`: only these can be held to one command.
    pub cli: String,
    pub name: String,
}

/// What `bot.json` holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bot {
    pub id: String,
    pub name: String,
    pub job: String,
    pub tools: Vec<String>,
    /// The cost limit of one reply.
    pub budget_usd: f64,
    /// The Office employee it is (`E1`-`E5`), if any.
    pub office_id: Option<String>,
    /// The name of one of [`COLORS`]; see [`Bot::color`].
    pub color: Option<String>,
    /// `None` is the chosen CLI's default. Routines never use it.
    pub model: Option<Model>,
    pub created_at: String,
    pub last_read_at: Option<String>,
}

impl Bot {
    /// The name and value of its color: the one chosen, or else one its id gives.
    pub fn color(&self) -> (&'static str, &'static str) {
        let chosen = COLORS
            .into_iter()
            .find(|(name, _)| self.color.as_deref() == Some(*name));
        chosen.unwrap_or_else(|| {
            COLORS[self.id.bytes().map(usize::from).sum::<usize>() % COLORS.len()]
        })
    }
}

/// What the user decides about a Bot.
#[derive(Debug, Clone, PartialEq)]
pub struct BotDraft {
    pub name: String,
    pub job: String,
    pub tools: Vec<String>,
    pub budget_usd: f64,
    pub office_id: Option<String>,
    pub color: Option<String>,
}

impl BotDraft {
    pub fn validate(&self) -> Result<(), String> {
        office::checked_name(&self.name)?;
        let job = self.job.trim();
        if job.is_empty() {
            return Err("Write the job: what should it do?".into());
        }
        if job.chars().count() > MAX_JOB_CHARS {
            return Err(format!(
                "The job can have at most {MAX_JOB_CHARS} characters"
            ));
        }
        if self.tools.is_empty() {
            return Err("Choose at least one thing it can use".into());
        }
        if self.tools.len() > MAX_TOOLS {
            return Err(format!("It can use at most {MAX_TOOLS} tools"));
        }
        if let Some(bad) = self
            .tools
            .iter()
            .find(|t| !READ_TOOLS.contains(&t.as_str()))
        {
            return Err(format!(
                "{bad} cannot be used by a Bot; choose from {}",
                READ_TOOLS.join(", ")
            ));
        }
        if !(MIN_BUDGET_USD..=MAX_BUDGET_USD).contains(&self.budget_usd) {
            return Err(format!(
                "The limit per reply must be between ${MIN_BUDGET_USD:.2} and ${MAX_BUDGET_USD:.0}"
            ));
        }
        if let Some(seat) = &self.office_id {
            if !office::DEFAULT_NAMES.iter().any(|(id, _)| id == seat) {
                return Err(format!("{seat} is not an Office seat"));
            }
        }
        if let Some(color) = &self.color {
            if !COLORS.iter().any(|(name, _)| name == color) {
                return Err("Choose one of the colors".into());
            }
        }
        Ok(())
    }

    /// Writes the user's choices onto `bot`.
    fn apply(&self, bot: &mut Bot) {
        bot.name = self.name.trim().into();
        bot.job = self.job.trim().into();
        bot.tools = Vec::new();
        for t in &self.tools {
            if !bot.tools.contains(t) {
                bot.tools.push(t.clone());
            }
        }
        bot.budget_usd = self.budget_usd;
        bot.office_id = self.office_id.clone();
        bot.color = self.color.clone();
    }
}

/// Whether `id` has the shape of a Bot id, and so is safe in a path.
pub fn valid_id(id: &str) -> bool {
    id.strip_prefix(ID_PREFIX).is_some_and(|rest| {
        (1..=60).contains(&rest.len())
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

/// The name in lower-case ASCII with dashes; empty when it has no such letters.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').into()
}

fn timestamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub(crate) fn gone(id: &str) -> String {
    format!("There is no Bot {id}; it may have been deleted")
}

/// A lock in the folder of the Bot `id` that could not be opened: the folder is
/// not there once the Bot was deleted.
fn lock_failed(id: &str, e: std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => gone(id),
        _ => e.to_string(),
    }
}

/// The places Bots live in.
#[derive(Debug, Clone)]
pub struct Bots {
    /// The per-machine config directory.
    pub home: PathBuf,
    /// The checkout, for conversations under `outputs/`.
    pub repo_root: PathBuf,
}

impl Bots {
    pub fn live() -> Bots {
        Bots {
            home: crate::config::home_dir(),
            repo_root: crate::runner_util::repo_root(),
        }
    }

    fn root(&self) -> PathBuf {
        self.home.join("bots")
    }

    /// Where the Bot's files are. `id` must be a [`valid_id`].
    pub fn dir(&self, id: &str) -> PathBuf {
        self.root().join(id)
    }

    /// Where the Bot's conversation is.
    pub fn output_dir(&self, id: &str) -> PathBuf {
        self.repo_root.join("outputs").join("bots").join(id)
    }

    pub fn get(&self, id: &str) -> Option<Bot> {
        if !valid_id(id) {
            return None;
        }
        let text = std::fs::read_to_string(self.dir(id).join("bot.json")).ok()?;
        let mut bot: Bot = serde_json::from_str(&text).ok()?;
        bot.id = id.into();
        Some(bot)
    }

    /// Every Bot, oldest first.
    pub fn list(&self) -> Vec<Bot> {
        let mut all: Vec<Bot> = std::fs::read_dir(self.root())
            .into_iter()
            .flatten()
            .filter_map(|e| self.get(e.ok()?.file_name().to_str()?))
            .collect();
        all.sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
        all
    }

    /// The lock every create, update and delete holds. Taken before the one on
    /// the Office's names, never after it.
    fn lock(&self) -> Result<FileLock, String> {
        FileLock::exclusive(&self.root().join(".lock")).map_err(|e| e.to_string())
    }

    /// Runs `f` under `lock`, a file in the folder of the Bot `id`. Refused when
    /// the Bot is gone, also when it went during the wait; its folder is never made
    /// again for the lock.
    fn locked<T>(
        &self,
        id: &str,
        lock: &Path,
        f: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let exists = || self.get(id).map(drop).ok_or_else(|| gone(id));
        exists()?;
        let _lock = FileLock::exclusive_in_place(lock).map_err(|e| lock_failed(id, e))?;
        exists()?;
        f()
    }

    fn write(&self, bot: &Bot) -> Result<(), String> {
        let value = serde_json::to_value(bot).map_err(|e| e.to_string())?;
        atomic_write_json(&value, &self.dir(&bot.id).join("bot.json")).map_err(|e| e.to_string())
    }

    fn seat_is_free(&self, seat: Option<&str>, id: &str) -> Result<(), String> {
        let Some(seat) = seat else { return Ok(()) };
        match self
            .list()
            .into_iter()
            .find(|b| b.id != id && b.office_id.as_deref() == Some(seat))
        {
            Some(other) => Err(format!("{} already sits there", other.name)),
            None => Ok(()),
        }
    }

    /// Writes `bot`, then the Office's `names`. When those cannot be written,
    /// puts back `old` (or removes a new Bot), so an error means no change.
    fn commit(&self, old: Option<&Bot>, bot: &Bot, names: &[(&str, &str)]) -> Result<(), String> {
        let written = self
            .write(bot)
            .and_then(|()| office::set_names(&self.home, names));
        if written.is_err() {
            // Best effort: the error to report is the one that got us here.
            let _ = match old {
                Some(old) => self.write(old),
                None => std::fs::remove_dir_all(self.dir(&bot.id)).map_err(|e| e.to_string()),
            };
        }
        written
    }

    /// The first free id for `name`: `bot-mia`, `bot-mia-2`, ... or `bot-1`,
    /// `bot-2`, ... when the name gives no slug.
    fn new_id(&self, name: &str) -> String {
        let slug = slug(name);
        // A conversation left behind must not pass to a new Bot.
        let free = |id: &String| !self.dir(id).exists() && !self.output_dir(id).exists();
        let id = if slug.is_empty() {
            (1..).map(|i| format!("{ID_PREFIX}{i}")).find(free)
        } else {
            let base = format!("{ID_PREFIX}{slug}");
            std::iter::once(base.clone())
                .chain((2..).map(|i| format!("{base}-{i}")))
                .find(free)
        };
        id.unwrap_or_default()
    }

    pub fn create(&self, draft: &BotDraft, now: DateTime<Utc>) -> Result<Bot, String> {
        draft.validate()?;
        let _lock = self.lock()?;
        if self.list().len() >= MAX_BOTS {
            return Err(format!(
                "There are already {MAX_BOTS} Bots; delete one first"
            ));
        }
        let mut bot = Bot {
            id: self.new_id(&draft.name),
            name: String::new(),
            job: String::new(),
            tools: Vec::new(),
            budget_usd: DEFAULT_BUDGET_USD,
            office_id: None,
            color: None,
            model: None,
            created_at: timestamp(now),
            last_read_at: None,
        };
        draft.apply(&mut bot);
        self.seat_is_free(bot.office_id.as_deref(), &bot.id)?;
        let seat = bot.office_id.as_deref();
        let names: Vec<_> = seat.map(|s| (s, bot.name.as_str())).into_iter().collect();
        self.commit(None, &bot, &names)?;
        Ok(bot)
    }

    /// Replaces what the user decided; the id and the dates stay.
    pub fn update(&self, id: &str, draft: &BotDraft) -> Result<Bot, String> {
        draft.validate()?;
        let _lock = self.lock()?;
        let old = self.get(id).ok_or_else(|| gone(id))?;
        let mut bot = old.clone();
        draft.apply(&mut bot);
        let seat = bot.office_id.as_deref();
        self.seat_is_free(seat, id)?;
        let mut names: Vec<_> = seat.map(|s| (s, bot.name.as_str())).into_iter().collect();
        // A seat left for another one gets its own name back, or two
        // colleagues would carry the Bot's.
        if let (Some(from), Some(to)) = (old.office_id.as_deref(), seat) {
            if from != to {
                names.extend(office::default_name(from).map(|name| (from, name)));
            }
        }
        self.commit(Some(&old), &bot, &names)?;
        Ok(bot)
    }

    /// Sets the model of the next replies. Refused during one.
    pub fn set_model(&self, id: &str, model: Option<Model>) -> Result<Bot, String> {
        let known = |m: &Model| {
            matches!(m.cli.as_str(), "claude" | "codex") && crate::models::is_valid_name(&m.name)
        };
        if !model.as_ref().is_none_or(known) {
            return Err("That model cannot be used here".into());
        }
        let _busy = conversation::try_busy(self, id)?.ok_or(conversation::STILL_REPLYING)?;
        let _lock = self.lock()?;
        let mut bot = self.get(id).ok_or_else(|| gone(id))?;
        bot.model = model;
        self.write(&bot)?;
        Ok(bot)
    }

    /// Removes the Bot's folder, for [`routines::delete_bot`]. It is renamed first:
    /// someone who waits for a lock in it must not add a file while it is emptied.
    fn remove(&self, id: &str) -> Result<(), String> {
        let away = self
            .root()
            .join(format!(".deleted-{}", uuid::Uuid::new_v4().simple()));
        std::fs::rename(self.dir(id), &away)
            .map_err(|e| format!("could not delete the Bot: {e}"))?;
        std::fs::remove_dir_all(&away)
            .map_err(|e| format!("the Bot is deleted, but not all of {}: {e}", away.display()))
    }

    /// Records that the user has seen the conversation.
    pub fn mark_read(&self, id: &str, now: DateTime<Utc>) {
        // Best effort: a failure only leaves the unread dot.
        let Ok(_lock) = self.lock() else { return };
        if let Some(mut bot) = self.get(id) {
            bot.last_read_at = Some(timestamp(now));
            let _ = self.write(&bot);
        }
    }

    /// Renames the employee on the seat `pick` chooses, given the seats Bots
    /// hold, and the Bot sitting there. Gives back the seat.
    pub(crate) fn rename_seat(
        &self,
        pick: impl FnOnce(&[String]) -> Result<&'static str, String>,
        name: &str,
    ) -> Result<&'static str, String> {
        let name = office::checked_name(name)?;
        let _lock = self.lock()?;
        let all = self.list();
        let seats: Vec<String> = all.iter().filter_map(|b| b.office_id.clone()).collect();
        let seat = pick(&seats)?;
        match all.iter().find(|b| b.office_id.as_deref() == Some(seat)) {
            Some(old) => {
                let mut bot = old.clone();
                bot.name = name.into();
                self.commit(Some(old), &bot, &[(seat, name)])?;
            }
            None => office::set_name(&self.home, seat, name)?,
        }
        Ok(seat)
    }
}

#[cfg(test)]
mod tests;
