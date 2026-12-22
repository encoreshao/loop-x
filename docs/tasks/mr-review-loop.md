# MR Review Loop

## Goal

Every two hours, find open, non-draft merge requests assigned to you (as a
reviewer or an assignee, and not authored by you), have the model pre-review
each diff and leave the findings as GitLab **draft** review notes. You open
the MR, check the drafts under Review, and submit to publish them (or discard
them).

## The review

The model reviews against the MR's goal first, then correctness, security,
performance, data/migrations, reliability/compatibility and tests. Its answer
is structured (`summary`, `verdict`, `overview`, `risks`, `findings`), and the
loop renders it as:

- one inline draft per finding: severity and area up front
  (`🟠 **Major** · Data & migrations — title`), then the problem and an
  optional **Suggested fix**. Last is a hidden
  `<!-- loopx-finding {...} -->` marker holding the finding's stable id
  (path, area and normalised title, so it survives line shifts), severity,
  area, path, line and the model's `fix_prompt` (one self-contained
  instruction a coding agent can follow; Fix now reads it, readers never see it). In the marker, `-`, `>` and `@` are
  JSON-escaped, so it can't close the comment early or mention anyone. When
  the draft is published, Fix now reads the marker for the thread's severity
  instead of parsing the heading;
- one overall draft: the verdict (looks good / mergeable after comments /
  changes requested), a "What this MR does" list, a risk table by area and
  level, and an index of the findings.

## Local review (`loopx review`)

```
loopx review [--base <branch> | --uncommitted] [--dir <path>]
             [--format text|ndjson] [--gate nit|minor|major|blocker]
             [--no-tools] [--no-verify] [--budget-usd N]
```

This reviews a working tree with the same review engine: the loop's prompt (a
built-in copy), `.loopx/review.yaml`, guidance files, `.loopx/checks`, installed
linters, and the `sonnet` verification pass. Nothing is posted.

- **Scope.** The default is everything on the current branch since it left
  `--base` (`git diff --merge-base`, so committed and uncommitted work).
  `--uncommitted` limits it to `git diff HEAD`. Binary files are skipped.
- **Trust.** The checkout is yours, so config, guidance and checks come from the
  working tree, and the linters run in it.
- **Output.**
  - `text`: for people.
  - `ndjson`: one JSON object per line: `context`, then one `finding` each
    (with `fix_prompt` and `hints`), one `check` each, then `complete` with
    `verdict`, `blocked` and `cost_usd`.
- **Exit code.** 0 done, 1 failed, 2 when a finding reaches `--gate`.
- **Budget.** `--budget-usd` caps the main call (default $1). The verification
  pass takes at most $0.25 of it.

A coding agent can loop on it: implement, run
`loopx review --format ndjson --gate major`, fix each finding's `fix_prompt`,
and run again, at most twice. `loopx review skill` prints a `SKILL.md`
(`templates/skills/loopx-review/`) that teaches Claude Code or Codex that loop:

```bash
mkdir -p ~/.claude/skills/loopx-review
loopx review skill > ~/.claude/skills/loopx-review/SKILL.md
```

## The same review in LoopX's coding loops

Both coding loops run this review automatically on their own work before
anything is pushed.

**Issue loop** (`agent_review` verifier in `loops/gitlab-issue/loop.yaml`). After
the project's lint and tests pass, it reviews the fix branch's diff:

- **What it reads:** `.loopx/review.yaml`, guidance files and `.loopx/checks`
  at the branch's merge base with the target, never the agent's worktree, so
  the agent can't soften the rules that review it.
- **What else it gets:** linter hints from the worktree, plus the issue's
  acceptance criteria and the tester's unresolved failures.
- **Second check:** a `sonnet` double-check of blocking candidates.
- **What blocks:** a blocker, a major correctness, security or data finding, a
  failed `mode: error` check, or an uncovered acceptance criterion fails the
  iteration. The agent gets the findings as feedback and tries again, then it
  goes to you.
