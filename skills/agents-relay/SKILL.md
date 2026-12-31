---
name: agents-relay
description: Use Agents Relay for durable multi-step or multi-agent work that needs Jobs and Tasks, planning, dependencies, independent review, failure recovery, human escalation, or progress across sessions. Also use it for content production with real approval/handoff boundaries. Use direct tools instead for one-shot work without durable coordination.
---

# Agents Relay

Relay owns durable Jobs and Tasks; do one-shot work directly. On Neo Master, use the deployed **native Rust** commands `agents-relay` and `agents-relayd`. Build from `rust/Cargo.toml`; the live PM2 daemon and CLI must use the same Rust revision. There is no Node/npm Relay backend or `dist/cli.js`. For fresh macOS installs, `bin/services.mjs setup` provisions the signed-version pinned native Relay CLI and daemon from the independent GitHub release into the user's local bin directory with SHA-256 verification, before registering the Skill-owned PM2 service. On a new user store, it initializes the canonical empty unified SQLite using the native Relay-owned schema (`agents-relayd --init-live-store`); this operation refuses existing databases and legacy job state. No Homebrew, compiler, or Neo source checkout is required.

## Capability tree

- Create/inspect: Job ID, SQLite state, and immutable `job.projectRoot` (canonical independent Git root); `repository` is its basename, never `owner/repo`.
- Execute: normal Planner or plan-free Coordinator DAG; use the native CLI deployed with the daemon.
- Review/merge: local Git head and normal Job gate; `COMPLETED` requires no network or PR.
- Deliver: optional verified non-force origin/main push after completion; never changes Job state.
- Daemon: no Workspace scan and no `--workspace` requirement. Restart PM2 intentionally after installing a verified Rust binary; never rely on npm package publications.

## Codex Thread-aware routing and recovery

Every Codex Task persists its `threadId` from verified Codex JSONL
`thread.started` to SQLite, fenced by the exact current `executionId`. A
new execution of the **same Task** resumes that ID with turn-scoped
Profile, Model, Provider and reasoning instead of creating a new thread.
The live Codex adapter requires a configured native executable and a validated canonical Job Git root; no separate repository allowlist or environment setting is needed. The Model Router offers exactly one configured Model per Profile (including
the implicit `default` Profile) and ranks eligible Profiles according to the
configured routing policy and health. Confirmed quota/429 failures can exclude the failed Profile and reschedule the
same Task through the Graph in a new owned process generation. Completed tool
effects are preserved only when the terminal JSONL failure has a verified
persisted Thread ID and no outstanding tool action. Resume that thread with
the new execution identity and instructions not to repeat completed actions.
A confirmed pre-tool incompatible-history rejection on resume excludes that
route as well. Never silently start a fresh thread, replay an uncertain
action, or exceed the attempt budget. If no eligible Profile remains, fail closed.

All Codex model roles share structured provider failure recovery: at most two
safe route switches per durable Task/Plan, independent of logical attempts.
Troubleshooter is a **one-logical-attempt specialist** (`maxAttempts=1`).
A proven provider rejection may continue the same Task via a new fenced
generation; semantic failure is never retried/reopened and must escalate.

## Native Codex Worker execution permissions

**Every** trusted local Codex subprocess launched by Relay uses the shared
`--dangerously-bypass-approvals-and-sandbox` permission profile: Planner,
Implementation, Troubleshooter, other Model Workers, standalone Outcome Reviewers,
and Codex thread Continuations. No Codex sandbox and no interactive shell approval
prompts. This allows Xcode,
SwiftPM, and other developer tools to access system/user cache paths outside the
repository. This is an operator-authorized, high-trust execution mode; only
allowlisted native Codex executables and authorized Task contexts may be run.
It does not bypass Relay's durable process ownership, Task/Graph completion,
independent Final Review, or external/public/paid-action authorization rules.
This setting applies to all Codex subprocess launch paths. Claude Workers use
Claude Code `auto` permission mode instead. Browser Workers, non-Codex tools, and external provider policies remain independent.

## Source Worker completion

DAG child Tasks (`dagNode` set) **must not publish `task.completed` directly**. After writing the declared structured result file (`status: COMPLETED`, `output: {}`, `artifacts: []` or declared object), call `agents-relay task complete --repo --id --task-id --execution-id [--summary]` WITHOUT `--commit-sha`. Relay validates the result, string artifact paths, and declared project stage before atomically completing the Graph Task and publishing the terminal event. An invalid result returns an error without failing the Task; repair it in the same Worker execution and retry. The native Script Adapter invokes this same DAG pre-completion validator before its internal terminal event.

