# LoopX reference

The detailed reference for LoopX: where files live, configuration, scheduling, the dashboard, connectors, CLI commands and safety rules. For the short overview, see the [README](../README.md).

## Directory layout

Using the default install path, everything lands under one folder:

```
~/.loopx/            # the install directory (loopx binary, config, run state)
├── bin/loopx                   # the loopx binary (install-loopx.sh)
├── projects.json                # your config: GitLab projects to track  ┐
├── topics.json                  # your config: topics to monitor         │
├── loops.json                   # your config: scheduled-loop registry   ├─ yours
├── instructions.md              # your free-text instructions            │
├── connectors.json              # your config: connector accounts        │
├── ai_cli.json                  # your config: which AI CLI   ┘
├── bots/<id>/                   # a Bot (bot.json) and its memory (memory.json)
├── loop_scheduler_state.json    # managed automatically, not hand-edited
├── PROGRESS.md                  # live run state, updated every run
├── outputs/                     # ← generated docs & run history live here (gitignored)
│   ├── daily-review.md          #   latest GitLab-issue-loop report
│   ├── connectors/test-results.json  #   last Test result per connector account
│   ├── messages.json             #   Dashboard → Activity message thread
│   ├── status.json               #   GitLab loop's current/last run status
│   ├── status/<loop_name>.json   #   every other registered loop's current/last run status
│   ├── bots/<id>/                #   a Bot's conversation and the files attached to it
│   └── history/<date>.{md,log}   #   every past run's report + log
└── worktrees/                    # ← per-issue git worktrees for tracked projects (gitignored)
    └── <project>-issue-<iid>/    #   that project's own checkout, on branch feature#<iid>-<slug>
```

`projects.json`, `topics.json`, `loops.json`, `instructions.md`, and `ai_cli.json` always resolve to `~/.loopx/…` regardless of where this repo is checked out. `projects.json`'s scaffolded `worktree_root` defaults to `~/.loopx/worktrees` too.

Two more config files live outside this tree entirely, editable from the dashboard's **Settings → Connectors** and **Settings → Notifications** pages instead of by hand: `~/.gitlab/config.json` and `~/.slack/config.json`. Neither holds a secret: tokens and webhook URLs are in the macOS Keychain, and the files hold `keychain:` references. A secret pasted into a file is moved to the Keychain the next time LoopX reads it; if the Keychain cannot be used, LoopX refuses it and says why.

## Configuration


