//! A Bot's reply: who is replying now, starting one and stopping it, and what the
//! sidebar says about each Bot. The pages are in `pages/bots.rs`.
//!
//! A reply holds two things. The map below gives the page its stream; it is this
//! process's alone. The file lock ([`conversation::try_busy`]) keeps every other
//! process out, and dies with the one that took it.

use super::i18n::{self, Lang};
use super::office;
use super::pages::chat::{chat_runtime, jobs};
use super::state::UiState;
use chrono::{DateTime, Local, Utc};
use loopx_core::ai_cli_config;
use loopx_core::bots::files::{self, File};
use loopx_core::bots::{conversation, gate, routines, turn, Bot, Bots};
use loopx_core::chat::{run_chat_job, ChatRuntime, StreamItem};
use loopx_core::chat_tools::{pending, Env};
use loopx_core::file_lock::FileLock;
use loopx_core::messages::MessageStore;
use loopx_core::runner_util::cli_launch_path;
use serde_json::Value;
use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Bot id -> the key of the reply it is writing.
static RUNNING: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
/// Bot id -> how its last reply failed.
static FAILED: LazyLock<Mutex<HashMap<String, Failure>>> = LazyLock::new(Default::default);

fn lock<T>(map: &'static Mutex<HashMap<String, T>>) -> MutexGuard<'static, HashMap<String, T>> {
    map.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How a reply failed, or that the user stopped it.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    /// In English.
    pub why: String,
    /// How many routines it had proposed. Their cards went with it, as no message
    /// shows them.
    pub dropped: usize,
}

pub fn bots(state: &UiState) -> Bots {
    Bots {
        home: state.home_dir.clone(),
        repo_root: state.repo_root.clone(),
    }
}

/// Frees the Bot when its reply thread ends, however it ends.
struct Reply {
    bots: Bots,
    bot: String,
    key: String,
    /// When it started, in seconds.
    since: f64,
    _busy: FileLock,
}

impl Drop for Reply {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let error = "The reply ended unexpectedly".to_string();
            jobs().finish(&self.key, Some(error), None);
        }
        // First: what is left of its CLI must not make another card.
        end_turn(&self.bots, &self.bot);
        if let Some(Some(why)) = ended(&self.key) {
            let dropped = drop_cards(&self.bots, &self.bot, self.since);
            lock(&FAILED).insert(self.bot.clone(), Failure { why, dropped });
        }
        // Before the lock goes, so that whoever takes it next finds no old key.
        lock(&RUNNING).remove(&self.bot);
    }
}

fn end_turn(bots: &Bots, bot: &str) {
    if let Err(why) = conversation::end_turn(bots, bot) {
        // It ends with the lock all the same.
        eprintln!("loopx: the turn of {bot}: {why}");
    }
}

/// Discards the routines `bot` proposed after `since` that no message shows, and says
/// how many. The card of a sheet being saved exists only under the same lock.
fn drop_cards(bots: &Bots, bot: &str, since: f64) -> usize {
    let env = Env::new(bots.repo_root.clone(), bots.home.clone());
    let dropped = conversation::locked(bots, bot, || {
        let messages = conversation::store(bots, bot).read_messages();
        let shown = |id: &str| {
            let mut tools = messages
                .iter()
                .filter_map(|m| m["tools"].as_array())
                .flatten();
            tools.any(|t| t["pending"]["pending_id"] == id)
        };
        let mut ids = pending::created_since(&bots.repo_root, bot, since);
        ids.retain(|id| {
            let card = pending::lookup(&env, id, bot, None);
            card.is_some_and(|c| c.tool == routines::CREATE)
                && !shown(id)
                && pending::discard(&env, id, bot)
        });
        Ok(ids.len())
    });
    dropped.unwrap_or_else(|why| {
        eprintln!("loopx: the cards of a failed reply of {bot} stay: {why}");
        0
    })
}

/// How the job ended: `None` while it runs, else its error, if any.
fn ended(key: &str) -> Option<Option<String>> {
    let items = jobs().stream(key)?.next_batch(Duration::ZERO)?;
    items.into_iter().find_map(|item| match item {
        StreamItem::Done { error, .. } => Some(error.filter(|e| !e.is_empty())),
        _ => None,
    })
}

