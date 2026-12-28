//! What a Bot remembers: `<home>/bots/<id>/memory.json`, as
//! `{"kept": [...], "waiting": [...]}`. Only `kept` entries may reach a prompt;
//! a `waiting` one is a proposal the user has not pressed Keep on.

use super::{timestamp, Bots};
use crate::file_lock::lock_path_for;
use crate::settings_store::atomic_write_json;
use chrono::Utc;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const MAX_ENTRIES: usize = 100;
pub const MAX_TEXT_CHARS: usize = 300;

/// Who wrote a memory.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Bot,
    User,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub text: String,
    pub created_at: String,
    pub source: Source,
}

#[derive(Default, Serialize, Deserialize)]
struct Memory {
    #[serde(default)]
    kept: Vec<Entry>,
    #[serde(default)]
    waiting: Vec<Entry>,
}

fn path(bots: &Bots, bot: &str) -> PathBuf {
    bots.dir(bot).join("memory.json")
}

/// Empty when there is no file; an error when there is one that cannot be read,
/// so that no write replaces it.
fn read(path: &Path) -> Result<Memory, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| broken(path, e)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Memory::default()),
        Err(e) => Err(broken(path, e)),
    }
}

fn broken(path: &Path, why: impl std::fmt::Display) -> String {
    format!("Cannot read {}: {why}", path.display())
}

fn load(bots: &Bots, bot: &str) -> Memory {
    if bots.get(bot).is_none() {
        return Memory::default();
    }
    read(&path(bots, bot)).unwrap_or_else(|why| {
        eprintln!("{why}");
        Memory::default()
    })
}

/// Runs `f` under the lock on the Bot's memory.
pub(super) fn locked<T>(
    bots: &Bots,
    bot: &str,
    f: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    bots.locked(bot, &lock_path_for(&path(bots, bot)), f)
}

/// Reads, changes and writes the Bot's memory under its lock.
fn change<T>(
    bots: &Bots,
    bot: &str,
    f: impl FnOnce(&mut Memory) -> Result<T, String>,
) -> Result<T, String> {
    let path = path(bots, bot);
    locked(bots, bot, || {
        let mut memory = read(&path)?;
        let out = f(&mut memory)?;
        let value = serde_json::to_value(&memory).map_err(|e| e.to_string())?;
        atomic_write_json(&value, &path).map_err(|e| e.to_string())?;
        Ok(out)
    })
}

/// Characters nobody sees, or that change the order of the others: with them the
/// text the user agrees to is not the text that is stored. By property, so that
/// none has to be known by name; those listed draw nothing but have neither. The
/// three left out are needed in some writing, see [`joined`].
fn hidden() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(concat!(
            r"[[\p{C}\p{Default_Ignorable_Code_Point}",
            r"\x{2800}\x{FFFC}\x{13441}\x{13442}\x{16FE4}\x{1D159}\x{FA2E}\x{FA2F}]",
            r"--[\x{200C}\x{200D}\x{FE0F}]]"
        ))
        .expect("static regex")
    })
}

/// Where an invisible character belongs to what is seen: the emoji style U+FE0F
/// after an emoji or symbol, or in a keycap; the joiner U+200D between two emoji;
/// U+200C between two letters that are not ASCII, as Persian has it.
fn joined() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let emoji = r"\p{Extended_Pictographic}[\x{FE0F}\p{Emoji_Modifier}]?";
        let letter = r"[\p{L}--[a-zA-Z]]";
        Regex::new(&format!(
            r"{emoji}(?:\x{{200D}}{emoji})*|[0-9#*]\x{{FE0F}}\x{{20E3}}|{letter}(?:\x{{200C}}{letter})+"
        ))
        .expect("static regex")
    })
}

/// Whether `text` has something [`hidden`], or a joiner where [`joined`] has none.
pub(super) fn has_hidden(text: &str) -> bool {
    let joiner = |c: char| matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0f}');
    hidden().is_match(text) || joined().replace_all(text, "").chars().any(joiner)
}

/// `text` as it is stored: one line, with single spaces.
fn checked(text: &str) -> Result<String, String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if has_hidden(&text) {
        return Err("A memory cannot contain hidden characters".into());
    }
    if text.is_empty() || text.chars().count() > MAX_TEXT_CHARS {
        return Err(format!(
            "A memory must be 1-{MAX_TEXT_CHARS} characters long"
        ));
    }
    Ok(text)
}

fn room(list: &[Entry]) -> Result<(), String> {
    if list.len() >= MAX_ENTRIES {
        return Err(format!(
            "There are already {MAX_ENTRIES} memories; delete one first"
        ));
    }
    Ok(())
}

fn entry(text: &str, source: Source) -> Entry {
    Entry {
        id: uuid::Uuid::new_v4().simple().to_string()[..8].into(),
        text: text.into(),
        created_at: timestamp(Utc::now()),
        source,
    }
}

fn take(list: &mut Vec<Entry>, id: &str) -> Result<Entry, String> {
    match list.iter().position(|e| e.id == id) {
        Some(i) => Ok(list.remove(i)),
        None => Err("That memory is no longer there".into()),
    }
}

