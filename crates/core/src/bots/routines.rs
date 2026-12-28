//! What a Bot does on a schedule: a routine is a custom automation
//! ([`crate::custom_loops`]) whose entry names its Bot in `custom.bot`. The Bot can
//! only propose one; [`approve`], the user's yes to the card, is the one place that
//! makes it. The scheduler runs it like any automation, and [`deliver`] puts the
//! result into the Bot's conversation.

use super::conversation::{self, STILL_REPLYING};
use super::{gone, memory, Bot, Bots};
use crate::chat_tools::automation::{self, accounts, can_notify, check_setup, draft_args};
use crate::chat_tools::{pending, Env};
use crate::connectors::Account;
use crate::custom_loops::describe::{self, english};
use crate::custom_loops::{self, Draft, Store};
use crate::run_queue::RunQueue;
use serde_json::{json, Map, Value};

/// The tool name of a card that waits for the user. No tool has this name, so the
/// main chat cannot run such a card.
pub const CREATE: &str = "routine.create";
/// How many routines one Bot can have.
pub const MAX_ROUTINES: usize = 10;

const EXPIRED: &str = "This action expired or was already handled.";

/// How a routine failed, as its Bot's conversation says it. No other text about a
/// failure gets there ([`plain`]): it could quote what the run read.
pub const FAILED: &str = "The AI could not finish this routine.";
pub const USAGE_LIMIT: &str = "The AI's usage limit was reached, so this routine did not finish.";
pub const SIGN_IN: &str =
    "The AI is not signed in any more, so this routine did not finish. Sign in again.";
pub const COST_LIMIT: &str =
    "This routine reached its cost limit before it finished. Raise the limit or ask for less.";
pub const TIME_LIMIT: &str = "This routine ran out of time and was stopped.";
pub const NO_TOOLS: &str =
    "The Bot may no longer use any of the tools this routine needs. Give the Bot one of them \
     again, or change or delete the routine.";
pub const RESULT_NOT_ADDED: &str =
    "The routine finished, but its result could not be added to this conversation. It is in \
     the routine's history.";
const RESULT_NOT_SHOWN: &str =
    "The routine finished, but its result is left out here because this conversation could not \
     be marked private. It is in the routine's history.";
const FAILURE_NOT_SHOWN: &str =
    "The routine failed, but the reason is left out here because this conversation could not be \
     marked private. It is in the routine's history.";

/// All that LoopX itself says about a routine's run in a conversation.
pub const SENTENCES: [&str; 9] = [
    FAILED,
    USAGE_LIMIT,
    SIGN_IN,
    COST_LIMIT,
    TIME_LIMIT,
    NO_TOOLS,
    RESULT_NOT_ADDED,
    RESULT_NOT_SHOWN,
    FAILURE_NOT_SHOWN,
];

/// The one of [`SENTENCES`] that `why`, a run's own account of its failure, has in it,
/// else the general one.
pub fn plain(why: &str) -> &'static str {
    let known = SENTENCES.iter().find(|s| why.contains(**s));
    known.copied().unwrap_or(FAILED)
}

/// The routine that `args` describe, for `bot`; an argument that is not part of one
/// is ignored.
pub fn draft(env: &Env, bot: &Bot, args: &Map<String, Value>) -> Result<Draft, String> {
    let (draft, _) = automation::drafts(env, automation::CREATE, args)?;
    let texts = [&draft.label, &draft.description, &draft.instructions];
    let mut words = texts.iter().flat_map(|t| t.split_whitespace());
    // The user must see on the card everything the routine will be told.
    if words.any(memory::has_hidden) {
        return Err("A routine cannot contain hidden characters".into());
    }
    Ok(Draft {
        bot: Some(bot.id.clone()),
        ..draft
    })
}

/// [`draft`], if it could be made right now.
fn checked(env: &Env, bot: &Bot, args: &Map<String, Value>) -> Result<Draft, String> {
    let draft = draft(env, bot, args)?;
    if let Some(tool) = draft.tools.iter().find(|t| !bot.tools.contains(t)) {
        return Err(format!(
            "{tool} is not one of this Bot's tools; its routines can use: {}",
            bot.tools.join(", ")
        ));
    }
    let accounts = accounts(env);
    let places: Vec<&Account> = accounts.iter().filter(|a| can_notify(a)).collect();
    if let Some(id) = draft
        .notify
        .iter()
        .find(|id| !places.iter().any(|a| a.id == **id))
    {
        let ids: Vec<&str> = places.iter().map(|a| a.id.as_str()).collect();
        return Err(format!(
            "{id} is not a place results can be sent to. Leave notify out for this \
             conversation only, or choose from: {}",
            ids.join(", ")
        ));
    }
    check_setup(&draft, &accounts)?;
    custom_loops::has_room(&automation::store(env), &bot.id)?;
    Ok(draft)
}

/// Makes a card for the user and nothing else. The answer has the shape of
/// [`crate::chat_tools::run`]'s for a write tool.
pub fn propose(
    env: &Env,
    bots: &Bots,
    bot: &Bot,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    // So that no card is made for a Bot that is being deleted.
    let _lock = bots.lock()?;
    let bot = bots.get(&bot.id).ok_or_else(|| gone(&bot.id))?;
    let draft = checked(env, &bot, args)?;
    let cli = crate::ai_cli_config::get_selected_cli(&env.home_dir.join("ai_cli.json"));
    let summary = describe::facts(&draft, None, &accounts(env), &cli, &english).text();
    // Only what the card shows.
    let args = Value::Object(draft_args(&draft));
    let id = pending::create(env, CREATE, &args, &bot.id, &summary, None)
        .map_err(|e| format!("could not make the card: {e}"))?;
    Ok(
        json!({"status": "pending_approval", "tool": CREATE, "summary": summary,
              "args": args, "id": id}),
    )
}

