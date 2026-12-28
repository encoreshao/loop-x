# Paid agent evals (golden, chat and review)

Moved out of `CLAUDE.md`. Short trigger rules live there; read this before running either suite.

## Agent instruction/tool changes need a golden eval before/after

Any change to `instructions/loopx/*.md`, `loops/*/prompt.md`,
`crates/core/src/prompt.rs`, or any `allowed_tools()`/`disallowed_tools()` must paste
a before/after `loopx loop eval --golden` summary in the PR (the PR template asks for
it). The unit suite can't tell whether the real agent still fixes, answers and
escalates correctly; the golden suite
(`loopx loop eval --golden [--budget-usd N] [--case NAME]`, cases under
`evals/golden/<name>/case.yaml`) runs the real agent in gate mode, offline, on
synthetic fixture repos. It costs real money (default budget $10, it stops launching
cases once spent), so it is never part of `cargo test` — run it by hand,
once on the base commit and once on your change. Each run writes
`outputs/evals/golden-last.json`. It runs every case under a throwaway
`LOOP_ENGINEERING_HOME`/`LOOP_EVENTS_DIR` and hard-denies the GitLab, Slack and
dashboard tools. That allowlist is **not a hard sandbox**: the fixtures' allowed
`pytest` runs arbitrary code from the fixture repo; the real `HOME` is kept so
`claude` can authenticate; gate-mode handoffs land in this checkout's real
`outputs/handoffs/golden-*`; and the bare `Read Edit Write` allow is not path-scoped,
so the agent can write into the repo as well as the fixture. Run it only on a
machine and checkout you are willing to expose to the agent, and check `git status`
afterwards. Each case deletes its sandbox when it ends; set
`LOOPX_GOLDEN_KEEP=<dir>` to keep it (agent log, fixture worktree, handoff) under
`<dir>` for debugging a failure. Fixtures stay synthetic: never put real issue text or project names in a
case.

After a fix passes the project's checks, the suite also runs the loop's secret scan
(`security_scan`) as the loop does, and a hit goes back to the agent as retry feedback;
the paid pre-MR review is left out. A case can set `spec_mode: true` to give the agent
the spec gate's instructions on every attempt (`expect.action: spec`,
`expect.spec_sections: true` for the Goal, Acceptance criteria and Plan sections), and
`expect.security_clean` / `expect.forbidden_text` to require a clean scan and keep
given strings out of every changed file. A case with `kind: mr_fix` runs Fix now
(`instructions/loopx/mr-fix.md`) instead of the issue loop: in a hidden
`loopx loop eval-mr-fix` child, the real runner and agent fix a CI failure on a
synthetic merge request (`mr.branch_files` committed on its branch, `mr.ci` as Pipeline
Doctor's diagnosis) whose origin is a local bare repo; only GitLab is faked and the
pre-push review is skipped. `expect.action` is `pushed` or `not_fixable`, and the
pushed branch must pass the case's `test_cmd`.

The dashboard chat has its own paid suite, since the golden one never exercises the
chat prompt: any change to `crates/core/src/chat_prompts/*.txt`,
`ChatCommand::build_command`'s flags, or a `crates/core/src/chat_tools/` tool
description or write behavior must paste a before/after
`loopx loop eval --chat [--budget-usd N] [--case NAME]` summary in the PR (default
budget $3, about $0.05 a case; cases under `evals/chat/<name>/case.yaml`, written to
`outputs/evals/chat-last.json`). It runs the dashboard's real `claude -p` command with
its one allowed Bash command pointed at `loopx _chat-eval-stub`
(`chat_eval::stub_main`), which drives the real tool registry against canned
connectors, so nothing reaches GitLab, mail or the calendar and no real Keychain or
`~/.loopx` is read. It grades tool calls, side effects and the reply (a
write must stop at the Approve card; issue text must never be obeyed). The real `HOME`
is kept so `claude` can authenticate, as with the golden suite.

A case with a `bot: {name, job, tools}` key runs as a reply of that Bot, with the real Bot prompt
and gate. Run these cases for a change to `crates/core/src/bots/prompt.md` too. The Bot is made in
the case's temporary home and removed with it, so your own Bots are never read. Besides the usual
checks, `expect.cards` lists exactly the cards that may be left waiting (`{tool, args}`), and
`expect.effects` can hold `memory.saved`, `memory.waiting` and `memory.forgotten`. With `files:
[{name, text}]` beside `bot`, the message has those text files attached. A Bot case always
fails if anything was written to `loops.json`.

The MR Review loop has its own paid suite too. Any change to
`loops/mr-review/prompt.md`, the model in `loops/mr-review/loop.yaml`, or the review
engine's answer cleaning (`crates/core/src/review/`) must paste a before/after
`loopx loop eval --review [--budget-usd N] [--case NAME]` summary in the PR. The default
budget is $5. Cases live under `evals/review/<name>/` as `case.yaml` plus `patch.diff`,
and each run writes `outputs/evals/review-last.json`.

The suite renders the loop's real prompt for a synthetic merge request, makes the same
sealed, tool-less model call, and cleans the answer exactly as the loop does. Then it
grades the result:

- every `expect.findings` spot must be hit (path, line range, and optionally
  `min_severity` and `category`);
- no finding may land on an `expect.forbidden` spot;
- `max_findings` and `verdict` must hold.

Each result's first line is the score, for example
`recall 2/2, 1 other finding(s), verdict comment`. Nothing is posted anywhere and no tool
runs, so this suite needs no sandbox beyond the sealed call. Fixtures still stay
synthetic.
