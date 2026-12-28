//! The only door a replying Bot has: `loopx bot-tool <id> call <tool> '<json>'`.
//! It checks every call against the Bot's saved tools and this turn's record,
//! `outputs/bots/<id>/turns/<turn>.json`, so that text planted in an issue or a
//! mail cannot send private data out in a search or put itself into the memory:
//!
//! - private data read in this conversation ends web search until a new one;
//! - after any read, public ones too, this turn cannot change the memory;
//! - in a conversation that was private before, a new memory waits for the user.
//!
//! A turn ends with its reply: a call counts only while the reply holds the Bot's lock
//! and the turn is its current one ([`conversation::is_turn`]). That is looked at before
//! a tool runs, after it, and where something is written.
//!
//! A routine may be proposed at any time: it is only a card, and nothing runs until
//! the user has seen on it all that the routine will do ([`routines`]).

use super::conversation::{self, turns_dir, MEMORY_FORGOTTEN, MEMORY_SAVED};
use super::memory::{self, Source};
use super::{files, gone, routines, Bot, Bots};
use crate::chat_tools::{untrusted, Env};
use crate::custom_loops::gate::{allowed, describe as describe_tools, guarded, is_public};
use crate::custom_loops::gate::{Record, SearchFn, SEARCH};
use crate::file_lock::{with_lock, write_atomic};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const ROUTINE_PROPOSE: &str = "routine.propose";
const FILE_READ: &str = "file.read";
/// The forms a schedule can have, for the prompt.
const SCHEDULES: &str = r#"{"frequency":"daily","hour":9,"minute":0}, {"frequency":"weekly","weekdays":[1,2,3,4,5],"hour":9,"minute":0} with 1 = Monday, {"frequency":"monthly","day":1,"hour":9,"minute":0}, {"frequency":"hourly","interval_hours":4} or {"frequency":"hourly","interval_minutes":30}"#;
const NO_TURN: &str = "this command only works while the Bot is replying";
const NO_SEARCH: &str = "This conversation contains private data, so I can't search the web here. \
                         Start a new conversation to search.";

/// What one turn is and has done so far. A file without all of `bot`, `read`
/// and `private` was not made by [`start_turn`].
#[derive(Serialize, Deserialize)]
struct Turn {
    bot: String,
    /// It has called a read tool, or `files` is set.
    read: bool,
    /// Its prompt has a file, or an image of an earlier message.
    #[serde(default)]
    files: bool,
    /// The conversation was private when it started, or it read private data.
    private: bool,
    /// The searches, counted by [`guarded`].
    #[serde(flatten)]
    usage: serde_json::Map<String, Value>,
}

/// Only what [`start_turn`] makes: 32 lower-case hex digits.
fn valid_turn(turn: &str) -> bool {
    turn.len() == 32
        && turn
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn turn_path(bots: &Bots, bot: &str, turn: &str) -> Result<PathBuf, String> {
    if !valid_turn(turn) {
        return Err(NO_TURN.into());
    }
    Ok(turns_dir(bots, bot).join(format!("{turn}.json")))
}

/// This Bot's turn at `path`; anything else there, or nothing, is refused.
fn read_turn(path: &Path, bot: &str) -> Result<Turn, String> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Turn>(&text).ok())
        .filter(|t| t.bot == bot)
        .ok_or_else(|| NO_TURN.into())
}

/// An error unless `turn` is the one of the reply under way.
pub(crate) fn in_turn(bots: &Bots, bot: &str, turn: &str) -> Result<(), String> {
    match conversation::is_turn(bots, bot, turn) {
        true => Ok(()),
        false => Err(NO_TURN.into()),
    }
}

/// Records, before a read tool runs, that this turn called one.
fn mark_read(path: &Path, bot: &str, private: bool) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("could not record the call: {e}");
    with_lock(path, || {
        let mut turn = read_turn(path, bot)?;
        turn.read = true;
        turn.private |= private;
        write_atomic(path, json!(turn).to_string().as_bytes()).map_err(failed)
    })
    .map_err(failed)?
}

