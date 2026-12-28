//! The files the user attached to a Bot's conversation, each in a folder of its own at
//! `<conversation>/files/<id>/`: the original, what the Bot reads of it, and `file.json`.

use super::extract::{self, Kind, Tools};
use super::{conversation, timestamp, Bots};
use crate::settings_store::atomic_write_json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

pub const MAX_PER_MESSAGE: usize = 5;
pub const MAX_BYTES: usize = 20_000_000;
/// All files of a conversation together.
const MAX_TOTAL: u64 = 100_000_000;
const MAX_NAME_CHARS: usize = 200;
/// How much of a text the Bot reads at a time.
pub const PART_CHARS: usize = 8000;

pub const TOO_LARGE: &str = "A file can have at most 20 MB.";
pub const FULL: &str =
    "The files of a conversation can have at most 100 MB together. Start a new conversation.";
pub const TOO_MANY: &str = "A message can have at most 5 files.";
pub const SENT: &str = "This file belongs to a message already.";
pub const GONE: &str = "This file is no longer there. Attach it again.";
pub const NEW_CONVERSATION: &str =
    "A new conversation started while the file was read. Attach it again.";

/// Names the conversation the files belong to: a new one has another content.
const CONVERSATION: &str = "conversation";
/// Before the id, while a file is being read.
const UNFINISHED: &str = ".new-";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct File {
    pub id: String,
    /// The user's name for it: only shown, never a path.
    pub name: String,
    pub kind: Kind,
    /// Of the original, in bytes.
    pub size: u64,
    /// Its text was too long to keep whole.
    pub cut: bool,
    pub created_at: String,
    /// It belongs to a message.
    pub sent: bool,
}

fn dir(bots: &Bots, bot: &str) -> PathBuf {
    bots.output_dir(bot).join("files")
}

/// The folder of the file `id`, which must be as [`add`] makes them.
fn folder(bots: &Bots, bot: &str, id: &str) -> Option<PathBuf> {
    let digit = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    let valid = super::valid_id(bot) && id.len() == 32 && id.bytes().all(digit);
    valid.then(|| dir(bots, bot).join(id))
}

pub fn get(bots: &Bots, bot: &str, id: &str) -> Option<File> {
    let text = std::fs::read_to_string(folder(bots, bot, id)?.join("file.json")).ok()?;
    serde_json::from_str(&text).ok()
}

fn list(bots: &Bots, bot: &str) -> Vec<File> {
    let entries = std::fs::read_dir(dir(bots, bot)).into_iter().flatten();
    let ids = entries.filter_map(|e| e.ok()?.file_name().into_string().ok());
    ids.filter_map(|id| get(bots, bot, &id)).collect()
}

fn write(bots: &Bots, bot: &str, file: &File) -> Result<(), String> {
    let folder = folder(bots, bot, &file.id).ok_or(GONE)?;
    write_in(&folder, file)
}

fn write_in(folder: &Path, file: &File) -> Result<(), String> {
    let value = serde_json::to_value(file).map_err(|e| e.to_string())?;
    atomic_write_json(&value, &folder.join("file.json")).map_err(|e| e.to_string())
}

/// The last part of `name`, without what could make it look like another.
fn shown_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    let clean: String = last
        .chars()
        .filter(|c| !hidden(*c))
        .take(MAX_NAME_CHARS)
        .collect();
    match clean.trim() {
        "" | "." | ".." => "file".into(),
        clean => clean.into(),
    }
}

fn private_dir(path: &Path) -> Result<(), String> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|e| format!("could not store the file: {e}"))
}

fn token(bots: &Bots, bot: &str) -> Option<String> {
    std::fs::read_to_string(dir(bots, bot).join(CONVERSATION)).ok()
}

fn room(bots: &Bots, bot: &str, size: u64) -> Result<(), String> {
    let used: u64 = list(bots, bot).iter().map(|f| f.size).sum();
    match used + size > MAX_TOTAL {
        true => Err(FULL.into()),
        false => Ok(()),
    }
}

/// Stores the file and reads it. The conversation is private from before that on. No lock
/// is held while it is read, so a [`conversation::reset`] can come in between.
pub fn add(
    bots: &Bots,
    bot: &str,
    name: &str,
    bytes: &[u8],
    tools: &Tools,
    now: DateTime<Utc>,
) -> Result<File, String> {
    if bytes.len() > MAX_BYTES {
        return Err(TOO_LARGE.into());
    }
    prune(bots, bot, now);
    let size = bytes.len() as u64;
    let id = uuid::Uuid::new_v4().simple().to_string();
    let root = dir(bots, bot);
    let unfinished = root.join(format!("{UNFINISHED}{id}"));
    let mine = conversation::locked(bots, bot, || {
        room(bots, bot, size)?;
        conversation::mark_private(bots, bot)?;
        private_dir(&unfinished)?;
        if let Some(token) = token(bots, bot) {
            return Ok(token);
        }
        let write = std::fs::write(root.join(CONVERSATION), &id);
        write.map_err(|e| format!("could not store the file: {e}"))?;
        Ok(id.clone())
    })?;
    let read = || -> Result<File, String> {
        let original = unfinished.join("original");
        std::fs::write(&original, bytes).map_err(|e| format!("could not store the file: {e}"))?;
        let done = extract::convert(tools, &original, &unfinished)?;
        let file = File {
            id: id.clone(),
            name: shown_name(name),
            kind: done.kind,
            size,
            cut: done.cut,
            created_at: timestamp(now),
            sent: false,
        };
        write_in(&unfinished, &file)?;
        extract::protect(&unfinished).map_err(|e| e.to_string())?;
        Ok(file)
    };
    let file = read();
    let stored = conversation::locked(bots, bot, || {
        if token(bots, bot) != Some(mine) {
            return Err(NEW_CONVERSATION.into());
        }
        let file = file?;
        // Again, for files that were read at the same time.
        room(bots, bot, size)?;
        std::fs::rename(&unfinished, root.join(&id))
            .map_err(|e| format!("could not store the file: {e}"))?;
        Ok(file)
    });
    if stored.is_err() {
        let _ = std::fs::remove_dir_all(&unfinished);
    }
    stored
}

