# Task Failure Recovery and Human Escalation — Current Contract

Use the `agents-relay` Skill for Task recovery, durable comments and escalation; use the `events-bus` Skill for generic event publication/history. Recovery decisions remain Graph-owned.

**Status:** Current recovery contract. Query Task state, recovery status, and comments through the matching Relay CLI.

The direct Escalation CLI has an **operator-selected executor**, configured
only through `AGENTS_RELAY_ESCALATION_COMMAND`. The canonical Graph maps
`resolved`, `failed` and `needs_user` results to durable workflow actions;
missing configuration or a failed/invalid provider result is a technical
failure, not proof that a human should be contacted. This is separate from
Relay's durable `task escalate` action, which the Troubleshooter may use only
when it has concrete evidence of an owner-only boundary. A Neo deployment may
select `["/opt/homebrew/bin/neo","escalation"]` as its executor, but Relay
cannot assume Neo exists. By default the diagnostic executor returns the human action without notifying; the durable BLOCKED Troubleshooter gate owns notification and retry. A deployment can configure its notifier through the Relay Skill. Never pass arbitrary Task text as a Shell command.

## Principles and ownership

- **Events Bus is neutral.** Its generic event envelope consists of event identity, type, time, and opaque client-defined data (plus any transport metadata needed by the bus). It must not understand Relay Jobs, Tasks, roles, or verdicts.
- **One agent Task event contract** applies to Implementation, Reviewer, and Troubleshooter: `task.started`, optional `task.progress`, then exactly one agent terminal event, `task.completed` or `task.failed`. Role-specific results belong in `data`. A review with findings is a *completed* review, not a failed agent execution.
- **`task.blocked` and `task.unblocked` are authoritative Relay lifecycle transitions**, not ordinary agent terminal events. A human may authorize unblocking a Troubleshooter but does not directly unblock the failed original Task.
- **Troubleshooter owns diagnosis and recovery decisions.** It chooses technical repair/retry, blocker-Job dependency, or human escalation. There is no separate Escalator agent.
- For an authorized technical prerequisite in another repository, use the create-or-reuse action in [`blocker-job-recovery.md`](blocker-job-recovery.md); repository boundaries alone never justify human escalation.
- **Relay owns transitions and dispatch.** Troubleshooter requests authorized operations through Relay CLI, then checks the CLI response and fresh Task Context. Event transport acceptance alone is not confirmation of a Task transition.
- Preserve the original failure, exact execution correlation, evidence, and idempotency throughout retries and resumes.

## External recovery interface

Task agents publish their required Task events via the canonical Neo Events Bus
protocol. All Relay status reads and authorized changes use the Prompt-pinned
Relay CLI (`task context`, `task show`, `task events`, `task recover`,
`task escalate`, or other documented commands as appropriate). Event transport
acceptance does not confirm a Task transition. Never access Relay backing
storage, PR markers, or private HTTP endpoints to infer or change state.

## Overall flow — Task outcome and recovery branches

This captures the overall decision tree in the accompanying design screenshot, with the **human-action branch corrected** to the agreed ownership: Relay blocks the **Troubleshooter Task**, not the original failed Task.

```mermaid
flowchart TD
    A["Worker / Reviewer"] --> B{"Task outcome"}
    B -->|Success| C["task.completed"]
    B -->|Failure| D["task.failed"]
    D --> E["Relay dispatches Troubleshooter"]
    E --> F{"Recovery decision"}
    F -->|Technical recovery| G["Fix and verify; request retry"]
    G --> H["Original Task resumes"]
    F -->|Authorized cross-repository technical work| I["Create or reuse blocker Job"]
    I --> J["Dependency resolution"]
    J --> K["Original Task resumes after verification"]
    F -->|Human required| L["Troubleshooter requests escalation"]
    L --> M["Relay records human action and blocks TROUBLESHOOTER"]
    M --> N["Wait for human action"]
    N --> O["Human unblocks TROUBLESHOOTER"]
    O --> P["Troubleshooter resumes; verifies result"]
    P --> Q{"Problem resolved?"}
    Q -->|Yes| R["Relay retries original Task"]
    Q -->|No| F
    R --> S["Original Task resumes"]
```

The original Task remains `FAILED` while its Troubleshooter is blocked for a human action. Technical and dependent-Job paths may close the Troubleshooter Task after durable recovery or handoff; the human-action path resumes that same recovery responsibility after authorized unblock.

## Flow 1 — Failure → Troubleshooter → Recovery