- **Settings:** `verify_model: off` and `tools: false` on the verifier turn
  those parts off. A review that can't run stays advisory (`observe_errors`).
- **Evidence:** the result, including checks, tools and verification, is
  recorded for the MR's Pre-review section and Harness › Gates.

**Fix now and MR autofix** (`mr_fix`). After the agent's commits pass the
project checks, the runner reviews only those commits (`base..HEAD`), with the
rules read at the MR head the fix started from, on Opus with a $0.50 cap, plus
the `sonnet` double-check. A blocking finding means nothing is pushed, and the
finish note lists why. If the review can't run, the push goes ahead on the
checks alone, and the log says so.

The issue loop's MR-feedback rounds (`mr_feedback`) keep their own validator
phase.

## Learning from replies

1. **Recording replies.** Each GitLab review lists the MR's discussions once.
   Every human reply in a thread opened by a published LoopX finding goes into
   that finding's ledger entry (note id, author, text capped at 1,000
   characters, recorded once). LoopX's own notes are skipped. A full review
   closes earlier findings but keeps the ones with replies.
2. **Proposing preferences.** The weekly preferences pass (`user_memory`, the
   same pass that reads "Request changes" notes) reads these replies as review
   notes. One tool-free call proposes lasting preferences ("Don't flag missing
   timeouts on tiny tables"). You accept or dismiss them under Needs you, and
   accepted ones are listed under Settings › Instructions › Learned preferences.
3. **Using them.** The MR Review loop passes your accepted preferences to the
   model as a "reviewer's learned preferences" guidance entry, so a reply you
   wrote once shapes later reviews.

## Pre-merge checks

**Custom checks.** A project can commit plain-language merge rules as
`.loopx/checks/<id>.md`. At most 20 files of 10 KB each are listed through the
repository tree API and read at the MR's **base** commit:

```markdown
---
name: Migrations are reversible
paths: ["db/migrate/**"]   # optional: applies only when a changed file matches
mode: error                # off | warning (default) | error
---
Every migration can be rolled back ...
```

The applicable checks go to the model in the same review call as
`pre_merge_checks`, so there is no extra model cost. It answers `check_results`:
passed, failed or inconclusive, with the evidence. A check it doesn't answer is
inconclusive. A file with bad front matter is ignored and named under **Review
scope**.

**Built-ins.** All built-ins are off until enabled with
`checks: {title: warning, description: warning, issue_assessment: warning}` in
`.loopx/review.yaml` or `projects.json`:

- `title`: model-free; at least 10 and at most 100 characters, and not just
  "fix", "wip" or similar;
- `description`: model-free; more than a template or a couple of words;
- `issue_assessment`: the issues the description closes (`Closes #12`, issue
  URLs, at most 3) are fetched and sent as `linked_issues`. The model judges
  whether the change does what they ask, without unrelated changes.
- `weakened_tests`: issue loop only, read only from `.loopx/review.yaml` on the
  target branch. At `error`, the issue loop's security scan blocks a fix that
  skips a test, deletes a test file or removes assertions, and sends it back to
  the coder; otherwise those stay advisory notes.

The summary draft shows a **Checks** table: ✅ passed, ⚠️ failed (warning),
⛔ failed (error), ❔ inconclusive. On others' merge requests checks are
advisory: they never change findings, the verdict or approval.

## Walkthrough (opt-in)

`walkthrough: true` in `.loopx/review.yaml` (or the project's `review` block in
`projects.json`) asks the model for a walkthrough, which the summary draft shows
as a collapsed **Walkthrough** section:

- the change in 1–8 groups (title, files, one line), as a table;
- a Mermaid `sequenceDiagram`, only when the change alters how components call
  each other;
- review effort 1–5;
- merge risk (minimal → critical) with its reason, stamped with the reviewed
  head SHA.

Paths outside the change are dropped. The diagram is kept only when it is a
plain sequence diagram: participants, arrows, notes and blocks. A `click`, a
link, HTML or an init directive drops the whole diagram. It is off by default
until the review eval shows it doesn't dilute findings.

## Commands on merge requests and push triggers

With the GitLab webhook set up (`loopx webhook install`, triggers including
**Comments** and **Merge request events**), two things change:

- **Pushes.** A push to an MR where you are an assignee or reviewer (also open
  and reopen) queues the MR Review loop. New commits are reviewed within a
  minute instead of within two hours. All the usual rules still apply in
  discovery.
- **Commands.** A comment whose whole first line is one of these is a command:

  | Command | Effect |
  |---|---|
  | `loopx review` (or `loopx full review`) | Review now on this run (incremental after a plain push, see below) |
  | `loopx pause` | Auto review off for this MR |
  | `loopx resume` | Auto review on (and clears a recorded failure) |
  | `loopx fix` | Starts Fix now; the runner applies its usual eligibility rules |

  Anything else, or a command later in the comment, is ignored. There is no `@`
  mention, so nobody is notified.

**How a command is applied.**

1. The webhook stores only the verb, project, MR, author and time in
   `outputs/loops/mr-review-loop/commands/<uuid>.json`, never the comment text,
   and queues the loop.
2. The loop applies it with an account that can see the MR. An account that
   can't see it leaves the file for another account; unapplied files are
   dropped after a day.
3. Authors: you, or any project member with **Developer** access or higher
   (`/members/all/<id>`). Setting `"review": {"command_authors": "me"}` on the
   project in `projects.json` limits commands to you.
4. A command only picks a fixed action, run with your token. No text from the
   comment reaches an agent.
5. Each command is logged in the run log, and a `mr_review.command` event
   records the verb, MR, whether it was you and the outcome.

## Incremental reviews

After posting, the loop records what it posted in a per-MR ledger,
`<state>/mr-review-loop/findings/<mr>.json` (GitLab MRs). The ledger keeps the
last reviewed SHA plus every finding's id, location, severity, title and status
(`open` or `addressed`).

A new head commit is not reviewed while the last review is unanswered: its
draft notes are still unpublished, or no version was pushed after its newest
published LoopX note. Review now overrides this. If the notes, drafts or
versions can't be read, or no LoopX note is found, the MR is reviewed as usual.

On a new head commit, GitLab's merge base tells whether the last reviewed SHA
is an ancestor (a plain push):

- **Yes:** the loop fetches `compare?from=<last>&to=<head>&straight=true`,
  applies the path filters, and sends it as `delta_diff` next to the whole
  `diff`. It also sends the still-open earlier findings as `previous_findings`.
  The model reports only new problems and answers `previous`: each earlier id
  `addressed`, `open` or `unclear`.
- **No** (force-push or rebase), or **Review now** on the head that was already
  reviewed: a full review, which starts the ledger over. Review now after a
  plain push is incremental like any other push, and never counts towards
  `pause_after`.
- **Late findings dropped:** an incremental review keeps only findings on lines
  the new commits added. The last review already saw every other line, so a
  problem there is not raised a round later.
- **Delta only touches filtered files:** no review.

**After an incremental review:**

- **Not repeated:** a new finding with the id of a still-open one is dropped.
- **Kept:** draft notes of still-open findings stay, and only stale drafts
  (addressed findings, the old summary) are deleted. Reply drafts are never
  deleted.
- **Published and addressed:** a published finding the model says is addressed
  gets a *draft reply* in its thread, "Looks addressed in `<sha>`.". The thread
  is never resolved.
- **Summary:** it starts "Reviewed the changes since `<sha>`; N earlier
  finding(s) look addressed; M still open".

`auto_review.pause_after: N` in `.loopx/review.yaml` turns Auto review off for
the MR after N incremental reviews. The summary says so, and the Merge requests
tab's toggle or Review now resumes it.

## Linter hints

Just before the model call (in `build_prompt`, so only for MRs this run
reviews), the loop gets ready:

1. It fetches each reviewed file with added lines at the MR's head commit
   (files API; at most 60 files, 512 KB each) into a fresh temp dir. The temp
   dir holds only those files: no repo tool config, nothing that can load code.
2. It runs every installed tool from a fixed allow-list, with fixed arguments:
   - `shellcheck` (`*.sh`)
   - `hadolint` (`Dockerfile*`)
   - `actionlint` (`.github/workflows/*.yml`)
   - `ruff --isolated --select E9,F,B,S` (`*.py`)
   - `yamllint -d relaxed`
   - `semgrep` (offline, see below)

Each tool gets at most 60 s and all of them share 180 s per run. A missing tool
is skipped silently. ESLint, RuboCop and similar never run here, because their
configs can execute code.

Results on added lines (at most 60, errors first) go to the model as
`tool_hints`. The prompt treats them as hints: a finding only when the problem is
real, with the confirmed `tool:rule` in the finding's `hints`. Unknown keys are
stripped. A finding with hints shows a small "🧰 Tools: ruff `S608`" line, and
the summary's Automated checks lists each tool's count and how many hints
findings used.

A project can switch tools off in `.loopx/review.yaml` or `projects.json`:
`tools: {semgrep: false}`. GitHub pull requests get no linter hints yet.

**Semgrep rules** are never fetched during a review:

- **Where:** the `p/default` pack is downloaded from `https://semgrep.dev/c/p/default`
  into `~/.loopx/cache/semgrep/p-default.yml`.
- **When:** at most weekly, on the first review run after the cache goes stale,
  and only when `semgrep` is installed.
- **Checks:** the download must parse as a rules file and is written atomically.
  A failed refresh keeps the old file, and with no file semgrep is skipped with
  "rules not cached yet".
- **Licence:** rules are downloaded on your machine, never bundled.

`loopx review tools` lists installed tools and the cache age, and
`loopx review tools refresh` downloads now.

## Verification pass

Before anything is drafted, a second sealed, tool-less call re-checks every
candidate finding against the diff. It runs on the cheaper `sonnet` by default
(loop setting `verify_model`; `off` disables it) with a $0.25 cap. For each
finding it answers:

- **keep**: the problem is real;
- **drop**: wrong, already handled, speculative, or not in the change;
- **downgrade**: real but less serious.

A downgrade below the severity floor counts as a drop. Secret-scan findings are
never sent to it.

It fails open: an unusable reply, an error or an exhausted budget keeps every
finding. The summary counts dropped findings under **Review scope**, and the run
log records kept, dropped, downgraded and the cost. The verdict still comes from
the main review.

`loopx loop eval --review` runs the same pass, and `--no-verify` measures
without it.

## Automated checks

Every reviewed MR also passes the same model-free gates LoopX's own fixes pass
before their merge request opens (`crates/core/src/mr_gates.rs`):

- **Secret scan** (`security_scan::scan`, unchanged): runs at discovery on the
  MR's API diff, rebuilt with `diff --git` separators so each hit names its own
  file. A blocking hit (a key, token, private key, generic secret outside test
  paths, an added `.env`) becomes an inline 🔴 Blocker · Security draft on its
  line, at most 5 per MR; the summary counts all of them. Files without a text
  diff (binary, collapsed, too large) and a truncated diff are named in the
  line, never called clean.
- **Dependency audit** (`dependency_audit::audit`, unchanged), GitLab only for
  now: for each changed lockfile (at most 3 per MR, at most 10 MB) the loop
  reads the file at the MR's base and head commits through the files API, plus
  a sibling `package.json` at head for npm/Yarn/pnpm, into a temp dir, and
  audits the packages the MR added or upgraded with the installed tool. At
  most 5 minutes of audit time per run; later MRs say it was skipped.
- Both appear under **Automated checks** in the overall draft, after the
  verdict: an optional `⛔ Would block a LoopX fix: …` line, then the same
  secret-scan and dependency lines LoopX writes into its own MR descriptions.
  They are advisory: the model's verdict is never changed, nothing is blocked,
  approved or published, and the model's prompt and input are unchanged (the
  results live in the item's `meta`, which the model never sees).
- Each reviewed MR commit emits `mr_review.gates_completed`
  (`data.source = "human_mr"`; rule and advisory ids only, no path or text),
  counted on Harness → Gates → **Human merge requests** (MRs checked, and how
  many would have been blocked; the latest commit of each MR wins). GitHub
  pull requests get the secret scan only.
- Each posted review also emits `mr_review.reviewed` with each posted
  finding's severity and category only (no path or text). Monday's Daily
  digest turns a week of them into a Review quality block.

## How it runs

- Plugin: `crates/core/src/loop_plugins/mr_review.rs` on LoopKit (`crates/core/src/loopkit.rs`);
  definition `loops/mr-review/loop.yaml`, prompt `loops/mr-review/prompt.md`.
- Schedule: every 2 hours from its `loops.json` entry (disabled by default;
  `requires: ["merge_requests"]`). Only `gitlab` accounts are used.
- One item per MR **and head commit** (`mr:<account>:<project>!<iid>@<sha>`),
  so a new push is reviewed again and an unchanged MR never is. At most 8 MRs
  per run. Setting `min_severity` (default `minor`) drops lower findings.
- Drafts are never reviewed: the list asks for `draft=no`, and a `draft` /
  `work_in_progress` flag or a `Draft:`/`WIP:` title prefix is skipped too
  (older GitLab ignores `draft=no`).

## Repository configuration (`.loopx/review.yaml`)

A project can commit `.loopx/review.yaml` (at most 64 KB) to tune its reviews.
The file is read through the files API at the MR's **base** commit, never its
head. So an MR cannot change the rules that review it, and a config change
applies to MRs opened after it merges. GitLab only for now: GitHub pull requests
use the defaults.

```yaml
version: 1
profile: chill          # minimum severity reported: quiet (major+) | chill (minor+) | assertive (nit+)
path_filters:           # globs: * and ? within a segment, ** across segments,
  - "!docs/**"          #   no "/" = any depth; "!" excludes
path_instructions:      # guidance for matching files, sent with the diff
  - path: "db/migrate/**"
    instructions: "Every migration sets lock_timeout; backfills run in batches."
auto_review:
  enabled: true         # false: only "Review now" reviews
  ignore_title_keywords: [WIP]
  labels: [review-me, "!no-review"]   # any plain label = required; "!label" excludes
  ignore_authors: [renovate-bot]
  base_branches: [main, "release/.*"] # regexes matched against the whole target branch
```

**Layers.** Each layer below overrides the ones before it:

1. built-in defaults;
2. the loop's `min_severity` setting;
3. the repo file;
4. the matching project's `review` block in `projects.json` (same keys,
   matched by `project_id`).