/// Removes a file that belongs to no message.
pub fn remove(bots: &Bots, bot: &str, id: &str) -> Result<(), String> {
    conversation::locked(bots, bot, || {
        let file = get(bots, bot, id).ok_or(GONE)?;
        if file.sent {
            return Err(SENT.into());
        }
        let folder = folder(bots, bot, id).ok_or(GONE)?;
        std::fs::remove_dir_all(folder).map_err(|e| e.to_string())
    })
}

/// The ids of the files that belong to no message yet.
pub fn unsent(bots: &Bots, bot: &str) -> Vec<String> {
    let files = list(bots, bot).into_iter().filter(|f| !f.sent);
    files.map(|f| f.id).collect()
}

/// Gives the files `ids` to one message. All of them, or none and why.
pub fn claim(bots: &Bots, bot: &str, ids: &[String]) -> Result<Vec<File>, String> {
    if ids.len() > MAX_PER_MESSAGE {
        return Err(TOO_MANY.into());
    }
    conversation::locked(bots, bot, || {
        let mut files: Vec<File> = Vec::new();
        for id in ids {
            let file = get(bots, bot, id).ok_or(GONE)?;
            if file.sent || files.iter().any(|f| f.id == file.id) {
                return Err(SENT.into());
            }
            files.push(File { sent: true, ..file });
        }
        for file in &files {
            write(bots, bot, file)?;
        }
        Ok(files)
    })
}

/// Takes back a [`claim`]: the message could not be stored.
pub fn release(bots: &Bots, bot: &str, files: &[File]) {
    let _ = conversation::locked(bots, bot, || {
        for file in files {
            let sent = false;
            write(
                bots,
                bot,
                &File {
                    sent,
                    ..file.clone()
                },
            )?;
        }
        Ok(())
    });
}

/// What the user attached, as it was.
pub fn original(bots: &Bots, bot: &str, id: &str) -> Option<PathBuf> {
    get(bots, bot, id)?;
    Some(folder(bots, bot, id)?.join("original"))
}

/// The image the Bot sees, if the file is one.
pub fn image(bots: &Bots, bot: &str, id: &str) -> Option<PathBuf> {
    let folder = folder(bots, bot, id)?;
    let names = ["image.png", "image.jpg"].map(|name| folder.join(name));
    names.into_iter().find(|path| path.is_file())
}

/// The text of part `part`, counted from 1, and how many parts there are.
pub fn part(bots: &Bots, bot: &str, id: &str, part: usize) -> Result<(String, usize), String> {
    let folder = folder(bots, bot, id).ok_or("There is no such file in this conversation")?;
    let text = std::fs::read_to_string(folder.join("text.txt"))
        .map_err(|_| "There is no such text file in this conversation")?;
    let parts = text.chars().count().div_ceil(PART_CHARS);
    if !(1..=parts).contains(&part) {
        return Err(format!("The file has the parts 1 to {parts}"));
    }
    let from = (part - 1) * PART_CHARS;
    Ok((text.chars().skip(from).take(PART_CHARS).collect(), parts))
}

/// Removes what was attached a day ago and never sent, or never finished.
pub fn prune(bots: &Bots, bot: &str, now: DateTime<Utc>) {
    let root = dir(bots, bot);
    if !root.is_dir() {
        return;
    }
    let old = |at: DateTime<Utc>| now - at > chrono::Duration::days(1);
    let _ = conversation::locked(bots, bot, || {
        let made = |f: &File| DateTime::parse_from_rfc3339(&f.created_at).map(|t| t.to_utc());
        for file in list(bots, bot) {
            if !file.sent && made(&file).is_ok_and(old) {
                let _ = std::fs::remove_dir_all(root.join(&file.id));
            }
        }
        for entry in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            let unfinished = entry.file_name().to_string_lossy().starts_with(UNFINISHED);
            let changed = entry.metadata().and_then(|m| m.modified());
            if unfinished && changed.is_ok_and(|t| old(t.into())) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
        Ok(())
    });
}

/// Removes every file of the conversation, for [`conversation::reset`], which has the lock.
/// They are moved away first: one that is being read must not add to the folder meanwhile.
pub(super) fn delete_all(bots: &Bots, bot: &str) -> std::io::Result<()> {
    let away = bots.output_dir(bot).join("deleted-files");
    let gone_is_fine = |r: std::io::Result<()>| match r {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    };
    // From a time when this failed half way.
    gone_is_fine(std::fs::remove_dir_all(&away))?;
    gone_is_fine(std::fs::rename(dir(bots, bot), &away))?;
    gone_is_fine(std::fs::remove_dir_all(&away))
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
