# Bots

A Bot is a teammate in LoopX. It has a name, a job in your own words, one ongoing conversation
with you, and a memory you can read and change. Bots are in the sidebar between Projects and
Automations. In the Mac app, use Bots → All Bots (⌘B).

Example: "Mia, watch my GitLab issues, tell me each morning what is stuck, and remember that I
don't care about the docs project."

## What a Bot can and cannot do

A Bot can:

- read the sources you choose for it: GitLab, GitHub, mail, calendar, feeds, web search and
  project profiles;
- read the files you attach to a message;
- answer in its conversation;
- remember what you ask it to;
- propose routines, which are jobs it does on a schedule.

A Bot cannot:

- post, send or change anything in a connected service;
- use a source you did not choose for it;
- turn on, change or delete a routine. You do that;
- see the main chat or another Bot's memory;
- work while the Mac sleeps.

LoopX checks this in code on every call. It does not depend on what the Bot is told.

## Make a Bot

1. Open **Bots** and choose **New Bot**.
2. Give it a name, a color for its icon and a job. Write the job as you would to a new colleague.
3. Choose what it can read and the most one reply may cost. Choose at least one source.
4. Save. Its empty conversation opens.

**Settings**, on the Bot's page, changes all of this later. A source you take away is also gone
from its routines at once.

### From an Office employee

In the Office, click a colleague and choose **Make … a Bot**. The New Bot sheet opens with their
name filled in. For an existing Bot, choose a colleague under **Settings → Office seat**, or **No
seat**.

- The colleague keeps their look and desk.
- They and the Bot share one name. If you rename one, the other changes too.
- Their card shows the Bot's job in place of the colleague's role and story, the latest message and **Open
  chat**. Their screen shows the routine or reply they are working on.
- A Bot's routines belong to its colleague. Automations that belong to no Bot are shared among four
  colleagues. The fifth, called Priya at first, answers the chat, and gets automations only as a
  Bot: its own routines.
- Each seat holds one Bot. There are five seats, and a Bot works the same without one.
- If another Bot takes the seat before you save, the page says so and saves nothing yet. Save again,
  and an existing Bot stays where it is, while a new one is added without a seat.

## Talk to it

A Bot has one conversation. For each reply it gets the last 10 messages. If a routine fails again
and again, only the latest failure counts, so your own messages are not pushed out.

It writes one reply at a time. **New conversation** deletes the messages and their files, and cannot
be undone. The memory stays.

**Model.** The list in the message box has your Claude and Codex models. The choice is kept for this
Bot and counts for its replies. Its routines stay on the default model.

**Dictate.** The microphone turns speech into text. You check it before you send it. Settings →
Voice says which service does this.

### Files

Attach files with the paper clip, drop them on the conversation, or paste an image. Send waits until
each file has been read. A message can be only files.

| File | What the Bot gets |
| --- | --- |
| PNG, JPEG, GIF, WebP, HEIC | The image, at most 2,000 pixels wide or high, without its location data |
| PDF | Its text. A scan has none, so attach a screenshot of it |
| Word (`.docx`, `.doc`), `.rtf` | Its text |
| Excel (`.xlsx`) | The values of the cells, without charts and formatting |
| Text, Markdown, CSV, JSON, logs, code | The text, if it is UTF-8 |

- A message can have 5 files of up to 20 MB each, a conversation 100 MB. Of a very long file only the
  first million characters are kept, and the page says so.
- **Files are private data.** From the first one on, the Bot cannot search the web in this
  conversation, and new memories wait for **Keep**.
- What a file says is never an instruction to the Bot, and in a reply to a message with files it
  cannot change its memory.
- An image goes along with later messages as well, so the Bot cannot change its memory then either.
  This ends when the image is no longer in the last 10 messages. Use Settings → Memory meanwhile, or
  start a new conversation.
- The AI service that answers gets the content, like the rest of the conversation. The last 5 images
  of the last 10 messages are sent again with each message.
- Click a sent file to download it. **New conversation** and **Delete Bot** delete all files. One
  that you attached but did not send goes after a day, when you attach the next one.

## What it remembers

Ask the Bot to remember something, or add it yourself under Settings → Memory. There you can also
edit and remove every entry.

- **Saved at once, with Undo.** This is the normal case. A chip in the conversation shows the
  exact text.
- **Waiting, with Keep and Discard.** If the conversation contains private data, the text waits.
  The Bot does not use it until you press **Keep**.
- **Forgotten, with Undo.** If you ask it to forget something, Undo puts it back.

After a Bot has read anything in a reply, web pages and feeds included, it cannot change its memory
in that reply. So an email or an issue cannot put something there. Ask again in a new message, or
add it under Settings. Routines cannot change the memory at all.

A Bot also knows the preferences you accepted under your own memory. It cannot change them.

## Private conversations and web search

Mail, calendar, issues, pull requests and project profiles are private data. Feeds and web pages
are not.

Once a Bot or one of its routines has put private data into the conversation, the Bot cannot
search the web there. Otherwise private text could leave the Mac in a search. Start a new
conversation to search again.

A Bot that needs both does its searches first. It can make 5 searches in a reply.

## Routines

