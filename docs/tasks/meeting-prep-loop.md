# Meeting Prep Loop

## Goal

Shortly before each meeting, send a short prep brief: what the meeting is for,
the agenda, what is still open, what to raise and what was left over from last
time. Daily Digest lists the day's meetings each morning; Meeting Prep is the
per-meeting complement.

## How it runs

- Plugin: `crates/core/src/loop_plugins/calendar_prep.rs` on LoopKit (`crates/core/src/loopkit.rs`);
  definition `loops/calendar-prep/loop.yaml`, prompt
  `loops/calendar-prep/prompt.md`.
- Schedule: every 15 minutes (`{"frequency": "hourly", "interval_minutes": 15}`)
  from its `loops.json` entry, disabled by default; `requires: ["calendar"]`,
  so add a Google Calendar connector first. Between those calendar refreshes
  the minute scheduler also starts a run on the tick a meeting in the agenda
  the last run saved (`today.json`) comes within `lead_minutes`
  (`loop_scheduler::meeting_prep_due`), so a brief goes out about
  `lead_minutes` before the meeting rather than whenever the next refresh lands.
- Discovery: for each calendar account (or only `settings.calendar_account`),
  events starting within the next `lead_minutes` (default 45). All-day events,
  events already started, events you declined and events with no other
  attendee (unless `include_solo` is `yes`) are skipped. One item per
  occurrence, key `cal:<account>:<event id>:<start>`, so each occurrence gets
  one brief and a moved meeting gets a fresh one.
- Each item carries the invite (title, time, organizer, attendee names,
  location, join link, description trimmed to 4000 characters) plus:
  - **Linked GitLab work**: issue/MR URLs in the description that belong to a
    configured GitLab account, at most 5, fetched for title, state, last
    update, assignees/reviewers and MR merge status.
  - **Recent mail**: `search_recent` on every connected mailbox for the
    organizer and attendees (never you), last `mail_days` days (default 30),
    at most 10 rows of subject/sender/date/snippet - never bodies. Only when
    the selected AI CLI is Claude; `mail_days: 0` turns it off.
  - **Last time**: the previous brief's summary and follow-ups for the same
    recurring series, from `outputs/loops/meeting-prep-loop/series.json`
    (gitignored, written atomically after each brief).
- Answer: `{summary, agenda, open_items: [{text, link}], talking_points,
  follow_ups}`. Every string is sanitised and capped (summary 400 characters,
  5 entries of 200 per list); an `open_items` link survives only if it was one
  of the offered GitLab URLs.
- Quality filter: after the model answers, list markers are stripped and
  empty, placeholder ("N/A", "None", "TBD", "No agenda provided"), too-short
  and duplicate entries are dropped, so a brief only holds content the model
  could ground in this meeting's data. The prompt requires that grounding.
- Delivery: one Slack mrkdwn block per brief through the loop's Notify via
  routing: bold title, then **Date & Time** (weekday, date, range, timezone,
  minutes until start), **Attendees** (up to 8 names, "+N more") and
  **Meeting Link**, then the quoted summary, agenda, open items, talking points
  and follow-ups. Empty sections are omitted.

## Meeting notes summary

After a meeting ends, Gemini's "Take notes for me" attaches a Google Doc
(titled "Notes by Gemini", localised but always naming Gemini) to the event,
usually a few minutes later. Each run also looks at meetings that ended within
the last `notes_window_hours` (default 6; the calendar fetch reaches back into
yesterday when the window does):

- Discovery: a meeting you did not decline whose attachments include a Google
  Doc naming Gemini becomes one item, key `notes:<account>:<event id>:<start>`.
  No notes attached yet means no item, so the next run looks again until the
  window closes.
- The Doc is read through a Google Docs connector (`describe_doc`; trimmed to
  30000 characters). No Docs connector, or none that can open it (notes in an
  organizer's Drive not shared with you), logs the error class and retries next
  run.
- Prompt `loops/calendar-prep/notes-prompt.md`; answer `{summary, decisions,
  action_items, open_questions}`, cleaned like a brief (summary 800
  characters, 10 entries of 200 per list).
- Saved as Markdown in
  `outputs/loops/meeting-prep-loop/notes/<local date>-<title>-<key hash>.md`
  (gitignored). That file marks the meeting done, so its Doc is never read again.
- The same summary (not the link) is appended to the meeting's own notes
  (`meeting-notes.json`, key `cal:...`) below anything you wrote; an empty
  summary adds nothing. The Content tab shows no separate row for it: the
  meeting gets a button to the Gemini Doc, from the notes item's Content record.
- The summary and the first 5 action items and open questions replace the
  series' `last_time` in `series.json`, so the next brief of a recurring
  meeting follows up on what the meeting actually decided.
- Nothing is sent to Slack for notes.

## Settings

| key | default | meaning |
|---|---|---|
| `calendar_account` | empty = all | connector id of the calendar to watch |
| `lead_minutes` | 45 | how far ahead to look, 15-120 |
| `mail_days` | 30 | mail lookback in days; 0 turns mail off |
| `include_solo` | `no` | `yes` also briefs events with no other attendees |
| `notes_window_hours` | 6 | summarise Gemini notes of meetings that ended this many hours ago at most, 0-24; 0 turns it off |

Invalid numbers fall back to the default and are clamped to the range, both when
saved from the dashboard and when the loop reads them.

The Settings tab also lists the calendar connectors with their sign-in state,
Test, Reconnect and Edit. Test and Reconnect are the Connectors page's own
actions, posted with `back=meeting-prep` so they return to this tab.

## Safety boundary

- Read-only: reads calendar, GitLab, mail and the Gemini notes Doc; writes only
  the notification, its own `series.json` and the local notes summaries.
- Invite text, GitLab titles, mail snippets and meeting notes are untrusted; the prompt says
  so, the model runs sealed, and notification text goes through the chat
  sanitizers.
- Attendee addresses that are not plain email addresses never reach a mail
  search query.
- Errors log only the exception class name; a failing calendar, GitLab link or
  mailbox never stops the other sources or the brief.
- A failed model call leaves the occurrence unseen, so the next run retries it
  while the meeting is still upcoming.
