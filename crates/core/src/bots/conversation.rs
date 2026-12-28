//! A Bot's one conversation, under `<repo root>/outputs/bots/<id>/`: its
//! messages, and the `private` file that says private data was read in it. Never
//! the main chat's store, whose unseen user messages the loops pick up.

use super::memory::Entry;
use super::{files, gone, lock_failed, Bots};
use crate::file_lock::{is_held, write_atomic, FileLock};
use crate::loop_plugins::custom::without_images;
use crate::messages::MessageStore;
use serde_json::{json, Value};
use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::Duration;

/// Why a [`reset`] is refused during a reply.
pub const STILL_REPLYING: &str =
    "The Bot is still replying. Wait for the reply or stop it, then try again.";
/// The tool name on the message that marks a new memory, kept or waiting.
pub const MEMORY_SAVED: &str = "memory.save";
/// The tool name on the message that shows a memory the Bot forgot.
pub const MEMORY_FORGOTTEN: &str = "memory.forget";
/// The tool name on the message that carries a routine's result.
pub const ROUTINE_RESULT: &str = "routine.result";
/// The tool name on the user's message for each file they sent with it.
pub const FILE_ATTACHED: &str = "file.attached";

/// The Bot's messages; the session of each is the Bot's id. Write the user's
/// with [`MessageStore::append_message_seen`], so no loop can pick them up.
/// `bot` must be a [`super::valid_id`].
pub fn store(bots: &Bots, bot: &str) -> MessageStore {
    MessageStore::new(bots.output_dir(bot).join("messages.json"))
}

fn private_path(bots: &Bots, bot: &str) -> PathBuf {
    bots.output_dir(bot).join("private")
}

/// Where the records of the conversation's turns are ([`super::gate`]).
pub(super) fn turns_dir(bots: &Bots, bot: &str) -> PathBuf {
    bots.output_dir(bot).join("turns")
}

/// Holds the id of the turn of the reply under way.
fn current_path(bots: &Bots, bot: &str) -> PathBuf {
    turns_dir(bots, bot).join("current")
}

/// Makes `turn` the Bot's current one. Only for the reply that has [`try_busy`]'s lock.
pub(super) fn set_turn(bots: &Bots, bot: &str, turn: &str) -> Result<(), String> {
    let write = || write_atomic(&current_path(bots, bot), turn.as_bytes());
    locked(bots, bot, || {
        write().map_err(|e| format!("could not start the reply: {e}"))
    })
}

/// Whether `turn` is the one of the reply under way. A process that outlives its reply,
/// or the server, finds the lock free, or taken by a later reply with another turn.
pub(super) fn is_turn(bots: &Bots, bot: &str, turn: &str) -> bool {
    let now = std::fs::read_to_string(current_path(bots, bot));
    now.is_ok_and(|now| now == turn) && is_busy(bots, bot)
}

/// Ends the turn under way, if any: from here on its calls change nothing. Only for the
/// one who has [`try_busy`]'s lock, or who stops that one's reply.
pub fn end_turn(bots: &Bots, bot: &str) -> Result<(), String> {
    locked(bots, bot, || {
        match std::fs::remove_file(current_path(bots, bot)) {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                Err(format!("could not end the last reply: {e}"))
            }
            _ => Ok(()),
        }
    })
}

fn exists(bots: &Bots, bot: &str) -> Result<(), String> {
    bots.get(bot).map(drop).ok_or_else(|| gone(bot))
}

/// Whether private data was read in this conversation. Yes when that cannot be
/// told.
pub fn is_private(bots: &Bots, bot: &str) -> bool {
    private_path(bots, bot).try_exists().unwrap_or(true)
}

/// Marks the conversation private, until [`reset`].
pub fn mark_private(bots: &Bots, bot: &str) -> Result<(), String> {
    exists(bots, bot)?;
    std::fs::create_dir_all(bots.output_dir(bot))
        .and_then(|()| std::fs::write(private_path(bots, bot), ""))
        .map_err(|e| format!("could not mark the conversation private: {e}"))
}

fn busy_path(bots: &Bots, bot: &str) -> PathBuf {
    bots.dir(bot).join("busy.lock")
}