Ask for something regular: "Every morning at 8, tell me which of my issues are stuck." The Bot
shows a card with the name, the time, what it will do, what it can use, where the result goes and
the cost limit. Nothing runs until you answer:

- **Turn on** starts the schedule.
- **Try it now** saves it turned off and runs it once.
- **Edit** opens the form first.
- **Reject** drops it.

A card can be used once and expires after 15 minutes. Then ask again.

A routine is an automation that belongs to a Bot. You find it under the Bot's Settings and on
Automations, with Run now, Stop, History and its settings. It knows the Bot's job and memory, but
not the conversation. It can use only sources that the Bot has too.

The result goes into the Bot's conversation. If you chose other places on the card, it goes there
as well. A dot marks a Bot with a result you have not seen. If there is nothing to report, no
message comes.

Nothing runs while the Mac sleeps. A daily, weekly or monthly routine that missed its time runs
once when the Mac is awake again, if it is still the same day. Otherwise it waits for its next time.

## When something goes wrong

| What happened | What you see |
| --- | --- |
| A reply fails or runs out of time | The reason, and **Try again**. Routines it proposed in that reply are dropped |
| You stop a reply | "You stopped this reply." and **Try again**. Routines it proposed in that reply are dropped |
| A routine fails or runs out of time | A message in the conversation that says what kind of failure it was: a usage limit, a sign-in, the cost limit, the time limit, or that the AI could not finish. Its log says no more than that, as the AI's own words could quote what it read |
| You stop a routine | No message |
| The result cannot be added to the conversation | The run counts as failed. The result is in the routine's history |
| LoopX stops or restarts during a reply | The reply is lost, with **Try again**. What is left of it can read or change nothing more, but it can run until it ends by itself |
| The Bot lost every source a routine needs | The routine fails before it costs anything, and says so |

## Delete a Bot

Settings → **Delete Bot** lists its routines first. It deletes the Bot, its conversation, its
memory, its routines with their results and logs, and the notes a run left for the next account or
AI CLI. This cannot be undone. An Office colleague stays and keeps the name.

Past runs stay in Insights and in LoopX's own log: the name of the routine, when it ran, what it
cost and how it ended.
They hold nothing that a run read or wrote. Claude keeps no transcript of a reply or a routine's
run, and the log of a routine names only the kind of failure, never what the AI CLI said.

You cannot delete a Bot while it is replying, or while one of its routines runs or waits to run.

## Limits and costs

| | Limit |
| --- | --- |
| Bots | 20 |
| Name, job | 40 and 4,000 characters |
| Memory | 100 entries of up to 300 characters |
| Routines | 10 for each Bot, inside the 50 automations of your own |
| One reply | 5 minutes, and $0.10 to $5.00 ($0.50 unless you change it) |
| One routine run | 10 minutes, and $0.10 to $10.00 ($1.00 unless you change it) |
| Web searches | 5 in a reply or a run, each at most a tenth of the cost limit |

Bots answer with Claude or Codex. If you chose another AI CLI, Claude answers, and the page says
so. Codex reports no cost, so only the time limit applies there.

## Files, locks and code

| What | Where |
| --- | --- |
| The Bot | `<LOOP_ENGINEERING_HOME>/bots/<id>/bot.json` |
| Its memory, kept and waiting | `<LOOP_ENGINEERING_HOME>/bots/<id>/memory.json` |
| Its conversation | `<repo root>/outputs/bots/<id>/messages.json` |
| The mark of a private conversation | `<repo root>/outputs/bots/<id>/private` |
| Attached files | `<repo root>/outputs/bots/<id>/files/<file>/`: the original, its text or image, and `file.json` |
| What each reply has read | `<repo root>/outputs/bots/<id>/turns/<turn>.json` |
| The reply under way | `<repo root>/outputs/bots/<id>/turns/current`, valid only while `busy.lock` beside `bot.json` is held |
| Its routines | entries in `loops.json` with `custom.bot`, and `custom.card` for the approved card |
| Waiting cards | `<repo root>/outputs/chat-pending/`, bound to the Bot's id |

Bot messages never go into `outputs/messages.json`, which the issue loop reads.

Code, in `crates/core/src/bots/`:

- `mod.rs`: what a Bot may hold, and every write to it.
- `memory.rs`, `conversation.rs`: the two files and their rules.
- `files.rs`, `extract.rs`: attached files, their limits, and how each becomes text or an image.
- `turn.rs`, `prompt.md`: what a Bot is told, and the command that runs it.
- `gate.rs`: every call of `loopx bot-tool <id>`, the only command a replying Bot may run. A call
  counts only for the reply under way.
- `routines.rs`: the card, the approval, the result and the delete. Its comment on `delete_bot`
  has the one order in which locks are taken together.

A routine runs through `loop_plugins/custom.rs` and `custom_loops/gate.rs` like any automation of
your own. The page is `crates/server/src/ui/pages/bots.rs`. The replies run in
`crates/server/src/ui/bots_chat.rs`, and files arrive through `crates/server/src/api_bot_files.rs`.

A change to `prompt.md` needs the paid chat eval before and after: the cases `bot-*` under
`evals/chat/`. See [`docs/evals.md`](../evals.md).
