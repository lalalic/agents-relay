# Agents Relay Task / Job Contract

Use the `agents-relay` Skill for the version-matched Job/Task/Review CLI; requirements authoring and clarification use `speckit-specify` Skill and `speckit-clarify` Skill. Use the `events-bus` Skill for Worker-owned event publication. Schema and Graph invariants below remain authoritative.

This contract is the shared protocol for every component that creates, schedules, reviews, or executes Agents Relay jobs and tasks.

Job `interactiveReviewEnabled` is an optional boolean (default false), independent of `reviewEnabled` (Final Review). Create with `--interactive-review` or `--no-interactive-review`; only DRAFT Jobs may change this policy. Effective Agent capability is bound to the Task execution by Relay. Existing bound review decisions retain their lifecycle.

## Job and Task authoring format

Job objectives and Task inputs are **Markdown** and are durable execution context, not short labels. Use Mermaid where a diagram materially explains a workflow, state model, architecture, dependency graph, relationship, or other visual structure. **Mermaid-first applies to that explanation/section, not to the entire Job objective or Task input.** Put the diagram before the prose that explains that visual model, but keep normal document structure: start with the goal/context when that is what the reader needs first. Do not force a Mermaid block at the top of every objective/input, and do not add decorative or redundant diagrams when Markdown is clearer.

Create, update, and read Job objectives and Task inputs only through the version-matched Relay CLI. Do not parse or edit PR bodies, comments, hidden markers, or private files to obtain or alter Relay state.

Every Job has one immutable local repository identity: `repository` is the canonical Git root directory name and `projectRoot` is the validated absolute canonical Git root. Each Neo Project must have its own Git repository; there is no `job.projectPath` subdirectory. A Git remote is not part of Job identity: optional post-completion delivery inspects the existing local `origin` and verified `origin/main` without CLI GitHub/PR options. Never use a GitHub owner/repository string or a `local/...` alias as `repository`, and never infer project ownership from `graphStartContext.projectRoot`. Jobs for separate Git worktrees must bind to the canonical root, not a worktree. Local Git remains authoritative for final review and merge.

For long-form content, use files instead of shell-quoted arguments:

- Job create/update: `--objective-file PATH` (or `--objective-file -` for stdin) is preferred. `--objective` is for short/simple content only. They are mutually exclusive.
- Task create/update: `--input-file PATH` (or `--input-file -` for stdin) is preferred. `--input` is for short/simple content only. They are mutually exclusive.

When creating a new Job from an active discussion, the orchestrator must consolidate **all context needed to finish the Job without the originating thread** into the Job objective before creation. Include, as applicable: goal, relevant background, decisions already made, requirements, constraints, lifecycle/workflow semantics, non-goals, implementation boundaries, acceptance criteria, delivery/review instructions, and any important known issues. Do not create a Job whose objective is only a one-line summary when the discussion contains material implementation context.

Use `job create` with standalone objective Markdown. Existing PRs are not imported as Jobs. Use Relay CLI for subsequent Job reads and updates; do not infer Job state or objective from GitHub.

## Agent-created Job quality gate

- Job creation requires explicit user authority and a standalone, complete, testable objective preserving original requirements and settled decisions. A design discussion alone does not authorize creating a Job.
- For requirements-driven Jobs, the creator is accountable for requirements quality through the `speckit-specify` Skill and `speckit-clarify` Skill, and for independent pre-creation `PASS` from the `agents-relay` Skill's built-in `job-acceptance-reviewer`. Missing or failed review is never PASS.
- The reviewed Markdown must be the same Objective/specification provided at Job creation, including the original user request, constraints and acceptance criteria. No parallel preflight artifact, Job state or Reviewer Task is authorized.
- Creation requires the exact non-persisted `--preflight=true` (`options.preflight: true` via JSON Control). Missing, false or malformed assertion rejects the Job with `JOB_PREFLIGHT_REQUIRED` and no mutation; the assertion is creator responsibility, not cryptographic review evidence.
- Declared Project DAG Runs use the `neo-project` Skill's validated runner and Graph/input contract instead of a new requirements review. The runner supplies the creation assertion internally.
- The authoring review does not replace Planner quality, Worker self-review or SHA-bound Final Review. Material changes to the accepted objective require renewed quality review.

