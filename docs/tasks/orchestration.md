# Orchestration

## Goal

Hand one large coding task on a linked project to LoopX and get one draft
merge request back. A planner agent splits the task into subtasks, worker
agents build them in parallel (each in its own git worktree), and LoopX merges
their branches into one integration branch, runs the project's checks and
opens the draft MR. Start it from the dashboard chat or the CLI:

```bash
loopx orchestrate "Add a CSV export to the reports page" --project web
loopx orchestrate status            # the newest run: phase, each subtask, the MR
loopx orchestrate list
loopx orchestrate approve <id>      # a plan that is waiting for you
loopx orchestrate stop <id>         # stops every agent of the run, keeps worktrees
loopx orchestrate resume <id>       # a stopped, interrupted or failed run
loopx orchestrate clean <id> [--force]
```

In the chat, ask for the change and name the project; `orchestrate.start`
always waits for your Approve.

## Requirements

- The project has a `local_path` checkout, a `target_branch` and works in
  worktrees (`use_worktree` is not `false`). Anything else is refused before a
  single agent runs.
- `worktree_root` is set in `projects.json`. Each worker's worktree gets the
  project's `.worktreeinclude` files, like the issue loop's.
- The selected AI CLI is Claude Code or Codex. Claude's tool lists, and on Codex
  its read-only sandbox and LoopX's job sandbox, keep the planner read-only and
  stop workers from pushing; other CLIs are refused. Codex reports no cost, so
  *Budget per agent* does not stop its agents; each one stops after an hour.

## The flow

1. **Plan.** LoopX fetches the target branch, creates the integration branch
   `loopx/orch-<id>` and asks the planner (read-only tools) for subtasks: each
   with a title, a self-contained prompt, the paths it may edit, what "done"
   means and the subtasks it depends on. A plan that is not valid JSON, has a
   cycle, an unknown dependency or too many subtasks gets one retry, then the
   run fails.
2. **Approval.** A plan with more subtasks than *Ask above subtasks*, or whose
   total budget (subtasks × *Budget per agent*) is over *Ask above total*,
   waits in `awaiting_approval`. With the defaults (3 subtasks, $5, $2 per
   agent) any plan of 3 or more subtasks asks. `--yes` never asks, `--ask`
   always does.
3. **Work.** Up to *Workers at once* workers run in parallel. A worker starts
   once every subtask it depends on has merged, from the integration branch,
   so it sees their work. It commits on `loopx/orch-<id>-<subtask>` and writes
   a report (`succeeded`, `failed` or `needs_human`, with a summary and any
   question). It cannot push, open merge requests or call `loopx`.
4. **Settle.** A worker's own report is final: a reported failure is never
   retried, and its dependents are skipped. A worker that crashed, or stopped
   without a report or a commit, is retried from a clean worktree, up to 3
   attempts in all. The attempts share the subtask's one *Budget per agent*,
   so a plan never costs more than its approval estimate.
5. **Merge.** Each finished branch is merged into the integration branch with
   `--no-ff`, one at a time. On a conflict an integrator agent gets one try to
   resolve it; if it can't, the merge is aborted, the subtask is marked
   `conflict` and its dependents are skipped.
6. **Check and deliver.** The project's `test_cmd` and `lint_cmd` run on the
   integration branch. LoopX pushes it and opens a **draft** MR (title starts
   with `Draft: `) whose description lists each subtask's result, what did not
   merge and why, the check output and the cost. Merged worktrees are removed.
   Delivery is safe to retry: a second attempt updates the MR the first one
   opened instead of opening another.

A worker that asked a question shows on **Needs you** with its question, the
MR and **Continue in Terminal**, which reopens that worker's conversation.

## Settings

Settings → AI CLI → **Orchestration** (`~/.loopx/orchestrate.json`):

| Setting | Default | Range |
| --- | --- | --- |
| Ask above subtasks | 3 | 0-10 |
| Ask above total (USD) | 5 | 0-100 |
| Workers at once | 3 | 1-10 |
| Budget per agent (USD) | 2 | 0.5-20 |
| Most subtasks | 6 | 1-10 |

## Stop, crashes and resume

**Stop** kills the coordinator's process group, which holds every agent of
the run; the run is `stopped` only once that is proven. Worktrees and branches
are kept. If the coordinator dies (a reboot, a crash), the next scheduler tick
marks the run `interrupted`. **Resume** picks a run up where it was: lost
workers are settled as crashes, a half-finished merge is aborted, and merged
subtasks are not redone. LoopX never resumes a run on its own.

## Where things live

- `~/.loopx/orchestrations/<id>.json`: the run record (phase, plan, each
  subtask's status, report and cost).
- `~/.loopx/orchestrations/<id>/coordinator.log`: the coordinator's output.
- Events: `orchestrate.*` in the event log.
