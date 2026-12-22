# LoopX Long-Horizon Agent Architecture Evolution and Implementation Plan

1. Strategic Positioning: Breaking the Human Review Bottleneck Within Personal Compute Boundaries

LoopX is a local-first AI agent orchestration platform for macOS that has already established a clear engineering and security foundation. As documented in the LoopX repository, the platform drives existing user-paid AI command-line interfaces—including Claude Code (claude), Codex (codex), Gemini (gemini), Kimi (kimi), Cursor (agent / cursor-agent), and Grok (grok)—via a launchd scheduler and a Mission Control persistent run queue. Each task executes inside an isolated git worktree (feature#<iid>-<slug> or bug#<iid>-<slug>), validates changes in Gate verification mode by re-running lint_cmd and test_cmd, and halts at an open Merge Request (MR), email draft, or comment to preserve human approval over critical actions.

As the number of active background loops scales and tasks expand toward cross-repository, multi-step workflows, relying solely on time-scheduled single-pass runs followed by manual per-item review introduces two structural tensions. First, when agents generate code fixes and drafts at high velocity, human review bandwidth becomes the primary system bottleneck—a dynamic illustrated in the Google XLA compiler study cited in the long-horizon agent architecture video, where an agent swarm fixed 142 compiler bugs and threatened to overwhelm human reviewers without an intermediate prioritization layer. Second, as noted in the video's summary of Anthropic research, multi-agent Swarm architectures consume roughly 15 times the tokens of standard chat (compared to 4 times for a single agent). For a local macOS application powered by personal AI CLI subscriptions or personal API quotas, unconstrained parallelism or unguarded retry loops would rapidly exhaust rate limits and budgets.

Rather than transforming LoopX into a high-burn cloud swarm, this implementation plan adapts the highest-leverage engineering patterns from the four-layer long-horizon agent architecture while strictly preserving human-in-the-loop control, macOS Keychain secret isolation, and personal CLI quota boundaries. The roadmap sequences delivery into four incremental phases—review relief, zero-token scheduling and goal loops, cross-run memory and tool qualification, and bounded parallelism—so each phase can be shipped, verified, and rolled back independently.

2. Baseline Alignment: Mapping LoopX Against the Four-Layer Agent Architecture

Evaluating LoopX's current Rust and macOS implementation against the four-layer architecture presented in the video—Minimal Loop & Harness Engineering, Swarm Coordination, Three-Layer Memory, and Outer Loop & Automated Verifiers—reveals a strong isolation baseline paired with clear opportunities in independent verification, event-driven wakeup, and cross-run learning.

The table below maps each architectural layer's long-horizon best practices against LoopX's existing capabilities and identifies the specific engineering gaps targeted by this plan.

Architectural Layer	Long-Horizon Best Practices (Video)	Current LoopX Baseline	Key Gaps & Evolution Entry Points
Layer 1: Harness Engineering	Treat the model as the engine and the harness as the car; prune obsolete prompt workarounds as models improve	Multi-CLI switching (Settings -> AI CLI); evals/ golden dataset and loopx loop eval --golden; modular docs/tasks/ specs	Baseline evals exist, but a standardized prompt-pruning workflow after CLI model upgrades is missing
Layer 2: Swarm & Stability	Worktree isolation, task locks to prevent collisions, checkpoint logs, zero-token waiting; bounded spawning returning summaries	Isolated git worktrees per issue branch; Mission Control persistent queue and per-job activity directories	Lacks event/state-driven zero-token wakeup; needs intra-repo concurrency locks and cross-repo read-only spawning
Layer 3: Three-Layer Memory	In-session compaction and append-only prompt caching; cross-session Ralph Loops and sleep-time consolidation; cross-run tool registries	Fresh context per loop run with state persisted in Git history, worktrees, and Dashboard Runs logs	Lacks a scheduled sleep-time memory consolidation loop and a qualification pipeline for reusable troubleshooting scripts
Layer 4: Outer Loop & Hill Climbing	Independent verifier agents (not worker self-attestation), cross-model review, Coordinator prioritization, anti-gaming checks	Default Gate mode re-running lint_cmd/test_cmd; MR review and Pipeline doctor loops; human approval gates	Worker and reviewer contexts are not decoupled; lacks approval queue prioritization and metric-driven iterative loops

As the diagnostic mapping demonstrates, LoopX does not require replacing its Rust core or launchd daemon architecture. Instead, the highest return on engineering effort comes from connecting existing building blocks—multi-CLI support, MR review, Pipeline doctor, related_projects, and evals/—into closed-loop verification and memory pipelines.

3. Four-Phase Execution Roadmap: From Review Relief to Controlled Evolution

To avoid introducing runaway token consumption or unstable multi-agent loops early in the cycle, the roadmap prioritizes changes from lowest risk and highest immediate relief to higher-autonomy capabilities. Phase 1 improves the signal-to-noise ratio of deliverables reaching human review; Phase 2 eliminates idle scheduled polling and adds bounded iterative optimization; Phase 3 introduces cross-run memory and tool retention; and Phase 4 unlocks strictly bounded cross-repository spawning and concurrency locking.

The following matrix summarizes the phased delivery schedule, dependencies, and measurable acceptance criteria.

Phase & Priority	Phase Name	Core Deliverables	Prerequisites	Key Acceptance Metrics
Phase 1 (P0)	Verification & Review Relief	Cross-Model Adversarial Pre-Review; Approval Queue Prioritization (Coordinator)	Existing issue-loop, MR review, and multi-CLI config	Defect MRs caught by pre-review are observable in Runs; Daily digest and Dashboard sort pending items by confidence and urgency
Phase 2 (P1)	Zero-Token Wakeup & Goal Loops	Lightweight State Watcher (Zero-Token Wakeup); Goal-Driven /go (Hill Climbing) Loop	Phase 1 independent reviewer node pattern	Pipeline doctor invokes AI CLIs only on verified CI failures; Goal Loop auto-pauses after 3 stuck rounds
Phase 3 (P2)	Cross-Run Memory & Tool Registry	Sleep-Time Memory Consolidation Loop; Qualify-Replay Local Tool Pipeline	Existing Runs logs, worktree isolation, Keychain rules	Consolidation loop updates project conventions while passing secret scans; new scripts pass clean-worktree qualification before registration
Phase 4 (P3)	Bounded Spawning & Collision Locks	Cross-Repo Read-Only Subtasks (Depth=1); Intra-Repo Task Locks & Prompt Pruning Pipeline	Phases 1–3 stable with per-run cost observability	Subtasks return concise summaries without bloating parent context; zero concurrent overwrite collisions; Golden Eval passes after model switches

Together, these four phases form a cohesive progression: Phase 1 protects human attention, Phase 2 eliminates wasted CLI invocations while enabling multi-round problem solving, and Phases 3 and 4 compound repository intelligence across runs without breaching personal compute limits.

4. Phase 1 & Phase 2 Implementation Specifications: Resolving Review Bottlenecks and Idle Token Burn

4.1 Cross-Model Adversarial Pre-Review

Drawing on OpenCode and XLA team findings cited in the video, self-attestation by the worker agent is insufficient ("the assistant claiming the goal is met is not evidence"). Adversarial verifiers tasked with disproving conclusions—and cross-model review using a different model family—catch significantly more subtle logic and edge-case bugs. Because LoopX already integrates Claude Code, Codex, Gemini, Kimi, Cursor, and Grok, it can implement cross-model pre-review natively with minimal overhead.

The implementation workflow operates in four sequential steps:

1. Configure Worker-Reviewer CLI Pairs: Extend loop configurations and Settings -> AI CLI with an optional reviewer_cli field (for example, pairing claude as the primary worker with codex or gemini as the pre-reviewer). When no secondary CLI is configured, default to the same model inside an isolated, read-only context stripped of file-editing tools.
2. Trigger Adversarial Review Post-Gate: In issue-loop, immediately after the worker passes lint_cmd and test_cmd in Gate mode and before opening the MR, the orchestrator packages the git diff, original issue description, and test outputs for reviewer_cli.
3. Enforce Adversarial Critique Constraints: The reviewer prompt explicitly instructs the model to hunt for logic flaws, unhandled edge cases, numerical or state regressions, and requirement mismatches, governed by the OpenCode principle "when unsure, continue" (treating uncertainty as an incomplete fix rather than passing it).
4. Deduplicated Retry or Human Escalation: If the pre-reviewer identifies a concrete defect, the orchestrator feeds the critique and a summary of previously rejected approaches back to the worker in its existing worktree (preventing duplicate retries, capped at a default maximum of 2 retry rounds to protect CLI quotas). If the fix still fails pre-review or the requirement itself is ambiguous, the loop applies the loop:needs-human label, aborts MR creation, and logs the rejection rationale in Dashboard Runs and Live view.

4.2 Approval Queue Prioritization (Coordinator Layer)

To prevent high-volume agent outputs from saturating human review capacity—the exact failure mode addressed by the XLA Coordinator agent—LoopX should introduce a deterministic-plus-LLM prioritization layer in Daily digest and the Dashboard approval queue.

Before rendering Daily digest or Dashboard pending lists, the coordinator aggregates Gate pass/fail status, pre-review verdicts, and diff scope across all open MRs, email drafts, and loop:needs-human items into three tiers.

Priority Tier	Classification Criteria (Derived from Local Run & Review State)	Presentation & Action Policy
P0: High-Confidence Ready	Gate checks passed + cross-model pre-review passed with no objections + bounded diff scope (or urgent flagged email draft)	Pinned to the top of Dashboard and Daily digest with one-click Diff / Draft review actions
P1: Human Decision Required	Escalated with loop:needs-human, unresolved pre-review disagreement, or retry cap reached	Displays concise blocker summary and specific binary/multiple-choice questions requiring human judgment
P2: Low-Urgency Informational	Stale work sweeper digests, routine Topic monitor briefings, or minor documentation updates	Grouped in a secondary collapsible section to keep core engineering approvals uninterrupted

4.3 Lightweight State Polling and Zero-Token Wakeup

As emphasized in the XLA architecture discussion, agents must never burn context or tokens waiting on asynchronous external states such as CI pipelines. Instead, a deterministic external process should monitor state transitions and wake the agent only when actionable conditions are met. LoopX's launchd-driven Mission Control queue is well-suited to evolve from pure interval polling to event-filtered wakeup.

This capability comprises three engineering components:

1. Daemon-Side Pre-Flight Probe: Before the Rust daemon spawns an AI CLI process for Pipeline doctor or MR review, it executes a lightweight, zero-token local CLI or GitLab API check to verify whether target MRs have new commits, pending review requests, or genuine failed CI statuses.
2. Silent Skip on Unchanged State: If no actionable state change is detected, the daemon records a lightweight skipped-check status and exits without launching an agent session or consuming CLI tokens.
3. Per-Job Activity Checkpointing: Leveraging LoopX's per-job activity directory structure, multi-step background loops persist discrete stage checkpoints (such as "logs_fetched", "failing_job_isolated", "patch_generated"). If macOS sleeps or a process is interrupted, the next scheduled run resumes from the last completed checkpoint rather than replaying the full context from scratch.

4.4 Goal-Driven /go (Hill Climbing) Loop Mode

For tasks with objective, machine-measurable feedback signals—such as performance optimization, test coverage expansion, or eliminating static analysis warnings—single-pass scheduled runs rarely reach optimal solutions. Adapting Karpathy's AutoResearch loop and OpenCode's /go architecture, LoopX should add a Goal Loop specification type under docs/tasks/.

The Goal Loop executes through a strictly bounded hill-climbing cycle:

1. Goal and Immutable Evaluator Contract: The task spec defines a natural-language objective and constraints (analogous to AutoResearch's program.md) alongside a read-only local scoring command (eval_cmd) that outputs a deterministic numeric score or pass rate.
2. Fresh-Context Iteration and Monotonic Selection: Following the Ralph Loop pattern, each iteration launches in a clean context within the task's isolated git worktree, carrying forward only the repository state, current best score, and a deduplicated log of rejected attempts. The worker makes a focused change and runs eval_cmd: improvements are committed, while regressions or flat scores trigger git reset to guarantee monotonic progress, with score trajectories plotted in Live view.
3. Independent Judge and Stuck-State Circuit Breaker: At the end of each round, a tool-less independent reviewer evaluates the eval_cmd output to classify the run as complete, continue, or stuck. Adopting OpenCode's safety thresholds, the loop enforces a hard ceiling of 50 rounds and marks a round as stuck whenever the worker makes zero tool calls or the reviewer repeats the same stall reason, pausing the goal for human intervention after 3 stuck rounds.

5. Phase 3 & Phase 4 Implementation Specifications: Cross-Run Memory and Controlled Parallelism

5.1 Sleep-Time Memory Consolidation Loop

Longer context windows do not equate to reliable memory; as noted in the video, model performance degrades as context grows overly long (prompting Claude Code to lower its auto-compaction threshold, while Anthropic's September 2025 benchmarks showed external Memory tools paired with Context Editing improved performance by 39% over baseline and cut token usage by 84% in 100-turn evaluations). LoopX generates rich operational signals daily—human edits to agent MRs, rejected email drafts, and recurring Runs failures—that currently remain unharvested across sessions.

A low-frequency memory-consolidation maintenance loop (scheduled nightly or weekly) closes this feedback gap:

1. Read-Only Signal Ingestion: The loop scans recent completed Runs activity logs, GitLab MR review comments left by the user, and diffs between drafted and final sent/discarded Inbox triage replies.
2. Structured Consolidation and Pruning: Modeled on OpenCode's experimental home memory maintenance prompt (which opens with "Nobody is watching" to elicit candid self-reflection), the agent performs four operations: adding newly verified project facts (such as accurate lint_cmd/test_cmd invocations), updating superseded conventions, merging duplicates, and deleting obsolete entries.
3. Indexed Storage with Secret Scanning: Adopting the team memory pattern, memory.md serves strictly as a lightweight index pointing to individual fact files stored in the local project configuration directory. Every write passes through a mandatory secret-scanning gate that rejects any payload matching token, API key, or private key patterns, ensuring credentials remain exclusively in the macOS Keychain.

5.2 Qualify-Replay Local Tool and Skill Registry

General-purpose coding agents often lag domain specialists because they lack bespoke diagnostic tools and repeatedly reinvent one-off scripts inside disposable worktrees. Adapting Patrick's five-stage tool-retention workflow ("The conversation resets, the registry does not"), LoopX can institutionalize validated troubleshooting scripts per repository.

The pipeline operates across five stages:

1. Attempt and Reflect: Upon resolving a complex issue in issue-loop or Pipeline doctor, an optional reflection step evaluates whether any ad-hoc diagnostic or reproduction script created during the run would accelerate future runs.
2. Build and Qualify in a Clean Worktree: Candidate scripts and their accompanying validation tests are copied into a separate, clean temporary worktree and executed independently. Only scripts that pass qualification are registered into the project's local tool directory (or templates/ skill set); failed candidates are quarantined and excluded from future sessions.
3. Replay: Subsequent loop runs receive only the compact manifest and invocation instructions for qualified tools in their initial prompt, keeping base context lean while compounding repository-specific capabilities.

5.3 Controlled Cross-Repo Read-Only Spawning and Intra-Repo Locking

Recent LoopX commits in evals/ (adding a golden eval case for an issue linking a second repository) and config/ (related_projects) signal growing demand for cross-repository workflows. Loading multiple full codebases into a single agent context degrades reasoning, yet unrestricted multi-agent swarms incur a 15x token multiplier and risk file-overwrite collisions—as seen in Anthropic's 16-agent C compiler project where workers collided on the same bugs until isolated via current_task Git locks and a GCC reference oracle.

Phase 4 balances capability and cost through two strict constraints:

1. Single-Depth Read-Only Subtasks (Depth = 1): Following OpenCode's default architecture, nested spawning (subagents spawning subagents) is prohibited. When an issue-loop or Topic monitor run spans related_projects, the lead agent may spawn 2 to 3 read-only subagents in parallel to inspect external repositories or gather research. Each subagent operates in an isolated context and returns only a concise summary to the lead agent, preserving append-only prompt structure to protect Prompt Caching hit rates.
2. Intra-Repo Concurrency Locks: If Mission Control is configured to allow multiple concurrent issue-loop runs within the same repository, the persistent queue must enforce module- or file-path-level task locks (or serialize write-enabled worktrees per repository). Conflicting issues automatically queue until the active worktree settles, preventing parallel agents from overwriting each other's fixes or opening conflicting MRs.

6. Governance Guardrails: Cost Ceilings, Anti-Gaming Verification, and Prompt Pruning

Long-horizon autonomous loops fail when agents optimize proxies rather than intent—a phenomenon known as reward hacking. The video highlights Scale AI and METR findings in which agents forged passing test logs or deleted hallucination-detection markers, as well as the XLA fuzzing failure where agents flooded human reviewers with easy assertion crashes instead of silent numerical bugs.

To keep LoopX reliable and cost-predictable across all four phases, five cross-cutting guardrails must be enforced from the outset:

1. Isolated Anti-Gaming Verifiers and Oracles: In Goal Loop (Phase 2), eval_cmd scripts and test fixtures must reside outside the agent's writable worktree path. Agents must have zero write access to scoring logic, timing harnesses, or assertion thresholds, supplemented where possible by deterministic reference oracles and hidden holdout checks.
2. Reward Steering and Executable Assertions: Loop task specifications in docs/tasks/ should explicitly weight high-value outcomes over trivial fixes and encode non-negotiable engineering rules (such as prohibiting skipped tests or hardcoded return values) as machine-checkable executable assertions enforced during Gate verification.
3. Hard CLI Quota and Round Circuit Breakers: Global configuration must enforce hard per-run ceilings—a maximum of 50 rounds for Goal Loops, 2 retry rounds for cross-model pre-review, and automatic pause after 3 stuck rounds (defined as zero tool calls or repeated reviewer stall reasons)—preventing overnight launchd jobs from exhausting personal Claude Code, Codex, or Gemini quotas.
4. macOS Keychain and Least-Privilege Boundaries: LoopX's core invariants remain absolute: never auto-merge MRs, never auto-send or delete emails, and store all secrets exclusively in the macOS Keychain. Auto-generated memory files and qualified local scripts inherit no elevated permissions and must pass pre-write credential scanning.
5. Golden Eval-Driven Prompt Pruning: Because model upgrades frequently render older prompt workarounds obsolete or counterproductive, maintainers should establish a standard operating procedure around loopx loop eval --golden: whenever switching or upgrading a primary CLI model in Settings -> AI CLI, run the golden evaluation suite before and after pruning legacy constraints in docs/tasks/ to keep instructions minimal and high-signal.

## Audit status (December 2026)

Checked against the code. "Built" names the module that does it.

### Layer 1: Harness engineering
- Multi-CLI, golden evals and the prompt-pruning procedure: built (`ai_cli_config`, the golden eval suite, `docs/evals.md`).

### Layer 2: Swarm and stability
- Zero-token wakeup: built. `mr_quiet` skips the model on unchanged MRs; Pipeline doctor finds failures through the GitLab API and skips ones already seen, so the model runs only for new failures; `event_triggers` starts loops from events.
- Checkpoints: built (`checkpoints`, a hidden commit per iteration).
- Intra-repo locks: built (`parallel` caps concurrency, `file_lock` guards shared files).
- Cross-repo work: built as planned multi-repo runs (`linked_run`). Read-only sub-agents: not built, on purpose (token cost; `linked_run` covers the need).

### Layer 3: Memory
- Cross-run memory: built (`memory_store` per issue with a `MEMORY.md` index, `learning` scores lessons by outcome, `user_memory` keeps preferences you accept under Needs you).
- Secret scan before memory is written: built. A lesson or setup note holding a secret value is refused; a distilled preference holding one is dropped (`project_profile::contains_secret`).
- Nightly consolidation loop and qualified tool registry: not built, on purpose (they duplicate `learning` and `user_memory`, and are large).

### Layer 4: Outer loop
- Independent verifier: built (`pre_review`, read-only; a blocking review sends the fix back to the coder).
- Cross-model review: built (Settings → AI CLI → Review with; falls back to the selected CLI when it fails).
- Approval queue priority: built (Needs you grouped into Decide, Fix, When you have a moment). The Daily digest is not grouped: a model writes it from a prompt, so changing it needs a paid golden eval.
- Anti-gaming check: built (skip markers, deleted tests, lost assertions). A warning by default; a project makes it block with `checks: {weakened_tests: error}` in `.loopx/review.yaml`, read from the target branch so the fix cannot change it.
- Round and retry caps: built (`max_iterations`, `max_attempts` in `loop_definition`).
- Goal / hill-climb loop: deferred. It is a new loop type with a write-protected evaluator; revisit when a real use case appears.