The **procedural** authoring, reviewer invocation and disposition of verdicts live in [Orchestrator Workflows](orchestrator-workflows.md#job-creation-quality-gate), under the `agents-relay` Skill. This Contract owns the invariants, not the steps.

## Job-level advisory route preferences

A Job can carry optional, durable `routingPreferences` (`adapter`, `provider`, `model`, `profile`, `reasoning`), managed by `job create|update --prefer-*` and `job update --clear-routing-preferences`. Model/profile preferences are **soft exact-identifier hints**, not a Task route; `reasoning` sets the selected route's execution effort unless an exact Task constraint overrides it. Preferences do not enable models or remove availability/authorization gates. Their routing instructions take precedence over conflicting global Router guidance, while the Decision Engine selects among eligible routes. They influence only future unpinned normal Task selection; Final Review uses independent reviewer routing. `task update --adapter/--provider/--model/--profile/--reasoning` is an exact routing edit (and `--clear-routing` removes it), not an advisory hint. Do not silently convert Agent or Job preferences into Task hard constraints.

## Agent definitions and advisory frontmatter

Agent frontmatter `skills` and `model` are optional **hints**, not Task requirements. `reasoning` sets execution effort after selection when no Task or Job reasoning overrides it. See the canonical [Agent Definition Contract](agent-contract.md) for syntax, inheritance, the separate Worker/Router prompt consumers, and the unchanged hard-gate/Skill resolution semantics. Task producers must not turn those hints into durable Task routing constraints or required Skills.

## Task producers

Every persisted Task ID is a store-global, monotonically allocated positive
decimal string. Producers must use Relay's canonical allocator; a caller may
provide a durable idempotency key but never an ID. Business identity belongs
in structured fields and idempotency keys, not in Task IDs. Do not derive
identity from ID prefixes or retain string-ID compatibility paths.

Any task producer — orchestrator, planner, or nested task-producing agent — must follow this contract.
Task producers choose semantic task properties such as objective, dependencies, worker requirements, priority, and `storySize`. They do not normally choose an adapter, provider/model, or raw timeout milliseconds.

Before Task decomposition, distinguish tests achievable before publishing from live-only acceptance requiring the newly deployed runtime. The latter must be handed off for post-publish orchestrator or manual verification with an explicit `NOT_RUN`/`PENDING_POST_PUBLISH` status; do not create release-blocking Tasks for an unavailable future environment. Do not defer mandatory pre-publish security, compliance, or human approval gates. The authoritative policy and follow-up contract are in `agents/planner.agent.md` and `contracts/orchestrator-workflows.md`.

`Task.timeoutMs` is the inactivity window. Only an accepted `task.started` or newer `task.progress` event for the exact current execution resets it; duplicate, stale, and out-of-order progress does not.

### Planner role-first Task granularity

New Plan rounds assign at most one newly authored Task per effective Agent role. Group design, coding, Graph changes, CLI, testing, self-review, and internal phases in the same implementation worker Task instead of decomposing by technical subsystem. A missing/blank `agentName` is normalized to `implementation` for duplicate checks. PLAN_APPLY_VALIDATION_FAILED rejects duplicate effective roles atomically, with corrective detail. Distinct Agents may own truly independent work, and a later Plan round can reuse the same role for genuine revision/recovery. The automatic SHA-bound Final Review gate creates `job-acceptance-reviewer` itself; Planner does not emit that agent as an ordinary Task. Legacy review agents and historical Plans are read compatibly.

### Architect design handoff

When the Planner selects an Agency Architect, follow [Job-native Architect Design Handoff](architect-design-handoff.md). The Architect puts its **complete self-reviewed Markdown design** in the durable Task Result; the Planner verifies it and appends the accepted `## Architecture Design` to `Job.objective` via the existing version-matched `job update --objective-file` CLI, preserving original goal/acceptance sections and checking the read-back. Do not require a repository design file or depend on truncated `plan context` summaries. A downstream Job must explicitly import the relevant design from the upstream Job objective before its own preflight. Keep execution state in the canonical Relay store.

### Planning graph and semantic Task tree

The planning graph expresses execution flow. The Task tree expresses semantic ownership. `dependencies` answer which durable outcomes must succeed before a Task can run; `parentTaskId` answers which durable artifact or milestone owns the Task. These are independent relationships.

Each dependency edge may also declare `dependencyValidity`: `order-only` (the default), `revalidate` (check downstream evidence against the latest successful upstream result), or `rerun` (produce downstream verification again). Set this policy explicitly when later upstream revisions can change the validity of downstream evidence. It is execution evidence policy; it does not change Task ownership or normal DAG ordering.

A later Planner round must inspect the existing semantic tree and attach review, revision, re-review, validation rerun, release correction, or recovery work to the existing artifact subtree. Independent milestones remain roots. `plan-N` records are provenance/history and must never be semantic parents. Existing terminal Tasks remain immutable historical evidence and may continue to own later work.

### Declarative Agent DAG and Coordinator ownership

An executable `agentGraph` is reserved for a declared **Neo Project Run**
(`neo project run`), using its Project-owned `graph.mmd` or named `.mmd` Graph.
Only this caller may create a Coordinator Job with the validated
`--project-run-manifest` and private Run-local input/output; arbitrary Relay
`job create`, `task create --agent-graph-file`, and ordinary Planner `next_tasks` must not create DAGs. Plan Apply rejects executable `agentGraph` before materialization; use `agentName` and ordinary Task dependencies. Mermaid in the Plan assessment is explanatory only.
Neo Project creates its Job and Coordinator Task atomically and activates it with
`job run --id JOB --task-id NUMERIC_TASK_ID` using the Task ID returned by Job
creation. Ordinary Jobs should use a direct Implementation Task (or normal
Task dependencies) and independent Final Review without a Coordinator.

The Coordinator stays durable and does not consume a Worker lease. Each graph
node materializes as an independently durable Agent Task, with its own
`parentTaskId`, dependency edges, execution identity, standard retry and
human review. Its Script or Model executor follows the same Task lifecycle.
On accepted terminal completion the local Job Reconciler immediately
considers newly ready dependent nodes, launching independent branches in
parallel when global capacity permits. `QUEUED` is a persisted recovery and
capacity boundary, not a reason to wait for the next global scan.

The sole terminal Job reopen transition is the Graph-owned `project.rerun`
edge for a declared private Project Run with `rerunEnabled: true`. Its trusted
Neo caller atomically appends one node Revision Task to the same Job, Run,
Coordinator and DAG. The existing dependency-revision graph handles opted-in
Project DAG downstream revalidation; original Tasks, Coordinator receipt and
historical result receipts are retained. Read current Run artifacts and structured
predecessor results without comparing them to historical content fingerprints;
normal validation of the new Task result still applies. This is not a general Job rerun or
Task revise interface. Review, merge and publication authorization are never
inherited.

`Request Changes` on an Agent's human Preview requeues the **same Agent Task**
with feedback, not a fresh revision Task. The Task's new execution can use a
Model executor for edits and return to Script for validation. A Task cannot
claim success from a preview-delivery acknowledgement or a process exit.
The normal Job Final Review and Git Merge are unchanged by Coordinator
creation. Coordinator Project Runs are plan-free: manual and newly reconciled
Planner rounds are rejected by the Planner Graph. A historical terminal Plan
does not override a successful Coordinator DAG; an active Plan still fences
Job completion.

### Agent-owned reviewers

Optional Task `reviewers` is an array of independent reviewer Agent names.
Absent inherits the effective Agent default; an empty array clears it.
Use `--reviewers NAME,NAME` or `--reviewers []` on Task create/update.
The Relay Agent Definition Contract owns the selection and Model Worker
review procedure. It does not change the Task lifecycle or Job merge gate.

### Task input vs result

A Task input records **what is known and what has already been decided before execution**. A Task result records **what execution discovered and what was actually done**.

After creation, keep `Task.input` stable as the objective and initial
evidence. Use the Relay CLI to read or append Task Comments and to request
resolution/escalation changes. Comments are history; the current
`Task.resolution` and `Task.escalation` are obtained through the CLI.

Task input should include, as applicable:

- goal and observed behavior;
- evidence and reproduction details;
- constraints and acceptance criteria;
- **known root cause** only when it is already confirmed by the user, a prior Task, or durable evidence;
- **hypothesis** when a suspected cause is not yet confirmed;
- **proposed solution** when there is a candidate approach that the executor may validate or change;
- **required solution** when the user or orchestrator has already decided the implementation approach. Executors must follow it unless they discover that it is infeasible, unsafe, or conflicts with higher-priority constraints, in which case they must report the deviation explicitly.

Do not require a producer to invent a root cause or solution that is not known yet.

Every executing Task worker must make both of these explicit in its durable Task result:

- **root cause** — for bug, incident, failure, diagnostic, or recovery work, state the confirmed cause; if it cannot be determined, say so and preserve the remaining uncertainty. For feature, refactor, research, review, or other work with no failure cause to diagnose, explicitly state that root cause is not applicable and why rather than omitting it.
- **implemented solution** — describe what was actually changed or done. For read-only research or review work, state the concrete findings, recommendation, or resolution produced by the Task rather than omitting the solution.

Task results should also include, as applicable:

- **deviations** from any proposed or required solution, with the reason;
- **validation** showing how the result was verified;
- relevant changed files, commits, artifacts, CLI receipts, or remaining issues.

This is a worker result-content contract, not a requirement for dedicated `rootCause` / `solution` schema fields. Workers may satisfy it in normal durable result prose unless a Job defines a stricter structured output contract.

Keep these concepts distinct: observation is not root cause; hypothesis is not root cause; requested approach is not implemented solution; implementation is not validation.

Reviewers apply the same publish-first evidence boundary: they must not call a post-publish live-only test PASS, but may approve pre-publish implementation when all mandatory pre-release gates pass and deferred scenarios have an explicit owner, evidence gap, risk and actionable handoff. Missing mandatory pre-publish evidence still blocks approval. No reviewer may authorize an unverified merge or treat an unevaluated provider receipt as success.

### Worker self-review before success

Every artifact-changing implementation worker follows the shared [worker self-review loop](worker-self-review.md), regardless of its selected agent name or runtime adapter. Complete the implement → self-review → fix → re-review cycle until the latest full review has no actionable findings. Include review rounds, fixes, validation evidence, and the clean-review result in the durable Task result. The worker's self-review never substitutes for an independent final Reviewer, human approval, or Relay's Graph-owned lifecycle gates.

### Job-defined Task tag

`Task.state` is reserved for Relay lifecycle only: `DRAFT`, `QUEUED`, `RUNNING`, `BLOCKED`, `SUCCEEDED`, `FAILED`, and `CANCELLED`. `BLOCKED` is exclusive to Tasks whose `agentName` is exactly `troubleshooter`; ordinary Tasks never enter `BLOCKED` or an `UNBLOCKED` lifecycle state. A Job may additionally define one optional `tag` contract for a Job-specific result or classification that should be visible on each Task without changing its lifecycle state.

The Job owns the meaning of the tag. Its Job-defined tag contract declares a human-readable `description` explaining when workers should set it, allowed values, and their display strings:

```json
{
  "tag": {
    "description": "L3 verification outcome. Set pass only after the required recovery checks pass; otherwise set fail.",
    "values": {
      "pass": "✅",
      "fail": "❌"
    }
  }
}
```

A worker does **not** edit Relay state or PR markers directly. When the Job defines a tag and the tag applies to the work just performed, the worker reports one allowed durable value in the canonical terminal event as `data.tag`:

```json
{
  "type": "task.completed",
  "data": {
    "tag": "pass",
    "exit_code": 0
  }
}
```

Relay validates `data.tag` against `Job.tag.values`. Check the accepted tag and Task state through the Relay CLI; lifecycle status and Job-defined tag are independent:

```json
{
  "state": "SUCCEEDED",
  "tag": "pass"
}
```

The dashboard always keeps the normal lifecycle badge. When a valid Task tag is present, it additionally renders the display string from `Job.tag.values` after the lifecycle status. For the example above this appears as `SUCCEEDED ✅`.

A tag must describe something specific to the Job contract, not Relay lifecycle. Examples include a verified L3 result (`pass` / `fail`), publication result, validation classification, or another small Job-defined outcome. The Job description must tell the worker when to set the tag and what each allowed value means. Jobs without a `tag` declaration behave exactly as before.

For a validation Job, for example, the Job defines `pass -> ✅` and `fail -> ❌`; each L3 verification Task reports `data.tag` after the isolated replay and evidence checks, while Task lifecycle independently records the worker outcome.


### Task resolution classifications

`Task.resolutionClassification` is durable diagnostic metadata, separate from
`Task.state` and the recovery `Task.resolution` path. The `task classify` CLI action may classify a known FAILED
work Task as `superseded` or `invalid`; each record requires a different
durable target Task, evidence, and reason. Classification never changes the
FAILED lifecycle state, execution history, or result and never proves success.
Unknown outcomes, active executions, and Tasks with active recovery ownership
cannot be classified. Planners must preserve these fields in their assessment
and may treat classified history as covered when validating a fresh Plan.

### Optional Review Chair Tasks

Projects may use the shared `review-chair` agent as a normal Task or Agent
Graph node. The chair discovers specialist agent roles from the resolved
visible-agent catalog, records selection reasons, and creates sibling durable
specialist Tasks carrying the same immutable review target/version. Their
structured findings are synthesized into one attributed revision plan. A chair
may add a specialist when synthesis exposes a missing dimension. It never
chooses worker/model/provider, edits the artifact, or replaces the existing
SHA-bound final reviewer. For example, `video-director + market + style ->
review-chair -> unified revision plan` is a project pattern, not a hard-coded
Relay reviewer list.

Every Job is objective-driven. After a Task batch settles, Relay may create
further Plan rounds until the current Plan reports `objective_status: satisfied`.
A satisfied Plan alone is not Job completion: accepted implementation
evidence, immutable review when required, and verified delivery must still
be confirmed through the Relay CLI.

A newly created zero-task DRAFT Job waits for explicit initial planning (`plan` or `--initial-plan`) or direct work creation; this is only a start gate, not a distinct execution mode. Failed or blocked Tasks require durable Troubleshooter/owner recovery and never allow a fabricated completion. Duplicate events and daemon restarts must not create duplicate Plan rounds.


## Task evidence and head identity

For a **Job Final Review of committed source**, the existing immutable
`head_sha` identifies the code target. Do **not** apply that requirement to
**Agent Task interactive Preview**: `review.preview` uses the current
`jobId`/`taskId`/`executionId` and the durable Relay decision associated
with that Task. The task stops awaiting its human decision; a new revision
may be requested by resuming the same Task with feedback. No Git SHA,
content snapshot, additional revision Task or automatic Git commit is a
prerequisite. Git source/version history and the Task's human review event
history answer different questions. If an Agent chooses to commit a verified
artifact separately, use a meaningful descriptive Git message; do not use
review delivery itself to create commits or tags.

### Canonical Neo Project runs boundary

`runs/` is durable runtime evidence, not source code and not temporary checkout state. When a Task's declared file output is under `runs/`, that Task and every semantic descendant execute directly in the canonical resolved project directory. Agents Relay MUST NOT create or switch those Tasks into per-execution Git worktrees.

This is a strong execution boundary:

- tracked source/code work may use a managed local Git worktree;
- Neo Project runtime work under `runs/` uses the canonical project directory;
- continuations, reviews, QA, render, and publication Tasks beneath a `runs/` owner reuse that same canonical runtime directory;
- `runs/` remains ignored/private and must not be committed merely to move evidence between Tasks;
- a new Task/worktree must never make prior run evidence disappear.

For example, a `neo-build-log` episode whose output is `runs/2026-10-02/package.md` executes in the canonical `neo/neo-build-log` project directory, and its review/render/publish descendants see the same `runs/2026-10-02/` tree.

Task inputs must make evidence freshness and target identity explicit when those facts affect correctness. A Task may bind its own review, audit, or source evidence to an immutable SHA/version. That frozen target belongs to that Task; it must not be propagated mechanically into later dependent work. A downstream release, deploy, publication, or other Task must verify the current target/head at execution time using the Relay CLI and source evidence, unless the objective explicitly requires the earlier immutable target.

When success depends on the actual current UI, browser state, store listing, runtime state, or another externally observable surface, the Task contract must require fresh evidence from that real current surface. Reusing an existing screenshot, prepared asset, cached observation, or older evidence is valid only when the Job explicitly permits it.

This does not weaken immutable review semantics: final review and specialist review Tasks should continue to declare and inspect one exact immutable target/version.

When project context exposes a canonical design-principles or architecture
contract, Final Review must also verify the reviewed immutable target against
the principles that materially apply to the Job objective and changed area.
The reviewer should consume that project context rather than duplicating the
full architecture contract in the review Task. A second authority path or
stateful action is a blocking architecture finding when the project contract
forbids it.

## Dependency vs block and authoritative unblock

`dependencies` describe normal DAG ordering. An unmet dependency keeps ordinary work in `DRAFT`; dispatchable work is `QUEUED`. Dependency completion does not create an unblock lifecycle event or Planner unblock trigger; Relay releases dependent work when its prerequisites succeed. Worker, platform, semantic, and unknown-outcome failures are `FAILED`. Unknown worker outcome fails closed and never justifies rerouting. Only a Troubleshooter waiting for an authoritative human response may become `BLOCKED`.

A Troubleshooter is **one-shot**, and never retries, reopens, or executes a second time after a human response. When it cannot verify a real recovery, it must escalate through the durable authorized Relay CLI escalation workflow, with precise evidence. A human correction may authorize recovering the **original failed Task** through its own Graph and a new execution generation, but must not queue the Troubleshooter again. Prior `resolved` metadata and historical failure reports never authorize an attempt or prove success.

Do not create or infer an `UNBLOCKED` state for ordinary Tasks.

Read Plan rounds, current status, trigger/context, assessment and generated
Task IDs via the execution-bound `plan context` CLI command. PR comments are
not a source for Plan execution state.

A blocker Job owns reverse `unblocks` references. When it resolves, Relay releases matching dependency-waiting Tasks through their ordinary DRAFT/QUEUED path. It cannot unblock ordinary work or resume a Troubleshooter without the authoritative response flow.

Automatic Planner creation treats a currently BLOCKED Troubleshooter as a recovery gate. FAILED history alone does not authorize resolution or success; active DRAFT/QUEUED/RUNNING work still prevents a competing planning round.