/// Starts a reply of the Bot and gives back the turn's id, which its process
/// gets as `LOOP_BOT_TURN`. The caller has the lock of [`conversation::try_busy`], and
/// keeps it until the reply ends: that ends the turn. Call it after the history was put into the prompt:
/// a routine marks the conversation private before it adds its result, so then
/// the turn knows about everything the prompt holds. `has_files`: the prompt holds what is
/// in files, so the turn has read something from the start.
pub fn start_turn(bots: &Bots, bot: &str, has_files: bool) -> Result<String, String> {
    if bots.get(bot).is_none() {
        return Err(gone(bot));
    }
    if !conversation::is_busy(bots, bot) {
        return Err("the reply does not hold the Bot's lock".into());
    }
    let id = uuid::Uuid::new_v4().simple().to_string();
    let turn = Turn {
        bot: bot.into(),
        read: has_files,
        files: has_files,
        private: conversation::is_private(bots, bot),
        usage: serde_json::Map::new(),
    };
    write_atomic(
        &turn_path(bots, bot, &id)?,
        json!(turn).to_string().as_bytes(),
    )
    .map_err(|e| format!("could not start the reply: {e}"))?;
    conversation::set_turn(bots, bot, &id)?;
    Ok(id)
}

/// The tool list for the Bot's prompt.
pub fn describe(bot: &Bot) -> String {
    format!(
        "{}\n\
         {FILE_READ} (local): Read a text file the user attached to this conversation, one part \
         at a time. Args: id (of the file), part (a number, from 1)\n\
         {MEMORY_SAVED} (local): Remember one short fact or preference the user told you; it \
         must come before any read tool in a reply. Args: text\n\
         {MEMORY_FORGOTTEN} (local): Forget one of your memories by its id; it must come before \
         any read tool in a reply. Args: id\n\
         {ROUTINE_PROPOSE} (local): Show the user a card for a new routine, which starts only \
         when they approve it. Args: label (a short name), instructions (everything it must do, \
         complete on its own), tools (JSON list of the read tools above, only those it needs), \
         schedule (JSON, \
         one of {SCHEDULES}, local time; left out when it should run only by hand), notify (JSON \
         list of connector ids to send the result to as well; left out for this conversation \
         only), budget_usd (the most one run may cost, default 1), description (one line). Only \
         label, instructions and tools are required",
        describe_tools(&bot.tools)
    )
}

/// Runs one tool call in the turn `turn` of `bot`.
pub fn call(
    env: &Env,
    bots: &Bots,
    bot: &Bot,
    turn: &str,
    tool: &str,
    args_json: &str,
    search: SearchFn,
) -> Value {
    match checked(env, bots, &bot.id, turn, tool, args_json, search) {
        Ok(v) => v,
        Err(message) => json!({ "error": message }),
    }
}

fn checked(
    env: &Env,
    bots: &Bots,
    id: &str,
    turn: &str,
    tool: &str,
    args_json: &str,
    search: SearchFn,
) -> Result<Value, String> {
    // Read again: the user may have deleted it or taken a tool away meanwhile.
    let bot = bots.get(id).ok_or_else(|| gone(id))?;
    let path = turn_path(bots, id, turn)?;
    let now = read_turn(&path, id)?;
    in_turn(bots, id, turn)?;
    if [MEMORY_SAVED, MEMORY_FORGOTTEN, ROUTINE_PROPOSE].contains(&tool) {
        // Under the lock that ending the turn takes: nothing is written after that.
        return conversation::locked(bots, id, || {
            in_turn(bots, id, turn)?;
            let now = read_turn(&path, id)?;
            match tool {
                MEMORY_SAVED => save(bots, id, &now, args_json),
                MEMORY_FORGOTTEN => forget(bots, id, &now, args_json),
                _ => {
                    let args = serde_json::from_str::<Value>(args_json).ok();
                    let args = args.as_ref().and_then(Value::as_object);
                    let args = args.ok_or("Arguments must be a JSON object")?;
                    routines::propose(env, bots, &bot, args)
                }
            }
        });
    }
    if tool != FILE_READ && !allowed(&bot.tools, tool) {
        return Err(format!(
            "{tool} is not available to this Bot; it can use: {}, {FILE_READ}, {MEMORY_SAVED}, {MEMORY_FORGOTTEN}, \
             {ROUTINE_PROPOSE}",
            bot.tools.join(", ")
        ));
    }
    if tool == SEARCH && (now.private || conversation::is_private(bots, id)) {
        return Err(NO_SEARCH.into());
    }
    let private = !is_public(tool);
    // Under the lock, like every later write of the record: a call that arrives late
    // must not make the folder of a deleted Bot again.
    conversation::locked(bots, id, || {
        in_turn(bots, id, turn)?;
        mark_read(&path, id, private)?;
        match private {
            true => conversation::mark_private(bots, id),
            false => Ok(()),
        }
    })?;
    if tool == FILE_READ {
        return read_file(bots, id, args_json);
    }
    let record = Record {
        path: &path,
        turn: Some((bots, id, turn)),
    };
    let answer = guarded(env, &record, bot.budget_usd, tool, args_json, search)?;
    // The tool can have taken longer than the reply.
    in_turn(bots, id, turn)?;
    Ok(answer)
}