| File                                  | Holds                                                                                                                                                                                                                   | Managed via                                                                                                                                                                   |
| ------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `~/.loopx/projects.json`   | Which projects to track, their local checkout paths and target branch (both omitted for an issues-only project, which the loop analyzes and replies on but never changes code in), whether each uses worktrees, an optional `setup_cmd` (see [Worktree setup](#worktree-setup)), optional install/lint/test command hints, your GitLab username, and the worktree scratch directory (`worktree_root`, defaults to `~/.loopx/worktrees`) | Dashboard **Projects** page: the Track switch on each row of its Projects list, or copy [`config/projects.json.template`](https://github.com/encoreshao/loop-x/blob/main/config/projects.json.template) by hand, or let `install-loopx.sh` do it |
| ↳ per-project `instance` (optional)   | Overrides the top-level `gitlab_instance` for one project — set this when your projects span more than one GitLab instance. Falls back to `gitlab_instance` when omitted.                                               | Same file, per project entry — see the template's `harbor` example                                                                                                            |
| `~/.loopx/topics.json`     | Which topics to monitor and what counts as notable for each one (topic monitor loop only)                                                                                                                               | Copy [`config/topics.json.template`](https://github.com/encoreshao/loop-x/blob/main/config/topics.json.template) by hand, or let `install-loopx.sh` do it                                                                |
| `~/.loopx/inboxes.json`    | Which mailboxes to triage (provider, account, categories, VIP/excluded senders, Slack bundle) and the shared default category set (Inbox Triage loop only)                                                              | Dashboard's **Automations → Inbox Triage → Setup** (`/loops/inbox-triage-loop?view=setup`), or let `install-loopx.sh` scaffold it from [`config/inboxes.json.template`](https://github.com/encoreshao/loop-x/blob/main/config/inboxes.json.template)               |
| `~/.loopx/mail_oauth.json` | The Gmail/Outlook OAuth app's own client ID (and, for Google, client secret) — a one-time app-registration step, not a per-mailbox credential                                                                           | Dashboard's **Automations → Inbox Triage → Setup** page                                                                                                                                                     |
| `~/.loopx/loops.json`      | The registry of scheduled loops: each entry's name, schedule (weekdays/hour/minute), entry point module, timeout, and per-loop knobs — read by `loopx loop list`, polled by `loopx scheduler`                 | Copy [`config/loops.json.template`](https://github.com/encoreshao/loop-x/blob/main/config/loops.json.template) by hand, or let `install-loopx.sh` do it                                                                  |
| `~/.loopx/loop_scheduler_state.json` | Per-loop last-attempted date, so the scheduler never runs the same loop twice in a day — not something you hand-edit                                                                                            | Written automatically by `loopx scheduler`; seeded with today's date for every registered loop by `install-loopx.sh` and on the first launch of the Mac app / `loopx serve`, so enabling the scheduler doesn't fire an immediate run |
| `~/.loopx/instructions.md` (+ `instructions/<loop>.md`) | Your own free-text instructions, global and per loop, read at the start of every run                                                                                                                                             | Dashboard **Settings** page's Instructions tab                                                                                                                               |
| `~/.loopx/ai_cli.json`     | Which AI CLI (Claude Code, Codex, Gemini, Kimi, Cursor, Grok or an ACP agent) `loopx run` invokes for every registered loop; defaults to `claude`                                                                                                        | Dashboard **Settings** page's AI CLI tab, or let `install-loopx.sh` do it                                                                                                                |
| `~/.gitlab/config.json`               | GitLab instance URLs, project-alias → project-ID mappings, and a `keychain:` reference in place of each token                                                                                                               | Dashboard **Settings → Connectors** page                                                                                                                                                     |
| `~/.slack/config.json`                | Your Slack incoming webhook URL (and any per-bundle overrides)                                                                                                                                                          | Dashboard **Settings** page's Notifications tab (the default webhook) / **Settings → Connectors** page's Access bundles section (per-bundle overrides)                                                              |


`loopx project` and `loopx config` are the only code that reads `projects.json` — use them to sanity-check your config from a terminal:

```bash
loopx project list                 # every configured project alias
loopx project get <alias>          # that alias's full config, incl. resolved GitLab instance
loopx config get assignee          # the GitLab username being tracked
loopx config get worktree-root     # where per-issue worktrees get created
```

If `~/.loopx/projects.json` doesn't exist yet, every command that needs it fails fast with a message saying so — nothing silently guesses paths. Save a project from the dashboard's **Projects** page, or copy `config/projects.json.template`.

Note: the directory used to be `~/.loop-engineering`. The first `loopx` run (or `install-loopx.sh`) moves an existing one to `~/.loopx` and leaves a symlink at the old name, so paths already written into your configs and launchd plists keep working. Set `LOOP_ENGINEERING_HOME` to make loopx use a different directory.

**Access bundles** — per-project token/webhook overrides

Most projects just use their GitLab instance's default token. An **access bundle** is a named override — its own `{instance, token}` pair, plus an optional Slack webhook — for the rare project whose default instance token doesn't have the access that project needs.

Manage bundles from the dashboard's **Settings → Connectors** page, in their own "Access bundles" section:

- **Add a bundle**: name it, pick which GitLab instance it authenticates against, paste its token, and optionally a Slack webhook URL.
- **Assign a bundle to a project**: edit the project alias's row and pick the bundle from the **Bundle** dropdown — defaults to "(use instance default)".
- A bundle can't be deleted, and its instance can't be changed, while any project alias still points at it.
- Deleting a bundle also clears its Slack webhook override, if it had one.

Bundles live in `~/.gitlab/config.json`'s `bundles` key and, if a webhook override is set, `~/.slack/config.json`'s `bundle_webhooks` key — joined only by the bundle's name.

### Worktree setup

`git worktree add` brings no gitignored files, so every loop worktree also gets:

- **Built in:** `.ruby-version`, `config/database.yml`, and the Rails `config/master.key` and `config/credentials/{development,test}.key` when the project ignores them.
- **`.worktreeinclude`** at the root of the project's checkout (the same format Orca reads): one literal path per line, relative to the repository root; blank lines and lines starting with `#` are ignored. A leading `./` and trailing `/` are dropped. Absolute paths, `..`, `.git`, glob characters (`*`, `?`, `[`) and `!` lines are skipped. Only entries that exist in the checkout and that the worktree's `.gitignore` ignores are copied. A file is copied again when it changes; a directory only when the worktree has none yet. Symlinks pointing outside the checkout are skipped. At most 200 entries, a 64 KiB file, and 200 MiB / 10,000 files copied per worktree. Every skip is a `worktree include: skipped …` line, and the worktree is created anyway.
- **`setup_cmd`** (Project settings › Worktree setup command): one install command, `bundle install`, `bundle check`, `npm ci`, `pnpm install`, `yarn install` or `uv sync` with optional arguments and `RAILS_ENV=test `/`NODE_ENV=test `/`CI=true ` in front, no shell operators. It runs once in each new issue worktree (again only when the command changes), with a 15-minute limit. A failure is reported to the agent, which can still install on its own. In Fix now it replaces the lockfile install, and a failure stops the job.

### Subscription usage

**Settings → AI CLI → Subscription usage** (`pause_above_percent` in `~/.loopx/ai_cli.json`: 80, 90 or 95) pauses scheduled runs while the selected CLI's subscription is above that share of a usage window, until the window resets. "Run now" always runs, and a failed usage read never blocks a run.

- **Claude Code:** the 5-hour and weekly windows, read the way Claude Code's `/usage` reads them, for the account runs start on.
- **Codex:** read from Codex's own session files, `$CODEX_HOME/sessions/YYYY/MM/DD/rollout-*.jsonl` (default `~/.codex`), with no network call. LoopX takes the newest `token_count` record across the 20 most recently written files, so a long session that started days ago still counts. The home is the `CODEX_HOME` LoopX itself runs with: one set only in your shell profile is not seen. Its windows (5-hour, daily, weekly, monthly or rolling) are as of Codex's last session. A window whose reset time has passed is dropped.

**Settings → AI CLI → Fallback CLI** (`fallback_cli` in `ai_cli.json`, off by default; only installed CLIs other than the selected one are offered). A scheduled run that the pause would hold back runs on the fallback instead, unless the fallback is not installed or is paused itself; the pause still holds the selected CLI. With automatic account switching on (`auto_switch_accounts`), an issue-loop agent call that Claude stops for its usage limit resumes the same session on the next registered account with room (`claude --resume`, its transcript copied into that account's folder unless `loopx shared link` already shares it), and the run's later calls start on that account. A run (scheduled or Run now) that reaches its CLI's usage limit part way through, after any Claude account switch, is run again once on the fallback with `LOOPX_AI_CLI` set for everything below it and a handoff note in `outputs/handoffs/<run_id>/cli-fallback.md`: where the previous attempt stopped (the newest log lines), the handoffs it wrote and the files its checkpoints changed, capped at about 16,000 tokens (oldest log lines go first). The issue loop's prompts carry that note; the worktrees are kept. Each CLI's pause is kept separately in `quota_pause.json`. `run.started` records the CLI (`ai_cli`, `fallback: true` on the fallback) and a mid-run move emits `run.cli_switched`; both show in the activity feed.

The **Usage by CLI** card on the same tab shows the windows of every installed CLI it can read, tightest first, with Codex's "as of" time; a window at 80% or more takes the warning colour. Claude's row appears only while Claude is the selected CLI, since reading it takes Claude Code's Keychain token.

## Running it

**Manually**, once, to see it work before trusting it with a schedule:

```bash
loopx run issue-loop   # the daily GitLab issue loop
loopx run topic-loop    # the topic monitor loop
```

Both log to `outputs/history/`, and both also append every AI CLI invocation's output to `logs/loop-engineering.log` (viewable on the dashboard's **Runs → Logs** page); you can also trigger the GitLab loop from the dashboard's **Run now** button (Dashboard → Overview) without a terminal.

**On a schedule** — three ways:

- the LoopX app's built-in scheduler: while the app is open and **Settings → Run scheduled automations while LoopX is open** is on, it runs `loopx scheduler` every minute;
- launchd agents: `install-loopx.sh` renders the templates under [`launchd/loopx/`](https://github.com/encoreshao/loop-x/tree/main/launchd/loopx) into `<install dir>/launchd/` once, and you load them with a click each from the dashboard's **Settings → Daemons** page (which also shows whether each is currently loaded and its PID), or by hand with `launchctl load -w`;
- or run `loopx scheduler` from any scheduler of your own.

To check it is working, run `loopx scheduler status` (add `--json` for scripts): it shows when the last tick ran (each tick writes `~/.loopx/scheduler_heartbeat.json`; more than 3 minutes ago counts as stalled), what is queued or running, and each loop's next due time and last run, and exits 1 when something is wrong. `loopx doctor` includes the same tick check.

| Agent                                   | Runs                                                                                                                                             |
| ---------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------|
| `com.hermes.loop-engineering`           | `loopx scheduler`, every minute (`StartInterval`) — queues what is due; a worker runs the queue one loop at a time — runs whichever loop(s) registered in `~/.loopx/loops.json` are due |
| `com.hermes.loop-engineering-dashboard` | The web dashboard (`loopx serve`), always-on (`RunAtLoad` + `KeepAlive`)                                                                          |
| `com.hermes.loopx.backend`              | The backend bundled in `LoopX.app`, registered by the app itself (not a template in this repo)                                                    |

Which loops run and on what schedule is config, not code — edit `~/.loopx/loops.json` (see [`config/loops.json.template`](https://github.com/encoreshao/loop-x/blob/main/config/loops.json.template)) to change what is registered and when it's due; no new plist is needed. An entry runs only if its `entry_point` is one of the runners built into the binary or `custom:<name>`. To add your own, use **New automation** on the Automations page or describe it in Chat: it is saved as a `custom-<slug>` entry whose `custom` object holds its instructions, the tools it may read with and its cost limit per run, and one shared runner (`loops/custom/`) runs them all. They can only read and report. The **Settings → Daemons** page's per-agent schedule editor only applies to a plist's own `StartCalendarInterval`, which `com.hermes.loop-engineering` does not have (it ticks every minute on a fixed `StartInterval` and defers to `loops.json` for which loop is actually due) — editing a loop's own schedule is done in the **Loops** pages or by hand in `loops.json`.


## The dashboard

A localhost-only web UI (server-rendered pages, no JS framework) served by `loopx serve` — one Rust binary, also the API the Mac app talks to. `loopx serve --port N` picks the port (default `8420`; `--port 0` picks a free one). `install-loopx.sh` picks a random port in `48420`-`48620` the first time it renders the always-on `launchd` agent (overridable with `--port`, and never re-picked on a later `--upgrade`) — check `launchd/com.hermes.loop-engineering-dashboard.plist` in the install directory for the port an existing install is actually running on.


The sidebar keeps six views and Settings in reach, and lists what belongs to the open one: **Home** (Overview, Activity, Needs you, Office), **Tasks** (each project with its tasks under way), **Projects** (every project, then Add project), **Bots** (each Bot, then New Bot), **Automations** (pinned ones and those that need you, each with its state, then All automations), **Insights** (Runs, Analytics, Cost, Budget, Harness, Terminal) and **Settings** (General, Connectors, Daemons, Skills, Chat tools, Update). A dot on Tasks, Projects or Automations means something there needs you; on Bots, that a routine left a result you have not seen. Collapsed, or in a narrow window, only the views' icons remain; pointing at one shows its list beside it. `/work` and `/queue` lead to `/tasks`.

| Page | Shows |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Home** (`/`) | Views: Overview — Current/last run status, a live progress indicator, and the Run now button; Activity — A message thread with the loop, plus its own live progress indicator. Paste a GitLab issue link here to have the loop work on that one issue immediately, regardless of who it's assigned to. |
| **Tasks** (`/tasks`) | Every task LoopX is working on: issues, orchestrations and Fix now jobs, each with its project, what is being worked on first, then what needs you, with Planned and Closed (last 7 days, up to 20) folded below. `?project=<alias>` shows one project. Opening a task (`?task=<id>`) shows its steps, what its agents do now, plan, changes, branch, checks and cost, with Stop, Approve, Resume and Continue in Terminal where they apply. |
| **Bots** (`/bots`) | Your named teammates. Each opens as a conversation (`/bots/<id>`), with its memory, sources, routines and Delete under Settings (`?view=settings`). See [`docs/tasks/bots.md`](tasks/bots.md). |
| **Automations** (`/loops`) | What is running or waiting now, with Stop, Move to front and Remove, then a catalog splitting active loops from available ones; pinned loops, and any that need you, are listed in the sidebar while you are in Automations |
| — **GitLab Issues** (`/loops/issue-loop`) | Views: Live — Your currently assigned issues and open MRs, fetched live; Projects — Manage `~/.gitlab/config.json` (instances, project aliases, access bundles) and `~/.loopx/projects.json` (tracked projects, loop settings) without hand-editing JSON |
| — **Topic Monitor** (`/loops/topic-loop`) | Views: Live — Status and saved briefings for every configured topic; Topics — Add, edit, and delete monitored topics — a separate view on the same page, so configuration doesn't clutter the Live status view |
| — **Inbox Triage** (`/loops/inbox-triage-loop`) | Views: Inbox Triage's own live status (**Live**) plus mailbox connection and categories (**Setup**: connect Gmail/Outlook, categories, VIP/excluded senders, Slack bundle) |
| **Runs** (`/runs`) | Views: Automation Runs — Every run recorded under `outputs/loop-runs/` (one per issue or topic processed), most recent first — read-only; an overview strip shows total runs, success/escalation rate, average cost, and the experimental Loop Efficiency Score; History — Every past run's review report, newest first; Logs — The tail of `logs/loop-engineering.log` - every AI CLI invocation's output, across the GitLab loop, the topic monitor loop, and this dashboard's own chat assistant |
| **Projects** (`/projects`) | Every project, tracked or not. Each has an Overview (what needs you, tasks under way and recent, memory, setup), Memory (its profile, guide, lessons and proposals, and Rebuild profile) and Settings (repository, folder, branch, setup command, instructions, Tracked, worktree, delete). **Refresh memory** updates only the sections whose sources changed and keeps an approved profile approved. The Graph shows how projects are linked. |
| **Insights** (`/insights`) | Views: Analytics — The loop's performance over a selectable day window: a Loop Health score, outcomes, quality, risk & classification, failure breakdown, and learning trends; Cost — AI usage cost — the GitLab issue loop's own windowed cost, and total cost across every run under `outputs/loop-runs/`; Budget — Each recorded run's last-known budget status, plus rollups by loop definition and by day/week/month |
| **Harness** (`/harness`) | Views: Audit — A score and pass/fail checks for each loop definition |
| **Connectors** (`/connectors`) | Views: Accounts — Every connector account grouped by type, with capability chips, a Test button (**Send test message** for notification targets) showing its last result, and a "Managed on …" badge linking to the owner page for external accounts; Add — Pick a type and fill its form. Secrets go in a password field and are never shown again (leave blank to keep the stored one when editing) |
| **Settings** (`/settings`) | Views: General — Notifications (manage `~/.slack/config.json`'s default webhook), AI CLI (choose Claude Code, Codex, Gemini, Kimi or Cursor, with a live installed/not-found check for each; Gemini, Kimi and Cursor are marked experimental), Appearance (color mode, accent theme, auto-refresh interval — saved to this browser's `localStorage`), and Instructions (your own free-text instructions, read by the loop at the start of every run) — clustered as tabs on one page (the **General** view is split into Notifications / AI CLI / Appearance / Instructions tabs (`?tab=`)); Daemons — Load state, an editable schedule, and enable/disable for every `launchd` agent, plus a Registered Loops breakdown of every loop the unified scheduler runs (its own schedule and last-run status, read from `loops.json`); Skills — Find plugins (search the plugin catalogs of every marketplace Claude Code has added) and Recommended (encore-skills, superpowers and Anthropic's official development plugins), each with Install / Uninstall; then every external skill this loop depends on, and whether it's actually installed |

Every older URL (`/activity`, `/queue`, `/gitlab`, `/topic-monitor`, `/inbox`, `/loop-runs`, `/history`, `/logs`, `/analytics`, `/cost`, `/budget`, `/memory`, `/audit`, `/settings/general`, `/daemons`, `/skills`, and so on) permanently redirects (301) to its new home, query string kept, so bookmarks keep working.


## Connectors

A connector is an account the loops can talk to: a GitLab or GitHub instance, a Slack, Telegram or chat webhook, a Notion workspace, an RSS feed list, a Jira or Linear workspace, a mailbox, a Google Calendar, Google Docs, Google Sheets, Google Slides. Manage them on the dashboard's **Settings → Connectors** page (`/connectors`). Each type declares *capabilities* (`issues`, `merge_requests`, `pipelines`, `notify`, `feed`, `mail`, `docs`, `calendar`, `slides`, `gdocs`, `sheets`), and a loop can require a capability instead of a specific product.

| Type | Capabilities | What you enter | Secret |
| --- | --- | --- | --- |
| GitLab | `issues`, `merge_requests`, `pipelines` | URL | personal access token |
| GitHub | `issues`, `merge_requests`, `pipelines` | API URL (default `https://api.github.com`), username | token |
| Slack webhook | `notify` | — | webhook URL |
| Chat webhook | `notify` | pick a preset: Feishu, DingTalk, WeCom 企业微信 (group bot; personal WeChat has no bot API), Microsoft Teams, Discord, Google Chat, or Generic webhook | webhook URL |
| Telegram bot | `notify` | chat ID | bot token |
| RSS / Atom feeds | `feed` | feed URLs, one per line | — |
| Notion | `docs` (shown as Documents) | — | integration token |
| Jira Cloud | `issues` | site URL, email | API token |
| Linear | `issues` | — | API key |
| Mailbox | `mail` | external — managed on Inbox Triage setup | — |
| Google Calendar | `calendar` (shown as Calendar) | calendar ID (default `primary`) | Google sign-in (`calendar.readonly` plus `calendar.events`, so the chat can create events after you approve); the refresh token goes in the Keychain |
| Google Slides | `slides` (shown as Slides) | none | Google sign-in (`presentations` plus `drive`: copying a template someone else shared needs full Drive access); the refresh token goes in the Keychain |
| Google Docs | `gdocs` (shown as Docs) | none | Google sign-in (`documents` plus `drive`); the refresh token goes in the Keychain |
| Google Sheets | `sheets` (shown as Sheets) | none | Google sign-in (`spreadsheets` plus `drive`); the refresh token goes in the Keychain |

**Gallery and form.**

- **Add** opens a gallery of connector types, grouped into Google (first: Gmail, Google Calendar and Google Chat), Code hosting, Chat & notifications, Work tracking, Knowledge, Feeds and Mail (Outlook lives here), with a search box to filter them. Cards follow the accent selected in **Settings → Appearance** and each service's brand color, and each chat webhook preset has its own description.
- Each tile and each account row carries the service's brand logo (inline Simple Icons marks; services without one — Feishu, DingTalk, the generic webhook — get a lettermark).
- The chat webhook tile expands into the presets above, each with a one-line hint (for example, Teams Workflows webhooks may require Adaptive Cards) and a **Where do I get this?** link to that service's own docs.
- The add/edit form has an **Account** section (**Label** and **Connector id**; the id is suggested from the label until you edit it), a **Connection** section (the type's settings) and a **Credentials** section (the secret).
- Sign-in guide for Gmail and Calendar: [`authentication.md`](authentication.md).
- **Google Calendar** has no pasted secret: click **Connect with Google** (**Reconnect** once connected) to sign in. It reuses the Google OAuth client you already set up for Gmail on Inbox Triage's setup page (Gmail tab; if it is missing, the form links you there), so Google Cloud needs the same redirect URI, `http://127.0.0.1:<port>/oauth/google/callback`. The account row shows a **Connected** / **Not connected** marker, and **Test** reads the calendar. It requests `calendar.readonly` and `calendar.events`; a calendar connected before the second scope existed keeps working read-only until you click **Reconnect**.
- **Google Slides** also signs in with **Connect with Google** and reuses the same OAuth client (enable the **Google Slides API** and **Google Drive API** in Google Cloud). **Templates and decks** on its row opens `/connectors/slides`: **Refresh from Drive** caches the presentations you own or that were shared with you (`~/.loopx/slides/<id>.json`, file ids, names and links only), and the ticked ones are the only templates the chat can copy. Put `{{placeholders}}` in a template's text; the chat tools `slides.list_templates`, `slides.template_info`, `slides.create_deck` (a write: it waits for your approval) and `slides.review_deck` fill them in. Created decks are listed on the same page, where **Review** shows each slide's thumbnail and text next to an **Open in Google Slides** link. A connector signed in before this existed does not need to change.
- **Google Docs** and **Google Sheets** sign in the same way (enable the **Google Docs API**, **Google Sheets API** and **Google Drive API**). **Templates and documents** (`/connectors/gdocs`) and **Templates and spreadsheets** (`/connectors/gsheets`) work like the Slides page: **Refresh from Drive** caches names and links, and the ticked files are the only templates the chat can copy or edit. The chat tools `gdocs.list_templates`, `gdocs.template_info`, `gdocs.read`, `gdocs.create`, `gdocs.create_from_template` and `gdocs.edit` (and the same `gsheets.*`; `gsheets.create` takes `tabs`) read, create and edit files; the creates and edits are writes that wait for your approval. Chat can read a file that is a ticked template, one chat created, or one whose link or id you pasted into that chat session (pasted files stay read-only); it never opens an id it only saw inside a document. `gdocs.read` and `gsheets.read` take an optional `start` (a character offset into the document text, or a row offset counted across the sheet's tabs in order) and return `next_start` while there is more, so a long file is read in parts. `ops`, `fields` and `tabs` may be passed as JSON or as a JSON string. `slides.edit_deck` makes find-and-replace text edits on decks chat created; Docs and Slides edits report any `unmatched` find text, and the message after you approve names it. A preview panel beside the chat shows the file being read or changed.
- Required fields are marked `*`, the others say "(optional)", and fields have example placeholders. The secret field has a **Show**/**Hide** toggle.
- Buttons: **Save**, **Save and test** (saves, then runs the probe) and **Cancel**. If a save fails, the form is shown again with your non-secret values kept.

**Where things live.** Accounts you add on the page are *native*: their non-secret settings go in `~/.loopx/connectors.json`, and their secrets go in the macOS Keychain under the service `loop-engineering.connectors` (suffixed `.sandbox-<hash>` whenever `LOOP_ENGINEERING_HOME` is set, so a sandboxed run never touches the real ones). Secrets are never written to `connectors.json` and never shown again after saving.

**External accounts** are read through from the files that already own them, which stay where they are (only their secrets move to the Keychain): GitLab instances from `~/.gitlab/config.json` (id = the instance alias), Slack webhooks from `~/.slack/config.json` (`slack-default`, plus `slack-<bundle>` per bundle webhook), and mailboxes from `inboxes.json` (id = the inbox name). They show a "Managed on …" badge linking to the page where you edit them; you can still Test them here.

**Test buttons.** Every account has a **Test** button (**Send test message** for Slack, Telegram and chat webhooks); the last result is kept in `outputs/connectors/test-results.json`.

**Loops and notifications.** On **Loops**, a loop that needs a capability shows "Needs: …" chips, and it cannot be enabled (in the UI or by the server) until a connector with that capability exists. A loop whose `loops.json` entry declares `"routes_notifications": true` (its runner sends through `loopx notify --loop`) also gets a **Notify via** selection, stored as `notify: [connector ids]`. `loopx notify --loop` routes such a loop's notification to those connectors; with no `notify` set it posts to the default Slack webhook exactly as before. The built-in GitLab, Topic and Inbox loops don't declare it yet and still post to the Slack webhook directly; if one of them already has a `notify` list, Loops shows it read-only with a **Clear** button. You can try it from the CLI with `loopx notify --loop <loop> "<text>"`. The dashboard's AI panel can also list your connectors (chat tool `connector-list`). The chat can also call connector tools (GitLab and GitHub issues, pull requests and comments, RSS feeds, saved markdown documents), shows each call as a chip on the reply, and asks for an Approve click before any write.

**Already told.** An alert can carry an `about` key (`issue:<alias>#<iid>:<what>` for the issue loop's escalations, approvals, usage limits, specs and opened merge requests; `loopx notify --about=<key>` for your own). The outbox records each one it sends in `<LOOP_ENGINEERING_HOME>/told.json` (kept 14 days) and skips the same key from any loop for 24 hours, answering "already told". The daily digest receives the last day's list as `already_told`.

**Your memory.** `<LOOP_ENGINEERING_HOME>/you/` holds `preferences.json` (accepted preferences and the review notes already read), `history.json` (counts per project and loop per week, folded into months after 8 weeks and into years after 12 months) and `you.md`, rendered from both plus `projects.json`. The scheduler refreshes it weekly: it rolls new event files (complete days only) into the history, sends the review notes it has not read ("Request changes" notes on approvals and merge-request review comments the loop acted on) to one sealed model call capped at $0.10, and raises each lasting preference as a `preference` approval under Needs you. Remembering one adds it to `you.md`; Settings › Instructions lists and removes them. The issue loop and inbox triage read `you.md` with the custom instructions.

**Events that arrive mid-run.** Nothing interrupts a run. A loop queued while it is running (by its schedule, an event, a timer or a webhook) waits in the run queue, coalesced by loop and arguments, and runs after the current run ends. An issue comment posted while the agent works on that issue is not lost: `loopx issue comments --mark-seen` only moves the watermark past the notes in the copy synced at the start of the issue, so the next run reads the new comment.

**Outbox and quiet hours.** Every loop notification is tried once at once. If it fails in a way that can heal (HTTP 429 or 5xx, the server unreachable, a connector's network error) it is written to `outputs/outbox/` (one file per message, naming its target by account id and bundle, never a URL) and the scheduler's minute tick retries it after 1, 5, 15 and 60 minutes, then every 3 hours, for up to 24 hours. A timeout is not retried, since the message may have arrived. Quiet hours live in `<LOOP_ENGINEERING_HOME>/notifications.json` (`{"quiet_hours": {"start": "22:00", "end": "08:00"}}`, set on **Settings → Notifications**): routine messages are held and go out merged, per channel, when the window ends; urgent ones (approvals, escalations, Needs you, usage limits) are never held. The same page lists waiting and failed messages; failed ones are removed after 7 days or with **Clear**.

**Continue in Terminal.** The issue loop records the AI CLI session of every agent call (`issue.agent_session` events: CLI, session id, working directory, config dir). An escalated issue under Needs you whose session is known shows its resume command (`claude --resume <id>` or `codex resume <id>`) and a **Continue in Terminal** button. The button writes an executable `.command` file under `<LOOP_ENGINEERING_HOME>/resume/` and opens it with macOS `open` (only when the server may start processes), which starts your own interactive session (the default account's command clears `CLAUDE_CONFIG_DIR` / `CODEX_HOME` so a variable exported in your shell cannot redirect the resume) with your own permissions. Escalations without a recorded session show neither. The Mac app's "Needs your attention" alert (notch and island) offers the same as a **Terminal** button, through `POST /api/needs-you/continue` (`{"id": "escalated:<project>#<iid>"}`, with the lock file's token); the app sends only the item's id, never a command.

## Command names

`loopx --help` lists every command, and `loopx <noun> --help` its verbs. Commands follow one `noun verb` vocabulary: `loopx issue get web#42`, `loopx mr get web!7`, `loopx project get <alias>`, `loopx memory add`, `loopx report cost`. The nouns:

- Everyday: `serve`, `doctor`, `update`, `watch`, `run <loop>`, `review`, `loop` (`list|get|init|validate|audit|inspect|replay|status|doctor|cost|eval|exec`), `report` (`metrics|cost|learning`), `config` (`get|set|list`), `project` (`list|get|hints|lesson list|lesson add`), `issue` (`list|assigned|get|comments|images|comment|stats|risk`), `mr` (`list|get|diff|comment|open|push|fix`), `approval`, `auth`.
- Connectors and setup: `secret`, `mcp`, `slack`, `webhook`, `shared`, `timer`, `screenshot`, `gitlab` (`whoami|instances|projects|sync|cache`).
- Used by loops: `worktree add`, `memory`, `event`, `notify`, `topic`, `status set`, `message`.
- For your agents: `agent`. Everything the dashboard chat can do, as one JSON-printing command for a terminal, a script or another AI agent. `loopx agent --help` lists the actions and `loopx agent tools` the connector tools with their arguments:

  ```bash
  loopx agent status                                   # what every loop is doing
  loopx agent run-issue https://gitlab.example.com/g/p/-/issues/42   # start a worker
  loopx agent loop-disable inbox-triage
  loopx agent call timer.remind '{"when":"2h","note":"check the deploy"}'
  loopx agent call mail.search '{"query":"invoice","limit":5}'
  ```

  Combine it with `loopx worktree add`, `loopx run <loop>` and `loopx timer` for worktrees, workers and schedules. Write tools (`mail.send`, `gitlab.comment`, `calendar.create_event`, ...) still need your approval in the dashboard chat, so outside a chat session they run only when review is off for that tool in Settings.

**Renamed in 0.25.** The old spellings still work in 0.25: they run the new command and print its name on stderr. They are removed in 0.26.

| Old | New |
| --- | --- |
| `loops names`, `loops <field> <loop>` | `loop list`, `loop get <loop> <field>` |
| `ai-cli get\|set` | `config get ai-cli`, `config set ai-cli <name>` |
| `metrics`, `learning`, `cost report` | `report metrics`, `report learning`, `report cost` |
| `config aliases`, `config project`, `config command-hints` | `project list`, `project get`, `project hints` |
| `config assignee\|worktree-root\|local-paths\|instance` | `config get assignee\|worktree-root\|local-paths\|instance` |
| `issues list\|comments\|images`, `risk score` | `issue assigned\|comments\|images\|risk` |
| `gitlab get-issue\|list-issues\|post-issue-comment\|aggregate-issues` | `issue get\|list\|comment\|stats` |
| `gitlab get-mr\|get-diff\|post-mr-comment\|list-mrs` | `mr get\|diff\|comment\|list` (a ref is `project!iid`) |
| `gitlab list-instances\|list-projects\|sync-issue\|sync-project\|sync-group` | `gitlab instances\|projects\|sync issue\|sync project\|sync group` |
| `mr-fix run <ref>` | `mr fix <ref>` |
| `topic run`, `topic config names\|topic`, `topic seen get\|add` | `run topic-loop`, `topic list\|get`, `topic seen [--add]` |
| `memory-store add\|get` | `memory add\|get` |
| `memory get <instance> <project_id>` | `project lesson list` |
| `memory add <instance> <project_id> <lesson>` | `project lesson add`. No alias: the old form prints where the command moved and exits 1 |
| `events`, `messages`, `secrets`, `approvals` | `event`, `message`, `secret`, `approval` |
| `ledger backfill`, `loop ledger backfill` | `event backfill` |
| `notify-loop <loop> <text>` | `notify --loop <loop> <text>` |
| `status write\|topic` | `status set [--loop NAME\|--topic NAME]` |
| `timer cancel`, `worktree new` | `timer remove`, `worktree add` |
| `mcp add-playwright`, `mcp secret delete` | `mcp add playwright`, `mcp secret remove` |
| `auth google\|linkedin start`, `linkedin-login` | `auth google\|linkedin login` |
| `webhook setup\|off`, `approvals show` | `webhook install\|uninstall`, `approval get` |

## Scripts reference

Expand for the full list


| Command / script | Purpose                                                                                                                                                                                                                              |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `loopx run <loop>` | Runs one registered loop now (looked up from `~/.loopx/loops.json`) — logs to `outputs/history/`, records events, notifies Slack on failure; `loopx run issue-loop <alias> <issue_iid>` works a single issue. Invoked by `loopx scheduler` (on schedule) or the dashboard (on demand) |
| `loopx scheduler` | The tick launchd (or the app) runs every minute: reads `~/.loopx/loops.json`, adds whichever registered loop(s) are due to the run queue (`~/.loopx/run_queue.json`) and starts the queue worker, which runs them one at a time |
| `loopx loop list`, `loopx config get ai-cli` | The loops registry (`loops.json`: name, schedule, entry point) and which AI CLI (`claude`, `codex`, `gemini`, `kimi` or `cursor`) every loop invokes (`ai_cli.json`) |
| `loopx project`, `loopx config` | Reads `~/.loopx/projects.json` (`project list\|get\|hints`: aliases, per-project config; `config get\|list`: assignee, worktree root, local paths, instance, AI CLI; `config set ai-cli <name>` is the only write) |
| `loopx issue` (`assigned`, `list`, `get`, `comments`, …) | Lists open GitLab issues assigned to the configured user across configured projects; detects which notes on a cached issue are new since the loop last looked |
| `loopx project lesson list\|add`, `loopx memory` | Reads/records per-project lessons stored in the GitLab cache; reads/records per-issue task memory as markdown files (one per issue, plus a per-project MEMORY.md index) |
| `loopx shared [status\|link\|unlink\|here]` | One home for what AI tools keep between sessions, so switching Claude account or AI tool continues the same work. `link` merges every Claude account's `CLAUDE.md`, `projects` (sessions and memory), `plans`, `tasks`, `todos`, `skills`, `agents` and `commands`, Codex's `AGENTS.md`, `skills` and `prompts`, and Gemini's `GEMINI.md` and `skills` into `<home>/shared/` and replaces each with a symlink; the three instruction files become one `instructions.md`. Conflicting older files go to `<home>/shared/.backup/<time>/`. Quit running AI sessions first. `here` prints the task in progress (`PROGRESS.md`: done, next step, open questions, which tool or account last updated it), the newest Claude session to resume and the memory index for the current directory; the shared instructions tell every tool to read it first and keep `PROGRESS.md` current before it stops; `unlink` gives each tool its own copy again. Codex's sessions and memories stay its own (SQLite) |
| `loopx topic` | Topic registry (`topics.json`), the rolling 7-day dedup window per topic, and the topic monitor run (`loopx run topic-loop`) |
| `loopx run inbox-triage-loop`, `loopx loop list --kit` | The Inbox Triage runner; runs a LoopKit plugin |
| `loopx webhook install`, `loopx webhook status`, `loopx webhook uninstall` | GitLab webhooks at `POST /api/inbox/gitlab` (needs a tunnel you run; every other route refuses a non-localhost Host). `setup` stores a random secret token in the Keychain (`loop-engineering.gitlab-webhook`) and prints the GitLab settings: Comments, Issues events and Pipeline events. A delivery must carry `X-Gitlab-Token`; `X-Gitlab-Event-UUID` is de-duplicated over the last 1,000. An issue comment by someone other than `assignee_username`, or an open/update of an issue assigned to them, queues `issue-loop <alias> <iid>` (reason `event`); a failed pipeline of a configured project queues `pipeline-doctor-loop`. Each delivery is a `gitlab.webhook` event with kind, project, iid and what was queued, never the text |
| `loopx webhook add <name> [--signature-header H] [--delivery-header H]`, `loopx webhook list`, `loopx webhook remove <name>`, `loopx webhook deliveries <name>` | Signed webhooks from any service at `POST /api/hooks/<name>` (also through your tunnel). `add` stores a random secret in the Keychain (`loop-engineering.webhooks`) and prints the URL; the sender signs the body with HMAC-SHA256 in the signature header (default `X-Hub-Signature-256`, hex digest, optional `sha256=` prefix). Bodies over 256 KB are refused; the delivery header (else the body's hash) is de-duplicated over the last 1,000. Each accepted delivery is one `webhook.received` event with `hook`, `delivery` and the payload (JSON up to 16 KB, else a `truncated` marker), so a loop subscribes with `trigger: {type: event, on: webhook.received, where: {hook: <name>}}` and must treat the payload as untrusted. `deliveries` lists the last 100 outcomes (accepted, duplicate, bad signature, too large), never bodies |
| `loopx timer add <when> <note> [--urgent \| --run <loop> [--issue <alias>#<iid>]]`, `loopx timer list`, `loopx timer remove <id>` | One-off timers, kept in `outputs/timers/` and fired by the scheduler's minute tick. Without `--run` the note goes to you as a Slack reminder (through the outbox, so quiet hours apply unless `--urgent`); with `--run` the loop is queued then (reason `timer`) and, for an issue run, the note is added to the agent's prompt. `<when>`: `30m`, `2h`, `1d`, `09:00`, `2026-12-01 09:00` or RFC 3339; at most 90 days ahead, 200 waiting |
| `loopx notify`, `loopx notify --loop` | Posts a message to the configured Slack incoming webhook (`--urgent` sends it even during quiet hours); routes a loop's notification to its connectors. A message that cannot go out now waits in the outbox |
| `loopx worktree add`, `loopx mr open` | Creates (or reuses) an isolated git worktree on a `feature#<iid>-<slug>` / `bug#<iid>-<slug>` branch; pushes an issue branch and opens its MR — refuses anything not named `feature#*` / `bug#*` |
| `loopx mr create <project> --source B --target B --title T` | Opens a GitLab merge request from a pushed branch, its description on stdin; for people. The loops' Claude agents are denied it; the other AI CLIs have no tool list, so nothing refuses it there |
| `loopx screenshot` | Headless PNG of a page on localhost for an MR's before/after screenshots, using the Chrome already installed on the Mac: optionally starts an allowlisted dev server (`--serve "yarn dev"`), mocks backend calls (`--mock`), fakes a signed-in session (`--session`), and blocks every other origin. One `--timeout-s` budget (default 90 s) covers the server and the capture; a signal stops both and removes the temp Chrome profile |
| `loopx gitlab`, `loopx secret`, `loopx auth` | GitLab REST helpers and cache; connector secrets in the Keychain; Google/LinkedIn OAuth sign-ins |
| `loopx serve`, `loopx chat-tool` | The dashboard backend and the Mac app's API; the one command the dashboard chat assistant may run |
| `loopx bot-tool <id>` (hidden) | The one command a Bot may run, and only while it replies |
| `loopx loop`, `loopx event`, `loopx report`, `loopx issue risk` | Loop definitions (init, validate, audit, eval, ...), the event ledger and the reports built from it |
| `loopx doctor`, `loopx update`, `loopx status`, `loopx message`, `loopx approval` | First-launch checks; the update check; run status files; the dashboard chat inbox; pending approvals |
| `bin/scripts/install-loopx.sh` | Clone-free installer for the `loopx` binary: downloads the release build for this Mac, verifies it against `SHA256SUMS`, scaffolds the config, renders `launchd/loopx/*.plist.template`; `--upgrade` keeps config and replaces only the program; `--load-agents`, `--skip-service`, `--release-base` |
| `bin/scripts/uninstall-loopx.sh` | Removes a loopx install of either mode (LaunchAgents, `loopx.lock`, Keychain entries, `--remove-app`, `--keep-config`) |
| `bin/scripts/build_loopx_app.sh` | Builds the universal `LoopX.app` (Swift, `macos/LoopX`) around a given `loopx` binary |
| `bin/scripts/clean-build.sh` | Removes LoopX's old debug and test build output, keeping libraries and `target/release`; `build_loopx_app.sh --install` runs it |
| `bin/scripts/setup.sh` | Installs encore-skills, which holds the `gitlab-config` skill (the Settings → Skills set-up button runs it) |
| `bin/scripts/release_notes.sh` | Prints a version's section of `CHANGELOG.md` for the release notes |




## Safety boundaries

Fixed, and does not loosen with time or repeated success (see [`docs/tasks/gitlab-issue-loop.md`](https://github.com/encoreshao/loop-x/blob/main/docs/tasks/gitlab-issue-loop.md)):

- **Never merges a merge request.** The loop's job ends at "MR opened, verification passing" — merging is always a manual human step.
- Every code change happens on a `feature#<iid>-<slug>` / `bug#<iid>-<slug>` branch, never on the target branch directly: in its own git worktree, or in the checkout itself for a project tracked with worktree off.
- The agent works out each project's install/lint/test commands and logs them; an MR only opens after the loop itself re-runs that lint and test command and they pass, and the diff only touches files relevant to the issue.
- No arbitrary shell, no dependency upgrades, no reading `.env`/credentials/SSH keys — only the command allow-list in `instructions/loopx/gitlab-issue.md`.
- Issues are processed one at a time, sequentially, never in parallel.
- A verification failure on the same issue is never retried within a run — it escalates via a GitLab comment instead. (With `verification.mode: gate` the loop itself re-runs the project's checks and allows one bounded retry with the failing output as feedback; it never opens an MR whose tests/lint fail, and escalates with the `loop:needs-human` label instead.)

The Inbox Triage loop has its own fixed safety boundary (see [`docs/tasks/inbox-triage-loop.md`](https://github.com/encoreshao/loop-x/blob/main/docs/tasks/inbox-triage-loop.md)):

- **Never sends mail.** Neither mail provider module contains a send function, and the Outlook token it obtains is scoped without `Mail.Send` — sending is impossible at the token level, not just the code level.
- **Never archives, deletes, moves, or changes read state.** The only mailbox writes are creating `Loop/*` labels/categories, applying them, and creating reply drafts left in the mailbox's own Drafts folder.
- **Only `Loop/*` labels are ever applied.** Every category label, default or custom, must start with `Loop/` — `inboxes.json` is rejected on load otherwise, so a hand-edited system label like `TRASH` or `UNREAD` can never be applied to real mail.
- **Message bodies never persist.** They exist only in memory and in the prompt of the AI CLI call per inbox (plus at most one retry), which keeps no session transcript — never written to `outputs/`, logs, status, or the Slack digest, which only ever get sender, subject, category, the AI's short reason, and a draft link. The AI-written reply draft is saved only in the mailbox's own Drafts folder.
- **Inbox Triage runs on the selected AI CLI.** CLIs that cannot be locked down (Gemini, Kimi, Cursor) run with a visible warning. Claude runs with no tools; Codex runs with no shell, file writes, apps, plugins or MCP servers and keeps no session file (`codex exec --ephemeral --ignore-user-config`, so `~/.codex/config.toml` does not apply). Error text shown for an inbox is only loopx's own (exit code, timeout, could not start), never the CLI's output.
- **Refresh tokens and the Google client secret live only in the macOS Keychain**, never on disk in plain text or in a process's argv.

**Tool guard.** The issue loop's Claude calls already run with a `PreToolUse` hook (`loopx _agent-hook`, for the dashboard's activity line). The same hook now asks `crates/core/src/tool_guard.rs` about each Bash, Write and Edit call and answers `permissionDecision: deny` with a reason for a push to a protected branch, a branch deletion or `--mirror`/`--all` push, a download piped into a shell, `sudo`, a credential read (`security find-…`, `git credential fill`, `~/.ssh` keys, `~/.netrc`, `~/.git-credentials`, AWS and gh credentials), `rm -r` of `/` or a home folder, a LaunchAgent, cron job or `launchctl` install, a write to shell start-up files, or text matching a known secret shape. Each refusal is a `tool.denied` event carrying the tool and rule only. The other CLIs have no hook; they run in the agent sandbox instead.

**Skills and plugins.** Settings → Skills reads Claude Code's own files and runs nothing to list plugins: `plugins/known_marketplaces.json`, each marketplace's `.claude-plugin/marketplace.json` and `plugins/installed_plugins.json` in `~/.claude` (or a `CLAUDE_CONFIG_DIR` inside your home). The recommended plugins appear even before their marketplace is added. Nothing is installed until you click Install and confirm; LoopX then runs `claude plugin install <name>@<marketplace>` (or `claude plugin install <name> --marketplace <owner/repo>`, which adds the marketplace first) in the background with your login shell's `PATH`, one job at a time, and only for a plugin the catalog lists. It never passes `-y`, so a plugin that installs by running a marketplace-declared command fails instead of running it unasked. Uninstall runs `claude plugin uninstall`. Progress is in `outputs/plugin_install_status.json`, output in `outputs/plugin_install.log`. Plugins only affect Claude Code; the page says so when another AI CLI is selected. encore-skills has no marketplace file and keeps its set-up script.

**ACP agent.** Selecting `acp` in **Settings → AI CLI** runs loops on any agent that speaks the Agent Client Protocol (JSON-RPC over stdio), started from `acp_agent_command` in `ai_cli.json` (for example `npx @agentclientprotocol/claude-agent-acp`). Each run starts the hidden `loopx _acp` bridge under the agent sandbox; it starts the agent in the run's folder, opens one session with no MCP servers, sends the prompt, and prints one JSON result (reply, stop reason, the cost the agent reported in USD). It offers the agent no file or terminal access of its own. The agent decides which tool calls it asks about; LoopX allows reads, searches and commands, allows edits, deletes and moves only when every named path is inside the run's folders, and refuses everything else. That is not a tool allowlist, so `acp` runs unrestricted, like the other experimental CLIs. Near the run's timeout the turn is cancelled, then the agent is stopped. Chat, Inbox Triage, plugins and other sealed calls stay on Claude Code. The health check only confirms the command is set and its program is installed; it never starts the agent.

**Utility model.** **Settings → AI CLI → Utility model** stores an optional OpenAI-compatible endpoint as `utility_model` (`base_url`, `model`) in `ai_cli.json`, with its API key in the Keychain (`loop-engineering.config`, account `utility_model.api_key`). Release merge request summaries, title rewrites and review-memory distilling send one `POST {base_url}/chat/completions` there instead of a sealed CLI call; if the endpoint fails or is not set up, the call goes to the selected CLI as before. The URL must use https, or plain http on `localhost`, `127.0.0.1` or `::1`; redirects are not followed. Prompts sent there leave the machine unless the endpoint is local.

**Chat on Codex.** The dashboard chat runs `codex app-server`, the only Codex interface that sends a reply as it is written (`crates/core/src/agents/codex_chat.rs`). It has no shell, apps, plugins or hooks and keeps no session file. The app server reads `~/.codex/config.toml`, so LoopX turns off every MCP server and feature named there for the chat, uses Codex's default model unless you pick one in the chat, and stops the reply if another MCP server starts. Bots still run on `codex exec` and reply in one piece.

**Agent sandbox.** Claude runs are limited to the tools LoopX allows, but Codex (whose own sandbox never lets it commit in a worktree), Gemini, Kimi, Grok and Cursor Agent run with every tool call approved. In the issue loop, the topic monitor, LoopKit loops and the setup check LoopX starts them under `/usr/bin/sandbox-exec` (`crates/core/src/agent_sandbox.rs`): every write outside the run's work folders, the linked projects' git folders (issue loop and setup check), the temp folders, LoopX's home and outputs, Homebrew's prefixes and the CLIs' and toolchains' folders under `$HOME` is refused, and SSH keys, cloud credentials (`.aws`, `.azure`, `.config/gcloud`, `.kube`, `.docker`), `gh`, `~/.git-credentials`, `~/.netrc`, package-registry tokens and `~/Library/Keychains` cannot be read or written, except that `~/.ssh/known_hosts`, `config` and `*.pub` can be read so `git` over SSH works through your SSH agent. Codex's own `config.toml`, `hooks.json`, `rules` and `AGENTS.md` cannot be changed. Network, `git` and `loopx` keep working (LoopX's own secrets stay readable only through `loopx`, see the Keychain lock below). `LOOPX_AGENT_SANDBOX=off` turns it off. Chat does not need it: it already limits these CLIs to the chat tool.

**Codex job sandbox.** Where Claude is held to a fixed tool list and must not push (Fix now, the workers of an orchestration, the MR-feedback executor and the fix tester), Codex runs in a stricter version of that sandbox (`agents::codex::job_command`). It ignores your `~/.codex/config.toml`, apps and plugins, writes only in the job's folders, the git folder it commits in (not its `hooks` or `config`), the temp folders and the toolchains' folders, and cannot read LoopX's data, `~/.gitlab` or `~/.slack`, use your SSH agent, start `gh`, `glab`, `security` or a git credential helper, or reach the dashboard. The internet stays open. Codex reports no cost, so per-call budgets do not stop it; time limits do.

**Keychain lock.** When the running `loopx` is signed with an Apple-issued identity (Apple Development or Developer ID; `loopx doctor` shows `Keychain: only LoopX can read its secrets`), LoopX reads and writes its Keychain items through the Security framework and each item trusts only binaries with identifier `loopx` signed by that certificate. Any other program asking for one, including `security find-generic-password` from an AI CLI's shell, gets a macOS prompt instead of the secret. Items written by an earlier, unlocked build are moved under the lock the first time a locked build reads them. An ad-hoc or unsigned build (`Keychain: any program running as you can read LoopX's secrets`) keeps writing through `/usr/bin/security -i`, with the value on stdin, and those items trust `/usr/bin/security`. Once a signed build has locked them, an unsigned build or one signed with a different certificate gets a prompt per item (Always Allow adds it); `LOOPX_KEYCHAIN_LOCK=off` keeps a signed build unlocked.

**MCP secrets.** An MCP server with Keychain secrets is written into a run's `--mcp-config` as `loopx mcp-launch <spec> <sig>`: the file holds no secret, and the launcher reads them from the Keychain itself. `<sig>` is an HMAC of the spec (command, args, environment, which Keychain item feeds which variable) under a key kept in the Keychain service `loop-engineering.mcp-launch`, so a changed command is refused. The server starts with only the spec's environment plus `HOME`, `USER`, `LOGNAME`, `TMPDIR`, `LANG`, `LC_ALL`, `LC_CTYPE`, `TERM`, `SHELL`; anything else the caller sets (`NODE_OPTIONS`, proxies) is dropped.

The Slack agent (see [`docs/tasks/slack-agent.md`](https://github.com/encoreshao/loop-x/blob/main/docs/tasks/slack-agent.md)) has its own boundary:

- **Only allowlisted Slack users can start work.** An empty allowlist makes the listener refuse to start; anyone else gets one fixed refusal.
- **Everyone on the allowlist acts as you.** Each allowlisted person uses your full agent, gets replies built from your mail and calendar by DM, and can answer your approvals.
- **Agent replies are escaped** (`&`, `<`, `>`), so a reply cannot ping a channel or user or disguise a link.
- **Opt-in install.** Saving the connector or its tokens starts nothing; the background listener is installed only by a separate, explicit Install (or `loopx slack install`), after stating what it does.
- **Mail and calendar data is answered by DM, never in a channel.** A private-call ledger (`outputs/chat-private/<session>.jsonl`, written before the tool runs) makes a thread that ever touched mail or calendar DM-only, sticky for that thread; the ledger is never pruned.
- **Slack text is untrusted** user content under the chat agent's existing lock-down, and Slack turns are stored as already seen so no loop picks them up as new messages.
- **Approvals answered in Slack need the listener running** and an allowlisted user; the approvals store locks decisions, so a decided approval keeps its first answer.