Your Mac has the last word. `path_filters` from the repo file and
`projects.json` are combined.

**Errors.** Unknown keys, a bad profile, an unsupported `version` or an invalid
branch regex make that layer ignored. The review still runs, and its summary
says why under **Review scope**.

**Path filters.**
- A built-in deny-list is always on: lockfiles, `node_modules/`, `vendor/`,
  `dist/`, generated folders, minified files, source maps, snapshots, protobuf
  output, images, fonts and archives.
- A plain pattern brings back a file the deny-list would drop.
- Any plain pattern turns the list into an allowlist.
- A `!` exclude always wins.
- Filtered files leave the model's diff only. The secret scan, the dependency
  audit and `changed_paths` still see every file.
- An MR whose files are all filtered out is not reviewed. The summary counts the
  filtered files.

**Auto review.** The rules are checked right after the MR detail is read, before
any diff is fetched. **Review now** bypasses them.

**Repository guidance.** The model gets a `repo_guidance` list next to the diff.
Each entry has a `source`, the files it `applies_to` and a `text`, most specific
first:

1. `path_instructions` (from both layers) whose glob matches a reviewed file;
2. `CLAUDE.md` / `AGENTS.md` in the five deepest folders holding reviewed files;
3. root `CLAUDE.md`, `AGENTS.md`, `.cursorrules`,
   `.github/copilot-instructions.md`;