```mermaid
flowchart TD
    A["Implementation / Reviewer task.failed"] --> B["Relay records failure and dispatches Troubleshooter"]
    B --> C["Troubleshooter inspects events, Task, logs; diagnoses cause"]
    C --> D{"Selected resolution"}
    D -->|Repairable now| E["Repair / verify technical cause"]
    E --> F["Request original Task retry"]
    D -->|Needs another Job| G["Create or reuse blocker Job; register dependency"]
    G --> H["Troubleshooter completes after durable registration"]
    D -->|Requires real user action| I["Enter Flow 2: human escalation"]
    F --> J["Relay validates and requeues original Task"]
    J --> K["Troubleshooter completes after durable recovery evidence"]
```

1. Original agent reports `task.failed` with useful diagnostic `data`; Relay durably records `FAILED`.
2. Relay assigns a correlated Troubleshooter Task. Troubleshooter examines durable Task history and technical evidence before choosing a resolution.
3. For a technical remedy, Troubleshooter repairs/validates, requests authorized retry, confirms the original Task requeued, and completes **its own** Task.
4. For a blocker Job, Troubleshooter registers a durable dependency, then completes **its own** Task; the dependency mechanism later wakes the original Task after verified resolution.
5. Only a **real user action** calls for human escalation (Flow 2). Missing credentials that can be found or configured automatically, crashes, and retries are Troubleshooter work, not escalation.
6. If Troubleshooter itself encounters an unrecoverable execution failure, it emits `task.failed`; Relay handles that failure without discarding original context.

## Flow 2 — Human Escalation → Blocked Troubleshooter → Human Unblock → Original Task Recovery

```mermaid
flowchart TD
    A["Troubleshooter determines real human action is required"] --> B["Troubleshooter triggers escalation request"]
    B --> C["Relay durably records required action, context, and escalation ID"]
    C --> D["Relay marks TROUBLESHOOTER Task BLOCKED"]
    D --> E["Human acts and submits response"]
    E --> F["Human authorizes unblock of TROUBLESHOOTER"]
    F --> G["Relay validates authorization, records response, resumes Troubleshooter"]
    G --> H["Troubleshooter verifies action and re-diagnoses"]
    H --> I{"Original failure now recoverable?"}
    I -->|Yes| J["Troubleshooter requests original Task unblock/retry"]
    J --> K["Relay validates and requeues original Task"]
    K --> L["Troubleshooter task.completed"]
    I -->|No, still needs user| B
    I -->|No, technical issue| M["Continue Flow 1 recovery"]
    M --> H
```

1. **Troubleshooter** selects escalation as its recovery resolution and requests a concrete user action. Escalation is an interaction mechanism, **not a second problem-solving agent**.
2. Relay durably records the escalation ID, original failed Task/execution, Troubleshooter Task/execution, required human action, resolution condition, communication evidence/status, and audit trail; then it authoritatively moves the **Troubleshooter Task** to `BLOCKED`. The original Task stays `FAILED` (pending recovery), not `BLOCKED` merely because the Troubleshooter awaits a human.
3. While awaiting human action, no Troubleshooter execution continues running. Notification failures and duplicate requests must not silently create orphaned BLOCKED Tasks.
4. Human performs the requested action and explicitly unblocks the **Troubleshooter** through an authorized Relay operation. Relay stores the response and resumes Troubleshooter with its previous diagnostic context.
5. Troubleshooter validates whether the action resolved the problem. Human saying “done” is evidence, not by itself proof of technical resolution (unless the requested action was itself an authoritative approval).
6. If resolved, Troubleshooter requests Relay to unblock/retry the **original Task**, verifies the durable transition, then emits `task.completed` for its own Task. If unresolved, it continues technical diagnosis or initiates another recorded escalation.
7. Relay guards against stale execution IDs, cancelled/superseded Tasks, duplicate human responses, and paused Jobs. No old response may resurrect obsolete work.

## Event contract versus state transitions

| Actor | Action | Meaning |
| --- | --- | --- |
| Implementation / Reviewer | `task.completed` | Assigned work finished; Reviewer verdict is in `data` |
| Implementation / Reviewer | `task.failed` | Execution could not fulfill assigned work |
| Troubleshooter | `task.completed` | Technical recovery verified, or durable blocker-Job handoff established |
| Troubleshooter | `task.failed` | Troubleshooter execution failed |
| Troubleshooter | Escalation request (Relay operation) | Request a specific real human action; does **not** complete its own Task |
| Relay | Block / unblock Troubleshooter | Authoritative lifecycle actions before/after human interaction |
| Relay | Retry / unblock original Task | Authorized transition **only after** Troubleshooter establishes recovery |
| Events Bus | Transport generic events | No knowledge of task roles, blocker semantics, or response structure |