New source Tasks (`gitDeliveryRequired: true`) must commit with `Relay-Task: ID` and `Relay-Execution: EXECUTION_ID` trailers, then run the matching `agents-relay task complete` CLI with `--repo --id --task-id --execution-id --commit-sha --summary`. Relay verifies clean Git HEAD and execution before emitting completion. **Never directly emit `task.completed`**. Non-DAG file, Reviewer, Troubleshooter and legacy Tasks retain normal events.

## Job Execution Lifecycle (JEL)

**JEL:** Create → [Plan] → Execute → Final Review → local Merge → Completed. An immutable-head Final Review `approved` receipt from the *matching successful Final Reviewer Task* is authoritative completion evidence even when a preceding infrastructure-only Plan round FAILED; this never rewrites that Plan. For reviewed older Jobs missing `localMerge` despite `autoMerge=true`, the Rust daemon may stage a merge receipt only from the **currently checked-out non-main Git branch whose tip matches the exact approved head SHA** and whose existing target ref is `refs/heads/main`; SQLite CAS, Job Graph, and real local Git merge remain mandatory. Stale, detached or changed branches fail closed. Missing merge metadata is not proof that `COMPLETED` can be asserted. Plan-free Coordinator uses the same lifecycle. PASS merges. CHANGES_REQUIRED first verifies each finding's original Implementation owner; a fully attributed review directly creates Graph-owned Targeted Revision Task(s), reusing the original Codex Thread without mutating its succeeded evidence. Ambiguous/new findings go to the existing Planner for minimal new work, not a redundant whole-Job plan. Every subsequent Final Review gets a new SHA-bound verdict and may continue from a prior successful Final Reviewer Task thread only when its recorded execution provenance and Codex route remain valid. No post-success Plan. Planner/Workers use **ponytail** (YAGNI, reuse, minimal Tasks) without bypassing safety gates.

## 1. Choose and start a Job

Use Relay for durable multi-Task work with explicit objectives and acceptance criteria.

For **new requirements-driven Jobs**, apply the `speckit-specify` and `speckit-clarify` requirements/clarification contracts, then invoke `agents-relay review run --agents job-acceptance-reviewer --project-path DIR --prompt "Preflight-review ABSOLUTE/spec.md against the original request included in it; check objective completeness and testability"` against the **same** specification/Objective file **before** `job create`. `job-acceptance-reviewer` is the Relay built-in that inherits `reviewer.agent.md` (Final Reviewer), not a separately copied professional; the implicit generic Outcome Reviewer also runs. No `job-preflight.md` is needed. Only `PASS` authorizes creation; revise `CHANGE_REQUIRED`, stop on `BLOCKED`/review failure. A conversation-only design is not authorization. The creator explicitly declares completion using **`--preflight=true`** (only accepted spelling); missing, false, or any other value fails with `ERROR [JOB_PREFLIGHT_REQUIRED]` and exit 2 before creating a Job. This is a non-persisted responsibility assertion, not review evidence. No `job.preflight`, Preflight Task, Receipt, or new JEL state. Declared Project DAG Runs are exempt from requirements authoring/review; call `neo project run` directly. Its validated runner supplies the internal flag automatically. Full Spec Kit file-producing workflows require an authorized `.specify/` checkout; see `contracts/task-job-contract.md` and `contracts/orchestrator-workflows.md`.

Consult CLI help; examples:

```sh
agents-relay --help
agents-relay job create --repo LOCAL_ROOT_NAME --project-root /absolute/path/to/git-root --title "Objective" --objective-file job.md --preflight=true --initial-plan
agents-relay job show --id JOB_ID
agents-relay task list --repo LOCAL_ROOT_NAME --id JOB_ID
```

`job.repository` is the local Git root directory name and `job.projectRoot` is its immutable canonical path. Every Neo Project (`vlog`, `toyalive-3d`, etc.) has an independent Git root; no `job.projectPath` field exists. Remote owner/repository metadata is not part of Job identity. Use returned Job IDs. Omit `--initial-plan` for DRAFT-only or Coordinator Graph work. Local Git is the source of truth for review and merge; GitHub authentication and PRs are not part of Job execution.