/// The key of the reply `bot` is writing in this process.
pub fn running(bot: &str) -> Option<String> {
    let key = lock(&RUNNING).get(bot).cloned()?;
    if ended(&key).is_none() {
        return Some(key);
    }
    // The page asks again the moment a reply ends, which can be just before its
    // thread is gone.
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(1) {
        std::thread::sleep(Duration::from_millis(5));
        match lock(&RUNNING).get(bot) {
            Some(now) if *now == key => {}
            now => return now.cloned(),
        }
    }
    Some(key)
}

/// How the last reply failed, if it did.
pub fn failure(bot: &str) -> Option<Failure> {
    lock(&FAILED).get(bot).cloned()
}

/// Stops the reply under way, and ends its turn at once: its CLI may take a while.
/// `false` when this process writes none.
pub fn stop(bots: &Bots, bot: &str) -> bool {
    // Held to the end, so that this is no later reply's turn: each puts its key here
    // before its turn starts, and takes it out before the next can have the lock.
    let running = lock(&RUNNING);
    let stopped = running.get(bot).is_some_and(|k| jobs().cancel(k));
    if stopped {
        end_turn(bots, bot);
    }
    stopped
}

/// The entry of LoopX's own `names` in `message`, if it has every one of the string
/// `fields`. The name alone says nothing: a Bot's reply holds the names of all calls
/// it made, also of tools that do not exist.
pub fn own_tool<'a>(message: &'a Value, names: &[&str], fields: &[&str]) -> Option<&'a Value> {
    message["tools"].as_array()?.iter().find(|t| {
        t["name"].as_str().is_some_and(|n| names.contains(&n))
            && fields.iter().all(|f| t[*f].is_string())
    })
}

/// The user's last message when nothing answered it.
pub fn unanswered(messages: &[Value]) -> Option<&Value> {
    let at = messages.iter().rposition(|m| m["from"] == "user")?;
    let answered = messages[at..].iter().any(|m| {
        m["from"] != "user"
            && conversation::routine_result(m).is_none()
            && m["text"].as_str().is_some_and(|t| !t.trim().is_empty())
    });
    Some(&messages[at]).filter(|_| !answered)
}

/// The ids of the files the user sent with `message`.
pub fn file_ids(message: &Value) -> Vec<&str> {
    let files = conversation::attached(message);
    files.iter().filter_map(|f| f["id"].as_str()).collect()
}