fn read_file(bots: &Bots, bot: &str, args_json: &str) -> Result<Value, String> {
    let args: Value = serde_json::from_str(args_json).unwrap_or_default();
    let part = match &args["part"] {
        Value::Null => Some(1),
        part => part.as_u64().and_then(|p| usize::try_from(p).ok()),
    };
    let (Some(id), Some(part)) = (args["id"].as_str(), part) else {
        return Err("Arguments must be a JSON object with \"id\" and the number \"part\"".into());
    };
    let file = files::get(bots, bot, id).filter(|f| f.sent);
    let file = file.ok_or("There is no such file in this conversation")?;
    let (text, parts) = files::part(bots, bot, id, part)?;
    let result = json!({"file": file.name, "part": part, "parts": parts, "text": untrusted(&text)});
    Ok(json!({"tool": FILE_READ, "result": result}))
}

/// The one argument, `name`, of a memory tool.
fn only_arg(args_json: &str, name: &str) -> Result<String, String> {
    match serde_json::from_str::<Value>(args_json) {
        Ok(Value::Object(args)) if args.len() == 1 => {
            args.get(name).and_then(Value::as_str).map(str::to_string)
        }
        _ => None,
    }
    .ok_or_else(|| format!("Arguments must be a JSON object with only the string \"{name}\""))
}

fn nothing_read(turn: &Turn) -> Result<(), String> {
    if turn.files {
        return Err(
            "This reply has already read something: a file, or an image, which goes along with \
             the next messages too. So it cannot change the memory: text from outside must not \
             get in. The user can do it in Settings now, or start a new conversation."
                .into(),
        );
    }
    if turn.read {
        return Err(
            "This reply has already read something, so it cannot change the memory: text \
             from outside must not get in. The user can ask again in a new message, or \
             change the memory in Settings."
                .into(),
        );
    }
    Ok(())
}

fn save(bots: &Bots, bot: &str, turn: &Turn, args_json: &str) -> Result<Value, String> {
    nothing_read(turn)?;
    let text = only_arg(args_json, "text")?;
    // Shown first; not at all when the text is already kept.
    let mut shown = false;
    let show = |m: &memory::Entry| {
        shown = true;
        conversation::add_memory(bots, bot, &m.id)
    };
    let entry = if turn.private {
        memory::propose_after(bots, bot, &text, show)?
    } else {
        memory::save_after(bots, bot, &text, Source::Bot, show)?
    };
    let result = if turn.private && shown {
        json!({"status": "waiting", "note": "Not remembered yet: the user must press Keep first. \
               Say that it waits for them, never that you will remember it."})
    } else {
        json!({"status": "saved", "id": entry.id})
    };
    Ok(json!({"tool": MEMORY_SAVED, "result": result}))
}

fn forget(bots: &Bots, bot: &str, turn: &Turn, args_json: &str) -> Result<Value, String> {
    nothing_read(turn)?;
    let id = only_arg(args_json, "id")?;
    memory::remove_after(bots, bot, &id, |m| {
        conversation::add_forgotten(bots, bot, m)
    })?;
    Ok(json!({"tool": MEMORY_FORGOTTEN, "result": {"status": "forgotten"}}))
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