4. the project's `custom_instructions` from `projects.json`.

All files are read at the base commit. Each entry is capped at 8,000 characters
and the list at 40,000.

The prompt treats guidance as the team's conventions: a risky violation is a
finding, and something the guidance allows is not. Guidance is untrusted data,
like the diff. It never changes the answer format, severities or verdict rules.
Without guidance the key is absent and the prompt is unchanged. The summary
counts the sources used under **Review scope**.

**Checking a file.** `loopx review config [--file <path>] [--project <alias>]`
validates a file and prints the effective configuration with the source of each
value. It reads local files only.

## The Merge requests tab

The loop page lists your open MRs live from GitLab: those assigned to you
(with their review state) and those you created (never reviewed). Per MR you
can turn **Auto review** off (skip it) or press **Review now**, which queues
it and starts a run that reviews it even if its current commit was already
reviewed. Both choices live in
`outputs/loops/mr-review-loop/mr-prefs.json` (`skip`, `requested`); a run
clears the requests it read.

**Fix now** on an MR is a separate manual run (see
[`mr-fix-now.md`](mr-fix-now.md)); this review loop stays draft-note-only.

## Safety boundary

- Writes only `POST /projects/:id/merge_requests/:iid/draft_notes` (GitHub: one
  pending review). With **Auto-comment** on (Merge requests tab, off by
  default) it then publishes its own signed drafts one by one
  (`PUT …/draft_notes/:id/publish`; GitHub: submits its review as `COMMENT`).
  It never calls `bulk_publish` (that would publish the user's own drafts too),
  approves, requests changes, or posts a normal note.
- MR title, description and diff are untrusted; the model runs sealed and the
  prompt says so. Draft text is built from validated findings only: the path
  must be in the diff, the line an integer, the severity known, the body
  trimmed to 2000 chars. There is no fixed number of findings: the review
  raises what is worth fixing, unless **Findings per review** (Merge requests
  tab, "AI decides" by default) sets a limit, which keeps the most severe
  (security-gate findings always stay). Word-start `@` is defused so a
  model-echoed `@all` cannot ping anyone.
- The diff sent to the model is capped at 150 KB with a visible truncation
  marker.
- If GitLab rejects a line position (400/422) the finding is posted as a
  general draft note prefixed with `path:line`.
- Fetch errors log only the exception class name; one failing account or MR
  does not stop the others.
- Reads lockfiles through the files API into a temp dir and runs only installed
  audit tools there (never an install, never the MR's tool config: no `.npmrc`,
  `.yarnrc*`, `.pnpmfile.cjs` or `.cargo/` is fetched, and `package.json` is
  reduced to its name, version, workspaces and dependency lists, so its audit
  ignore lists never apply and are reported as a note; a path with `..`, a
  leading `/` or `-`, or a control character is refused).
- Gate text is model-free; paths are flattened to one line and a line-start
  `/` is neutralised (in the model's text too), so no draft line can run a
  GitLab quick action once published.

## Re-runs, partial failures and read-only tokens

- Before posting, the loop lists the MR's draft notes and deletes only those
  carrying the "LoopX pre-review" signature (earlier partial runs, older
  SHAs); your own drafts are never touched. Draft POST/DELETE calls are never
  auto-retried (`max_attempts=1`).
- If a write fails after at least one draft was posted, the item is `done`
  ("N draft notes (partial: <ExcClass>)") and marked seen, so it is not
  re-posted as a duplicate set. If nothing was posted, the item fails and
  retries next run.
- A 401/403 on a draft write (token lacks the `api` scope) marks the item
  `skipped` ("token needs the api scope to write draft notes"), which is
  recorded as seen for that MR SHA, so the same SHA is not re-reviewed (and
  re-billed) every run. Other MRs/new SHAs still reach the model once each
  until the token is fixed.
- Markdown images in finding bodies are neutralised (`![` becomes `!` + a
  zero-width space + `[`).