/// The lock a reply holds from its first message to its end, and [`reset`] while
/// it deletes; `None` when someone has it. Taking it ends the turn of the reply before. It dies with its process, so a restart
/// leaves no Bot busy.
pub fn try_busy(bots: &Bots, bot: &str) -> Result<Option<FileLock>, String> {
    exists(bots, bot)?;
    // Again, because an [`is_busy`] somewhere may have it for an instant.
    for _ in 0..3 {
        let lock = FileLock::try_exclusive_in_place(&busy_path(bots, bot))
            .map_err(|e| lock_failed(bot, e))?;
        if lock.is_some() {
            // It may have been deleted since, with the file this lock is on; this says so.
            end_turn(bots, bot)?;
            return Ok(lock);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(None)
}

/// Whether a reply runs, in this process or another.
pub fn is_busy(bots: &Bots, bot: &str) -> bool {
    is_held(&busy_path(bots, bot))
}

/// Runs `f` while no [`reset`] can delete what it writes, and the other way round:
/// a routine marks the conversation private and adds its result in one go. It may
/// do so during a reply, so this is not the lock of [`try_busy`]. Keep `f` short.
pub fn locked<T>(
    bots: &Bots,
    bot: &str,
    f: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    bots.locked(bot, &bots.dir(bot).join("conversation.lock"), f)
}

/// Starts a new conversation: deletes the messages, the files, the turns' records and the
/// private mark. What the Bot remembers stays. Refused while the Bot is replying.
pub fn reset(bots: &Bots, bot: &str) -> Result<(), String> {
    let Some(_busy) = try_busy(bots, bot)? else {
        return Err(STILL_REPLYING.into());
    };
    locked(bots, bot, || delete_conversation(bots, bot))
}

fn delete_conversation(bots: &Bots, bot: &str) -> Result<(), String> {
    let gone_is_fine = |r: std::io::Result<()>| match r {
        Err(e) if e.kind() != ErrorKind::NotFound => {
            Err(format!("could not delete the conversation: {e}"))
        }
        _ => Ok(()),
    };
    gone_is_fine(std::fs::remove_dir_all(turns_dir(bots, bot)))?;
    gone_is_fine(files::delete_all(bots, bot))?;
    if bots.output_dir(bot).exists() {
        gone_is_fine(store(bots, bot).delete_all())?;
    }
    // Last: whatever failed above leaves the conversation private.
    gone_is_fine(std::fs::remove_file(private_path(bots, bot)))
}

/// Removes the conversation's folder, for [`super::routines::delete_bot`].
pub(super) fn delete_folder(bots: &Bots, bot: &str) -> Result<(), String> {
    let deleted =
        files::delete_all(bots, bot).and_then(|()| std::fs::remove_dir_all(bots.output_dir(bot)));
    match deleted {
        Err(e) if e.kind() != ErrorKind::NotFound => {
            Err(format!("could not delete the conversation: {e}"))
        }
        _ => Ok(()),
    }
}

/// Adds a message from LoopX itself, with the `tools` entry the page draws.
fn add(bots: &Bots, bot: &str, text: &str, tool: Value) -> Result<(), String> {
    exists(bots, bot)?;
    store(bots, bot)
        .try_append_message("loop", text, Some(bot), Some(&json!([tool])))
        .map_err(|e| format!("could not add to the conversation: {e}"))
}

/// Shows that the memory `memory_id` was saved, or waits for the user.
pub(super) fn add_memory(bots: &Bots, bot: &str, memory_id: &str) -> Result<(), String> {
    let tool = json!({"name": MEMORY_SAVED, "memory_id": memory_id});
    add(bots, bot, "", tool)
}

/// Shows what the Bot forgot, with the text so that the user can undo it.
pub(super) fn add_forgotten(bots: &Bots, bot: &str, memory: &Entry) -> Result<(), String> {
    let tool = json!({"name": MEMORY_FORGOTTEN, "memory_id": memory.id, "text": memory.text});
    add(bots, bot, "", tool)
}

/// Adds what a run of the automation `routine` reported (`ok`), or why it failed.
pub fn add_routine_result(
    bots: &Bots,
    bot: &str,
    routine: &str,
    label: &str,
    ok: bool,
    text: &str,
) -> Result<(), String> {
    let tool = json!({"name": ROUTINE_RESULT, "routine": routine, "label": label, "ok": ok});
    add(bots, bot, &without_images(text), tool)
}

/// The `tools` of the user's message that has `files`.
pub fn attachments(files: &[files::File]) -> Value {
    let one = |f: &files::File| json!({"name": FILE_ATTACHED, "id": f.id, "file": f.name, "kind": f.kind, "size": f.size});
    files.iter().map(one).collect()
}

/// The entries of [`attachments`] in `message`. Only in one from the user: what a Bot's
/// reply holds are the names of the calls it made, and it can call anything.
pub fn attached(message: &Value) -> Vec<&Value> {
    let tools = message["tools"]
        .as_array()
        .filter(|_| message["from"] == "user");
    let strings = |t: &Value| ["id", "file", "kind"].iter().all(|f| t[*f].is_string());
    let entries = tools.into_iter().flatten();
    entries
        .filter(|t| t["name"] == FILE_ATTACHED && strings(t))
        .collect()
}

/// The `tools` entry of [`add_routine_result`] when `message` is from there. Its name
/// is not enough: a Bot can call a tool of any name, and the chat stores that with its
/// reply. `routine` and `label` are never in what the chat stores.
pub fn routine_result(message: &Value) -> Option<&Value> {
    message["tools"].as_array()?.iter().find(|t| {
        t["name"] == ROUTINE_RESULT
            && t["routine"].is_string()
            && t["label"].is_string()
            && t["ok"].is_boolean()
    })
}
