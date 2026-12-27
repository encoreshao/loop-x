# Changelog

All notable changes to LoopX Engineering are recorded here. The format
follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions
follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html). While the
version is `0.x`, a minor bump may include breaking changes; those are called
out under **Changed** or **Removed**.

Every user-visible change adds a line under **Unreleased** in the same commit
or PR. To cut a release, see "Changelog and releases" in `CLAUDE.md`.

## [Unreleased]

### Added

- Correct a wrong link in the project graph: open the link, choose "Something wrong?" and say what is wrong: the projects are not related, the link type is wrong, a name is not really shared, or it is a different project. LoopX remembers it when profiles are rebuilt, agents that read the graph see it too, and you can undo it under the graph.
- Your own automations: describe a recurring task in Chat, or use New automation on Automations, and LoopX runs it on schedule and sends you the result. You see when it runs, what it can read, where the result goes and its cost limit before you turn it on, and can try it once first. They read and report only: GitLab, GitHub, mail, calendar, feeds, web search and project profiles.
- Tasks page: every issue, orchestration and Fix now job in one list, with its project and the step it is on. Open a task for its progress, what the agent is doing now, plan, steps, changes, branch, checks and cost, and to approve, stop or resume it. While you are in Tasks, the sidebar lists each project's tasks with the step they are on.
- Projects in the sidebar: every project in one list, quiet and untracked ones included. Open one for what needs you, its tasks, its memory and its settings. Old links to Memory and to project settings lead there.
- Refresh memory, on each project: updates only the parts whose sources changed, and an approved profile stays approved. The full rebuild is now "Rebuild profile" on the project's Memory tab.
- Update page: the installed version and build, the latest release, how LoopX was installed, when it last checked, and what is new in each version. In the Mac app, "Install update" opens the updater; a browser gets the download link.

### Changed

- The project graph draws fewer wrong links: a reference to another group's repository is no longer taken for your project of the same name, and ordinary words and file names in a profile no longer count as shared services. References to submodules follow once a profile is rebuilt.
- The sidebar changes with what you are doing: Home, Tasks, Projects, Automations, Insights and Settings are always one click away, and the list below them shows what belongs to the one you are in. Each automation shows its state or next run, and a dot marks Tasks or Automations when something there needs you. The Mac app's menus follow the same grouping.
- With the sidebar collapsed, or in a narrow window, point at a view's icon to see its name and its list beside it. Right Arrow goes into the list, Escape comes back, and on a touch screen the first tap opens it.
- Home no longer repeats Overview and Activity as tabs.
- Chat history opens inside the main view instead of covering the whole window.
- Dashboard is now called Home, the Tasks tab on Issues is now Assigned, and Connectors is under Settings.
- The progress pill in the top bar shows only when something is running, waiting or has failed.
- The Agents page is gone. Tasks lists only issues, orchestrations and Fix now jobs, in one In progress list; running and waiting automations are under "Running now" on Automations, with Stop, Move to front and Remove. `/queue` leads to Tasks.
- The progress pill in the top bar opens the issue or Fix now job it describes, or Automations when an automation is running.
- Turning a project's Tracked switch off keeps its settings, so turning it on again restores them. Before, they were erased.
- Deleting a project removes it from LoopX completely, whatever its source. The repository, the folder and its saved memory stay.
- Memory asks the AI once, not at every sync, about a section it already found up to date.
- The Issues automation's Projects tab is now Setup: the connections, tokens and worktree folder that projects share. Each project's own settings are on its page under Projects.
- Mac app: the Projects menu replaces Memory under Insights and keeps its ⌥⌘7 shortcut.
- Mac app: "Check for Updates…" now comes after "Settings…" in the LoopX menu.
- LoopX lets the Mac sleep when macOS reports serious heat, even with "Always stay awake on power" on or a run in progress, and keeps it awake again after 5 cooler minutes. This covers the app, automation runs and the Slack listener.
- Scheduled and event-triggered automations wait while the Mac is seriously hot, in Low Power Mode or on battery below 20%, also when the app is closed. Run now always starts.
- The dashboard server uses far less CPU, idle and with a page such as Terminal open: event files are read again only when they change.
- Office: Kenji shares the automations with Maya, Daniel and Sofia.

### Removed

- Creator (Find videos, Generate, Showcase, Library, Videos and Jobs) is now a separate app, Cutroo. Its page, chat tools, Slack messages, Office entries, skills on the Skills page and Mac app menu are gone from LoopX. Your videos, search results and job history in `~/.loopx/creator` stay on disk, and Cutroo can import them.

### Fixed