/// The user said yes to the card `pending_id`: makes the routine, once, and gives
/// back its name. Everything is checked again; a refusal leaves the card.
pub fn approve(
    env: &Env,
    bots: &Bots,
    bot: &Bot,
    pending_id: &str,
    enabled: bool,
) -> Result<String, String> {
    // Held until the entry exists, so that no routine outlives its Bot.
    let _lock = bots.lock()?;
    let bot = bots.get(&bot.id).ok_or_else(|| gone(&bot.id))?;
    let card = pending::lookup(env, pending_id, &bot.id, None).filter(|c| c.tool == CREATE);
    let args = card.as_ref().and_then(|c| c.args.as_object());
    let draft = checked(env, &bot, args.ok_or(EXPIRED)?)?;
    pending::claim(env, pending_id, &bot.id, None).ok_or(EXPIRED)?;
    let now = chrono::Local::now().naive_local();
    let store = automation::store(env);
    custom_loops::create_from_card(&store, &draft, enabled, now, Some(pending_id))
}

/// The entries of `bot`'s routines, in registry order.
pub fn of(store: &Store, bot: &str) -> Vec<Value> {
    let mut all = store.all();
    all.retain(|entry| custom_loops::bot_of(entry) == Some(bot));
    all
}

/// The routines of `bot` for its prompt, one line each.
pub(super) fn list(bots: &Bots, bot: &str) -> String {
    let lines: String = of(&Store::at(bots.home.join("loops.json"), None), bot)
        .iter()
        .filter_map(|entry| {
            let draft = Draft::from_entry(entry)?;
            let on = if entry["enabled"] == true {
                "on"
            } else {
                "off"
            };
            let when = describe::when(&draft, &english);
            let label: Vec<&str> = draft.label.split_whitespace().collect();
            Some(format!("- {}: {when}, {on}\n", label.join(" ")))
        })
        .collect();
    match lines.is_empty() {
        true => "- (none yet)\n".into(),
        false => lines,
    }
}

/// What the Bot of the routine `entry` may use now; `None` when there is none.
pub fn tools(bots: &Bots, entry: &Value) -> Option<Vec<String>> {
    Some(bots.get(custom_loops::bot_of(entry)?)?.tools)
}

/// Adds what a run of `routine` reported, or why it failed, to the Bot's
/// conversation; a failure in the words of [`plain`]. A `private` one marks the conversation first; without the mark its
/// text stays out. `false`, with nothing written, for a Bot that is gone.
pub fn deliver(
    bots: &Bots,
    bot: &str,
    routine: &str,
    label: &str,
    result: Result<&str, &str>,
    private: bool,
) -> Result<bool, String> {
    let told = conversation::locked(bots, bot, || {
        let marked = match private {
            true => conversation::mark_private(bots, bot),
            false => Ok(()),
        };
        let text = match &marked {
            Ok(()) => result.unwrap_or_else(|why| plain(why)),
            Err(why) => {
                eprintln!("loopx: {routine}: {why}");
                match result {
                    Ok(_) => RESULT_NOT_SHOWN,
                    Err(_) => FAILURE_NOT_SHOWN,
                }
            }
        };
        conversation::add_routine_result(bots, bot, routine, label, result.is_ok(), text)
    });
    match told {
        // Also when it went while this waited for the lock.
        Err(_) if bots.get(bot).is_none() => Ok(false),
        told => told.map(|()| true),
    }
}

/// Deletes the Bot with its routines, waiting cards, conversation and memory. An
/// Office employee keeps the name. Refused, with nothing changed, while the Bot is
/// replying or one of its routines runs or waits to run.
///
/// The one order in which locks are taken together: the Bot's `busy.lock`, its
/// `conversation.lock`, the one of its `memory.json`, the one of all Bots
/// (`Bots::lock`), and last a single one of those on `loops.json`, the run queue,
/// `office_names.json`, a `messages.json` or a turn's record. Deleting the routines
/// looks at the run queue while it has the lock on `loops.json`, but only reads it,
/// which takes no lock.
pub fn delete_bot(
    bots: &Bots,
    store: &Store,
    bot: &str,
    queue: &RunQueue,
    now: &str,
) -> Result<(), String> {
    let Some(_busy) = conversation::try_busy(bots, bot)? else {
        return Err(STILL_REPLYING.into());
    };
    let remove = || {
        let _lock = bots.lock()?;
        custom_loops::delete_routines(store, bot, queue, &bots.repo_root, now)?;
        // The Bot itself goes last: when a step fails, it can be deleted again.
        pending::discard_all(&bots.repo_root, bot)
            .map_err(|e| format!("could not delete the Bot's cards: {e}"))?;
        conversation::delete_folder(bots, bot)?;
        bots.remove(bot)
    };
    conversation::locked(bots, bot, || memory::locked(bots, bot, remove))
}

#[cfg(test)]
#[path = "routines_tests.rs"]
mod tests;