pub fn size_label(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", bytes.div_ceil(1000).max(1)),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

/// Whether the message with this text and these files waits for an answer.
fn waits(store: &MessageStore, text: &str, files: &[String]) -> bool {
    let messages = store.read_messages();
    unanswered(&messages).is_some_and(|m| m["text"] == text && file_ids(m) == files)
}

/// What a reply thread takes from the server state, which it cannot keep.
struct Setup {
    rt: ChatRuntime,
    /// The CLI the user chose; [`turn::build`] decides what runs.
    cli: String,
    /// [`UiState::bot_cli`].
    fake: Option<PathBuf>,
    may_spawn: bool,
    now: DateTime<Local>,
}

impl Setup {
    fn of(state: &UiState) -> Self {
        Setup {
            rt: chat_runtime(state),
            cli: ai_cli_config::get_selected_cli(&state.ai_cli_config_path()),
            fake: state.bot_cli.clone(),
            may_spawn: state.bot_cli.is_some() || state.spawn_processes,
            now: state.now().with_timezone(&Local),
        }
    }

    /// The runtime of one turn. The order matters: the prompt is read first, then the
    /// turn starts, so that it knows about everything the prompt holds.
    fn runtime(
        self,
        bots: &Bots,
        bot: &Bot,
        text: &str,
        files: &[File],
        key: &str,
    ) -> Result<ChatRuntime, String> {
        if !self.may_spawn {
            return Err("AI CLIs are off here".into());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let (exe, mut rt) = (exe.display().to_string(), self.rt);
        let mut turn = turn::build(bots, bot, &self.cli, &exe, text, files, self.now);
        let id = gate::start_turn(bots, &bot.id, turn.has_files)?;
        if jobs().is_cancelled(key) {
            // Stopped before there was a turn to end.
            end_turn(bots, &bot.id);
        }
        let path = match self.fake {
            Some(fake) => {
                turn.argv[0] = fake.display().to_string();
                std::env::var("PATH").unwrap_or_default()
            }
            None => cli_launch_path(),
        };
        rt.store = conversation::store(bots, &bot.id);
        rt.env = vec![
            ("LOOP_BOT_TURN".into(), id),
            ("LOOPX_ROOT".into(), bots.repo_root.display().to_string()),
            ("PATH".into(), path),
        ];
        rt.turn = Some(turn);
        Ok(rt)
    }
}

/// Stores the user's `text`, with the attached `files` by their ids, and starts the reply to it; gives back the reply's key,
/// or what to tell the user. A failure after that shows in the conversation.
pub fn start(
    state: &UiState,
    lang: Lang,
    bot: &Bot,
    text: &str,
    files: &[String],
) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() && files.is_empty() {
        return Err(i18n::t(lang, "Message is required", &[]));
    }
    let bots = bots(state);
    let Some(busy) = conversation::try_busy(&bots, &bot.id)? else {
        return Err(i18n::t(lang, conversation::STILL_REPLYING, &[]));
    };
    let store = conversation::store(&bots, &bot.id);
    // Trying again answers the message that is already there.
    if !waits(&store, text, files) {
        let claimed = files::claim(&bots, &bot.id, files).map_err(|e| i18n::t(lang, &e, &[]))?;
        if claimed.is_empty() {
            store.append_message_seen("user", text, Some(&bot.id));
        } else {
            let tools = conversation::attachments(&claimed);
            store.append_message_seen_with("user", text, Some(&bot.id), &tools);
        }
        if !waits(&store, text, files) {
            files::release(&bots, &bot.id, &claimed);
            let error = "Your message could not be saved. Try again.";
            return Err(i18n::t(lang, error, &[]));
        }
    }
    let files: Vec<File> = files
        .iter()
        .filter_map(|id| files::get(&bots, &bot.id, id))
        .collect();
    lock(&FAILED).remove(&bot.id);
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    let key = jobs().create();
    lock(&RUNNING).insert(bot.id.clone(), key.clone());
    let reply = Reply {
        bots: bots.clone(),
        bot: bot.id.clone(),
        key: key.clone(),
        since,
        _busy: busy,
    };
    let (setup, bot, text) = (Setup::of(state), bot.clone(), text.to_string());
    let id = bot.id.clone();
    let spawned = std::thread::Builder::new()
        .name("bot-reply".into())
        .spawn(
            move || match setup.runtime(&bots, &bot, &text, &files, &reply.key) {
                Ok(rt) => run_chat_job(&rt, &reply.key, "", &bot.id),
                Err(e) => jobs().finish(&reply.key, Some(e), None),
            },
        );
    if let Err(e) = spawned {
        let error = "Could not start assistant thread: {error}";
        let error = i18n::t(lang, error, &[("error", &e.to_string())]);
        jobs().finish(&key, Some(error.clone()), None);
        let failure = Failure {
            why: error,
            dropped: 0,
        };
        lock(&FAILED).insert(id, failure);
    }
    Ok(key)
}

/// What the lists say about a Bot.
pub struct Glance {
    pub busy: bool,
    /// When its last message came.
    pub last_at: Option<DateTime<Utc>>,
    /// A routine's result came after the user last looked.
    pub unread: bool,
    /// The last thing it said, for the Office ([`office::last_message`]).
    pub said: Option<String>,
}

fn time(value: &Value) -> Option<DateTime<Utc>> {
    let at = super::pages::loops_common::aware(value.as_str()?)?;
    Some(at.with_timezone(&Utc))
}

/// The times in a conversation that the lists need, and its last words.
#[derive(Clone, Default)]
struct Times {
    last: Option<DateTime<Utc>>,
    routine: Option<DateTime<Utc>>,
    said: Option<String>,
}

impl Times {
    fn of(messages: &[Value]) -> Self {
        let last = |only: &dyn Fn(&Value) -> bool| {
            let seen = messages.iter().filter(|m| only(m));
            seen.filter_map(|m| time(&m["timestamp"])).max()
        };
        Times {
            last: last(&|_| true),
            routine: last(&|m| conversation::routine_result(m).is_some()),
            said: office::last_message(messages),
        }
    }

    /// Compared in milliseconds, as `last_read_at` holds no more.
    fn unread(&self, bot: &Bot) -> bool {
        let read = last_read(bot).map(|t| t.timestamp_millis());
        self.routine.map(|t| t.timestamp_millis()) > read
    }
}

fn last_read(bot: &Bot) -> Option<DateTime<Utc>> {
    time(&bot.last_read_at.as_deref()?.into())
}

/// What tells one version of a file from another. Every write puts a new file in
/// its place, so the inode changes even when size and time do not.
type Version = (Option<SystemTime>, u64, u64);

fn version(path: &Path) -> Option<Version> {
    let file = std::fs::metadata(path).ok()?;
    Some((file.modified().ok(), file.len(), file.ino()))
}

/// Every page shows the Bots' states, so a conversation is parsed only when its
/// file is another one than the last time.
static TIMES: LazyLock<Mutex<HashMap<PathBuf, (Version, Times)>>> = LazyLock::new(Default::default);

fn all_times() -> MutexGuard<'static, HashMap<PathBuf, (Version, Times)>> {
    TIMES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn times(bots: &Bots, bot: &str) -> Times {
    let store = conversation::store(bots, bot);
    // Before reading: a write in between is then read again the next time.
    let Some(now) = version(store.path()) else {
        all_times().remove(store.path());
        return Times::default();
    };
    if let Some((_, times)) = all_times().get(store.path()).filter(|(v, _)| *v == now) {
        return times.clone();
    }
    let times = Times::of(&store.read_messages());
    let mut all = all_times();
    all.retain(|path, _| path.exists());
    all.insert(store.path().to_path_buf(), (now, times.clone()));
    times
}

#[cfg(test)]
pub fn remembers(path: &Path) -> bool {
    all_times().contains_key(path)
}

pub fn glance(bots: &Bots, bot: &Bot) -> Glance {
    let times = times(bots, &bot.id);
    Glance {
        busy: conversation::is_busy(bots, &bot.id),
        last_at: times.last,
        unread: times.unread(bot),
        said: times.said,
    }
}

/// Whether a routine's result waits that the user has not seen.
pub fn unread(bots: &Bots, bot: &Bot) -> bool {
    times(bots, &bot.id).unread(bot)
}

/// The page has drawn the messages up to `at`, as it says itself. A time that is
/// malformed, after `now` or before the one already known changes nothing.
pub fn mark_read(bots: &Bots, bot: &str, at: &str, now: DateTime<Utc>) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one_at_a_time = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let (Some(at), Some(bot)) = (time(&at.into()), bots.get(bot)) else {
        return;
    };
    // Only a routine's result is ever unread, so nothing else is worth a write.
    if at <= now && last_read(&bot).is_none_or(|read| at > read) && unread(bots, &bot) {
        bots.mark_read(&bot.id, at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing in a reply panics on request, so this panics while it holds the guard.
    #[test]
    fn the_bot_is_free_again_when_its_reply_panics() {
        let dir = tempfile::tempdir().unwrap();
        let bots = Bots {
            home: dir.path().join("home"),
            repo_root: dir.path().join("repo"),
        };
        let draft = loopx_core::bots::BotDraft {
            name: "Panicky".into(),
            job: "Watch my issues".into(),
            tools: vec!["web.search".into()],
            budget_usd: 0.5,
            office_id: None,
            color: None,
        };
        let id = bots.create(&draft, Utc::now()).unwrap().id;
        let key = jobs().create();
        lock(&RUNNING).insert(id.clone(), key.clone());
        let reply = Reply {
            bots: bots.clone(),
            bot: id.clone(),
            key: key.clone(),
            since: 0.0,
            _busy: conversation::try_busy(&bots, &id).unwrap().unwrap(),
        };
        assert!(conversation::is_busy(&bots, &id));
        assert_eq!(running(&id).as_ref(), Some(&key));

        let thread = std::thread::spawn(move || {
            let _reply = reply;
            panic!("on purpose");
        });
        assert!(thread.join().is_err());

        let why = "The reply ended unexpectedly".to_string();
        let error = Some(why.clone());
        assert_eq!(running(&id), None);
        assert!(!conversation::is_busy(&bots, &id));
        assert!(conversation::try_busy(&bots, &id).unwrap().is_some());
        assert_eq!(failure(&id), Some(Failure { why, dropped: 0 }));
        assert_eq!(ended(&key), Some(error), "the page's stream ends too");
    }
}