At initial `plan apply`, a Job with Final Review enabled and exactly one new
source Implementation Task (no other work) delegates the review to that Task
by setting `reviewEnabled: false` and Task `reviewers: [job-acceptance-reviewer]`.
Normal no-review Planner/merge rules apply; later planned additional work
restores the original Job review policy. Explicit Job review edits take precedence.
Agent defaults and Task overrides are defined in `contracts/agent-contract.md`;
`review run --only-agents NAME,NAME` runs exactly those reviewers, while
`--agents` retains its existing generic-plus-specialists semantics.

New Job repositories must be discoverable independent Git roots under the configured Workspace root (default `~/Workspace/`), outside hidden directories such as `.worktrees/`. For isolated replay, clone there; if creation reports “repository is not authorized,” check discovery first, not a Codex allowlist.

Read `contracts/task-job-contract.md` before authoring or changing Jobs or Tasks and `contracts/orchestrator-workflows.md` when handling initial planning, P0/self Jobs, or merge/delivery boundaries. For content work, load the active Neo Project rules, its Agent Graph if present, and the relevant stage contracts—not a presumed universal production sequence.

## Agent frontmatter schema and Context selection

The [Agent Definition Contract](contracts/agent-contract.md) is the
**single canonical schema** for Relay and Neo Project Agent Markdown.
Read it when defining `extends`, startup and conditional mandatory
Contracts, on-demand `contracts`, directory `contexts`, or
`required_skills`. Do not duplicate this schema in project Skills.

A Job Task automatically receives the Contract declarations from
`worker.agent.md`, **without changing the Agent's own extends chain**.
Explicit `extends: worker` is still ordinary Agent inheritance.
Implementation and Planner declare
`contexts: [AGENTS.md]`, which loads the matching project-root
AGENTS.md when their effective Agent inherits that declaration.
Ordinary Workers and Neo Project DAG Stage Agents do not load that
project file automatically. `contexts` uses plain paths relative to
the active project's Git root, with **no** scope prefix.

Mandatory Contracts enter trusted System/Developer instructions.
`required_skills` contains **names only**; the Agent resolves them
using the native Harness Skills List (`neo skill list` in Codex)
and reads SKILL.md when needed. Relay does not inject Skill file
contents or validate document contents using SHA.

## 2. Plan and execute

`job create --initial-plan` starts Planner; `plan` advances an existing DRAFT Job. Direct `task create` is for orchestrator-authored Tasks. Describe outcomes/dependencies, not shell commands. Public outputs: `--output local-git` or `--output file --output-path PATH`; historical SQLite `task_pr` means local Git work. Include `storySize`; Agent `skills`, `model`, and `reasoning` are advisory. Optional Job `--prefer-adapter`, `--prefer-provider`, `--prefer-model`, `--prefer-profile`, `--prefer-reasoning` are **durable soft hints** for eligible, unpinned normal Task routes; use `job update --clear-routing-preferences` to reset. Task `--adapter/--provider/--model` edits are exact, and `task update --clear-routing` removes a selected route. See `contracts/agent-contract.md` and `contracts/task-job-contract.md`.

An execution Prompt pins the native CLI path, Role, contracts, Task/Plan ID and execution ID. Use the **exact matching Rust CLI path** from the execution Prompt; do not substitute a different executable revision. Use the generated Execution Bootstrap commands directly for routine lifecycle operations; consult this Skill for additional operations. Before acting, load execution-bound context:

```sh
# Use the pinned native CLI path from the Prompt when one is provided.
agents-relay task context --id JOB --task-id TASK --execution-id EXECUTION
agents-relay plan context --id JOB --plan-id PLAN --execution-id EXECUTION
```

Task/Planner context rejects stale identities. Planner submits via `apply_cli`; only `PLAN_APPLIED:<plan-id>:<execution-id>` proves application. Delegated Tasks remain durable.

### Plan-free Coordinator / DAG execution

`agentGraph` is a dependency DAG: one durable Coordinator Task plus one durable Agent Task per ready node. Coordinator owns the Graph without a Worker lease. Script/Model Tasks share retry, review and terminal semantics; terminal events immediately release successors, respecting capacity and dependencies.

Coordinator DAGs are **Neo Project Run-only**. Do not create Coordinator
Jobs directly for ordinary Relay work, even when an Implementation Job has a
single Agent. Run `neo project run` for a declared Project `graph.mmd` or
`project.run.json` named `.mmd` Graph; that caller supplies the validated
`--project-run-manifest` and private Run-local input/output. Relay retains
Coordinator support for previously created Jobs. Ordinary Jobs use one direct
Implementation Task (or normal dependencies), optional Planner and independent
Final Review.