/// Why the Bot's memory cannot be read, if so; [`list`] and [`waiting`] are then
/// just empty.
pub fn check(bots: &Bots, bot: &str) -> Result<(), String> {
    match bots.get(bot) {
        Some(_) => read(&path(bots, bot)).map(drop),
        None => Ok(()),
    }
}

/// The memories in force.
pub fn list(bots: &Bots, bot: &str) -> Vec<Entry> {
    load(bots, bot).kept
}

/// The proposals waiting for Keep or Discard.
pub fn waiting(bots: &Bots, bot: &str) -> Vec<Entry> {
    load(bots, bot).waiting
}

/// Remembers `text` at once. Text already kept gives back its entry.
pub fn save(bots: &Bots, bot: &str, text: &str, source: Source) -> Result<Entry, String> {
    save_after(bots, bot, text, source, |_| Ok(()))
}

/// [`save`], once `before` has run on an entry that was not kept yet; its error
/// saves nothing.
pub(super) fn save_after(
    bots: &Bots,
    bot: &str,
    text: &str,
    source: Source,
    before: impl FnOnce(&Entry) -> Result<(), String>,
) -> Result<Entry, String> {
    let text = checked(text)?;
    change(bots, bot, |m| {
        if let Some(had) = m.kept.iter().find(|e| e.text == text) {
            return Ok(had.clone());
        }
        room(&m.kept)?;
        let new = match m.waiting.iter().position(|e| e.text == text) {
            Some(i) => m.waiting.remove(i),
            None => entry(&text, source),
        };
        before(&new)?;
        m.kept.push(new.clone());
        Ok(new)
    })
}

/// Holds `text` until the user keeps it. Text already held or kept gives back
/// its entry.
pub fn propose(bots: &Bots, bot: &str, text: &str) -> Result<Entry, String> {
    propose_after(bots, bot, text, |_| Ok(()))
}

/// [`propose`], once `before` has run on an entry that is not kept, also one
/// already held; its error holds nothing new.
pub(super) fn propose_after(
    bots: &Bots,
    bot: &str,
    text: &str,
    before: impl FnOnce(&Entry) -> Result<(), String>,
) -> Result<Entry, String> {
    let text = checked(text)?;
    change(bots, bot, |m| {
        if let Some(had) = m.kept.iter().find(|e| e.text == text) {
            return Ok(had.clone());
        }
        if let Some(held) = m.waiting.iter().find(|e| e.text == text) {
            before(held)?;
            return Ok(held.clone());
        }
        room(&m.kept)?;
        room(&m.waiting)?;
        let new = entry(&text, Source::Bot);
        before(&new)?;
        m.waiting.push(new.clone());
        Ok(new)
    })
}

/// The user pressed Keep.
pub fn keep(bots: &Bots, bot: &str, id: &str) -> Result<(), String> {
    change(bots, bot, |m| {
        let kept = take(&mut m.waiting, id)?;
        room(&m.kept)?;
        m.kept.push(kept);
        Ok(())
    })
}

/// The user pressed Discard.
pub fn discard(bots: &Bots, bot: &str, id: &str) -> Result<(), String> {
    change(bots, bot, |m| take(&mut m.waiting, id).map(drop))
}

/// Forgets a kept memory.
pub fn remove(bots: &Bots, bot: &str, id: &str) -> Result<(), String> {
    remove_after(bots, bot, id, |_| Ok(()))
}

/// Forgets a kept memory once `before` has run on it; its error keeps it.
pub(super) fn remove_after(
    bots: &Bots,
    bot: &str,
    id: &str,
    before: impl FnOnce(&Entry) -> Result<(), String>,
) -> Result<(), String> {
    change(bots, bot, |m| before(&take(&mut m.kept, id)?))
}

pub fn edit(bots: &Bots, bot: &str, id: &str, text: &str) -> Result<(), String> {
    let text = checked(text)?;
    change(bots, bot, |m| {
        if m.kept.iter().any(|e| e.id != id && e.text == text) {
            return Err("There is already a memory with that text".into());
        }
        let found = m.kept.iter_mut().find(|e| e.id == id);
        found.ok_or("That memory is no longer there")?.text = text;
        Ok(())
    })
}

#[cfg(test)]
mod check_tests {
    use super::*;

    #[test]
    fn only_a_file_that_cannot_be_read_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let bots = Bots {
            home: dir.path().join("home"),
            repo_root: dir.path().join("repo"),
        };
        let draft = crate::bots::BotDraft {
            name: "Mia".into(),
            job: "x".into(),
            tools: vec!["web.search".into()],
            budget_usd: 0.5,
            office_id: None,
            color: None,
        };
        let id = bots.create(&draft, Utc::now()).unwrap().id;
        assert_eq!(check(&bots, &id), Ok(()), "there is none yet");
        save(&bots, &id, "Likes tea", Source::User).unwrap();
        assert_eq!(check(&bots, &id), Ok(()));
        std::fs::write(path(&bots, &id), "{broken").unwrap();
        let why = check(&bots, &id).unwrap_err();
        assert!(why.starts_with("Cannot read ") && why.contains("memory.json"));
        assert_eq!(check(&bots, "bot-gone"), Ok(()));
        assert_eq!(check(&bots, "../x"), Ok(()));
    }
}
