# Objective-driven Jobs

The immutable canonical Git root identifies the Job. SQLite owns Job, Plan, Task, Review and execution state. See the [Task/Job Contract](../skills/agents-relay/contracts/task-job-contract.md) for schemas and lifecycle; the executable authority is `workflow/job-lifecycle.mmd`, `planner-orchestration.mmd`, `task-lifecycle.mmd` and `review-lifecycle.mmd`.

A reviewed objective precedes ordinary Job creation; optional Planner creates the minimal independently owned Tasks. A design Task is conditional on real architectural need; accepted design becomes part of the durable objective. Task dependencies govern execution order, while parentTaskId governs semantic ownership. Declared Neo Project runs alone use the validated Coordinator DAG path. Do not add Plan/Coordinator/review Tasks merely for ceremony.

At initial Plan apply, an explicitly review-enabled Job with exactly one new
source Implementation Task and no other work may delegate Final Review to the
Task: set `reviewEnabled: false` and `task.reviewers: [job-acceptance-reviewer]`
in the same transaction. The Task invokes ordinary Outcome Review; the
unchanged no-review Planner/merge lifecycle applies. A later Plan adding work
restores Job Final Review unless the user explicitly changed the policy.

Independent Final Review is bound to the immutable target.
For ordinary Relay Jobs the target remains `job.projectRoot` and no
`projectRun` metadata is required. Neo Project Run Jobs require an immutable
`projectRun.reviewTarget` and `projectRun.initialHeadSha` at Coordinator
creation when a local Run Git exists or Final Review is enabled. An
unversioned Project Run with Final Review disabled may persist a Project
Run marker with both fields absent and has no Run Git review. Relay verifies
an independent remote-free Run Git root beneath
the parent project's `runs/`, ensures its creation HEAD is an ancestor of
the current Run HEAD, runs the Final Reviewer against that Run Git root,
and refuses missing/unsafe/legacy bindings without falling back to the
parent project's HEAD. `job.projectRoot` remains the stable Job identity
and source of ordinary Work/Task context; it is not a Run artifact target. Attributed findings route to targeted revisions; ambiguous ownership uses focused replanning. Local Git completion does not depend on optional origin publication.

Implementation: `rust/src/relay_create.rs`, `job_actions.rs`, `planner.rs`, `planner_runtime.rs`, `task_actions.rs`, `dag_task_runtime.rs`, `reconciler_review.rs`, `local_git_merge.rs`. Validate source and current CLI help before assuming exact fields or behavior.

A targeted revision may advance the Job source HEAD before its execution-fenced Git delivery receipt is committed. The Review Graph defers stale invalidation for an exact, correlated current-round revision-owned tip until Task delivery/settlement; unrelated head changes still invalidate the review and stale children. No old verdict authorizes merge of a changed head.

A targeted changes-required round stays in recovery until its revision delivery settles; only a different verified source head permits the next Final Review. Failure or cancellation alone never authorizes another review of the same head.

### Job execution timestamps

The authoritative Graph transition from DRAFT to ACTIVE records
`executionStartedAt`; ACTIVE to COMPLETED or CANCELLED records
`executionEndedAt`. These fields persist in the same Job snapshot as the
state transition. Elapsed wall-clock includes pauses, planning, review and
merge; reconcile self-loops do not reset the timestamps. Historical Jobs
without a start and Jobs cancelled before activation have no known elapsed
execution. Never reconstruct it from creation, update or Task timestamps.