`BLOCKED` is a durable Task state and `task.blocked` may be published by Relay as a state-change fact; it is **not** an agent-selected terminal outcome. Human unblocking resumes the blocked Troubleshooter Task rather than terminating or re-creating its recovery responsibility.

## Durable recovery history

`Task.input` remains the stable objective and original evidence. `Task.resolution` and
`Task.escalation` remain the current authoritative states; comments are append-only
history, not current state. Use `task context` through the matching Relay CLI
to read the current recovery state and history; do not read internal storage
or invent a second recovery-history source.

Human responses are comments. Resuming a Troubleshooter must not rewrite its
input or append a stale “Required resolution condition” as new objective text.
The condition remains in escalation provenance. Reviewer and Troubleshooter
prompts receive current authoritative state and relevant task comments as runtime
context; Troubleshooters independently verify a response against evidence from
the original failing execution. Repeating an identical escalation with unchanged
evidence is idempotent.

## Explicit operator retry

An explicit `task retry` starts a fresh routing cycle: clear the previous
selected route, worker selection and prior cycle's route exclusions.
Preserve the last retry's routing and failure evidence as audit metadata.
The Router still applies current health, quota and policy gates. The
automatic Troubleshooter and platform-failure paths retain their existing
exclusion semantics. Manual retry also retires the previous Troubleshooter-owned escalation or exact-original recovery resolution into bounded Task `resolutionHistory`, even if the Troubleshooter is already cancelled. A direct Troubleshooter cancellation retires only its verified matching pending escalation gate, not another execution's gate. Independent dependency resolutions and actual dependencies remain intact; retirement is not proof of resolution.
The Thread binding is not reset by retry; the Codex
adapter independently decides compatible resume versus fresh Thread.

## Recovery continuation input

`task retry --input TEXT` (or `--input-file PATH|-`) accepts optional operator direction. An active Troubleshooter can supply the same options to `task recover`. Relay stores the direction separately from Task input and consumes it atomically into the next execution history record. The prompt includes prior failure evidence and instructs the Worker to verify existing artifacts, recover authoritative context and finish only remaining work. On a compatible Codex Worker Thread resume (all profiles), send only the recovery assignment and current execution binding, refreshing reusable context if the current instructions changed or prior delivery is unverified; native profiles retain trusted Developer instructions, and Neo always includes the current bootstrap. On a new Thread use the complete managed prompt and original assignment retrieved through the current execution binding. Preserve the current Agent and mandatory Contracts. Recovery instructions never authorize bypassing verification, scope or lifecycle gates. A provider fallback within the same logical attempt retains its continuation instruction. A later logical retry without input does not inherit the earlier instruction.

## Codex Thread isolation

Provider fallback retains the durable Task or Plan identity, not its provider
conversation. The Codex adapter resumes a Thread only if the persisted
`threadRoute` (Provider, Model, Profile) exactly matches the selected route.
Reasoning effort alone does not change compatibility. Unbound legacy Thread
IDs and changed routes always start a fresh Thread; never infer historical
ownership from the latest mutable routing decision.

For a fresh recovery turn, Relay provides the original managed prompt, prior
Thread identity and, if uniquely located under the configured Codex home, the
previous session's JSONL **path only**. Relay never reads, rewrites, converts,
or injects that transcript. The Agent first checks the current authoritative
Task/Plan context and artifacts, selectively reads historical evidence if
needed, verifies uncertain effects before repeating them, and fails closed
if it cannot recover safely. Missing or ambiguous files do not prevent
context/artifact-based recovery. Only the fenced execution's observed
`thread.started` binds the new ID and route; old bindings stay in
`threadHistory`. Graph-owned retry and escalation rules remain unchanged.

## One-shot Troubleshooter policy

Each Troubleshooter has **one logical attempt** (`maxAttempts=1`).
A confirmed safe provider failure may switch routes within the shared bounded
infrastructure recovery allowance, on the same Task and a new fenced execution.
A logically failed Troubleshooter is never retried, reopened or recreated
for the same original Task. Failure immediately enters the existing durable escalation
contract; if no executor is configured, preserve the unresolved escalated
state rather than claiming success. A verified fix may authorize recovering
**the original Task**; that is not a retry of the Troubleshooter itself.

Routine Codex provider quota/429 failures without tool side effects are
handled by the normal Model Router / Task Graph fallback, never by creating a
Troubleshooter.