For Project runs, creation atomically persists a DRAFT Job and numeric Coordinator Task ID; reuse returned `taskId` for activation and caller Run bindings. DAG identity is `parentTaskId`/`nodeId`/`graphHash`. Normal activation queues; `--foreground` runs immediately and prints events, retaining durable state on interruption. `neo project run` binds and resumes the same Job. Reject legacy shortcut flags/modes. Final Review (`--review`/`--no-review`) and local merge (`--auto-merge`/`--no-auto-merge`) remain independent Job policies.

**Agent Coordinator.** A Run picks it with `neo project run --coordinator
agent` (`job create --coordinator-engine agent`); Projects never declare it.
Relay stores the one-node Graph `run[agent:dag-coordinator]` and names the
chosen DAG in the Task input. That built-in Agent walks that DAG itself, one node at a time, doing each Agent's work from its Shortcut,
else its `## Flow` chart, else its text, and records progress only through
`agents-relay dag status|mark` in `<run>/coordinator-progress.json`; a rerun
with the same Run resumes the node left running. `agents-relay dag shortcut`
runs an Agent's Shortcut through the trusted Script runner. The dashboard draws
the Job chart from that progress file. The code Coordinator above stays the
default for stable Projects.

For an opted-in private Project Run, Neo alone may request a node rerun through
the native internal caller `agents-relay project rerun --id JOB --repo REPO
--from NODE --request-id ID [--input TEXT] [--dry-run]`. Opt in with
`project.run.json` `rerunEnabled: true`; the request appends a Revision Task to
the same Job and canonical Run, under the original Coordinator and DAG. The
request ID is bound to the exact repo/job/node/input payload. This operation
requires a settled completed run with review and merge/publication policy
disabled. Workers inspect current Run files and Git changes; historical artifact
fingerprints are not rerun eligibility gates. Do not use it as a general Job reopen or Task revision command.

## 3. Verify, review, and recover

Inspect Tasks with the version-matched native Rust CLI. Final Review: `agents-relay review job --repo LOCAL_ROOT_NAME --id JOB_ID`. Reviewer routing follows normal Router/Graph behavior and verified Task execution provenance. Agent review: `agents-relay review run --prompt-file PATH --project-path DIR` (standalone context only; never `job.projectPath`).

Process exit or Preview receipt is not completion. Emit `task.started`, optional `task.progress`, and one correlated `task.completed` or `task.failed` through `events-bus`; never `task.blocked`. Verified reviewer findings use `task.completed` with `data.verdict: changes-required`, `data.head_sha` and actionable findings; unverifiable reviews fail. See `contracts/event-contract.md` and `contracts/worker-self-review.md`.

**Diagnose before retrying** failed Tasks; inspect events and `contracts/task-recovery-flows.md` (external prerequisites: `contracts/blocker-job-recovery.md`). Use the version-matched native Rust CLI for `task recover --task-id ORIGINAL --recovery-task-id TROUBLESHOOTER` or verified human-only `task escalate`; a stale receipt is not resolution. For operator retry or agent recovery, optionally pass `--input TEXT` or `--input-file PATH|-` to supply continuation instructions for the next execution without editing the original Task input.

## 4. Configured escalation and host-owned Interactive Review

`agents-relay escalation` requires configured `AGENTS_RELAY_ESCALATION_COMMAND`; missing/broken configuration is a technical failure. `task escalate` instead escalates a Task. The live daemon delivers durable pending escalation notifications using exactly one operator-configured `AGENTS_RELAY_ESCALATION_NOTIFY_URL` or `AGENTS_RELAY_ESCALATION_NOTIFY_COMMAND` (absolute executable/JSON argv, receives a private `--request-file`). It requires a positive provider receipt, never mere process success; isolated stores do not inherit live transports.

For host-owned Review use `agents-relay review interactive --path ABS --id JOB --task-id TASK --execution-id EXEC`. Neo `review.preview` or Markcut owns Preview; receipt is not approval. Approve or Request Changes resumes the same Task; each execution owns at most one Review. Durable feedback is not a Git commit.

## 5. Manage services when needed

For service operations load `daemon-service-manage`. Use `node <skill-dir>/bin/services.mjs setup|status|doctor`. Never restart Relay for ordinary Job commands or create legacy PM2 names.