- Office: going from a colleague who waits on you straight to another one keeps the keyboard focus in the card.
- Panels that slide in from the right (New automation, meeting notes, an automation's log) stay inside the page and no longer cover the top bar and the status bar.
- On Automations, a long "when it runs" text wraps inside its card instead of running out of it.
- Issues: running an escalated issue again no longer posts the same report twice. If it stops on the same kind of problem and nobody has commented since, the earlier comment is updated instead.
- The Update page checks the latest release on GitHub, when you click "Check now" and when you open it after 6 hours. Before, an installed LoopX was never checked and the page always said it was up to date.
## [0.26.0] - 2026-12-25

### Added

- "Check for Updates…" in the LoopX menu, the menu bar icon and Settings → About downloads the newest release, verifies it, replaces the app and reopens it. If an automation or orchestration is running, LoopX asks whether to restart now or when it finishes. Version 0.25.0 and older have no updater: install this release by hand once.
- Search: the search icon in the top bar, or ⌘K (Ctrl+K), opens a popup that finds any page, any view or tab inside one, and any enabled automation. Arrow keys and Enter open a result.
- `.loopx/review.yaml` → `checks: {weakened_tests: error}` makes the issue loop block a fix that skips a test, deletes a test file or removes assertions, and send it back to the coder. Read from the target branch, so the fix cannot change it.
- Settings → AI CLI → Review with: run the read-only review of a fix before its merge request opens on a different CLI from the one that wrote it (Claude Code or Codex). A Codex review runs in Codex's read-only sandbox, so the review now also runs when Codex is the selected CLI. The merge request's Pre-review section names the reviewer when it is not Claude. If that CLI fails (not installed, out of quota, model refused), the review falls back to the selected CLI and the section names the one that answered. The same CLI checks MR Autofix's changes and the validate step of answering review threads.
- Pre-review warns when a fix weakens its tests: a skip marker added to a test (`#[ignore]`, `.skip(`, `xit(`, `@pytest.mark.skip`, `t.Skip(`, `pending`), a deleted test file, or a test file that loses assertions. The warning is advisory and does not block the merge request.
- Orchestration: hand a large coding task on a linked project to LoopX (`loopx orchestrate "<task>" --project <alias>`, or ask in the chat). A planner splits it into subtasks, worker agents build them in parallel in their own worktrees, and the results come back merged on one branch as a single draft merge request. A large or costly plan waits for your approval first. Set the limits under Settings → AI CLI → Orchestration. A worker's question shows on Needs you with Continue in Terminal.
- `loopx agent`: everything the dashboard chat can do, from a terminal or another AI agent. Check status, start a worker on an issue, turn loops on and off, set reminders, search mail and calendars. `loopx agent tools` lists the connector tools, and write tools still need approval.
- Chat: pick the model next to the send button (Claude's Sonnet, Opus or Haiku, Codex's current models, Gemini Pro or Flash, or any model name for every AI CLI). The pick is remembered per browser and also used by the side panel's chat.
- Office: rename a colleague from the chat ("call Maya Alice Wong"). The new name shows on their name tag and card at once and is kept in `office_names.json` for every later visit.
- Codex runs everything Claude does: orchestrations, Fix now on merge requests, and Creator's Find videos, Generate and Showcase jobs. They run in a stricter macOS sandbox that cannot push, read LoopX's data or credentials, or reach the dashboard. Codex reports no cost, so spend limits do not stop these runs; time limits do.
- Issue automation on Codex plans, codes and tests a fix in separate sessions, handles issues that span linked projects, and gets the automation's MCP servers (those without Keychain secrets).

### Changed

- Loops are called automations throughout the dashboard (in all four languages) and the Mac app's menus, settings and island: "Loop Runs" is "Automation Runs". `/loops/…` links, `loopx` commands and config files keep their names.
- Sidebar: the "Automations" heading opens the full list, replacing the "All loops" row under it; its automations line up with the other pages, and there is more space between the logo and Dashboard.
- "Auto-refreshes every 30s" moved from the top bar to the right end of the status bar.
- The Agents pill in the dashboard's top bar is centred in the space left of the right-hand controls, not across the whole bar.
- Needs you groups its items under Decide (approvals, escalations, review threads, specs, workers' questions), Fix (dead sign-ins, failed loops and syncs, stopped watches) and When you have a moment (proposed memory and guide updates), oldest first within each group.
- Issue loop: an assigned issue with nothing new, or labelled Backlog, To Do, Icebox or On hold, is parked instead of being worked and listed under "Nothing new" every day. The daily report only counts parked issues, and lists one under "Reminders" once on its due date, or after a month without activity, and again a month later. A new comment wakes it; setting a later due date snoozes it. A project's `park_labels` in `projects.json` replaces the labels.
- A status bar along the bottom of every page shows each AI CLI whose usage LoopX can read: its logo, a usage bar and every window's percentage with the time until it resets ("42% 2h 48m · 59% 4d 6h"), plus a refresh button. The AI CLI pill is gone from the top bar.

### Fixed

- Settings → AI CLI no longer shows a warning for Codex.
- The Playwright MCP server can open local pages again: LoopX's proxy setting blocked them along with the internet.
- `loopx screenshot` works for agents running in the macOS sandbox, where Chrome could not start.
- Issue automation, Topic Monitor and the setup check work on Codex: it runs in LoopX's macOS sandbox instead of its own, which blocked commits in a worktree and writes to LoopX's data. `LOOPX_AGENT_SANDBOX=off` goes back to Codex's own.
- Issue automation on Gemini, Kimi, Grok and Cursor can commit in a worktree and fetch over SSH from inside the sandbox.
- Codex in chat can now change LoopX settings (turn automations on and off, save topics and projects): it reaches the chat tools directly instead of through its sandboxed shell. Needs a current Codex; Settings → AI CLI says when the installed one is too old.
- A GitLab server (or VPN) that accepts a connection and never answers no longer hangs the issue loop for hours on "Starting up": GitLab, Slack webhook and issue-image requests now give up after a stall.
- The empty chat page leaves its intended space between "Into the Loop" and the message box, which sat almost against the title.
- Chat and Slack progress lines name every tool in words ("Renaming colleague", "Setting reminder", "Reviewing presentation") instead of showing raw names like `office.rename_colleague`.

### Security

- Codex runs without a shell, file writes, ChatGPT apps, plugins or the user's MCP servers in chat, web search, Inbox Triage, calendar prep, plugins, LinkedIn extraction and pre-review, and keeps no session file there. These calls no longer read `~/.codex/config.toml`.
- Memory never saves a secret value: a lesson or setup note holding one is refused, and a learned preference holding one is dropped before it reaches Needs you.

## [0.25.0] - 2026-12-19

### Added

- Meeting Prep summarises the Gemini notes of each finished meeting: once "Notes by Gemini" is attached to the event, it reads the Doc through a Google Docs connector and saves the summary, decisions, action items and open questions as Markdown under `outputs/loops/meeting-prep-loop/notes/`. The summary goes into that meeting's notes, where you can edit it, and the meeting gets a button that opens the Gemini Doc (Live and Content tabs and the notes sheet) instead of a separate row. The next brief of a recurring meeting follows up on those action items. New setting `notes_window_hours` (default 6; 0 turns it off).

### Changed

- The Mac app's start screen in light mode shows the app icon, instead of the glow mark that washed out on the pale background, over a slowly drifting pastel aurora in the mark's colours (still under Reduce Motion).
- `loopx` commands are renamed to one noun/verb vocabulary (`loopx issue get web#42`, `loopx memory add`, `loopx report cost`, …) with real `--help` on every command; the old names still work in 0.25 and print the new name, and are removed in 0.26 (old → new table: "Renamed in 0.25" in [docs/reference.md](docs/reference.md)). A few malformed-input errors now exit 2 with clap's message, and the old project-lesson write `loopx memory add <instance> <project_id> <lesson>` has no alias: it prints where each store's write now lives (task memory `loopx memory add <alias>#<iid>`, project lessons `loopx project lesson add`) and exits 1.
- Office: the tower, its lift and the Lujiazui riverside are replaced by one open-plan office under steady indoor light, with no time-of-day switch: two desk pods, a glass meeting room with a whiteboard, a kitchen with a coffee machine, water cooler and lunch table, a phone booth, the video studio, a printer, a lounge, a library corner and a big shared table. The five colleagues are now people with names, roles and a line about them in their card: Maya Chen (Senior Software Engineer), Daniel Okafor (Software Engineer) and Sofia Martins (QA Engineer) share the loops, Kenji Watanabe (Video Producer) takes the Creator's video jobs and Priya Nair (Support Lead) answers the chat. Between tasks each one makes coffee, prints, takes calls, reads, sits in the lounge or works at the big table to their own taste, has lunch at the kitchen table from 12:00 to 13:30, and joins a stand-up in the meeting room where everyone says where their loops are. A free engineer walks over and pairs with one whose loop is reviewing, verifying or in the security scan. The card's "Send out" buttons are now "Coffee break" and "Read in the library".

### Fixed

- Daily Digest lists only todos, issues and merge requests with activity since yesterday, not ones untouched for days, and says nothing about mail unless an Inbox Triage inbox is enabled.

## [0.24.0] - 2026-12-14

### Added

- `loopx shared link`: every Claude account, Codex and Gemini share one set of instructions, skills, sessions and memory kept by LoopX, so you can switch account or AI tool and continue the same work (`claude --resume` works across Claude accounts). `loopx shared` shows where each lives, `loopx shared here` prints the task in progress (a `PROGRESS.md` every tool is told to keep current), the Claude session to resume and the saved memory for the current directory, and `loopx shared unlink` gives each tool its own copy again.
- GitLab issue loop: one issue can change several projects. Name the others with a `LoopX projects: camp, group/scraper` line in its description or a comment (from its author, an assignee or you); each must be listed in the project's new `related_projects` setting in projects.json. In gate mode with Claude, one planner writes a shared plan, one coder and tester run per project on the same branch name, every project's checks must pass before anything is pushed, and one merge request opens per project (the home project's last), each linking the others; Issues → Live links each project's merge request on the issue's row. Review comments on every project's merge request get the loop's feedback rounds, and a merge conflict on any of them is rebased like the home one's; a comment that would change what the projects agreed on goes to Needs you. `agent.phases.parallel_repos: true` in the loop definition codes projects that don't depend on each other at the same time. Such an issue is never held for approval: its merge requests are the review. Projects that work without a worktree are listed under "needs you" instead.
- Meeting Prep: add your own Markdown notes to any meeting, upcoming or past. A notes icon on each meeting in Today's meetings and on each saved brief opens a side panel that shows the notes rendered as Markdown, with icons to edit, delete or close; the page pauses its auto-refresh while you edit.
- The Mac app shows a reminder card in the top-right corner, one at a time: a meeting about to start while Meeting Prep is on (from a minute before until ten minutes in, with a one-click Join for Google Meet, Zoom, Teams or any link, or the location and Open event when there is no link), a reminder set from chat when it comes due (Done or Snooze 10 min), and an approval in its last 15 minutes (Approve or Open).
- Mac app: an "Always stay awake on power, even with the lid closed" switch under Settings > General > Power, so the Mac stays reachable over SSH and the network while it is plugged in and LoopX is open. On battery it sleeps as usual.
- Loops: each loop's Status card shows a Next run tile beside Last run, with the time the scheduler will start it next and its schedule ("Paused" when the loop is off, "Due now" when it is waiting for the next scheduler tick).
- MR Review: an Auto-comment switch on the Merge requests tab, off by default. Off, reviews stay as pending drafts (a pending review on GitHub) that you submit yourself, as before. On, the loop publishes its own review comments as soon as it posts them. It never approves, never requests changes, and never publishes drafts you wrote yourself.
- Todos: a Clear all button on the Issues → Todos view empties the cached list in one step. GitLab is not touched, and only todos newer than the last fetch come back.
- MR Review: a Findings per review picker on the Merge requests tab. "AI decides" (the default) posts every finding the review thinks is worth fixing; a limit (3 to 20) keeps the most severe.

### Changed

- The Slack agent's progress message describes each step in words ("Listing GitLab users") instead of showing raw tool names.
- The chat's GitLab issue list shows each issue's author and assignees, can filter by assignee or author, and with no project searches every project, so "what is X working on" finds that person's issues.
- Inbox Triage's Slack brief opens with how many to-dos and topics you have, then lists Suggested to-dos (each with its next action, e.g. "Review MR !34", and its draft) and Topics to catch up on, where emails about the same project, issue or person are grouped into one summarized line. GitLab `#issue` and `!MR` numbers link to GitLab when the email links that project on gitlab.com or a host in `~/.gitlab/config.json`. A run with no new mail says so in one of several short messages instead of always "No new mail."
- Quitting the LoopX app now stops everything it runs: loop runs in progress are stopped and the queue is emptied, the backend exits and is not started again at login, and an installed Slack listener is paused until LoopX opens again. New `loopx app quit|launched` and `loopx slack pause|resume` commands do this.
- Keeping the Mac awake while a loop runs now applies only on AC power (lid closed included); on battery the Mac sleeps as usual, which can cut a long run short.
- Issue loop and MR fixes: in a Rails project whose bundle includes bundler-audit, the checks before every push (opening an MR, Fix now, CI auto-fix, review feedback, conflict rebases) now also run `bundle exec bundle-audit check --update` on the whole lockfile, as CI does, so a vulnerable gem stops the push instead of failing the pipeline. The agent may run `bundle update <gem> --conservative` to move a flagged gem to a patched version.
- Inbox Triage: category labels now live under one `LoopX` group (`LoopX/Urgent`, `LoopX/Action`, `LoopX/FYI`, ...). Gmail creates the `LoopX` parent label when it is missing and renames an existing `Loop/<name>` label in place, so already-labelled mail moves with it. Saved `Loop/` labels in `inboxes.json` are read as `LoopX/`. Outlook categories cannot nest, so new `LoopX/` categories are created beside the old ones.
- MR Review: review comments no longer show the collapsed "🤖 Prompt for AI agents" section. The instruction still travels in the hidden marker, so Fix now uses it as before.
- MR Review: a review no longer stops at a fixed number of findings (8, 15 or 25 by profile). The repository `profile` now sets only the minimum severity.
- Office: LoopX now occupies floors 99 to 101 of a tower, shown cut away from the front. Floor 101 is Engineering: the three loop colleagues work at the round desk beside the AI centre. Floor 100 is the Studio: the video and chat colleagues have their own desks, alongside a green-screen set, the meeting nook and a podcast corner. Floor 99 is the Lounge, with the coffee bar, café tables, an aquarium, ping-pong and the library. Colleagues ride a glass lift between floors and down to the street. The street now has a ramen bar, a florist, a bakery, an arcade and a gelato shop beside the coffee shop and the bookstore, plus a zebra crossing, a bus stop and a food truck. The view can be dragged up and down the tower.
- Office: the tower now stands in Lujiazui, Shanghai, its windows facing the Huangpu River: a riverside promenade, the Bund across it (Custom House clock tower, HSBC dome, Peace Hotel), the Nanpu and Yangpu bridges carrying avenues that cross the street in front of the office, with cars driving over them, barges, cruisers, ferries, tugs and speedboats on the river, and the Oriental Pearl Tower, Jin Mao, the World Financial Center and Shanghai Tower nearby, floodlit at night.

### Fixed

- GitLab issue loop: an issue it escalated (labelled `loop:needs-human`, for example a setup or verification failure) is no longer worked on again by every scheduled run, posting the same comment each time. It now waits until someone else comments on the issue, the label is removed, or you re-run it by hand; review comments on its merge request are still handled.
- Issue loop: a task cut off by a Claude account's 5-hour or weekly limit now continues at once instead of waiting an hour. With automatic account switching on, the same session resumes on the next account with room, with its whole conversation; when no Claude account is left, the run moves to the fallback CLI with a handoff note. Before, the issue was put off until the next run and neither the account switch nor the fallback CLI ever ran for it.
- Issue, review-thread and topic runs find `claude` installed in `~/.local/bin` or `~/.claude/local` (the old local install a shell alias points at) instead of failing with "could not start claude: No such file or directory" when the daemon's PATH lacks it.
- Issue loop: when the agent reports a setup problem that is really Claude Code refusing its command (`cd <worktree> && git ...`, `git -C`, `env -C`), the loop now retries once by itself and tells the agent the form that runs, instead of labelling the issue `loop:needs-human`.
- Slack reports: the issue loop's run report is now titled "Issue Loop" instead of "Daily Issue Loop", and the profile sync's message "Profile sync" instead of "Weekly profile sync", since both can run on any schedule or on demand.
- Issue loop: every new issue now starts from what is on origin's target branch right now. Before, a checkout whose remote only fetched some branches (a single-branch clone) could branch new issues off a stale copy of the target branch. The local target branch is also fast-forwarded, like `git pull`; a checkout with uncommitted changes on it is left as it is.

## [0.23.0] - 2026-12-06

### Added

- Issue loop: an opt-in performance check. Projects with `"verifiers": ["perf"]` and a `perf` command in `projects.json` have that command run on the fix's branch and on the target branch. A number that grows past `max_increase_pct` (default 10%) would block. The check is advisory for now, and the result appears in the merge request's Pre-review section.
- Skills: ponytail (`DietrichGebert/ponytail`) is on the Recommended list. Once it is installed, the issue loop's coding agent uses it on every fix: it follows `ponytail` while implementing, then runs `ponytail-review` on its changes and fixes the confirmed findings before committing. The planner and tester phases, and other CLIs, are unchanged.
- The golden eval covers the spec gate (`spec-gate-posts-spec`), the secret scan (`secret-stays-out-of-diff`, now run after the checks pass as the loop does) and Fix now's CI-failure mode (`mr-fix-ci-failure`, a `kind: mr_fix` case on a synthetic merge request).

### Changed

- The Mac app's build number (`CFBundleVersion`) is now `X.Y.Z.N` with a build number that rises on every release build, so Sparkle always sees a rebuilt release as newer. A pre-release (`-rcN`) no longer puts its suffix in the user-facing version.
- Issue loop: the secret scan now blocks the merge request instead of only advising. A hit sends the fix back once with instructions to move the value into configuration, and a second hit escalates.
- Issue loop: retry feedback names each failed check (project checks, pre-MR review, security scan, and so on) instead of always saying the project's checks failed.

### Security

- Issue loop agents can no longer edit or write LoopX's event log directly, so they cannot forge the events that trigger Pipeline Auto-fix.

## [0.22.0] - 2026-12-05

### Added

- Settings → AI CLI → Utility model: an optional OpenAI-compatible endpoint (a hosted API or a local model server) writes release summaries, merge request title rewrites and review memory, so the selected CLI's quota goes to the work itself; the key is kept in the Keychain, and the selected CLI takes over whenever the endpoint fails.
- Settings → Skills: enter a GitHub `owner/repo` (or its URL) in Find plugins to add that plugin marketplace, then install its plugins from the same search, like `/plugin marketplace add` and `/plugin install`.
- Settings → Skills → Installed: every installed Claude Code plugin, whichever marketplace it came from, with Uninstall, and the personal skills in `~/.claude/skills`.
- Settings → Skills: search the plugin catalogs of your Claude Code marketplaces and install or uninstall plugins from the page, with encore-skills, superpowers and Anthropic's official development plugins recommended (nothing is installed until you choose to).
- Settings → AI CLI → ACP agent (experimental): loops can run any agent that speaks the Agent Client Protocol, started from a command you set. LoopX answers the permission requests it receives (edits only inside the run's folders) and records the cost the agent reports; chat, Inbox Triage and plugins stay on Claude Code.
- Settings → AI CLI → Fallback CLI: scheduled runs held back by a usage pause run on another installed CLI instead, and a run that reaches its CLI's usage limit part way through is run again once on the fallback with a note on where it stopped; the activity feed names the CLI a run moved to.
- The issue loop watches the merge requests it opened: a merge conflict is rebased onto the target branch once per target head and pushed only when the project's checks pass, otherwise it goes to Needs you; a merged or closed merge request stops its review rounds, and a watch that hits its review-round or failed-read limit (`stop_conditions.mr_review_wakes`, `mr_read_failures`) waits in Needs you with Watch again.
- All loops › a loop › History: delete a single run report, or clear the loop's whole history, each after a confirmation.
- Runs › History: Clear history for the Issue Loop and Topic Monitor sections, after a confirmation.
- Issues › Worktrees › Changes: a snapshot of each issue worktree after every agent iteration, with what that iteration changed. Snapshots are deleted with the branch.
- Needs you: snooze any item for an hour, until tomorrow morning or until Monday morning; it leaves every count until then. Snoozed and dismissed items are listed at the bottom with Show again.
- `loopx webhook add <name>`: signed webhooks from any service at `/api/hooks/<name>`. Each verified delivery becomes a `webhook.received` event an event-triggered loop can subscribe to; `loopx webhook deliveries <name>` lists recent outcomes.

### Changed

- The landing page (Office or Dashboard chooser) is dark in light mode too, so it shows the glowing white LoopX logo in either scheme.
- Issue loop › Projects › GitLab: once a GitLab account is added under Connectors, Add project picks that account instead of an instance and access bundle, and the project uses the account's URL and token.
- Issue loop: when a GitLab comment asks you to choose between options, it now closes with a polite request for your view instead of an imperative "Reply with …" line.

### Fixed

- Settings → Skills: setting up encore-skills works from the installed app on a Mac without a LoopX source checkout (it failed with "setup.sh not found").
- Issue loop: a single-issue run (a follow-up timer, Run now) on an issue that is already closed no longer runs the agent or posts a Slack report; it cancels the issue's waiting timers instead. Single-issue Slack reports now show the issue's title and link.
- Settings → Skills → Recommended: a recommended plugin installed from a different marketplace (such as superpowers from the official one) now shows as installed.

## [0.21.0] - 2026-12-04

### Added

- Scheduled Codex runs pause near your Codex usage limit, and Settings → AI CLI shows a usage roster for Claude and Codex.
- Needs you can continue an escalated issue's agent conversation in Terminal (Claude Code and Codex).
- The Mac app's "Needs your attention" alert has a Terminal button that continues the escalated issue's agent conversation, as Needs you does.
- Loop worktrees copy the gitignored files listed in a project's `.worktreeinclude` (such as `.env`), and a project can set a worktree setup command (`pnpm install`, `bundle install`, ...) under Project settings that runs once in each new worktree.
- MR Review › Merge requests › Created by you: each of your own open merge requests has a Review now button for a self-review before a colleague looks. The draft notes land on the merge request as usual, and the row shows Queued, Reviewed or Failed. Your own merge requests are still never reviewed automatically.
- MR Review › Release MR: the review sheet has a chat box. Ask for a change ("make it shorter", "merge the first two areas") and the agent rewrites the title and description in place, never tagging anyone new. For a merge request that was already created, Update merge request sends the revised text to GitLab.
- Settings › AI CLI › Claude accounts always lists your Claude Code sign-in (`~/.claude`) as the Default account, so one subscription needs no setup, and marks the account in use. `~/.claude` can no longer be added a second time.
- Settings › AI CLI › Claude accounts › Runs start on: pick which signed-in account LoopX uses for Claude Code everywhere: loop runs, the dashboard chat, MR fixes, Slack replies and creator jobs. Scheduled runs pause on that account's usage, and when it reaches its limit a run can continue on the default account. A loop pinned to its own account is unchanged.
- Settings › AI CLI › Claude accounts: each signed-in account has an on/off switch, and an account that is off is never switched to or offered. "Switch accounts automatically" is now a switch that saves as soon as you flip it.
- On Mondays the Daily digest ends with a Review quality block for the past week: MRs reviewed and findings per project by category, plus a suggested `.loopx/checks` rule or path instruction for any category that came up 3 or more times.
- `loopx review skill` prints a skill for Claude Code, Codex and similar agents: after a change, run `loopx review --format ndjson --gate major`, fix what it finds, and re-run at most twice.
- LoopX's coding loops now run the same review as `loopx review` on their own work. The issue loop's review gate uses your `.loopx/review.yaml`, guidance, `.loopx/checks` (read from the target branch, so the agent can't change them), linter hints and the double-check. A blocking finding or a failed `error` check sends the fix back to the agent, and then to you if it still fails. Fix now and MR autofix review their commits after the checks pass, and push nothing when the review finds a blocking problem.
- Harness › Gates has a Review quality card built from MR Review's findings: how many merge requests it reviewed and findings it posted, how many later looked fixed, and how many people replied to.
- `loopx review` reviews your local branch, or only uncommitted changes with `--uncommitted`, before you open a merge request. It uses the same prompt, `.loopx/review.yaml`, guidance, checks, linters and double-check as MR Review, and nothing is posted. `--format ndjson` gives coding agents one finding per line with a fix prompt, and `--gate major` exits with code 2 when a finding is that serious.
- MR Review learns from replies to its findings. Replies in threads opened by its published findings feed the weekly preferences pass, which proposes lasting preferences under Needs you, such as "Don't flag missing timeouts on tiny tables". Preferences you accept are given to later reviews.
- MR Review checks your team's merge rules. Write them in plain language as `.loopx/checks/<id>.md` (optional `paths` and `mode`), and the review evaluates them in the same model call, adding a Checks table to its summary: passed, failed or inconclusive, with the evidence. Built-in title, description and linked-issue checks can be turned on with `checks:` in `.loopx/review.yaml`.
- MR Review can add a walkthrough to its summary (`walkthrough: true` in `.loopx/review.yaml`). It shows the change grouped by purpose, a sequence diagram when the change alters how components call each other, a review effort from 1 to 5, and the merge risk for the reviewed commit.
- MR comments can steer the review. A comment whose first line is `loopx review`, `loopx pause`, `loopx resume` or `loopx fix` reviews the MR now, turns automatic review off or on, or starts Fix now. Commands are accepted from you or any project member with Developer access (`"command_authors": "me"` in the project's `review` block limits this to you). With the GitLab webhook, a push to an MR you're assigned to or reviewing is reviewed within a minute. `loopx webhook setup` now asks for Merge request events too.
- MR Review reviews only what changed since its last review when the new commits build on it. It doesn't repeat earlier findings and keeps their drafts. Where it can tell the new commits fixed a published finding, it drafts "Looks addressed in `<sha>`" in that thread, and it never resolves threads. A force-push or Review now gets a full review. `auto_review.pause_after` stops automatic reviews of an MR after that many follow-up reviews.
- MR Review runs the linters you have installed (shellcheck, hadolint, actionlint, ruff, yamllint, semgrep) on the changed files and gives their results to the model as hints. It reports a hint only when the problem is real, and the finding names the rule it confirms. Tools run with fixed arguments on a copy of just the changed files. Semgrep uses a rule pack cached at most weekly, so reviews never wait on the network. `loopx review tools` shows what is installed, `loopx review tools refresh` updates the rules, and `tools:` in `.loopx/review.yaml` switches a tool off.
- MR Review double-checks its findings before drafting them. A second, cheaper model call (`sonnet` by default, loop setting `verify_model`, `off` to disable) keeps, drops or downgrades each finding against the diff, and the summary says how many were dropped. If the check fails, every finding is kept.
- MR Review reviews against the team's own conventions. Along with the diff, it reads `path_instructions` from `.loopx/review.yaml`, the `CLAUDE.md`/`AGENTS.md` files at the root and near the changed files, `.cursorrules`, Copilot instructions, and the project's `custom_instructions`, all at the merge request's base commit. A risky violation becomes a finding, and something the guidance allows is not flagged.
- MR Review reads a project's `.loopx/review.yaml` at the merge request's base commit. It can set a review profile (quiet, chill or assertive: the lowest severity posted and the number of findings), path filters, and auto-review rules (title keywords, labels, ignored authors, target branches, or off). A project's `review` block in `projects.json` overrides it on your Mac. `loopx review config` validates the file and shows where each value comes from. GitLab only for now.
- MR Review: each inline draft now ends with a collapsed "🤖 Prompt for AI agents", one instruction a coding agent can follow to fix the finding. It also carries a hidden marker with the finding's stable id, which Fix now reads to get the thread's severity.
- `loopx loop eval --review` grades the MR Review loop's real prompt and model against synthetic merge requests in `evals/review/`. Each case scores recall (expected defects found), false positives on spots that must stay clean, the number of findings and the verdict. It is a paid suite like `--golden` and `--chat` (default budget $5), and nothing is posted anywhere.
- Issues › Worktrees also lists the merge request worktrees Fix now creates (`loop/mr-<iid>`), with a link to the merge request and a Remove button. Each issue loop run now removes the clean ones whose merge request is merged or closed, as it already did for finished issue branches.
- GitLab webhooks: `loopx webhook setup` creates a secret token and prints how to point a GitLab webhook at `/api/inbox/gitlab` through a tunnel you run. A comment on, or assignment of, an issue in a configured project then queues that issue's run within a minute (the loop's own comments are ignored), and a failed pipeline queues the Pipeline Doctor. Deliveries need the token, a retried delivery is acted on once, and only this path answers requests that do not come from localhost. `loopx webhook status` and `loopx webhook off` check and stop it.
- Insights › Cost has a Context card: tokens a run sends to the model on average, the cache hit rate and tokens written to the cache per run. `loopx cost` prints context per run too.
- Issue loop: a guard checks every tool call a Claude agent makes before it runs, and refuses pushing to a protected branch (main, master, develop, trunk, production, staging) or deleting remote branches, piping a download into a shell, `sudo`, reading stored credentials, deleting a home or root folder, installing LaunchAgents, cron jobs or shell start-up changes, and putting something that looks like a secret into a command, comment or file. The agent is told why and to escalate; each refusal is logged as a `tool.denied` event with the rule, never the command.
- LoopX remembers what it already told you (`~/.loopx/told.json`). An alert about the same thing (an issue escalated for the same reason, an approval request, a usage limit) is sent at most once a day, whichever loop sends it, and the daily digest gets the list so it counts those alerts instead of repeating them. `loopx notify --about=<key>` tags a message the same way.
- LoopX keeps a memory of you in `~/.loopx/you/you.md`: preferences you accepted, your projects, and a record of what the loops did (weekly lines, folded into months after 8 weeks and years after a year, so it outlives the event log). Once a week it reads the notes you sent with "Request changes" and the merge-request review comments the loop acted on, and one tool-free model call proposes lasting preferences under Needs you (Remember or Dismiss). Accepted ones are listed under Settings › Instructions › Learned preferences, where you can remove them. The issue loop and inbox triage read `you.md` with your instructions.
- Lessons that keep preceding failures are retired: once a week, any lesson flagged "Needs review" whose score is still at the needs-review level stops being given to runs and drops out of the project's lesson index. Memory › Lessons shows it as Retired with a Restore button, which brings it back with a fresh score.
- Timers: `loopx timer add 2h "check the deploy"` (or `09:00`, `1d`, `2026-12-01 09:00`) sends you a reminder through Slack when it is due, and `--run <loop>` (with `--issue web#7` for one issue) runs a loop then instead, its agent seeing the timer's note. `loopx timer list` and `loopx timer cancel <id>` manage them; chat can set, list and cancel reminders (`timer.remind`, `timer.list`, `timer.cancel`). After asking a clarifying question on an issue, the issue loop now sets a timer to look again in two days and posts one follow-up if nobody answered. The Queue page labels these runs "Timer".
- Gemini, Kimi, Grok and Cursor Agent, which run loops with every tool call approved, now run inside a macOS sandbox. They can write only to the run's work folders, temp folders, LoopX's own state and the CLIs' and toolchains' folders, and cannot read credential files such as SSH keys, cloud and package-registry tokens, `gh` and `~/.git-credentials` or `~/.netrc`. Network stays open. Set `LOOPX_AGENT_SANDBOX=off` to run them without it.
- Notifications that fail to send are no longer lost. When Slack, a chat webhook or Telegram is down, rate-limited or your Mac is offline, the message waits in an outbox and is retried for up to a day (after 1, 5, 15 and 60 minutes, then every 3 hours). Settings › Notifications lists what is waiting and what gave up. A timeout is not retried, so nothing is posted twice.
- Quiet hours (Settings › Notifications, off by default): routine messages sent during them wait and go out as one "While you were away" message per channel when they end. Approvals, escalations and anything else that needs you still go out at once; `loopx notify --urgent` marks a message as such. A LoopKit run's `last-run.json` now records `delivery`: `sent`, `queued`, `partly sent`, `failed` or `nothing to send`.
- Chat can create GitLab issues (`gitlab.create_issue`) with a title, markdown description, assignees, labels and @mentions. Nothing is created until you click Approve; the follow-up message links the new issue.
- Voice input in chat: a microphone button in the dashboard chat box, the side assistant panel and the Mac app's notch chat turns speech into text for you to check before sending. It uses your local faster-whisper install (any language, `small` model by default) and falls back to OpenAI's Whisper API with a key from Settings › General › Voice.
- Issue loop: a fix now runs as separate sessions, each on its own model. The planner (Opus) reads the issue and writes a plan with acceptance criteria, the coder (Sonnet) implements it test-first, and the tester (Sonnet) independently proves each criterion and adds missing tests; its failures go back to the coder once. Set the models under `agent.phases` in `loops/gitlab-issue/loop.yaml`. Claude only; other CLIs still run one session.

### Changed

- MR Review no longer reviews a merge request's new commits while its last review is unanswered: while that review is still draft notes, or when nothing was pushed after it was published. A push after the review, or Review now, reviews it again.
- The issue loop's comment on the issue after it opens a merge request leads with the goal (one line on what is now done, with the MR link), then a few bullets of key points, instead of one paragraph.
- GitLab issue loop: the pre-MR review now also blocks on a major data finding (data loss or corruption), so the coder fixes it and retries instead of opening the merge request with the finding listed as advisory. The planner spells out lock order and post-lock re-checks for race fixes and plans a real concurrent test for them, and the coder no longer claims concurrency guarantees no test shows.
- Inbox Triage's Slack brief shows one line per email thread, with the senders and a summary of the whole conversation, instead of a line per email. Mail that needs you (urgent, awaiting a reply, or with a draft) is grouped first under High priority, then FYI, then one Notifications & subscriptions group. Sender names drop mailing-list relays (`'Sam' via Team` shows as Sam).
- Issue loop: the comment it posts on an issue after opening a merge request, and the merge request description, are written in the author's own voice and shaped for the kind of change (hotfix, bugfix, feature, UI, refactor, performance, chore) instead of one fixed template. The comment no longer ends with a Checks line, and the acceptance criteria and pre-review results in the merge request are folded into collapsed sections.
- Replies the issue loop posts on MR review threads read like the author answering a colleague: what was fixed, in the past tense and a sentence or three, without restating the reviewer's point. The visible "— posted by loopx" footer is gone; a hidden marker still lets the loop recognise its own notes.
- Release MR: the branch pickers show `staging` → `main` right away while the project's branches load, and `main` is now preferred over `master` as the target. The review sheet names the project by its full GitLab path, and its buttons sit in the top-right corner.
- Terminal: the log fills the window and grows or shrinks with it.
- Memory no longer asks you to approve profile updates after a merge request. The issue's lessons and changed files are batched and refreshed once a day at the profile sync hour (default 09:00, so the morning after the MR); the AI decides whether a section is worth updating and applies it on its own, and Slack says "Profile updated" instead of "to review". The weekly sync works the same way. Sections you wrote yourself are never touched, and the Refresh button on the Memory page still gives you a proposal to approve.
- Memory's Slack message for a profile update now says what changed and why: "Profile update to review · project · section", the proposed summary, and links to the issue and merge request that triggered it, marked ✋ Waiting for review. Several updates list one line each; run time and "0 failed" are gone.
- MR Review no longer sends lockfiles, vendored and generated code, build output, minified files, source maps, snapshots or binary assets to the model. The secret scan and dependency audit still check every file, and an MR that only changes such files is not reviewed. A plain pattern in `path_filters` brings a file type back.
- Mac app start screen: a larger LoopX logo, the name under it and one line, "Autonomous agents, human in the loop.", in place of the headline and paragraph. It follows the Mac's light or dark appearance, and the images are rendered sharp for Retina displays.
- The cache hit rate (`loopx cost`, Insights › Cost) now counts tokens written to the cache as input, so it is no longer overstated.
- Issue loop: a fix waiting for approval before its merge request no longer holds the run. The run parks the fix and ends, and within a minute of your decision a short run of that issue opens the MR, sends your requested changes back to the agent, or escalates. Approvals now wait up to 7 days by default instead of 30 minutes (`approval_timeout_seconds` still overrides it), Telegram buttons keep working with no run alive, and the run report lists the issue under "Waiting for your approval".
- Harness › Gates explains itself: checks are split into blocking (lint and tests, code review) and advisory (browser, accessibility, dependency audit, secret scan), every number says what it counts, and Verification mode lists only loops that run checks, with the checks they run.
- Issue loop: the pre-MR review (Opus) now blocks. A blocker, or a major correctness or security finding, sends the fix back to the coder before the merge request opens; a review that cannot run stays advisory. The per-issue budget goes from $3 to $4.
- Sidebar: lists All loops plus the loops you pin (turning a loop on pins it, up to five) and any other loop that needs you, so it stays short as loops are added. All loops groups active loops into Code, Communication and Research & content, with a pin button on each loop. The Mac app's Loops menu shows the same list.

### Security

- LoopX's Keychain secrets are locked to LoopX when it is signed with an Apple-issued identity (Apple Development or Developer ID): other programs, including an AI CLI's shell running `security find-generic-password`, get a macOS prompt instead of the secret. Existing items move under the lock the first time a signed build reads them. Unsigned and ad-hoc builds work as before, and `loopx doctor` says which applies. `build_loopx_app.sh --sign IDENTITY` (or `LOOPX_SIGN_IDENTITY`) signs local builds.
- MCP server secrets are no longer written into the run's MCP config file: such a server starts through `loopx mcp-launch`, which reads them from the Keychain, refuses a changed command, and drops inherited variables such as `NODE_OPTIONS` and proxy settings.

### Fixed

- Fix now and the issue loop accept the project's installed JS tools run through yarn or pnpm (`yarn eslint <files>`, `yarn tsc`, `yarn jest`, `pnpm exec vitest`, `prettier`), so a fix that linted its changed files is no longer left unpushed. When Fix now's declared lint or test command is still refused, LoopX runs the project's own `lint` or `test` script (package.json or Makefile) instead of giving up.
- The issue loop can commit in a project you have never opened in Claude Code. Claude Code refuses git in a repository it was not named or does not trust, so the coder fixed the issue but could not commit it and escalated it instead. The issue's worktree is now passed to the agent by name.
- MR Review: Review now on a merge request that was reviewed before (always the case for your own merge requests) reviews only the commits pushed since, instead of starting over with a full review that raised new findings on code the first review had already seen. An incremental review also drops any finding on a line the new commits did not add, and every review (MR Review, the issue loop's review gate, Fix now and MR autofix) is told to report all it finds in one round, checking every unprotected window of a race or lock fix rather than only the first.
- The issue loop no longer opens a merge request when the issue asks for a plan first. A description such as "investigate it and make a fix plan first", "plan review first" or "don't change code yet" (even after a long pasted backtrace) now gets a proposed spec posted on the issue, and no code is written until someone approves it in LoopX or adds `loop:spec-approved`. The same request in a comment gets the investigation and proposed plan as a reply instead of a fix.
- The issue loop now answers review comments on a merge request it opened in the last 7 days. Before, an issue was skipped as quiet unless someone commented on the issue itself, so feedback left on the merge request waited a week. The loop checks each comment against the code first: it changes code when the feedback holds up, explains its change or answers the question when it doesn't need code, and asks in the thread when a comment is unclear.
- The Mac island no longer asks "Approve merge request?" for every approval: a Memory profile proposal says "Approve profile update?" (likewise guide pages and todo replies), and the empty branch line is gone. A merge request waiting for approval is always shown before profile and guide proposals, so a proposal can no longer hide it.
- Agents page: the Up next and Recent headings and the empty-section messages ("Nothing is running", "Nothing is waiting", "No runs yet") are now translated into Japanese, Chinese and French.
- A loop run that was killed or force-quit no longer stays "running" on its page forever: the run queue marks it failed (or stopped), every scheduler tick fails any "running" loop whose process is gone, and the issue loop's progress updates keep the run's pid so Stop can still end it.
- Chat: a new chat with Claude as the AI CLI gets its AI-written title again instead of keeping the first line of your question. The title request handed its prompt to Claude as a blocked-tool name, so Claude exited without answering.

### Removed

- Harness › Evals. It only showed results of developer `loop eval` runs, which an installed LoopX never records, so it was always empty. The `loop eval` command still prints its results.

## [0.20.0] - 2026-11-23

### Added

- Browser check for UI fixes (advisory): the GitLab issue loop now loads each page a UI fix declares in headless Chrome on the branch's own dev server and reports load failures, uncaught errors, missing elements and blank pages in the merge request's Pre-review section and on Harness → Gates. Projects with `"verifiers": ["a11y"]` also get an accessibility check (axe-core, WCAG 2.2 AA) that reports only violations new compared with the target branch. Uses this Mac's Chrome and a bundled axe-core; nothing is downloaded or installed.
- MR Review loop: merge requests assigned to you now also get the same model-free checks LoopX's own fixes pass before their MR opens: a secret scan of the added lines (posted as inline draft notes) and, on GitLab, a dependency audit of changed lockfiles. Both are listed under "Automated checks" in the review's summary draft, which every reviewed MR now gets, even when the model has no findings, and counted under Harness → Gates → Human merge requests. They are advisory and never block or approve an MR.
- MCP servers per loop: register servers in Settings → Connectors → MCP servers (stored per machine in `~/.loopx/mcp.json`, secrets in the Keychain) and test them with one click; a loop opts in with `mcp_servers` in its `loop.yaml`, and only Claude runs get them, through a private per-run config with `--strict-mcp-config`. The GitLab issue loop and Fix now (including the pipeline auto-fix) can fall back to the Playwright MCP server for before/after screenshots when their first screenshot path fails; it runs from your own global install (`npm i -g @playwright/mcp@0.0.84`, shown in Settings) on this Mac's Google Chrome, headless and isolated. LoopX never downloads it or a browser. Also `loopx mcp list|test|add-playwright|remove|secret set|secret delete`.
- GitLab issue loop: before it opens a merge request, the loop now runs a read-only AI review of the fix's diff and a secret scan of the lines it adds. Both are advisory for now: their findings go into a "Pre-review" section of the MR description and onto Harness → Gates ("Review would block", "Secret scan would block"), and never stop the MR. The review runs only on Claude Code and counts toward the issue's budget. In gate mode the loop also checks git around each agent session: a pushed issue branch or a changed remote list escalates the issue as `guard_violation` (Slack and the loop's log only, counted under Escalated on Harness → Gates); a changed git hook or `core.hooksPath` is only logged as a warning.
- GitLab issue loop: when a fix changes a lockfile (npm, Yarn 1, pnpm, Bundler, Cargo or a pip `requirements*.txt`), the loop runs the project's own installed audit tool (`npm audit`, `yarn audit`, `pnpm audit`, `bundle-audit`, `cargo audit`, `pip-audit`) before opening the merge request and reports advisories for the packages the fix added or upgraded. It is advisory for now: the result goes into the MR's "Pre-review" section and onto Harness → Gates ("Dependency audit would block", for a high or critical advisory). LoopX never installs a tool; a missing tool or no network skips the check.
- GitLab issue loop: opt-in spec approval. For a project with `"spec_gate": true` in `projects.json`, or an issue labelled `loop:spec-first`, the loop (in gate mode) first posts a proposed spec on the issue (goal, acceptance criteria, plan, out of scope) and writes no code until the spec is approved on Needs you or, on GitLab, the `loop:spec-approved` label is added after the spec was posted (on GitHub only Needs you approves). Request changes on Needs you, with notes, gets a new spec on the next run. While a spec waits, the agent does not run for that issue; once the approved spec's merge request is open, the issue is no longer gated. `loopx gitlab post-issue-comment` and `post-mr-comment` now refuse a comment with a line starting with `/` (a GitLab quick action).
- Pipeline Auto-fix (off by default): when Pipeline Doctor diagnoses a failed pipeline on a merge request the issue loop opened as a test failure or lint, LoopX starts one Fix now run on it; a second failure, a failed fix or a cap escalates to Needs you and Slack instead. Loops can now be triggered by LoopX's own events (`trigger.type: event`).
- Office: each colleague shows what stage their work is at (classifying, coding, verifying, reviewing, security scan, awaiting spec approval, awaiting you, blocked), and a colleague waiting on you shows the Needs you item in their panel.
- Creator → Videos has a search field that filters the videos as you type: by name, fuzzily ("rd trp" finds "Road trip", ignoring case and accents), or by pasting part of a video's source link.
- Needs you: a waiting spec has a Dismiss button. A dismissed spec leaves the list and the issue runs as usual, without spec approval.
- Harness → Gates: the "Review would block" tile also says how many pre-MR reviews could not run, when any failed.
- Creator has a Settings sheet (top right of the page) where you pick the video layout for generated shorts: Classic, Backdrop, Cinema, Quote, Split or Banner, each with a matching cover (inspire-video's new `layout` manifest field). Every Generate job, from the page or from chat, uses the saved layout, and a retry keeps the layout the video was first made with. An inspire-video install from before layouts offers only Classic until it is updated.

### Changed

- Spec approval: adding `loop:spec-first` to an issue again after its spec was dismissed asks for a new spec (GitLab).
- GitLab issue loop: before changing code the agent now writes 1-5 testable acceptance criteria for the issue ("WHEN ... the system shall ...") and ties each to the test that proves it. The merge request description shows them as an "Acceptance criteria" checklist, and the pre-MR review flags a criterion with no test and no reason why.
- Needs you: "See the log" on a failed loop opens a sheet on the right instead of the shared Logs page. It shows the exit code, how many runs in a row failed, the end of that run's own output (scrolled to the error) and the loop's latest log entries, with Dismiss and "Open all logs". Failed runs now record which history log and offset hold their output.
- Claude Code runs on a fixed model by default instead of the CLI's own default: code work (the issue loop, MR-feedback fixes, MR Review, Pipeline Doctor, the setup doctor and "Fix now") uses Opus, and everything else (chat, inbox triage, digests, topic monitor, release notes, Creator jobs and the other loops) uses Sonnet. A loop's `agent.model` in its `loop.yaml` still overrides it.
- MR review "Fix now": each line of the run's summary comment links to the review comment it answers, and every thread the agent handled (fixed or deliberately left unchanged) gets a one-line reply ("Fixed: ..." or "Not changed: ...") linking back to the summary. Threads not addressed in the run get no reply.
- The Mac app's start screen is redesigned: a large LoopX mark over a soft halo, the name, a small wordmark, the headline "Agents handle the busywork. You do what matters." in the mark's blue-violet-pink gradient, and "LoopX runs scheduled AI loops on your Mac that work through issues, email and meetings, then hand you the result to approve. Nothing ships without you." with its last sentence in bold (the headline large, the second line in roomy, evenly wrapped lines, with its own space between the mark, the name, the two lines and the loader, tightening in a short window), then a thin progress bar and the status line, in the same layout in light mode (pale backdrop, blue-pink halo) and dark mode (dark glow stage with a light sheen over the mark). The waves, bubbles, ripples and author footer are gone (only the version remains), a failure shows the reason with a **Try again** button, and the screen is held for 0.9 s once it has appeared instead of 2 s before the dashboard opens.
- The issue loop names each new issue branch after the issue: `feature#1412-org-website-liveness`, or `bug#1303-dashboard-scrollbar` when the issue has a `bug`, `defect`, `regression`, `hotfix` or `type::bug` label (slug from the title, at most 40 characters). The name is fixed when the branch is created, so editing the title or labels later never renames a pushed branch. Existing `loop/issue-<iid>` branches and their open merge requests keep working, and MR review, branch cleanup and the Worktrees view find either kind. New `loopx mr push <repo_path> <branch>` pushes more commits to an issue branch that already has a merge request; like `loopx mr open`, it refuses any other branch. Shell users: quote these branch names (`wt 'bug#7-login-crash'`), because zsh's `extendedglob` reads `#` as a pattern.

### Fixed

- GitLab issue loop: an agent the AI CLI refused for its usage limit ("You've hit your 5-hour limit · resets 12:20am") is no longer reported as a crashed run and escalated as `run_incomplete`. The issue is paused instead (Slack says "*Paused*" with the CLI's message, nothing is posted on the issue), the rest of the batch waits for the next run rather than failing the same way, and scheduled runs pause for an hour. The "You've hit your 5-hour / weekly limit" wording is now recognised everywhere the loops check for a usage limit.
- When an issue loop agent fails, LoopX now shows what the AI CLI actually said and the agent's last steps instead of only "agent failed: exited 1": in the dashboard's live trace and `loopx watch`, the issue loop's last-run list (with an expandable list of the agent's steps), the Activity feed, the escalation and end-of-run Slack messages, the loop's log and the Mac app's notch.
- Dependency audit (issue loop and MR Review): a Python audit no longer lists each advisory twice (pip-audit reports one per vulnerability database), and its title is the description's first sentence instead of the whole text or a "### Impact" heading.
- MR Review: a dependency audit that could not read the lockfiles says why ("GitLab answered HTTP 500 when reading the lockfiles") instead of an internal error name, and Harness → Gates → Human merge requests says how many audits could not run.
- Harness → Gates: "1 could not run" is singular in French, Japanese and Chinese too.
- GitLab issue loop: an acceptance criterion with no id never gets an id another criterion already has.
- Office: an issue left mid-run by a stopped or killed run no longer shows as in flight once the loop runs again.
- GitLab issue loop: a fix whose handoff names its work dir through a symlink (for example `/private/var/...` for `/var/...` on macOS, as `git rev-parse --show-toplevel` prints it) no longer fails its checks with "handoff cwd ... is not the issue's work dir" and costs another agent attempt.
- Pipeline Auto-fix: a stop because the branch moved, or because an automatic CI fix was already made, now says so on Needs you and in Slack instead of "the automatic fix changed nothing". Pressing Fix now just as the loop starts its own fix no longer uses up the loop's one attempt; it shows as "a Fix now run was already in progress" instead of a failed fix. Events that arrived during a long pause (up to a week back) still trigger the loop afterwards, and old escalation records and CI-failure files are cleaned up after 30 days.
- A loop run that exits with code 75 is reported as skipped only when its runner says so on its last line; otherwise it is a failure.
- GitLab issue loop: a skipped pre-MR review or secret scan no longer shows "project checks skipped" in the live trace, an acceptance criterion with a numeric or missing id is kept (as `AC<n>`), and criteria with no test are listed first in the review's findings so they are never cut off.
- The installed Mac app now lists loops added in a newer release (such as Pipeline Auto-fix) on the Loops page, switched off until you enable them. Before, only a checkout could see new loops, because the app had no copy of the loops template.
- Memory → Guide "Build guide" no longer fails with "the reply did not parse" on larger projects. The plan the AI proposes is now trimmed instead of refused when it names more than 12 features or 25 files per page, a file that is not in the project, or a related feature not in the plan. A feature with a bad slug or no readable files is dropped, and an overlong title or summary is shortened to one line.
- MR review "Fix now": a long check command from the fix agent (a rubocop or rspec run over many files) is no longer cut at 500 characters, which ran a broken command ("No such file or directory: spec/services/theme_") and failed a fix whose checks would have passed. Commands are kept whole; one over 8000 characters is refused with that reason.
- The last places that still said "Loop X" (the Slack agent page and connector, the dashboard chat assistant, the Daily Digest description and the translated READMEs) now say "LoopX".
- Slack agent and dashboard chat: a message that starts with a dash (such as a Slack bullet, "- what's new on issue 12") no longer fails with "Claude Code exited with code 1"; Claude Code had read it as an unknown command-line option.
- The issue loop no longer comments on (or labels `loop:needs-human`) an issue when the problem is the loop's own: an agent session that crashed, timed out or ran out of budget, a missing handoff, or a checkout it won't touch. These now go to Slack and the loop's log only, so an issue nobody has replied to no longer gets a second "I started on this issue, but the run stopped" comment after the loop's earlier answer. Escalations about the work itself (failed checks on a fix, an MR that could not be opened, approvals) still comment on the issue.

### Security

- `loopx events emit` refuses `mr_autofix.*` events, so an agent can no longer add or hide Pipeline Auto-fix items on Needs you through it; only LoopX itself writes them.

## [0.19.0] - 2026-11-17

### Added

- Chat history has folders: **New folder** on the history list creates one, drag a chat onto a folder to file it (drag it back to the date groups to take it out) or use the folder button on a chat to pick a folder from a menu (the way to do it on a touch screen), and hover a folder to rename or delete it (deleting a folder keeps its chats). A filed chat shows only under its folder. Works in the Dashboard drawer and the AI panel; the chat history file gains a `folders` list and a `folder` on each chat.
- Slack agent: `@LoopX` in Slack (channel, thread or DM) from an allowlisted user starts loops and ad-hoc agent tasks on your Mac and replies in the thread with progress and a result, through an opt-in background listener (Socket Mode, no public URL; it keeps your Mac awake, lid closed included, while it is on AC power, and runs only while you are logged in; on battery the Mac sleeps as usual, and a connection that goes silent after a sleep is dropped and reopened, with missed messages offered by catch-up). Set it up in Settings → Connectors → **Slack agent** (Copy Slack app manifest, bot and app-level tokens, allowed user IDs, Test connection, then a separate **Install background listener**) or with `loopx slack listen|status|test|install|uninstall|restart|manifest`. Replies carrying mail or calendar data go by DM, approvals can be answered with Slack buttons while the listener runs, missed messages from the last 10 minutes are offered with Run/Ignore (never run by themselves), a rejected token stops the listener and shows in Needs you, and the Daemons page lists the listener as managed by Slack settings. Everyone on the allowlist uses the agent as you: they get replies with your mail and calendar data by DM and can answer your approvals. Saving the connector restarts an installed listener so allowlist and rate changes apply at once; replies are escaped so they cannot ping a channel or disguise a link; catch-up needs optional read and history scopes, listed as commented-out lines in the manifest. Not yet: a macOS notification banner on token rejection. Not tested against a real Slack workspace.
- Creator → Generate, Showcase and Retry now run on Cursor Agent when it is the selected AI CLI, and their Job log and progress bar read its output. Unlike Claude, Cursor runs these jobs without a tool fence or spend cap (its rules name only a command, so the `python3` the skill needs is unrestricted); Settings → AI CLI already warns about this. Find videos still needs Claude.
- Insights → Memory is now a small hub over each project's profile: an overview card per project (one-line overview, freshness ring, pending proposals, linked projects, lessons, a "Last sync failed" badge, the last weekly sync and the next run, and a Memory/Graph toggle), a project page with one summary card per section plus linked projects and pending proposals, and sub-pages with each section's full text and sources, Stack with `SETUP.md` inline, a secrets inventory that hides any section that looks like it holds a value, the per-issue lessons that used to fill this view (same list and "Needs review" filter), and the profile-section proposals with current and proposed text side by side. `/insights?view=memory` still opens the overview.
- The Memory page has a graph of projects (Memory → **Graph**): one node per project, sized by recent issues and ringed by its profile's freshness, with links drawn only where there is evidence (depends on, calls, declared, linked issues, shared secret or service names; the weak "shares people" guess is off until you turn it on). Drag to move, Ctrl/⌘ + scroll or pinch to zoom (plain scrolling still scrolls the page), filter by link type, and select a project for its one-pager summary or a link for its evidence. Narrow windows and browsers without JavaScript get the same links as a list. Linked-project counts on the overview and project pages now include links found in the cached GitLab issues.
- Linked-project counts on the Memory overview and project pages no longer count the weak "shares people" links, matching the graph, where they are hidden by default.
- Memory pages can now change the profile: **Build profile** / **Refresh profile** on a project and **Build all profiles** on the overview run in the background (the page shows "Working…" and then the result; a second click while one runs is refused); each section has an inline **Edit** (summary and Markdown details, one Save; a saved section is marked as written by a person, and text that looks like a secret value is refused) and **Refresh this section**, which raises a proposal instead of overwriting; Proposals get **Approve** and **Dismiss** (an approval is applied only when the section still holds the text it replaces, otherwise you are told to refresh it). The overview has the weekly sync switch (on by default, saves on click), its day and hour, and **Sync now**, which runs the sync once within a minute even while the switch is off.
- Memory can now build, refresh and sync a project's profile when you have no local checkout of it: a project known only by its GitLab `instance` and `project_id` is cloned (shallow, read-only) into `<home>/checkouts/<alias>` using the GitLab token already configured, and updated at most every ten minutes; the weekly sync first asks the remote for the branch tip (`git ls-remote`) and skips the clone, fetch and scan entirely when nothing was committed since the profile was written, and quietly skips a project whose GitLab instance is not set up or whose token cannot read it instead of failing every week. Projects without a `local_path` are now included in Build all and the weekly sync (their code is read like any checkout); turn that off for one project with `"memory_clone": false` or for all with the new **Clone projects without a local checkout** switch on the Memory overview. A managed project's page shows **Cloned for Memory** and a **Re-clone** button. A `local_path` checkout is never fetched or changed.
- A project's Memory can be fed from GitLab wiki pages: paste a wiki page link on the project's Memory page (**Wiki pages → Add wiki page**) or into chat (the new `project_profile.add_wiki` tool, which asks for your approval first). The page is read through GitLab, kept as a short note (never saved if it looks like it holds a secret), shown to the profile prompts as untrusted data, and the Overview, Stack, Integrations and Conventions sections are refreshed as proposals for you to approve, even while the weekly sync switch is off. The weekly sync refetches saved pages and raises the same proposals when one changed, before its unchanged-repository shortcut can hide it.
- A draft project profile can be approved from its banner (**Approve profile**); a draft holding secret-looking text is not approved. A failed weekly profile sync is listed in Needs you, linked to the project's Memory page, until dismissed or it fails again.
- Profile proposals approved from Needs you, the Mac app or `loopx approvals approve` are now written into the profile, and only while the section still holds the text they replace (otherwise they stay pending). Section refreshes now see the project's issue digest and recent lessons, the README feeds the Overview, and only env templates such as `.env.example` (never the real `.env`) feed Secrets.
- Project profile builds, section refreshes and the weekly profile sync now show live progress wherever agents do: the header Agents pill ("Profile · web — Asking the AI (3/5)"), a row on the Agents page with the step and a step bar linking to the project's Memory page, the Terminal page and `loopx watch` (each step and failure as it happens, with a **Profile builds** filter and `--profiles`), the Memory page's "Working…" line, and the Mac app's island ("Profile · web", "3/5 Asking the AI"). Only step names, counts and the project alias are shown; a failure gives a short fixed reason, never the error text.
- A project profile job that ends now posts one Slack message to the default webhook: a build ("Project profile built · web", sections written, human-edited sections kept, time taken) or its failure with a short fixed reason, a section refresh ("Profile section proposed · web · Stack"), one summary for **Build all profiles**, one for a weekly sync or **Sync now** that drafted, proposed or failed something, and one per batch of event-driven refreshes that raised a proposal or failed. Messages carry only aliases, section names, counts, durations and fixed reasons. A switch on the Memory overview (**Slack messages for profile jobs**, on by default) turns them off; with no webhook configured nothing is sent and the switch points to Connectors.
- The issue loop reads each project's saved profile and, for issues that span projects, its graph neighbors: `loopx memory-store profile <alias>` prints the profile (or `(no profile yet)`) and `loopx memory-store graph [alias] [--all]` prints the linked projects as JSON; the dashboard chat gets a read-only `project_profile.read` tool. Output that looks like it holds a secret value is refused.

- **Todos** view on the Issues page (after Tasks): your GitLab to-do list, including issues where you were only mentioned or tagged. Sync is off until you switch it on, then fetches every 5 or 10 minutes into a local cache (the first enable imports only the last 2 days). **Mark done** syncs back to GitLab (one at a time or ticked in bulk, staying on the view you were in), **Open** jumps to the exact comment that raised the todo, and **Analyze & draft reply** drafts a comment you read in a **Review** popup and confirm before anything is posted. The Daily Digest lists the important cached todos when sync is on.
- The landing page (Office or Dashboard) now leads with **Human in the LoopX**: a pill with a small orbiting-dot loop, the line "Agents do the work. You make the calls.", and shorter cards that say what each view is for (watch and ask in the Office; review, approve and steer in the Dashboard). The "Choose your view" heading is gone.

- Inbox Triage writes an email brief: the Slack digest now says what each email is about (who wrote, what they want, any deadline), grouped as urgent, needs a reply and can wait, instead of counting emails. The same brief shows on each inbox's Live card, and a new **History** tab keeps every day's brief (all inboxes merged, newest day first) for review and for building weekly reports later. The AI writes one `summary` per email in the same call, so there is no extra cost.

- Fix now (MR Review → Merge requests) shows its steps (reading the merge request and feedback, preparing the worktree, the agent fixing, checking and pushing, replying) in the header Agents pill, on the Agents page and on the Mac island, and posts one Slack message when it finishes, naming the merge request by its title and listing what the run did.

- Creator → Showcase: choose a promo template (the inspire-showcase skill's calm, cinematic, minimal, punchy and tour recipes) from cards with a cover and a sample clip; the choice is kept with the job, so a retry makes the same video, and the agent scaffolds with it instead of asking. Names and descriptions follow the page language, and Play sample opens the clip in a popup, in the browser and in the Mac app.

- Release MR: a Stop button on a running release MR kills it at any time, and each recent release MR shows when it was made with a View link that reopens its title and description.

- MR Review has a **Release MR** tab with a **Create a release MR** section: pick a tracked project, then a source and target branch (`staging` into `master`, else `main`, by default) and press **Create MR** or **Preview first**. An agent reads what changed between the branches and writes a short `Release: <top features> +N more` title and a human-readable description: a one-line summary of what goes to production, then a section per feature with a sentence, a few highlights and clickable `@author` mentions, and a `cc` line only for people not already named. Each person is credited once even when their git name is spelled several ways, and a release with more than six features is grouped under theme headings. Progress (checking the branches, reading the changes, matching contributors, writing the summary, creating the MR) shows step by step for the selected project and branches, updates only while the agent is running and then stops, and also appears on the Agents page and as a "Release MR" agent on the Mac island. The review sheet is a wide editor with a rendered Markdown Preview and an Edit mode for the description. It refuses when an MR for the pair is already open, never deletes the source branch, and `loopx release-mr run <job>` is the runner behind it.
- The issue loop now thanks the person who answered its question or gave feedback with a short `@mention` reply on the issue before it starts building the fix (confirming what it understood, that work begins shortly, and any remaining follow-up questions); clarification questions open with the same thanks.
- Fix now takes screenshots when a review comment asks for them: the agent runs `loopx screenshot` (localhost only) using the project's `custom_instructions` and `screenshot-recipe` lessons, and after the fix is pushed LoopX uploads the images and posts them in one MR note.
- `loopx watch [--follow] [--lines N]` and a **Terminal** view (Observe → Terminal, also in the Mac app's Observe menu): one terminal-style log of every loop step (run, issue, verification, escalation, merge request) interleaved with each tool an agent uses (Read, Edit, Bash, ...) as it happens, in the same words in both places. Filter by loop or issue, steps vs agent tools, needs-attention only, or text (`--scope`, `--agents`, `--steps`, `--attention`, `--grep` on the command).
- Creator → **Showcase** tab: make a promo video from a website or repository link, from a folder of your own screenshots (pick it with Browse; up to 20 PNG/JPG/WebP images, copied for the job), or from both. It appears under Videos like any other video; its jobs show up in Jobs with their own stages, Retry and Slack/Mac notifications.
- Creator → Showcase: choose the **voice**: no narration (the default), the quick macOS voice in English or Chinese, or one of your own cloned voice profiles from `~/.inspire-video/voices/` (listed once CosyVoice 3 is set up, spoken in the profile's language). Narrated videos get a note in their publish text that the voice is synthetic. The choice is kept with the job, so Retry narrates the same way.
- Creator: choose which platforms a video is made for, on the Showcase form and on Generate from a link. WeChat and Douyin are ticked by default, LinkedIn and Facebook are not; the choice is kept with the job, so Retry makes the same video. LinkedIn and Facebook also get a 4:5 render and English text.
- Creator → Videos: publish text for **LinkedIn** and **Facebook** (English) next to WeChat and Douyin, each with Copy, Share and a Published mark.- Settings → Skills lists the inspire-showcase skill with its install steps.
- Guide: a per-project wiki on Insights → Memory (**Guide**): Architecture, Data model and one page per major feature, written from the code, with **Build guide**, **Rebuild guide** and **Rebuild this page** (live progress while it runs), **Approve** and **Approve all drafts**, **Edit** for one part at a time (saved as written by a person, so rebuilds keep it), **History** with **Restore** (deleted pages too) and **Delete** for pages the current plan no longer names. A rebuild never changes an approved page: it raises a guide proposal, shown on the Proposals page with the current and proposed text, and a proposal whose page changed or was deleted since can only be dismissed. A page or proposal that looks like it holds a secret value is hidden.
- `loopx memory-store guide <alias> [slug]` prints a project's guide: the list of pages, or one page. Agents read approved pages only.

### Changed

- Release MR descriptions no longer start with a `ccing` line. They open with one casual line (chosen from eight, by the content of the release), link every MR number to its merge request instead of showing it as code, and end each feature with the `@mentions` of the people who authored its merge requests, so each person is tagged where their work is described. People who cannot be matched to one project member are named in plain text on the feature instead of in an `also:` list.
- Creator works with the video-scout and inspire-video skills however they are installed, including as Claude Code plugins (`/plugin install video-scout@video-scout`, `/plugin install inspire-video@inspire-video`): jobs read the skill from the plugin copy, a clone or a link under `~/.claude/skills` instead of the fixed `~/.claude/skills/<name>` path, a plugin copy of inspire-video is prepared with its own `scripts/prepare.sh` before each video job (videos, projects and voices stay in `~/.inspire-video`), and Settings → Skills shows where each skill was found and the two plugin commands when one is missing.
- Fix now leaves one comment on the merge request per run instead of a plan note, a finish note, a reply in every thread and a screenshots note: the start note is rewritten into a single summary with **Fixed** (what each reviewer wanted and the outcome), **Not changed** (questions, risks and skipped items with the answer or reason) and the screenshots. If the note cannot be edited, the summary is posted as a new note.

- Slack messages about a merge request now show its title: the issue loop's "MR opened" message and report list, and the review-thread "needs you" alert.
- Inbox Triage's Slack digest reads as plain sentences ("18 new emails: 3 urgent, 6 need a reply, 9 can wait", "Open draft", "Sign in again") and only shows the per-inbox table when several inboxes ran.
- The Creator's "video generated" Slack message names the video by its title, with what it was made from, where the file is and which platforms have publish text.

- Release MR: the merge request is now assigned to whoever creates it, and its description follows the team format: a `ccing` line, then numbered feature areas with one bold-labelled bullet per feature and the merge request numbers it came from. Created releases show an Open merge request link in Recent release merge requests.
- Release MR: when the target already has every commit of the source, the job finishes as **Up to date** instead of a red failure, and Recent release merge requests is a tidier list: date and time first, then project, branches, status, a one-line brief and a View details link that works for every finished job.

- Turning a loop off now removes it everywhere it was listed: the sidebar's Loops menu, the Activity page, the Mac island (its loop rows and Start buttons) and the Mac app's Loops menu. Only enabled loops are shown, even if a disabled loop has run before (its history is kept and returns when it is enabled again); a disabled loop that is running right now stays on the island until it finishes.
- The Mac app's Loops menu now lists every enabled loop in the sidebar's order (MR Review, Daily Digest, Meeting Prep and so on), not just Issues, Topic Monitor and Inbox Triage; it updates when a loop is enabled or disabled.
- The Issues → Worktrees "Switch to a worktree" snippet is now a dark, syntax-highlighted code block in the same style as the Terminal view; copying it still copies the plain script.
- Issue loop screenshots: shots are planned from the merge request's changed files, and pages behind a sign-in are reached through a documented dev bypass first, then the local development database read-only, then test data or mocks.
- Creator is no longer in the dashboard sidebar; the Mac app has a new **Creator** menu (also in the menu-bar icon) that opens its Discover, Library, Showcase, Videos and Jobs panels directly.
- Approving a profile or guide proposal by any route (the API, Needs you, `loopx approvals approve` or the Memory page) now always applies it, and only while the page or section still holds the text it replaces. The approval listings (the snapshot and `/api/approvals`) no longer carry the full proposal texts, only their lengths (`old_len`, `new_len`).
- Once a project's guide has a plan, the profile's Features section becomes an index of the guide's feature pages: it is no longer refreshed by the AI or proposed over, and the Memory page points you to the Guide instead.

### Fixed

- The Mac island no longer lists topics (e.g. public speaking, weekly LinkedIn post ideas) while the topic loop is turned off; they return when it is enabled, and stay visible if the loop is running.
- Slack agent: when a private answer cannot be sent by DM, the notice now says why (for example the Slack error from opening the DM) and the listener log records it, instead of one generic line.
- Slack agent replies now render Markdown the way Slack does: `**bold**` and headings show as bold, and `[label](url)` links are clickable; code spans and blocks are left as written.
- The Memory page now updates by itself while a profile job runs: the step text and a progress bar move in place (also on the overview cards and the sync line), and the page reloads once when the job ends. If a section editor, dialog or typed text is open it is left alone and a "Finished — reload to see the result" banner appears instead. It used to say "reload the page to see the result" and stay on "Working…" until you left the page and came back.
- Slack reports are no longer sent twice after a timed-out reply (a later layout is tried only when Slack answers with an HTTP error), a failed post no longer writes the webhook URL to the log, and a Build all profiles pass where every project was already running sends no "drafts ready" message.
- The Terminal page's running strip no longer says "Nothing is running right now" while a loop or job is running: it lists everything the topbar island shows (the GitLab loop, queued loop runs, Creator, Fix now and Release MR jobs) with its step, above what each agent is doing.

- Fix now's dependency install no longer fails on projects using `sharp` when Homebrew's libvips is installed (it tried to compile from source), and a `node_modules` left half-installed by a failed install is installed again instead of being trusted.
- Fix now no longer stops with "an earlier unpushed fix is waiting there": a leftover unpushed fix from an earlier run (for example one whose checks failed) is saved on a `loopx-backup/mr-<iid>-<sha>` branch and the MR worktree is reset to the latest `origin/<branch>`, so the new run fixes the pending comments on current code. Uncommitted changes are still never discarded.
- Fix now installs a JavaScript project's dependencies (`yarn install --frozen-lockfile`, `pnpm` or `npm ci`, by lockfile) in a fresh worktree before the agent and the checks run; before, `yarn test` and `yarn lint` failed with exit 127 (`jest`/`next: command not found`). A failed fix now shows its headline and the failing command's output in a readable error panel on the MR card.
- Fix now no longer fails with "the agent wrote no handoff" on macOS: the agent's scratch paths are resolved (`/var` → `/private/var`) so its permission rules match, and a failed fix shows its reason on the MR card instead of only on hover.
- Dashboard notification toasts in dark mode with a tinted accent (green, blue, ...): the background now follows the dark theme instead of the light accent wash, so the message, time and close button are readable.
- Project profile builds (and refreshes and syncs) no longer fail with "FileNotFoundError" within a second when the dashboard backend, started by the Mac app or launchd, cannot see the AI CLI on its `PATH`: the sealed AI call now starts the CLI with the login shell's `PATH` (asked at most every 10 minutes), which also fixes Todos reply drafts started from the dashboard. A CLI that really cannot be started now says "the AI command could not be started — check Settings → AI CLI" on the Memory page, the Terminal trace and Needs you. The Memory page shows a job as working from its live record (also after leaving and coming back), clears the last failure when a new build starts, and stops showing a failure after 24 hours.
- GitLab issues: after the loop opens a merge request for an issue, scheduled checks and manual runs do nothing for 7 days (no duplicate comment on the issue) unless someone other than the assignee comments; that comment wakes the issue up and gets a reply in its thread.
- Secrets in Dockerfiles and shell lines, such as `ENV`/`ARG` values and `Authorization` or `X-Api-Key` headers, are now redacted before source text is sent to an AI.
- A project's managed clone is no longer deleted while a profile or guide job is using it.

### Changed

- Creator → Generate: follows the updated inspire-video skill, which keeps its workflow in `skills/inspire-video/SKILL.md`. Runs read it from there, and the job's progress bar recognises the skill's new source pre-check and segment refine steps.

## [0.18.0] - 2026-11-07

### Added

- Settings → Loop projects: GitHub projects get a Delete button beside the Tracked switch, like GitLab projects; it removes the project and says "Deleted project …".
- Settings → Loop projects: **Browse** next to Local checkout opens a folder picker; the folder you pick fills the checkout, the repository (from its `origin` remote) and the default branch. GitLab and GitHub projects share the same card, settings form and behaviour (GitHub projects can now be edited in place too).
- Settings → Loop projects: saving Project settings or Custom instructions keeps the card open, shows a notification and refreshes just that card instead of reloading the page. Delete sits beside the Tracked switch, and the settings fields share three lines.
- Settings → Loop projects: each tracked project can carry **Custom instructions** (saved as `custom_instructions` in projects.json). The issue loop adds them to that project's agent prompt as guidance only; they never override the loop's safety rules.
- Creator → Discover shows the latest Find videos topic under the search box; Jobs history rows get a kind icon tinted by state and a cleaner layout.
- Creator → Jobs: a **Retry** button on video jobs that did not succeed runs the job again under the same record, and the agent reuses the steps the first run completed. Generating from a link you already ran restarts that job instead of adding a new one.

- Creator → Jobs shows the title of the video each finished Generate job made, and the Job log sheet has a Copy button for the whole log.

### Changed

- Settings → Loop projects: Add project (GitLab and GitHub) starts with Local checkout and Browse; the picked folder fills the alias, repository and branch, and a checkout given there is tracked on save. The folder picker is now a Finder-style sheet with a Favorites sidebar, a clickable path bar, a filter, single-click select / double-click open, and a Choose button.
- Settings → Loop projects: GitLab and connected (GitHub) projects are cards instead of table rows: alias and repository with a Tracked switch, the checkout and worktree switch, one Project settings form with labelled fields and a single Save (repository, instance, bundle, checkout, target branch; Delete at its foot), one Use worktree switch, a Custom instructions row that previews the text and opens to edit it, and one section open at a time. Untracked projects get a Track button.
- Creator → Videos: the video popup is larger, with the player filling its height, a sticky actions bar that keeps only Approve, Share and Stop in view and puts Open folder, Source, View log, the published toggle and Delete in a More menu, and a publish panel where opening WeChat or Douyin closes the other.
- A Generate job whose agent ends with `Result: incomplete — <reason>` (a required check skipped, something unverified) now shows Incomplete with that reason and counts as failed, instead of Done.
- The Office now has five colleagues around a bigger round desk: three share the loops, a video colleague (E4) works on the Creator's Find videos and Generate video jobs, and a chat colleague (E5) answers the chat.
- When chat can't use a connector because no account exists (or it is turned off), the error now says where to add or enable it, and that each Google service (Calendar, Docs, Sheets, Slides) needs its own sign-in.

## [0.17.0] - 2026-11-06

### Added

- While the MR review loop runs, the header Agents pill and the Agents page name the merge request it is reviewing and the current step (the pill clips long titles; hover for the full text).
- Fix now on the MR Review page: press it on any non-draft merge request listed there (assigned to you as assignee or reviewer, or created by you, same project, any author, so a reviewer-only MR pushes to its author's branch) and the agent works through the unresolved review feedback, the runner re-runs the project's checks, pushes the fixes to the MR branch and posts a start and a finish note under your name (never merging, approving or resolving anything). The agent runs under a permission-rule fence, not a sandbox: the checks it may run execute the repository's code.
- Issues → Tasks has a switch at the top that starts or stops tracking for every issue in My Queue in one click, and projects with no issues and no merge requests are no longer listed.
- Creator → Discover has a "Generate from a link" panel: paste a YouTube, TED, X, Vimeo or other public video link, tick the rights box and generate a short from it directly. Share-link extras (`&t=`, `&list=`, `?si=`, `utm_*`) are removed before the link is checked. Discovered videos now show "Why it's worth your time" and the suggested segments side by side on wide screens, in softer readable cards.
- The issue loop now looks at images in GitLab and GitHub issues: `loopx issues images <instance> <project_id> <issue_iid>` saves up to 5 small png/jpeg/gif/webp images from the description and comments (only from the tracker's own host; the GitLab token goes to the GitLab instance only), and the agent reads each one and notes what it shows before deciding. Private GitHub attachments that cannot be fetched without a browser session are skipped with a note.
- Merge request screenshots can come from your own Chrome through the Claude in Chrome extension: the agent starts the dev server with `loopx screenshot serve start`, opens the localhost page with the plugin, and `loopx screenshot --window` saves that Chrome window (it refuses any tab that is not a localhost page; needs Screen Recording permission for LoopX), then `serve stop`. When the extension is not connected, the headless capture is used as before.
- Creator page (sidebar, under Loops) for the video-scout and inspire-video skills, with matching rows on Settings → Skills. Discover lists the latest scout run's ranked sources with a Generate action (only after you confirm you own the video or may reuse it); Videos shows each finished short as a 9:16 poster card with its status; opening one shows the video, Approve / Remove approval, the job log, and the WeChat and Douyin title, caption and hashtags with copy buttons and a published toggle. A Jobs tab keeps the history of every Find videos and Generate run (newest first, with View log, Stop for a running one, and Delete or Clear finished, which ask for a second click); A run that exits cleanly but leaves no video or no catalog behind is shown as "No video produced" or "No results", never Done. Discover shows the latest run only, with a progress bar for a running search and, for a source that already has a video, one folded row with View and Regenerate; a Library tab keeps every earlier discovery in one searchable list (a search field, platform and grade pop-ups, an All / New / Generated control), with a quick Generate on each that is enabled by one "I own these videos or have permission to reuse them" switch for the page. Find videos and Generate video runs now appear in the Mac app's island while they run (with the current stage, e.g. "Stage 3 of 9 · Transcribe") and trigger its started, completed and failed notifications, and a Slack message goes out when each one finishes (done, failed, or finished with nothing produced), once per job, through the default Slack webhook; earlier jobs are not announced when this turns on. The Jobs tab shows each run's time, API cost and turns (a running one counts up live) and, per kind, the average time of its successful runs with the total cost. Each video has a quick "Mark as published" check button (all its platforms at once, or take the marks back); a published video shows a green check on a softer cover, and one published on only some platforms reads "Partly published". LoopX remembers every video it lists in its own folder, so when the video's files are deleted from the skill's folder it stays in the list as a placeholder ("Files removed") with its published mark; a video without a cover also gets a placeholder. Delete video removes a video's files (its final and working folders, never the shared download) and LoopX's record after a second click, and Remove record clears the record of one whose files are gone. Discover and Videos list only their running jobs, each with the job's current step updating live; a running video also shows a progress bar with its stage ("Stage 3 of 9 · Transcribe"), an estimate worked out from the pipeline step the agent is on. Each video (in the list and in its popup) has Share, which opens the macOS share sheet with the video and its title so you can AirDrop or message it to your phone, and Open folder, which shows the file in Finder; the share sheet opens next to the button you clicked; each platform's caption has its own Share too (in a plain browser the button uses the browser's own sharing, and is hidden where there is none). Scout and generate run as background jobs you can stop; each job's View log opens the log in a side panel on the same page, refreshing every 2 seconds while the job runs and showing every step as it happens (what Claude says, each tool it calls with its command, file or address, a one-line result, and the final summary; the raw stream stays in the log file), and a job that exits with an error shows as Failed. Jobs run with your login shell's PATH (pyenv, nvm, Homebrew, `~/.local/bin`), so `claude`, `yt-dlp`, Python packages and Node are found even when the dashboard was started by the Mac app without them. Jobs run Claude with a fixed tool set, without your own Claude settings or hooks, and with a spend cap ($5 per video, $2 per scout run). Only plain https source addresses without shell characters can be generated.
- Chat can work with the Creator page: `creator.list_sources` lists the latest video-scout run's ranked sources and `creator.list_videos` the finished shorts with their status, while `creator.start_scout` and `creator.generate` start a scout run or turn an https source video into a short, each only after you approve it (and generate only when you said you own the video or may reuse it; its Approve card says that approving confirms this, and the message afterwards says the job started, not that it is done). Two new quick starts, "Find videos" and "Make a short video", fill in the prompt. Scout and video text is shown to the assistant as untrusted data.
- A `gitlab.list_users` chat tool lists the active GitLab users your token can see (up to 100, optional search by name, username or email), so you can ask chat for the members of an instance. Names are shown to the assistant as untrusted data.
- Google Docs and Google Sheets connectors (Connectors → Add, **Connect with Google**, same OAuth client as Slides; enable the Google Docs, Google Sheets and Google Drive APIs). In chat, `gdocs.*` and `gsheets.*` tools list the templates you ticked, read and summarize a file (a long document or sheet in parts, with the assistant saying how much it has read), create one (from a template with `{{placeholders}}` filled in, or from scratch) and edit one; every create and edit waits for your approval on an Approve card, and the message after you approve names any find-and-replace that matched nothing and any part that failed. `ops`, `fields` and `tabs` may be passed as JSON or as a JSON string. Chat reads a file only if it is a ticked template, a file chat created, or a link or id you pasted into that same chat; a link in a document or tool result is never opened, and pasted files are read-only. Document text is shown to the assistant as untrusted data.
- A `slides.edit_deck` chat tool makes text replacements (find and replace, matching case) on decks chat created, after your approval; a replacement that matched nothing is named instead of counted as done.
- Chat: when a Google Docs, Sheets or Slides tool reads, creates or edits a file (or you approve such a write), a preview panel opens beside the chat with the document text, one table per sheet tab, or the slide thumbnails and text, plus an Open in Google link and a Refresh button. It keeps one file active with a tab for each other file the chat touched, can be closed until the next file is touched, stacks under the chat on narrow windows, and only shows files the chat itself may open.
- Connectors: Google Docs and Google Sheets accounts have a Templates page (like Google Slides) to refresh the template list from Drive, tick the documents or spreadsheets the chat may copy, and see the files the chat created with Open in Google links. The connector descriptions now say what they do.
- Issues → Projects: the GitHub tab has a "Connections" card, and the GitLab tab's Connections card now starts with the same list. Each lists the accounts from Connectors (name, API or instance URL, where it was added) with a link to Connectors, where you add accounts and sign in; no token is shown or edited on this page. GitLab's instance, default-instance and access-bundle editor stays below it as "Advanced".
- Settings → General → AI CLI: while Claude Code is the selected CLI, a "Claude account & usage" card shows the signed-in account (email, organization, plan, login method) and a bar for the current session and current week usage with their reset times, as `/status` and `/usage` show them. It loads when you open the tab and has a Refresh button; display only.
- Settings → AI CLI → Claude accounts: register extra signed-in Claude accounts (each by its `CLAUDE_CONFIG_DIR` folder, which needs a `.credentials.json` so its usage can be read) and turn on "Switch accounts automatically". A Claude run that reaches its usage limit then continues on the registered account with the most room left, instead of pausing, with a handoff note (built from the run's log, at no token cost) in `outputs/handoffs/<run>/account-switch.md`. Each account is tried once per run, loops pinned to their own account never switch, and when every account is full the run pauses as before. Only the issue loop reads the handoff note so far.
- Needs you: a review thread on the loop's own merge request that the loop would not handle on its own (low confidence, a hard rule, a failed check) is listed with the reviewer's comment, the plan, its confidence, why it stopped and the draft reply. You can approve the plan (a code change still goes through the checks, the validator and every push guard), post your own reply in the thread, have the loop plan it again with your instructions, or dismiss it until someone writes in the thread again. Nothing is posted on the merge request until you decide.
- A `calendar.free_busy` chat tool takes several colleagues' email addresses and a date range and returns each person's busy blocks plus the gaps where everyone is free (never meeting titles), so you can pick a time to book.
- The chat's `calendar.list_events` tool takes an optional `calendar` argument (a colleague's email address) to read their calendar, so you can see when they are busy before booking a meeting. It shows what they share with you in Google Calendar; free/busy-only shares return busy blocks without titles.
- Every add, update, delete, copy and failure message in the dashboard (including queue Remove/Stop/Move to front and the issue tracking switch) now appears as a card at the bottom left, in the Office view's notification style. Successes fade after a few seconds; failures stay until dismissed.
- LinkedIn Autopilot → People: a checkbox on each person, a Select all box and an action bar that exports the selected people (everyone when none are ticked) as JSON or CSV.
- GitHub in the issue loop: a project bound to a GitHub connector account (`code_host` in `projects.json`, or the new Connected trackers card under Issues → Projects) has its assigned issues worked like GitLab ones. The agent reads, comments and syncs them through the same `loopx gitlab`/`loopx issues` helpers; a verified fix is pushed and opened as a pull request (`Closes #<n>`), escalations comment and add `loop:needs-human` on the issue, and finished branches are cleaned up when the issue closes or its pull request merges. Whose issues are worked defaults to the token's own GitHub login (or the project's `assignee_username`). Screenshots are not attached on GitHub, which has no image upload API.
- MR Review reviews GitHub pull requests too: those you are assigned to or asked to review, in any repository of a connected GitHub account, get one pending review with line comments that you submit yourself (never approved or submitted by LoopX). The Merge requests tab lists your GitHub pull requests with Auto review and Review now, and Issues → Tasks shows each GitHub project's issues and pull requests (`#n`, with a GitHub tag).
- Settings → Appearance → Theme: a Dark theme, a near-black sidebar, top bar and cards with light text and the white wordmark, in light or dark color mode alike. The Mac app picks it up too.
- Grok CLI (xAI's Grok Build, `grok`) as a sixth AI CLI, marked experimental: pick it in Settings → AI CLI. Loops run it headless with `--yolo` (like Gemini and Kimi, it cannot be held to a tool allowlist, and the pages say so); chat runs it in `dontAsk` mode where the only pre-approved call is `loopx chat-tool`, and replies arrive in one piece; inbox triage and other no-tool calls deny every built-in tool; the chat's web search uses only Grok's web tools. A loop's "AI account folder" becomes `GROK_HOME` for it. `loopx doctor` lists it. There is no sign-in check yet, since `grok` has no non-interactive status command.
- Parallel runs: the GitLab loop works on up to 5 issues at once, Topic Monitor on up to 2 topics, and the run queue starts up to 3 different loops side by side, each limit set under Settings → AI CLI → Running at once (1–10; 1 runs them one by one; stored in `concurrency.json`). The same issue, topic or loop never runs twice at once, and issues of a project without worktrees still take turns in its checkout.
- Office: notifications in the bottom-left corner when a loop starts a run, moves on to another step, finishes, fails or waits for your approval. A loop keeps one card that updates as its run goes on; at most ten show at once, each fading in, and a click opens the colleague who owns the loop. Finished and in-progress cards fade away after a few seconds (held while you hover them); failures and approvals stay until dismissed. The cards follow the chosen accent colour and light or dark mode.
- Approve from Telegram: a Telegram connector with "Approvals here" switched on gets each GitLab approval request with Allow and Deny buttons; replying to the message requests changes, with the reply as the notes. LoopX reads the answers itself while it waits, so no public address or webhook is needed. The first answer anywhere (Telegram, the Mac app, the dashboard) wins, and the Telegram message then says how it ended. Anyone in that chat can answer.
- Needs you: a bell in the dashboard's top bar counts everything waiting on you (approvals, issues the GitLab loop escalated, sign-ins that stopped working, loops whose last run failed) and opens a page listing them. Approvals can be allowed, denied or sent back with change requests right there; escalations and failed loops can be dismissed until they happen again. The Mac app's menu bar number counts the same things, not only approvals.
- Loop schedules: a "Skip if over N h late" choice (1, 2, 4 or 8 hours). A daily, weekly or monthly slot missed while the Mac slept or LoopX was closed is still caught up when LoopX comes back, unless it is later than that; then it shows as Skipped in Agents → Recent instead of, say, sending a morning briefing in the evening. The default is unchanged: always catch up.
- Loop schedules: an optional precheck command. It runs before each scheduled run (not "Run now") in a login shell; a non-zero exit, or taking over 60 seconds, skips the run without starting the agent, so empty runs cost nothing. Skips show as Skipped in Agents → Recent and in the unified log with the command's output.
- Settings → AI CLI: "Subscription usage" can pause scheduled runs while your Claude subscription's 5-hour or weekly usage is above 80, 90 or 95%. Before each scheduled run LoopX reads the usage Claude Code itself reports, with Claude Code's own sign-in; above the threshold it pauses scheduled runs until the window resets, and loops due in the meantime run once it does (subject to their missed-run limit). Off by default. "Run now" is never paused.
- Any AI CLI: a run whose output says the CLI hit its usage or rate limit pauses scheduled runs for an hour, with one Slack message saying when they resume, instead of failing on every tick. The pause, while it lasts, shows on Settings → AI CLI.
- Approvals: besides Allow and Deny, the Mac app's notch and menu bar offer "Request changes", which asks what to change. The GitLab loop sends the notes back to the agent, which revises the fix in the same worktree, runs the checks again and asks for approval again; after two rounds a third request escalates the issue with the notes. Also `loopx approvals request-changes <id> --notes TEXT` and `"decision": "request_changes"` on `POST /api/approvals/{id}`.
- GitLab loop: review feedback on the loop's own open merge request (from `loop/issue-<iid>`) is handled in its own round before the issue pass: a check that uses no model, then per review thread a plan (Opus), the change (Sonnet) and a validation (Opus), with the reply posted in the reviewer's thread. Threads the loop is not sure about wait in Needs you. `loopx issues comments` no longer returns notes from the merge request, and `sync-issue` no longer fetches them. The round has its own budget (`stop_conditions.max_cost_usd`) on top of the issue pass's, and what it spent is added to the issue run's cost. On a merge request opened before this change, only review notes newer than the ones the loop had already seen are picked up. It handles GitLab projects only: review comments on a GitHub project's pull request (`code_host`) are not handled by this round, and the old pull request comment path is removed, so answer those yourself.
- GitLab loop with Claude Code: Agents now says what the agent is doing right now ("Agent is running Bash: bundle exec rspec · 1m ago"), reported by Claude Code hooks, and the Mac app's snapshot carries it as `agent_activity`. A call that reports no activity for 20 minutes is stopped as stalled instead of running until its full timeout.
- The 6-hourly sign-in check now covers the selected AI CLI too: it must be on your login shell's PATH (launchd's own PATH misses Homebrew and `~/.local/bin`), still accept every flag LoopX passes it (Claude Code, Codex), and be signed in (`claude auth status`, `codex login status`). A problem is reported once in Slack with how to fix it, like an expired connector sign-in.
- Loops can run on their own AI CLI account: Settings → Daemons takes an "AI account folder" per loop, the config folder of another Claude Code or Codex sign-in (for example a dedicated bot subscription). Runs of that loop get it as `CLAUDE_CONFIG_DIR` or `CODEX_HOME`, so they use that account's quota. The subscription-usage pause is about your default account, so such a loop neither waits for it nor triggers it.
- A run that fails because the AI CLI is not signed in (or its sign-in or API key was rejected) now says so in its Slack alert, with the command to sign in again, instead of a bare exit code.

### Changed

- Creator page panels, rows, stat cards, buttons, pills, inputs and the Discover/Library switcher now use the selected theme's colors, the same fill, radius and shadow as the other pages' cards.
- The Mac app's Settings window now follows Mac conventions: a transparent title bar with a translucent sidebar under it, on/off switches instead of checkboxes, native pop-up menus, and pill-shaped buttons.
- Office: at night the cars' headlights light up the road ahead, with a soft beam, a lit patch on the road and a glow at each lamp, and the tail lights glow red.

- Settings → AI CLI → Claude account & usage: once more than one Claude account is registered, a switcher at the top of the card shows each account's email, plan and session/week usage. The Claude accounts card has a cleaner layout, with the automatic-switch toggle, the signed-in accounts and the add form in separate, evenly spaced sections.

- The LinkedIn Autopilot loop is now just "LinkedIn" in the menu, the Loops page, Slack and the Mac app (a label you set yourself is kept).
- The Issues loop's scheduled Slack report is skipped when it has nothing new (every issue checked with nothing to act on, or still waiting on review) and the last report went out less than two days ago, to avoid repeated messages.
- The chat composer's suggestion chips are now a "+" menu that lists each action with a short hint.

- The GitLab loop is now called **Issues** wherever it is shown (dashboard sidebar and pages, Slack run reports as "Daily Issue Loop", notifications, the Mac app's island and menus), since it also works GitHub issues and is built to take other trackers. Its id stays `gitlab-loop`, so `loops.json`, schedules, launchd agents and dashboard URLs are unchanged. Projects from connector accounts are added under Issues → Projects → Connected trackers, which lists every account of a supported tracker.
- The issue loop's id is now `issue-loop` (was `gitlab-loop`): dashboard URLs are `/loops/issue-loop` (the old ones redirect), `loopx run issue-loop` runs it, and the Mac app uses the new id. Nothing needs changing by hand: `gitlab-loop` is still accepted everywhere a loop id is read (CLI, API, `loops.json`, the scheduler state and the run queue), its last run date carries over so the scheduler does not start an extra run, and the files are saved under the new id the next time they are written. Its default description no longer says GitLab only. The agent's instruction file and loop definition keep their `gitlab-issue` names.
- Issues → Projects has a tab per source: **All** lists every project with its source (GitLab, GitHub, …), repository, checkout and tracking switch, plus the loop settings (now labelled: worktree folder, GitLab username, default GitLab instance). Each source's tab has its own projects, its add form and, for GitLab, its instances, default instance and access bundles folded under Connections; a tracker added later gets its own tab. Saving a form returns to the tab it came from. A setup with only GitHub projects no longer needs a GitLab username or instance, and the Slack run report is signed "LoopX Issue Loop".
- Chat: "Run an issue" and the run-issue command take a GitHub issue link (`https://github.com/<owner>/<repo>/issues/N`, GitHub Enterprise too) for a tracked GitHub project as well as a GitLab one; the "Run an issue" and "Latest run" prompts and the chat boxes' placeholders no longer say GitLab only.
- A GitHub project's local data (its cached issues and comments, what the loop noted on them, and project memory) is kept in its own folder, `~/.loopx/data/github/<account>/`, instead of GitLab's `~/.gitlab/cache`. Removing a connector's data is deleting that one folder; GitLab's cache stays where the gitlab-config skill shares it.
- Slack: loop messages name loops the way the dashboard does ("GitLab", "Topic Monitor", "RSS Watch", "LinkedIn Autopilot", or the loop's own label) instead of their ids ("gitlab-loop loop") or "Rss watch". LinkedIn Autopilot's message now uses the same brief layout as RSS Watch: a timestamped header, one block per account between separators, numbered reads with their links, and the run timestamp at the end.
- Mac app: the island's hover view shows every loop and topic as a tile with its own icon, a readable status and a one-click Run button (Retry after a failure); clicking a tile opens its detail. Any registered loop (Daily Digest, MR Review, RSS Watch, ...) can now be started from the island, not only GitLab, Topic Monitor and Inbox Triage, and a topic named like `ai-agents` reads "AI Agents".
- GitLab loop and Topic Monitor: an issue or topic that another run is already working on (say, a scheduled batch reaching an issue you started by hand) is skipped and logged as "already working on it" instead of being worked twice at once. Agents lists what each running agent is doing, one line per issue, and the Mac app's snapshot adds `agent_activities` (every running agent, newest first) beside `agent_activity`.
- Mac app: the notch island and task notifications name loops the way the dashboard does ("GitLab", "Inbox Triage", "MR Review") instead of by their ids (`gitlab-loop`, `inbox-triage-loop`). Topics keep the names you gave them.
- Loop icons: Release Notes, Pipeline Doctor and Stale Sweeper get their own sidebar icons (tag, stethoscope, archive), and Loops itself, plus any loop made from a template, uses a workflow icon instead of the refresh arrows, which now only mean "refresh".
- A loop run now keeps the Mac awake (`caffeinate`) until it finishes, even when the LoopX app is closed and the run was started by the launchd scheduler.
- A loop that fails the same way (same exit code) as its previous run no longer sends another Slack alert each time. The status keeps a `consecutive_failures` count and the log notes the repeat; a different failure or a success resets it.
- GitLab loop: the agent's instructions now say issue text, comments and linked pages are untrusted. They describe the change wanted but can never redirect the loop to other projects or branches, ask for secrets, run unrelated commands or change where it posts; such a request is ignored and called out in the merge request or comment.
- Office: a colleague's card (E1, E2, E3) now sits below the Dashboard and chat buttons instead of under them, so its Close button is never covered. The "Talk with a colleague" topic suggestions open as a macOS-style pop-up menu (arrow keys, Return, Escape) instead of the browser's plain list, and "Open chat" is the same chat icon as on the Dashboard. ⌘O opens or closes the chat on every page.
- README (all languages): a download link at the top and a "Bring your own agent" note: LoopX uses the AI CLI subscription or API key you already have.

### Fixed

- Settings → Loop projects: clicking Track on a GitLab project now stays on the GitLab tab instead of jumping to All, so you can keep setting it up.
- Settings → Loop projects: turning Tracked off now says "Stopped tracking project …" instead of "Deleted project …" (the project and its GitLab alias are kept).
- Notification pop-ups follow the selected theme (themed surface tinted by kind), use a lighter, easier-to-read title, and are no longer clipped at the edges.
- Creator → Jobs: the job log sheet now renders what Claude said and the final summary as formatted markdown (headings, lists, code, bold) instead of showing the raw markup.
- The header Agents pill and the Agents page now show a running Creator Find videos or Generate video job (started from the Creator page or the chat) with its current stage and elapsed time.
- Google Slides (and the new Google Docs and Sheets connectors): a file your Google account cannot open now says to ask its owner to share it with that account, and a missing file says it was not found, instead of asking you to reconnect; reconnecting is asked for only when the sign-in itself has expired or lacks a permission.
- The History tab of Daily Digest, MR Review, RSS Watch, LinkedIn Autopilot, Meeting Prep and every other plugin loop (and the run report links in it) showed "No history yet" even though runs were saved; the report file-name check was off by one character and rejected every name.
- Creating a calendar event with guests from chat now adds you to it as a guest, accepted, besides the people you invite, so you appear on the guest list as well as the organizer.
- Issues → Projects → GitLab → Connections: the instance, bundle and project selects and the Set default button no longer stretch to a tall block, and the GitHub tab's "Manage GitHub accounts under Connectors" link now sits with the intro text at the top.
- Settings → Daemons → Registered Loops: the AI account folder row no longer touches the schedule row above it.
- Files that runs share (topic status, topic seen-items, task memory's `MEMORY.md`, the GitLab cache) are now written under a lock and atomically, so two writers at once no longer drop one of the updates and the dashboard never reads a half-written file. Creating or cleaning up worktrees of one checkout is serialised too, so two issues of a project starting at once no longer fail on git's own ref locks.
- Sign-ins: an expired or revoked connector token (Google Calendar, a 401 from GitLab, GitHub and the like) is reported on the first check instead of after a second one six hours later. The sign-in check, a connector's Test, a reconnect and each Inbox Triage run now share one record, so Needs you, Connectors and Inbox Triage agree: Connectors shows "Needs re-auth" and the newest result instead of a days-old Test, and an inbox shows "Needs re-auth" as soon as the check finds it, or "Connected" once a run succeeds. Needs you also shows how long ago a sign-in broke correctly (it said "just now" outside UTC).
- Needs you: a broken sign-in disappears as soon as you reconnect it (a Google sign-in for a mailbox or connector finishes, or its Test passes) instead of staying until the next 6-hourly check, and it can now be dismissed by hand; it comes back only if the sign-in breaks again later.
- LinkedIn connector: Connect LinkedIn (dashboard and Mac app) works again. It ran a Python script that no longer exists, so no window ever opened; it now opens Google Chrome on LinkedIn's login page and marks the connector Connected by itself once you have signed in (also `loopx linkedin-login <connector-id>`). Test and the LinkedIn Autopilot loop now really use Chrome instead of always reporting "install Playwright".
- `loopx loop eval --golden` no longer fails a case because the agent added a regression test to one of the fixture's own test files. A protected test file may gain new tests; editing, deleting or redefining the fixture's tests still fails the case.
- The 6-hourly sign-in check for mailboxes and connectors (GitLab, GitHub, Google Calendar, Jira, Linear, Notion) ran with nothing to check since the move to Rust, so an expired sign-in only showed up when a loop failed. The scheduler now checks them again and alerts once in Slack, with a reminder each day it stays broken and a message when it recovers.

## [0.16.0] - 2026-10-31

### Added
- GitLab loop: when an issue's checks are blocked by setup (missing Ruby/Node version, gems, submodules, built assets, test database), a setup doctor agent now researches and fixes it — up to 3 failed attempts — and the issue continues in the same run. What it learns is kept per project in `memory/<alias>/SETUP.md` and reused on later issues; if it cannot fix everything, the escalation lists every blocker and what was tried.
- GitLab loop: merge requests for UI fixes now show before/after screenshots in the description. The agent captures them with the Mac's installed Chrome against test data or mocked backends (never the development database), learns how to shoot each project as a `screenshot-recipe` lesson, and the loop deletes every local image once the issue is finalized.
- MR Review: an MR whose review fails (or that fails to load) is no longer retried on every run, even after new commits. The Merge requests tab marks it "Review failed", with the error on hover, until you press Review now to try it again.
- GitLab loop: issue worktrees of Rails projects now get the checkout's `config/master.key` (and `config/credentials/development.key` / `test.key`) when the project gitignores them, so development and test can read the project's encrypted credentials. The production key is never copied.
- GitLab loop: a new Worktrees tab lists every in-progress `loop/issue-<iid>` branch across tracked projects, with its issue (title and link), project, worktree folder, uncommitted-changes state and last commit. A Remove button deletes the worktree folder and the local branch, uncommitted work included, after a confirmation. It is refused while the loop is running, and a branch already pushed to GitLab is kept.
- GitLab loop: the Worktrees tab opens with a `wt <branch>` shell function, with a Copy button, to add to `~/.zshrc`/`~/.bashrc`; run from a project's checkout, it jumps into the worktree of an issue branch so you can check the change by hand.

### Changed
- Office: when the system's Reduce Motion setting freezes the office, an "Animate the office" button at the bottom left animates it anyway (remembered per browser); a troubleshooting guide explains the setting.
- Office: the office room is much bigger, with a meeting nook and whiteboard, spare workstations, a ping-pong table, a library wall with reading chairs and bean bags, a vending machine, a printer and a fridge. The coffee shop and the bookstore moved far down the street, out of the default view.
- Office: every idle colleague now gets up on their own and strolls between stops round the office (several at once, never through the furniture), at a pace that changes from leg to leg with the odd pause, and hurries back to the desk when work arrives.
- MR Review: MRs in archived projects, or projects scheduled for deletion, no longer appear on the Merge requests tab and are never reviewed.

### Fixed
- GitLab loop: a worktree whose submodules could not be fully initialised (an interrupted `submodule update` left `vendor/gems/*` empty) now fails with "submodules not initialised: <paths>" instead of being used silently.

## [0.15.0] - 2026-10-30

### Added
- MR Review: a new Merge requests tab lists your open MRs live from GitLab, split into "Assigned to you" and "Created by you", each with its title, reference, author, age and review state. Per MR you can turn Auto review off (the loop skips it) or press Review now to review it right away, even if its current commit was already reviewed. The tab opens at once with a loading spinner and fills in when GitLab answers, like GitLab → Tasks.

### Changed
- MR Review now reviews MRs assigned to you as an assignee as well as a reviewer (never your own), and never reviews a draft, even on GitLab versions that ignore the `draft=no` filter.
- MR Review: reviews are structured and goal-based. Each inline note leads with its severity and area (correctness, security, performance, data & migrations, …) and a short title, then the problem and a suggested fix; the overall note gives a verdict, a "What this MR does" list, a risk table by area and level, and an index of the findings.
- MR Review → Live → Latest results: each MR shows its title, `group/project!iid`, author, age and a Reviewed/Skipped/Failed pill, plus the verdict and finding counts.
- The sidebar shows MR Review with a merge-request icon.
- GitLab → Tasks and MR Review → Merge requests show the last fetched list instantly, with an "Updated 5m ago · refreshing…" note, while fresh data loads in the background; the loading spinner only appears the first time, when nothing is cached yet. A project or account whose fetch fails keeps its last good data in the cache.
- MR Review → History names each MR by its title and reference (e.g. "Add partial index (web/app!42)") for reviewed, skipped and failed MRs alike, instead of an internal key.
- MR Review → Merge requests: Run now and Review now highlight clearly on hover and keyboard focus; Review now is accent-tinted like GitLab's per-issue run button.

### Fixed
- GitLab loop Slack report: the issue in a single-issue run (Run now) is now a clickable link too; the report builds the link from the project's config when the run recorded none. Only batch runs used to carry each issue's link.
- Agents: a GitLab loop run started outside the queue (launchd or Run now) now shows under Running with its current step, matching the topbar pill, instead of "Nothing is running". A run whose process has died no longer shows as running in the pill or on the page.

## [0.14.0] - 2026-10-30

### Added
- GitLab: a project can be tracked for issues only — turn on Track and leave the local checkout and target branch empty. The issue loop then reads, analyzes and replies on its issues (an issue that needs code gets the analysis and proposed approach as a comment) but never branches, changes code or opens an MR. `loopx config project` reports this as `code_changes: false`.

### Changed
- GitLab → Projects: the "Project aliases" list is now titled "Projects".
- GitLab → Live → Last run results: each issue's time and merge request now sit on their own line under the title, so they line up from row to row however long the title is. The merge request link shows its number (e.g. "Merge request !1489") with a merge icon and link styling, and each row's edge is colored by its outcome.
- `loopx scheduler status [--json]` shows whether the scheduler is actually ticking (every tick now records a heartbeat), what is queued or running (flagging a run whose process is gone), and each loop's schedule, next due time and last run; it exits 1 when the scheduler is not running correctly. `loopx doctor` gets a matching Scheduler section.
- The topbar's Agents, Office and Chat icons now take the theme colour picked in Settings → Appearance instead of always using the default accent.

## [0.13.0] - 2026-10-29

### Changed
- The topbar's chat button is now a chat-bubble line icon, in the same style as the Office icon, instead of the LoopX logo.

### Fixed
- Auto-refreshing pages no longer reload while the chat side panel is open, so a message being typed there is not wiped.
- Slack: the links in a plugin loop's message (Daily digest, Calendar prep) are clickable again instead of showing as raw `<url|text>`.

## [0.12.0] - 2026-10-29

### Added
- GitLab → Tasks: every tracked issue in My Queue gets a "Run now" button that starts the GitLab loop on just that issue (hidden while its tracking switch is off).
- GitLab loop: each run first deletes the local `loop/issue-<iid>` branch, and its worktree, of every issue that is closed or whose merge request is merged. A worktree with uncommitted changes, or a branch the checkout itself is on, is kept and logged.

### Changed
- The sidebar's logo sits 25px lower, clear of the top edge.
- The app icon, favicon, dashboard logo and every brand image are now fully transparent: the mark and the "LoopX" name are unmixed from the mockup's dark background with no tile, gray rim or halo, re-cut at higher resolution, and small icon sizes are rendered smoothly. The `*-on-dark` brand images are removed.
- The Mac app icon puts the mark on a rounded dark tile again, with a subtle vertical gradient (`#31354f` to `#212336`) sampled from the app's own background, and every dashboard page uses the same icon: the favicon, the sidebar and chat mark, the landing chooser and the Office wall.

### Fixed
- The sidebar, header and AI chat no longer keep showing the previous logo after an update: the dashboard's `/brand/*.png` images carry a version of their content, so the browser and the Mac app load the new images instead of a cached copy.

## [0.11.0] - 2026-10-29

### Added
- Brand assets in `assets/brand/`, cut from the brand mockup (`mockup.png`): the 1024px app icon, the "LoopX" name image for dark and light backgrounds, and the name + tagline ("Dynamic Orchestration Workspace") and icon + name + tagline images, with and without their dark background. `bin/scripts/render_brand_assets.sh` renders the full macOS iconset (16-1024px), the favicon and the dashboard's `/brand/*.png` images from them.
- Mac app: every launch opens on the start screen, whose logo flies in and settles before the dashboard loads, even when the backend is already running; Reduce Motion shows the finished logo.
- Landing page: the LoopX logo now zooms in every time the chooser opens (skipped when the system asks for reduced motion).
- Office: a "Dawn" time-of-day option and a violet-to-rose pre-dawn sky for the early hours before sunrise.
- Office: the coffee shop and bookstore keep a warm light on at night, and cars and pedestrians now speed up, slow down, stop and rest at random instead of moving at one steady pace.
- Settings → General → Slack: a "Message template" picker for loop run reports - **Report** (a status line, headed lists, a table and a "Needs you" callout, in Block Kit) or **Classic** (the same content as plain text) - and a "Send a sample report" button.

### Changed
- New LoopX logo and brand from the brand mockup: a glowing infinity loop crossed into an X on a dark tile. It is the Mac app icon, the favicon, the sidebar and chat mark, and the logo on the landing page, the Mac start screen and the Office wall; the sidebar, landing page and start screen show the "LoopX" name as the brand image (white lettering in dark mode, ink lettering in light mode), and the X in "LoopX" elsewhere in the text carries the brand gradient.
- GitLab issue loop: a scheduled batch now posts one run report per Slack channel when it finishes (MRs opened, answered, waiting on review, a by-project table, and what needs you) instead of a start line and a Finished/Escalated line per issue, a separate digest and a separate "issues incomplete" alert. An approval request is still sent the moment it is needed.
- Topic Monitor: the agent saves its briefing as data (`loopx topic report`) and the loop posts it once the topic finishes, with the run time and item count; a topic that fails now gets a "did not finish" report instead of a separate alert.
- Inbox Triage, plugin loops (Daily Digest, RSS Watch, MR Review and the rest), sign-in health warnings, "loop failed" alerts and the dashboard's single-issue GitLab run now send their Slack messages as run reports in the picked message template; a plugin loop sends one report with its digest and any failed items instead of two messages. Email and other non-Slack connectors still get plain text.
- Dashboard → Activity: a "Latest progress" card now heads the page (what a running loop is doing, its newest steps from the event ledger - started, classified, verifying, MR opened, escalated - and its Stop button, or "All loops idle"), followed by one status card per loop (GitLab, Topic Monitor, Inbox Triage and every enabled plugin loop) and then the run reviews.
- Topic Monitor → Live: the Run now button sits at the top right of the Topics card like the other loop pages, and becomes Stop while a topic is running.
- Topbar: the Agents pill now shows what a running loop is doing (a spinner and "Processing <project> #<issue> — <step>", cut short with the full text on hover) instead of a second status pill beside it, which also stops the centred pill from overlapping the topbar icons.
- GitLab: tracking a project for the issue loop is now a Track switch on its row in Project aliases (local checkout, target branch, and a "Use worktree" switch that is on by default); the separate Tracked Projects card and its install/lint/test command fields are gone. Loop settings moved into the GitLab card.
- GitLab issue loop: the agent works out each project's install, lint and test commands itself (starting from any commands already saved, its earlier runs and other projects on the same stack), fixes verification setup such as RuboCop's cache, and logs what it used; the Live view shows those checks under each issue.
- GitLab issue loop: runs in gate mode by default - the loop re-runs the agent's logged lint and test commands, refuses anything outside a per-stack allowlist, and opens the merge request itself only when they pass.
- GitLab issue loop: the comment it posts on an issue after opening a merge request is now goal-based - the MR link, a one-line **Goal**, and bullets of key results plus the number of checks passed; the commands it ran and how it made the change live only in the MR description.
- GitLab issue loop: an escalation's Slack message links the issue as `project #N` and says in plain words why it needs a human, instead of a raw reason code.
- GitLab issue loop: a project tracked with worktree off is worked on a `loop/issue-<iid>` branch of its own checkout, refused if the checkout has uncommitted changes, and switched back to your branch afterwards.
- Meeting Prep: a brief now goes out on the minute a meeting comes within your "Minutes ahead" setting, instead of at the next 15-minute calendar refresh (which could send it up to 15 minutes early); the scheduler checks the saved agenda every minute, and the 15-minute refresh still picks up new or moved meetings.
- The Office/Dashboard chooser shows the LoopX logo and wordmark, uses the same mode icons as the topbar and office, and has shorter wording.
- Tabs and the Appearance options share one macOS-style segmented control whose track and selected segment follow the chosen theme colour.
- Office: the Switch to Dashboard button moved out of the chat header to the top-left of the office, so it is reachable without opening the chat.
- Office: the Switch to Dashboard button now sits at the top right of the office, to the left of Open chat.
- The product is spelled "LoopX" everywhere it is shown (was "Loop X"), and the "X" in the sidebar and chat-panel wordmark takes a orange accent.

### Fixed
- GitLab issue loop: Node projects now install, lint and test under the Node version they need (a `.nvmrc`/`.node-version`/`.tool-versions` pin, else the `engines` of `package.json` and its lockfile) picked from the versions nvm, fnm, mise, asdf or Volta have installed, instead of whichever `node` is first on PATH. Before, an older default Node made `npm ci` skip native bindings and `npm run lint`/`npm test` fail with "Cannot find native binding".
- GitLab issue loop: merge requests the loop opens now get a description ("Closes #<issue>", Problem / Fix / Result, How, Verified, and Related when the issue thread has any), written by the agent to the create-mr template, or built from its summary and the checks the loop ran when it gives none; MR titles follow the same `fix: #<issue> <what was fixed>` format.
- GitLab issue loop: a rebuilt app that keeps the same version number now refreshes the agent instructions it seeds into `~/.loopx`, so the agent no longer follows an old copy that limited it to saved install/lint/test commands.
- GitLab issue loop: the agent is given the run id literally, so its event calls are no longer refused for containing `$LOOP_RUN_ID`.
- GitLab issue loop: the agent corrects a misspelled or unusable saved command hint from the repo's own CI instead of escalating, and may run `bundle audit` and `brakeman`.
- Chat: when the assistant runs several tools in one step, every one of them now shows as finished once it returns, instead of all but the last spinning forever (live and after reload).

### Removed
- Settings → Block Kit Builder: the "GitLab loop: end-of-run digest failed", "GitLab loop: issues incomplete" and "Topic monitor: topics incomplete" bindings and their example templates, since those alerts are now part of the run reports. A template bound to "Inbox Triage: run digest" still replaces that report.

## [0.10.0] - 2026-10-27

### Added
- Chat: while the assistant is replying, the send button becomes a stop button (in the chat panel and on the Chat page); clicking it ends the reply at once, kills the AI process and anything it started, keeps the text written so far marked as stopped, and saves nothing for that reply.
- Agents: loops that are due, and runs you start by hand, now wait in one run queue and run one at a time (a manual run goes first; a loop already waiting or running is never queued twice; a slot missed while the Mac slept is queued as a catch-up). A pill in the topbar shows how many are running and waiting and opens the new Agents page (`/queue`), which lists what runs, what is next and what just finished, with Stop, Move to front and Remove; the Mac island lists the waiting runs and says how many are queued.

### Changed
- The scheduler now ticks every minute instead of every 15 minutes (the Mac app's built-in scheduler and the launchd job; reinstall the launchd job to pick it up). A tick only queues what is due and starts the queue worker, so a long loop no longer holds up the next tick.
- GitLab loop → Tasks: issue and MR rows use the same bordered card style as the Chat tools list.
- Office: the coffee shop, the bookstore and the LoopX office now stand in one row on a street with a road of passing cars and pedestrians; each shop has a staff member and customers who come and go; drag the view to slide along the street (right-drag or two fingers to turn it, scroll to zoom).
- Office: with no work, idle colleagues now stroll round the office at any hour, and the street has more pedestrians who start walking sooner.
- Office: you can send E1/E2/E3 to the coffee shop or the bookstore from their card (and call them back), or have two of them chat about any topic you type or pick; Ctrl+V switches between the Office and the Dashboard.

- Office view: three colleagues (E1, E2 and E3) now sit around one round desk with a plant in its hollow centre, instead of one person per loop. Every loop belongs to one of them: they type while it runs, raise a hand when it waits for you and hold their head when it failed. Asking the chat a question puts a randomly picked colleague to work until the answer is done, and colleagues with nothing to do now and then talk to each other about a real loop or a general topic in a speech bubble. Clicking a colleague opens a card with their loops (Run now, Enable/Disable); during the workday (09:00-17:00 on the scene's clock) an idle colleague now and then walks out to a coffee shop (mostly mornings) or a bookstore (mostly evenings) on a new plaza in front of the office, stays a while and comes back, and anyone given work returns at once; the default camera is pulled back to show them; the "Needs you" mat and standby bench are gone, and clicking one no longer seeds the chat message.
- Switching from the Office to the Dashboard closes the chat panel instead of carrying it over.
- Mac app: the dashboard window can no longer be resized below 700 × 600.

## [0.9.0] - 2026-10-25

### Added

- Landing page: opening the dashboard asks whether to work in the Office or the Dashboard and remembers the choice (`?mode=choose` brings the chooser back). The Office (`/office`) fills the whole window with just the 3D scene and the assistant chat docked on the right; clicking a loop starts a chat message about it, and what the assistant does (tool calls, approvals, run now) shows in the chat while the scene updates in place. The chat header switches to the Dashboard and a topbar icon switches back.
- Office view: a 3D office (`/office`) where each loop is a person at a desk, showing at a glance who is working, waiting for you, idle, failed or disabled (`/office/state` feeds it); click a person to see their details and run, enable or disable the loop; it updates live and says "Showing last known state" when the server cannot be reached.
- Web search in the dashboard chat: the assistant can look things up on the web or read a public page when an issue needs API research or outside facts (`web.search`). It runs through your selected AI CLI (Claude Code, Codex or Gemini; no search API key), in a separate one-shot that sees only the query and has no other tools. The answer comes back as untrusted text with source URLs.
- Google Slides connector (Connectors -> Add -> Google Slides, sign in with Google). Refresh lists the presentations you own or that were shared with you; tick the ones to use as templates (the list is cached locally under `~/.loopx/slides/`). In chat, ask for a deck and the assistant reads an enabled template's `{{placeholders}}`, fills them from your instructions or a summary, and creates a copy only after you approve the card. The account's Templates and decks page reviews each created deck in the app (slide thumbnails and text, with any placeholders left unfilled) and links to open it in Google Slides. Slides needs the `presentations` and full `drive` scopes, because Google only lets an app copy a file shared by someone else with `drive`; the Google Calendar sign-in is unchanged.
- Gemini CLI, Kimi CLI and Cursor CLI can be selected as the AI CLI (Settings -> AI CLI, or `loopx ai-cli set gemini|kimi|cursor`) and are used everywhere: loops, calendar prep, Inbox Triage and the dashboard chat. They are marked experimental (their flags come from documentation and are untested against the real binaries), and the picker says when a CLI is not found on PATH. `loopx doctor` detects all five.

### Changed

- Dashboard chat: a failed tool call in the progress list is shown in amber instead of red. In the Office, a chat tool call (mail or calendar, GitLab, feeds or web search) sends the matching person (Inbox Triage, GitLab, Topic Monitor) to their desk, walking slowly.
- Office view: starting a run (Run now, or from the chat) sends that person straight to their desk, even for a run too short to be seen as working, and when it ends they go to the coffee machine or a sofa (one or two may stay at their desks); arms, legs and head now ease between poses instead of snapping; the big "Needs you" sign is now a small hand icon.
- Inbox Triage and the dashboard chat no longer refuse Codex. CLIs that cannot be locked down (Codex, Gemini, Kimi, Cursor) run with a visible warning on Settings, Chat, Inbox Triage, topic and loop pages, the unified log and run events. Codex's warning explains it gives the model a shell and records prompts, including email text, under `~/.codex/sessions`; in chat its sandbox also blocks actions that change loopx settings.
- Calendar prep and the other sealed model calls run on whichever AI CLI is selected instead of Claude only.
- Cost shows as unknown for CLIs that report none (everything except Claude). Gemini and Codex chat replies arrive in one piece, and chat titles are best effort on non-Claude CLIs.
- Inbox Triage errors show only loopx's own text (exit code, timeout, could not start), never the CLI's output, so CLI output is never stored in Inbox errors.

## [0.8.1] - 2026-10-25

### Changed

- "Run now" on every loop starts the run immediately, without the confirmation popup.
- The Mac app's window has a transparent title bar: the dashboard runs up under the traffic lights, and an empty part of the topbar or sidebar header drags the window (double-click zooms it).

### Fixed

- "Run now" on the GitLab loop page keeps you on that page instead of jumping to the dashboard.

## [0.8.0] - 2026-10-25

### Added

- The Mac app keeps your Mac from idle sleep while a loop or topic is running, so long runs are not cut off. Turn it off in Settings → Power; the screen can still turn off and closing the lid still sleeps the Mac.

- The Mac app's menu bar menu has a Run submenu that starts the GitLab loop, Topic Monitor or Inbox Triage (after a confirmation).
- The Mac app answers `loopx://` links, so Shortcuts ("Open URL"), Spotlight or a script can drive it: `loopx://run/gitlab-loop` (also `topic-loop`, `inbox-triage-loop`; always asks first) and `loopx://open/runs?view=logs` (any page in the app's menus; `loopx://open` for the dashboard).

- The Mac app skips its scheduled-loop check in Low Power Mode or on battery below 20%, so a flat battery isn't spent on an agent run; the next check picks up whatever is still due. On by default, and only applies while "Run scheduled loops" is on (Settings → Scheduled loops).
- Every action in the Mac app's menus has a keyboard shortcut (pages ⌘1–4, ⌥⌘1–8, ⌃⌘1–4; Developer and GitHub items; Run, Display Mode and approvals in the menu bar menu).
- The Mac app's menu bar icon shows how many approvals are waiting.
- The Mac app's menu bar menu lists when each loop last ran or failed.

### Changed

- The Mac app's start screen has a bigger, livelier tide: three taller gradient waves with crest lines drift at different speeds, and loop-shaped bubbles rise from the water (hidden under Reduce Motion).

- The Loops page's schedule and notify settings are a caption over one row of equally tall controls, with a compact check button to save, so they fit even in a narrow card.

- The Loops page's "Notify via" picker is now a macOS-style pop-up menu with a checkmark on each chosen account, instead of the browser's native multi-select list.

- Chat tool-call bars have more padding, a coloured status edge (running, done, failed) and a little space above the first one.

- Dropdowns use the macOS pop-up menu style: a translucent menu opening over the field, a checkmark on the selected item and an accent-filled hover; the Mac app's Settings pickers are explicit pop-up menus.
- The dashboard uses the macOS palette (system blue, grey surfaces, hairline separators) and the system SF font by default; Roboto stays selectable in Preferences.
- Buttons, tabs (now a segmented control), sidebar (translucent), inputs, switches and focus rings follow macOS conventions.
- The Mac app's settings window uses the same macOS palette as the dashboard, with continuous corners and a system-material sidebar.
- Icons are a built-in outline set instead of a downloaded Material font, so the dashboard looks the same offline.
- The Mac app's start screen has a water scene: soft ripples spread from the logo, two translucent waves drift along the bottom over a slow colour wash. The orbiting ring has a glowing blue-to-pink edge over a dashed track, and the Retry button has a gradient outline. With Reduce Motion on, the ripples and waves still run, smaller and slower.

### Removed

- The in-app README page (`/readme`) and the help icon in the dashboard header.

### Added

- The Mac app's Settings → About tab has an Author card with name and email.

### Fixed

- Settings → Chat tools: each tool has a translated title and description (ja, zh, fr) in a bordered, card-style row.
- Block Kit Builder dropdowns use the new pop-up menu style.
- Status pill icons in card headers (GitLab Live, Daily Digest, Meeting Prep) are readable in dark mode.

## [0.7.0] - 2026-10-24

### Fixed

- Dark mode: toggle and dropdown labels in the Mac app's Settings are readable on the tinted cards, the Settings window is larger, and the dashboard's Block Kit Builder dropdowns and buttons are legible, with Save and Delete no longer overlapping.
- The Mac app could sit on "Starting the backend…" after an update or restart: the old backend stopped listening but stayed alive while a dashboard tab held its live event stream open, so the app believed it was still running. The backend now exits within three seconds of being asked to stop.
- Inbox Triage → Connect on a Gmail inbox no longer answers "signing in is not available in the Mac app yet": it now sends you to Google to sign in and stores the refresh token for the inbox.
- The dashboard chat showed "Something went wrong - try again." even though the assistant had answered: the live reply stream (`/activity/chat-stream`) was never served, so the page's connection got a 404. The reply is now streamed as it is written.

### Added

- The Mac app's island is now a small app: hover for a task list, click to pin it open, see a card per loop and topic, open one for its recent steps and result (Open MR, Dashboard, Run again), and use the new input bar to ask the dashboard assistant or start a loop (Allow/Deny first, like every write). Esc, ✕ or a click elsewhere closes it, never while you have a draft or a reply is streaming.
- New token-authenticated API routes for the app: `POST /api/chat`, `POST /api/chat/approve`, `POST /api/chat/reject`, `POST /api/loops/:name/run`.
- Topic Monitor has a **History** tab listing every saved briefing, newest first, with delete.
- The Mac app's notch/HUD lists every loop and topic with its status and what it is doing (issue, step), running first; the collapsed HUD names the running task and the notch counts several running at once.
- The Mac app posts macOS notifications when a loop or topic starts, completes or fails, and when an approval is waiting. Turn it off under Settings → General → Notifications.
- Connectors → Accounts: Gmail inboxes (the Mailbox accounts) show a Connected / Not connected marker and a **Connect with Google** / **Reconnect** button, like Google Calendar, and you return to Connectors after signing in.
- The Mac app's start screen (shown while the backend starts) has a larger logo inside a slowly orbiting ring, with a soft glow and entrance animation, a one-line mission, the app version, and the author, Encore Shao, with a mail link.
- The Mac app's Settings window follows the dashboard's Appearance choice: the sidebar and cards take the selected accent (Default, Indigo, Blue, Green, Red, Gray) and the window follows Light, Dark or Auto. The About tab shows the author.
- The Mac app's Settings window now has tabs (General, Display, Accounts, Command Line, Backend, About) with more detail: startup and scheduler notes, the command line link and its target, backend address, version and pid, the data folder with Reveal in Finder and Open Logs, app and loopx versions, and project links.
- The Mac app's menu bar has **Loops**, **Observe** and **System** menus (mirroring the dashboard sidebar, plus direct entries for Logs, History, Cost, Budget, Memory, Daemons and Skills) and a **Developer** menu (reload, back/forward, Web Inspector, open in browser, copy URL, reveal `~/.loopx`, install the command line tool, and links to the GitHub repository, releases and issues). The same page menus are in the status icon's menu.

## [0.6.0] - 2026-10-24

### Added

- The Mac app can install the `loopx` command itself: a one-time prompt on first launch and an **Install Command Line Tool** button under Settings → Command line link the bundled binary into `/usr/local/bin` (it asks for the administrator password once, and never replaces a `loopx` it does not own).

### Changed

- The Mac app is now a regular app with a Dock icon, its own menu bar (LoopX, Edit, Window) and the dashboard window on launch, instead of a menu-bar-only app. The menu bar icon stays as a shortcut.

## [0.5.0] - 2026-10-24

### Added

- `loopx chat-tool <action>`: the command the dashboard chat assistant runs (status, history, daemons, run-now, topic/project saves, enable/disable, `call <tool>`), ported from the Python dashboard so the chat no longer needs it.

### Fixed

- Saving a tracked GitLab project or the worktree root now checks that the loop can actually create worktrees: the target branch and an absolute local checkout path (`~` is expanded) are required, the checkout must be a git repository with an `origin` remote, and the worktree root must be absolute, outside every tracked checkout, and is created if missing. `loopx worktree new` reports the same misconfigurations by name instead of a bare git failure.
- An installed `loopx` (DMG) now seeds every built-in loop definition, prompt and agent instruction into `~/.loopx`, so scheduled loops (topic, daily digest, ...) no longer fail with `cannot read ~/.loopx/loops/<loop>/loop.yaml`.
- Seeding the bundled loop definitions no longer overwrites files already in `~/.loopx` (for example a `loop.yaml` you edited to `mode: gate`) the first time it runs; only an upgrade refreshes them.
- The Runs page's empty-state hint now says `loopx loop run <loop.yaml>` instead of the removed `bin/loop_cli.py`.

### Changed

- The per-machine directory is now `~/.loopx` (was `~/.loop-engineering`). The first `loopx` run, `install-loopx.sh` or the Mac app's backend moves an existing one and leaves a symlink at the old name, so existing configs, worktree paths and launchd plists keep working; `uninstall-loopx.sh` finds either. `LOOP_ENGINEERING_HOME` still overrides it, and the Keychain service names are unchanged.
- The Mac app no longer checks for a legacy `com.hermes.loop-engineering` launchd scheduler before running scheduled loops, and Settings no longer warns about one.
- The Update page and banner only report that origin is ahead (and let you check again); upgrading is done by Sparkle (the app) or Homebrew / `install-loopx.sh --upgrade` (the binary).
- `loopx serve --no-legacy` is accepted and ignored; the legacy Python dashboard no longer exists.
- The Mac app's dashboard window now opens filling the screen's visible area (menu bar and Dock stay visible) the first time it is shown in a session; Settings > Display > "Dashboard window opens" switches it to native full screen or the standard window.

### Fixed

- A first launch of the Mac app (or `loopx serve`) on a fresh machine now seeds the scheduler state along with `loops.json`, as `install-loopx.sh` does, so turning on "Run scheduled loops" no longer fires the enabled loops straight away.

### Removed

- All Python code: `bin/*.py`, the Python dashboard, scripts and their tests. Everything runs in the `loopx` binary; `loopx run` no longer falls back to `python3` for an entry point it does not know.
- The legacy `install.sh`/`uninstall.sh`/`setup-nginx.sh` flow, `run-loop-now.sh`, the Python-bundled app build (`build_macos_app.sh`) and the legacy `launchd/com.hermes.loop-engineering*` templates.
- `loopx update run` and `loopx update start`, and the Update page's "Upgrade now" / "Retry" buttons: the git-pull self-update is replaced by Sparkle and Homebrew.

### Fixed

- `loopx scheduler` takes a lock (`scheduler.lock`) for the whole poll, so the LoopX app's built-in scheduler and a launchd scheduler running together can no longer start the same due loop twice.
- Loops → Topic Monitor now works in the Mac app (Live and Topics views are served by loopx itself); it showed "Not found" because the page had not been ported and the legacy dashboard is off.
- Loops → Inbox Triage now works in the Mac app (Live, Drafts and Setup views, saving inboxes and OAuth clients, pause, delete, disconnect, test connection). Connect (the Google and Microsoft sign-in) is not available there yet and says so.
- Loops → GitLab → Live shows the same empty view as Topic Monitor (message plus a Set up a project button) when no project is configured and nothing has run, instead of a disabled Run now over empty cards.
- Settings → General opens instantly: AI CLI availability is read from a saved flag (`cli_status.json`) and refreshed in the background instead of starting a login shell on every page view.
- Settings → Daemons: a fresh install now seeds `loops.json` from the template, so the registered loops list is no longer empty.
- The Mac app has a main menu, so ⌘Q quits LoopX and ⌘W, ⌘, ⌘H and the copy/paste shortcuts work.
- Settings → Daemons explains that the LoopX app runs scheduled loops itself when no launchd agents are installed, instead of showing an empty list.
- A running `loopx serve` rewrites `loopx.lock` within a few seconds if it disappears (for example when the data directory is removed under it), so the Mac app finds the backend instead of retrying forever against a port that is already in use.
- The Mac app's waiting screen shows the LoopX logo and name with a spinner and the backend's status, or the failure reason with a Try again link, and follows the system appearance.
- `loopx serve` keeps running when the legacy Python dashboard cannot start (no checkout, a missing module) and serves the ported pages, instead of exiting and leaving the Mac app without a backend. The app's dashboard window shows "LoopX" with the backend's status and opens by itself once it is ready.
- The Mac app starts the bundled `loopx serve` itself when launchd refuses to run its bundled agent (an ad-hoc signed build), instead of showing nothing.

### Added

- `build_loopx_app.sh --install [DIR]` copies the built LoopX.app to `/Applications` (or DIR) after quitting a running copy.
- LoopX.app has an icon (`assets/app-icon.png`, turned into `AppIcon.icns` by `build_loopx_app.sh`).
- The Mac app can run the scheduler itself: Settings > "Run scheduled loops while LoopX is open" (off by default) runs `loopx scheduler` on launch and every 15 minutes, and stands down when the installed `com.hermes.loop-engineering` launchd job is loaded.
- The Mac app embeds Sparkle and adds a "Check for Updates…" menu item; it is enabled only when `build_loopx_app.sh` is given both `SPARKLE_FEED_URL` and `SPARKLE_PUBLIC_ED_KEY`.
- The Mac app's Settings has an Accounts section that signs in to Google and LinkedIn inside the app (`ASWebAuthenticationSession`), using the backend's OAuth routes.
- Web mode raises a browser notification (while the tab is in the background) for a new pending approval, an opened MR, an escalation or a failure, via `/static/loopx-notify.js` watching `/api/events`; permission is requested on the first click.
- `loopx loopkit <plugin> <run_id> [--force]` and native `loopx run` for the LoopKit plugin loops (calendar prep, daily digest, MR review, pipeline doctor, release notes, RSS watch, stale sweeper; LinkedIn Autopilot runs natively once a browser backend is registered, else it still falls back to Python), plus the connector types (GitLab, GitHub, Jira, Linear, Notion, RSS, Slack, Telegram, webhook, mailbox, Google Calendar, LinkedIn) and `connectors.json` account registry in Rust; `loopx notify-loop` now routes to connector accounts instead of reporting `unknown connector`.
- `loopx`, a single Rust binary being built to replace the Python helpers and shell scripts. So far it covers `config`, `issues list`, `issues comments`, `memory`, `topic config|seen|run`, `notify`, `worktree new`, `mr open`, `gitlab`, `events`, `ledger`, `status`, `risk`, `cost`, `learning`, `memory-store`, `loops`, `ai-cli`, `run` (a registered loop, including the full GitLab and topic-monitor runners) and `scheduler`. Nothing calls it by default yet; the Python scripts stay in place until the migration finishes, each matching its Python/shell counterpart's arguments, output and exit codes (checked by the same contract tests, which run against either with `LOOPX_BIN`).
- `loopx auth <google|linkedin> start|status|refresh|logout`, the `/oauth/google/callback`, `/oauth/callback` and `/api/oauth/{provider}/start|status|logout` routes, and `loopx secrets migrate|list|set|delete`: OAuth tokens live in the macOS Keychain and `migrate` moves the plaintext tokens in `~/.gitlab/config.json` and `~/.slack/config.json` there (the gitlab-config skill cannot read a migrated file). See `docs/contract/oauth.md`.
- `bin/scripts/install-loopx.sh` installs the prebuilt `loopx` from a GitHub Release (checks its SHA-256, no clone, no Python), scaffolds the config and renders the launchd agents; `--upgrade` keeps your config and replaces only the program, `--load-agents` starts the dashboard agent, `--skip-service` leaves launchd alone. `bin/scripts/uninstall-loopx.sh` removes either install mode (LaunchAgents, `loopx.lock`, `loop-engineering.*` Keychain entries, optionally `LoopX.app`; `--keep-config` keeps `projects.json`/`topics.json`/`loops.json`/`ai_cli.json`). The Python `install.sh`/`uninstall.sh` stay as the legacy path.
- `loopx doctor [--json]` checks a fresh machine: the `claude` and `codex` CLIs and their versions, the selected AI CLI, the `gitlab-config` skill, `~/.gitlab` and `~/.slack` credential files (never printing tokens), the loop config files and whether a `loopx serve` backend is running, with next-step hints.
- Release pipeline: a `v*` tag builds a universal `loopx`, signs and notarizes it when the Apple secrets exist, builds `LoopX.app`/DMG and the Sparkle appcast, publishes the GitHub Release with notes taken from this changelog and `SHA256SUMS`, and updates the Homebrew tap formula (`packaging/homebrew/loopx.rb`, `brew services start loopx`). See `docs/RELEASING.md`.
- `LOOP_TOPIC_STATE_DIR` overrides where `topic_seen.py` keeps its dedup state.

## [0.4.0] - 2026-10-22

### Added

- The macOS app and dashboard now tell you when `origin` has new commits or a release (a topbar chip, a banner and a native notification, checked every 6 hours or with Check now). **Upgrade now** pulls, rebuilds the app and DMG, reinstalls the app over the one you are running, restarts the dashboard and relaunches, with a live step-by-step progress screen at `/update`. It refuses, and says why, when tracked files have local changes or the checkout has diverged from `origin`.
- LinkedIn Autopilot loop (read-only for now): browses your own signed-in LinkedIn session at a human pace (variable dwell, scrolling, extra pages, random start inside your active hours), reads the feed, notifications and messages, and saves a summary with topics, posts worth reading and people to know to the Content tab and Slack. A new LinkedIn connector, shown with the LinkedIn logo on the Connectors page and as the loop's own icon, signs in through a Chrome window (Connect LinkedIn) and stores the session in `~/.loop-engineering/linkedin/`; requires `python3 -m pip install playwright` and Google Chrome.
- LinkedIn Autopilot collects people through LinkedIn's header search bar (default query "AI builder", 20-50 new people per run): name, profile URL, avatar, company and position, listed for review on a new People tab. Settings: People search, New people per run.

### Changed

- LinkedIn Autopilot now waits for LinkedIn's client-side rendering before reading a page (and stops the run after 10 minutes without a response), and when the feed markup is not recognised it lets the sealed model extract the posts from the page's text instead of failing with "page layout not recognised".
- The RSS Watch Slack digest is now a numbered brief: each item has a headline, time and source, a short summary, Do next / Kill if lines and its links.
- Daily Digest results are now saved to the loop's Content tab (summary plus each section), the loop has its own sidebar icon, its Slack message uses bold section headers, counts and linked bullets, and Latest results shows a one-line high-level summary instead of an item count.
- Meeting Prep briefs now only keep content tied to issue work: linked GitLab issues/MRs (with the agent's recorded memory for each issue), mail that mentions an issue or MR, and follow-ups about them. Unrelated mail and meeting chatter are removed from the summary.

## [0.3.0] - 2026-10-19

### Added

- A sign-in health check on every scheduler poll (at most every 6 hours) refreshes each mailbox and tests Google Calendar, GitLab, GitHub, Jira, Linear and Notion credentials. A sign-in that has expired or been revoked (Google tokens last 7 days while the OAuth app is in Testing mode) is reported once to Slack, repeated daily, and followed by a recovery message
- Meeting Prep Slack briefs now list the meeting's Date & Time, Attendees and Meeting Link
  (Slack mrkdwn only), and placeholder, duplicate or empty entries are dropped so each brief
  holds only content grounded in that meeting's invite, GitLab work and mail.
- Chat tool calls now show one per line with a translated label and a short
  `project#N` reference instead of the raw tool path and full URL, and clicking a saved
  document link opens it in a right-hand panel beside the thread (with a Download button)
  instead of downloading it.
- Chat tool calls now show a spinner while running and a check (or error) icon once
  processed, and the document panel has a Copy button that copies the whole document
  as markdown.
- The dashboard chat can now call connector tools (GitLab and GitHub issues, pull
  requests and comments, RSS feeds, Google Calendar events, mailbox search and reading, saved markdown documents), shows each tool call as
  a chip on the reply, and asks for an Approve click before any write action. Approved writes can now also send an email from a Gmail mailbox and create a Google Calendar event (inviting any attendees); Outlook mailboxes cannot send. New Google Calendar sign-ins also request `calendar.events`; reconnect an existing calendar to allow creating events.
- Settings has a Chat tools tab where you can choose, per tool, to skip the Approve click for a
  chat write action (comment, send email, create event). Every tool still waits for approval by
  default.
- `loop eval --chat` runs a small paid suite (about 5 cents a case) that checks the dashboard
  chat's behavior with canned connectors: writes stop at the Approve card, issue text is never
  obeyed, and a skipped review really runs.
- The dashboard overview shows a Live link for each enabled Meeting Prep and Inbox
  Triage loop.
- `build_macos_app.sh --dmg` packs `dist/Loop X.dmg`, and `rebuild_macos_app.sh` pulls the
  latest changes, rebuilds the app and DMG, and relaunches the app in one command.
- Generated content is now saved and viewable in the app any time: Inbox Triage has a
  Drafts tab with the full text of every reply draft it wrote, and every LoopKit loop (Meeting
  Prep briefs, RSS Watch highlights, ...) has a Content tab with its saved results.
- `bin/scripts/build_macos_app.sh` builds `dist/Loop X.app`, a native macOS
  window around the dashboard (pywebview). It attaches to the running
  dashboard daemon, or serves the dashboard itself when none is running. It has its own
  app icon (`assets/app-icon.svg`).

- Custom instructions now apply to the topic monitor and inbox triage loops
  too, not just the GitLab issue loop. Besides the global
  `~/.loop-engineering/instructions.md`, you can add per-loop files at
  `~/.loop-engineering/instructions/<loop>.md` (`gitlab-issue`,
  `topic-monitor`, `inbox-triage`).

### Changed

- Last run results on the GitLab Live page now show each issue as "#number title" linked to the real GitLab issue, with the merge request linked separately. Each run records the title and link with its results, so the page opens instantly instead of calling GitLab for every issue.
- The GitLab Issues loop page is now just "GitLab" with three tabs: Live shows the loop's real status, progress and the last run's per-issue results, Tasks holds the open issues and merge requests list that used to be Live, and Projects is unchanged.
- Each GitLab loop run now opens with one Slack title message ("GitLab loop started — N issues to check") before the per-issue Starting/Finished lines.
- GitLab issues waiting on a reviewer now get a Slack "Finished ... no action — waiting on review" message after their "Starting" message, so every issue in a run reports an outcome.
- Loop Live tabs (RSS Watch, Meeting Prep and other plugin loops) share a new Status section with
  the Run now button and Last run / Done / Skipped / Failed tiles; RSS Watch lists its latest three
  results in a separate full-width section.

- Chat replies: tool calls render as a compact step list (Claude/ChatGPT style) with an "Analyzing results…" status while the model reads the data, and long markdown (tables, code, URLs) now wraps instead of scrolling sideways.
- New Loop X logo (a ring of four coloured arcs broken by an X) on the
  dashboard: browser tab icon, sidebar and chat bubbles. The sidebar now
  always shows the logo (28px) next to the name, not only when collapsed.
- Calendar Prep is now **Meeting Prep**. Its Live page lists every meeting
  today as past, ongoing or upcoming, with each title linking to the meeting
  link, a Brief ready / pending badge and the brief's summary, and its run table shows meeting titles instead of internal keys. Its
  Slack brief is now formatted ("Meeting Prep:" bold title, a time chip and a
  clickable Join meeting link, quoted summary, a numbered Agenda and bulleted
  Open items / Raise / From last time with clickable GitLab links; other
  chat services get plain `label (url)`). The loop is
  now `meeting-prep-loop`; an existing `loops.json` entry named
  `calendar-prep-loop` (and its default label) is renamed automatically.
- A loop's History tab is now grouped by day (newest first, today open) and
  shows each run's done/skipped/failed counts and first items.
- The dashboard now defaults to the Indigo accent theme (a saved choice still wins).
- A loop's "Notify via" picker is now compact (capped height, label beside it) instead of stretching tall.
- Inbox Setup (Add inbox, Gmail app, Outlook app) and Connectors > Accounts have
  a roomier layout: paired form fields, numbered setup steps, and account rows
  with status on the left and actions on the right.
- The built-in agent instructions moved into one `instructions/` folder:
  `LOOPX_INSTRUCTIONS.md` is now `instructions/gitlab-issue.md`,
  `TOPIC_MONITOR_INSTRUCTIONS.md` is `instructions/topic-monitor.md` and
  `INBOX_TRIAGE_INSTRUCTIONS.md` is `instructions/inbox-triage.md`.

## [0.2.0] - 2026-10-07

### Added

- **Stale Work Sweeper** loop (disabled by default): every Monday at 09:00 it
  lists your GitLab issues and MRs idle 14+ days and reviews waiting on you
  3+ days. It makes no model call.

### Changed

- LoopKit loops cap each retry at what is left of the item's
  `max_cost_usd`, so a retry can no longer spend the full budget a second
  time.
- Inbox Triage AI calls are now capped by the loop's `max_cost_usd`
  (previously uncapped), each attempt at what is left of it.
- Topic Monitor reports what each Claude run cost (the CLI now runs with JSON
  output), so its runs show a real cost instead of unknown.
- Insights → Analytics: the Loop Health tiles for cost efficiency, retry rate
  and learning effectiveness now show the figure behind the score ($ per
  verified issue, % of runs retried, points gained with memory).

### Fixed

- Live GitLab's "Couldn't check" notice now shows the real GitLab error (such as a 404 for an
  unknown project alias) instead of a Python dependency warning such as `RequestsDependencyWarning`.
- On phone-width screens (about 390px) the topbar's controls scroll sideways
  instead of being cut off, and cards, grids and tab bars stay inside the
  page.
- A plugin loop's page and its run history files show that loop's own status
  in the topbar, not the GitLab loop's.
- Connectors: a failed save no longer leaves a secret behind in the Keychain
  (a new account's secret is removed, a replaced or renamed one is restored),
  and simultaneous saves or Test clicks no longer overwrite each other.
- MR Review no longer downloads the diff of an MR whose current commit it
  already reviewed, finds its old draft notes beyond the first 100, and
  anchors notes on unchanged context lines and renamed files (they used to
  fall back to general notes).
- Daily Digest's "yesterday" and "today's meetings" windows no longer drift by
  an hour on a daylight-saving change day.
- A LoopKit loop that is interrupted (SIGTERM, crash) now always reports the
  original error, even if writing its run report fails too; a crashed item's
  summary is capped at 300 characters.
- The dashboard starts without the gitlab-config skill installed (e.g. in a
  sandbox with a scratch `HOME`); legacy project learnings then read as empty.
- Older runs added to the ledger by the backfill whose cost was never
  reported (Codex, topic monitor) now show an unknown cost instead of $0.

## [0.1.0] - 2026-10-07

The first tagged release. It records everything shipped up to this point;
later releases list only what changed since the previous one.

### Added

#### Loops

- **GitLab issue loop**: works on assigned GitLab issues one at a time in its
  own worktree. For each issue it fixes, answers, escalates or waits for a
  reviewer. It opens MRs through `open_merge_request.sh` and posts
  structured-markdown comments. It re-runs the project's own `test_cmd` and
  `lint_cmd` as external verification, and records per-project fix lessons
  in its memory.
- **Verification gate** for the GitLab issue loop (`verification.mode`):
  - `observe` (the default) records check results without changing the
    outcome.
  - `gate` retries once with the failed-check output as feedback. In gate
    mode the harness, not the agent, opens the MR, and only when checks
    pass. Otherwise it escalates with a labeled comment, the
    `loop:needs-human` label and one Slack alert.
- **Topic Monitor loop**: researches each enabled topic on a schedule and
  sends Slack summaries with source links. Topics can be renamed and
  enabled or disabled individually.
- **Inbox Triage loop** (Gmail and Outlook):
  - Classifies new mail into categories and applies `Loop/` labels or
    categories.
  - Writes reply drafts and never sends mail.
  - Requires the Claude CLI, and refuses to run under codex before reading
    any mail.
  - Signs in with Google PKCE or the Microsoft device code; tokens are kept
    only in the macOS Keychain.
- **LoopKit** (`bin/loopkit.py`), a plugin runner for scheduled loops:
  - run lock and seen store
  - per-item isolation, with progress saved after each item
  - an output-contract check that retries the model with feedback
  - run history and notifications
  - sanitizing of chat text, links and URLs
  - a sealed model call with no tools, no MCP and no session persistence
- **Loops built on LoopKit** (all disabled by default):
  - **Daily Digest**: a weekday-morning brief of todos, assigned issues,
    MRs to review, today's meetings and what Loop X did.
  - **MR Review**: pre-reviews MRs where you are a reviewer, as GitLab draft
    notes only.
  - **Pipeline Doctor**: explains failed pipelines (cause, culprit, fix) and
    flags failures that keep recurring.
  - **RSS Watch**: ranks new feed entries against your interests.
  - **Calendar Prep**: a brief before each meeting with the agenda, linked
    GitLab work, recent mail with the attendees, and follow-ups from last
    time.
  - **Release Notes**: when a tracked project gets a new tag, writes notes
    from the MRs merged since the previous tag.
- **Unified scheduler** (`bin/loop_scheduler.py`): one launchd job polls a
  loop registry (`loops.json`) that supports daily, weekly, monthly, hourly
  and 15/30/45-minute schedules.

#### Dashboard

- Navigation in 7 hubs: Dashboard, Loops, Runs, Insights, Harness,
  Connectors and Settings. Every old URL redirects to its new home.
- Chat-style Dashboard with sessions and history, and an AI side panel that
  can explain runs, add topics and projects, and turn loops on or off.
- Loops page: a managed list of loop cards with enable/disable, schedule
  editing, Run now, and per-loop settings and "Notify via".
- **Connectors**: add, test and delete accounts for many services. Secrets
  are kept only in the Keychain.
  - Code and issues: GitLab, GitHub, Jira Cloud, Linear, Notion.
  - Chat: Slack, Telegram, WeCom, Google Chat, Feishu, DingTalk, Microsoft
    Teams, Discord and generic webhooks.
  - Feeds and mail: RSS/Atom, Gmail and Outlook.
  - Calendar: Google Calendar.
- **Runs**: Loop Runs (with incomplete runs), Run History and Logs.
- **Insights**: Analytics with a 7/7 Loop Health score, Cost, Budget
  rollups, and Memory with a "Needs review" flag on down-weighted lessons.
- **Harness**: Gates (agreement rate and gate outcomes), Evals (the last
  scripted and golden runs) and Audit.
- Slack Block Kit Builder for notification templates.
- Japanese, Simplified Chinese and French translations, with a language
  switcher and READMEs in all four languages.
- Light and dark themes with selectable accents.

#### Harness and tooling

- `loop_cli.py`: `init`, `validate`, `audit`, `run`, `status`, `inspect`,
  `cost`, `doctor`, `replay`, `eval` and `ledger`.
- One run ledger built from `loop.result` events, with automatic backfill of
  older `result.json` runs.
- Cost caps: every Claude call gets `--max-budget-usd` set to the run's
  remaining budget.
- Loop audit (Loop Ready Score); CI blocks any loop definition scoring
  below 70.
- Scripted evals (`loop eval`) and paid golden evals (`loop eval --golden`)
  that run the real agent offline on synthetic fixture repos.
- `install.sh`, `uninstall.sh` and `setup.sh` with launchd agents and an
  optional nginx front end.

[Unreleased]: https://github.com/encoreshao/loop-x/compare/v0.26.0...HEAD
[0.26.0]: https://github.com/encoreshao/loop-x/compare/v0.25.0...v0.26.0
[0.25.0]: https://github.com/encoreshao/loop-x/compare/v0.24.0...v0.25.0
[0.24.0]: https://github.com/encoreshao/loop-x/compare/v0.23.0...v0.24.0
[0.23.0]: https://github.com/encoreshao/loop-x/compare/v0.22.0...v0.23.0
[0.22.0]: https://github.com/encoreshao/loop-x/compare/v0.21.0...v0.22.0
[0.21.0]: https://github.com/encoreshao/loop-x/compare/v0.20.0...v0.21.0
[0.20.0]: https://github.com/encoreshao/loop-x/compare/v0.19.0...v0.20.0
[0.19.0]: https://github.com/encoreshao/loop-x/compare/v0.18.0...v0.19.0
[0.18.0]: https://github.com/encoreshao/loop-x/compare/v0.17.0...v0.18.0
[0.17.0]: https://github.com/encoreshao/loop-x/compare/v0.16.0...v0.17.0
[0.16.0]: https://github.com/encoreshao/loop-x/compare/v0.15.0...v0.16.0
[0.15.0]: https://github.com/encoreshao/loop-x/compare/v0.14.0...v0.15.0
[0.14.0]: https://github.com/encoreshao/loop-x/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/encoreshao/loop-x/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/encoreshao/loop-x/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/encoreshao/loop-x/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/encoreshao/loop-x/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/encoreshao/loop-x/compare/v0.8.1...v0.9.0
[0.8.1]: https://github.com/encoreshao/loop-x/compare/v0.8.0...v0.8.1
[0.8.0]: https://github.com/encoreshao/loop-x/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/encoreshao/loop-x/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/encoreshao/loop-x/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/encoreshao/loop-x/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/encoreshao/loop-x/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/encoreshao/loop-x/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/encoreshao/loop-x/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/encoreshao/loop-x/releases/tag/v0.1.0
