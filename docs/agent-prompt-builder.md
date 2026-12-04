# Relay Agent-Driven Prompt Builder (native Rust)

This document describes the current native Rust Prompt assembly model.
The authoritative **Agent frontmatter schema** lives only in
[Agent Definition Contract](../skills/agents-relay/contracts/agent-contract.md).
The [Agents Relay Skill](../skills/agents-relay/SKILL.md) is the operator
entry point; Neo Project Skills link to the same schema and do not copy it.

## Source selection and execution layer

1. Resolve the selected Agent's normal `extends` chain, `mode`,
   `sections` and merged metadata. The project Agent retains its own parent.
2. Load the Global shared Contracts declared in `agent-contract.md`
   (`global_startup_contracts`): execution boundary and checkpoint fallback.
3. For a **Job Task**, compose only the mandatory Contract declarations
   from `worker.agent.md` as an execution layer. Do **not** implicitly
   inherit the Worker Agent's role text or change its parent chain.
   Explicit `extends: worker` remains ordinary inheritance; deduplicate
   overlapping Contract files.
4. For **Plan execution**, load the effective Planner's declared
   `plan-execution.md` Contract; Plan Apply is not Task completion.
5. Add the matching Agent-declared startup and conditional mandatory
   DAG/Git/Event completion and artifact self-review Contracts. All
   required files must exist and be readable. No SHA content checks.

For a Graph-owned targeted revision, retain the original Agent identity,
inherited domain instructions, metadata, required Skills and Contracts. Append
the bundled [Revision Agent procedure](../skills/agents-relay/agents/procedures/revision.agent.md)
to the trusted role text, including on a compatible resumed Codex thread.
It replaces initial-delivery procedure with focused review-finding correction,
not the original role or any mandatory gate. It is not an independently
assignable Agent; existing routing and thread compatibility remain unchanged.

Agent-owned independent review uses the effective `reviewers` list:
Task array (including an empty array) replaces inherited Agent metadata.
The trusted Model Worker prompt requires the configured reviewers through
`review run --only-agents`, correction and re-review within the same Task.
It does not create a Graph review receipt or bypass any enabled Job gate.

## Prompt structure

| Surface | Contents | Authority |
| --- | --- | --- |
| Harness Global | Native Codex Global AGENTS or XChat bootstrap | Harness-owned |
| Trusted System/Developer | Effective Agent body; Global shared Contract; mandatory execution, Task/Plan, terminal and applicable self-review Contracts; bound `<execution-bootstrap>`; name-only required Skill instructions | Authoritative for this managed execution |
| User Task/Plan Assignment | Exact execution identity, named Bootstrap enforcement when enabled, project, task facts, lower-priority selected project Context | Current execution data |
| On-demand references | Explicit non-mandatory `contracts` and other authorized documents | Read only when needed |
| Harness Skills List | Available Skill names, descriptions and paths | The Agent resolves named Skills using this catalog; Relay does not pre-read SKILL.md |

### Execution Bootstrap

The shared Builder renders routine commands in the trusted System `<execution-bootstrap>` block from the selected
execution and Completion Contracts, not Agent names. Workers publish their own
start/progress/failure using the configured Events Bus API, retrieve fenced Task
Context and verify accepted state. Source and DAG success uses the pinned native
`task complete` CLI; event completion uses the declared result schema. Planner
loads Plan Context and uses its returned `apply_cli`; it never sends Task events.
The native runtime resolves its version-matched CLI and configured bus endpoint.
Effective Agent metadata may set `execution_bootstrap: false` to omit the
command section (default `true`); the User assignment refers to the block by name only when present. After compaction, reuse the trusted block and recover the current state before continuing. The execution binding and all mandatory
Contracts remain, and the Agent uses owning Skills for routine operations.
These commands are Relay `task.*` lifecycle operations only, not a conversation
reply channel. Routine commands need no Skill re-discovery; additional operations remain on
demand. Isolated evaluation prompts cannot use production lifecycle commands.

### Project directory Context

The project `AGENTS.md` is **not** automatically read from every Job Task.
Only the effective Agent's `contexts` declaration selects a
harness-compatible file within the active independent project Git root.
`contexts` uses plain relative paths only, such as `AGENTS.md` or
`src/AGENTS.md`; prefixes (`project:` / `relay:`) are not supported. Built-in `implementation.agent.md` and
`planner.agent.md` declare `contexts: [AGENTS.md]`; project
descendants inherit that declaration through normal `extends`.
A replacement Agent with no inherited parent must declare its own
mandatory dependencies. Generic Worker, Reviewer, Troubleshooter and Neo Project DAG Stage Agents declare no project Context by default. Relay development uses a project Reviewer override to select AGENTS.md; other projects can explicitly select their own context.

For implementation Jobs, the selected project `AGENTS.md` is read into a
lower-priority User reference section. A missing or unreadable **declared**
file fails closed; unrelated files and project README are not bulk-loaded.
An absent execution Context may not silently bypass Planner's declared
AGENTS.md requirement. Project Runs, including their DAG workers and recovery
helpers, do not select project implementation Context even if the Agent
inherits a `contexts` declaration. They retain their effective Agent,
mandatory Contracts, required Skills and Run assignment.

### Skill names, not files

The effective Agent may declare `required_skills: [markcut, ponytail]`.
Relay conveys the **names only** and does not compute Skill paths, read
SKILL.md, install Skills or infer alternatives. The executing Agent
uses the available native Harness Skills List (for Codex, the
`neo skill list` command) to select the exact name and read its SKILL.md
before performing dependent work. If a mandatory Skill is missing or
unreadable, the Agent must report failure rather than simulate use.

`skills` remains a separate advisory name list; `model` remains an advisory
Router hint. `reasoning` sets the turn effort after route selection. No file-content SHA is used for
acceptance. Internal fingerprints are diagnostic/report identifiers only.

## Harness delivery

**Codex:** The native Global AGENTS is Harness-owned. Relay sends trusted
instructions via Codex's supported developer-instruction configuration,
sends current assignment as the CLI User prompt, and disables implicit
directory AGENTS.md discovery with `project_doc_max_bytes=0`.
Explicitly declared Context still loads through the shared Builder.
The Codex Harness documents `neo skill list` as a Skill discovery entry.

**Neo profile (managed Codex adapter):** Once the Router selects
`profile=neo`, the Neo Profile Builder renders the shared effective Agent,
mandatory Contracts, current execution bootstrap, required Skill discovery and
assignment into the final User prompt. The generic Models Gateway forwards
only that latest User message. The Neo profile also sends a short turn-scoped
`You are <agent-name>. Your responsibility: ...` declaration from resolved
Agent metadata in the generic `x-neo-enforcement-context` HTTP header (UTF-8
hex). The Gateway places it in the existing bounded visible enforcement block,
even when the full prompt becomes an attachment. No Relay semantics enter the
Gateway; other profiles do not send this header.
Fresh Worker and incompatible-thread recovery use the complete canonical
bundle. All compatible Codex Worker continuations share one project-independent
assignment builder: rerun revisits prior work using current inputs; revise
addresses feedback/dependency changes; retry resolves failure and completes
remaining work; resume continues interrupted work. Corrective terminal turns
retain their existing narrow instruction. The current execution binding and
new authorized input replace the first assignment. No project or role-specific
workflow is embedded in this builder. For native profiles, trusted Developer
instructions remain current and complete. A compatible Neo resume sends
only the continuation assignment, new execution binding and current bootstrap.
No prior prompt receipt or content fingerprint is required. The persisted
thread and its provider/model/profile binding determine compatibility.
Fresh or incompatible threads receive the complete applicable context.
If a resumed Agent lacks its required role or Contracts, it must stop and
report the missing context. Planner keeps its existing full context delivery.
Neo ordinary
user-message authority is not privileged ChatGPT System/Developer delivery.

**XChat / WebChat:** The Neo XChat Bootstrap provides Global rules,
Harness instructions and a discoverable Skills List. Relay and XChat
reuse canonical Agent/Contract selection, but a WebChat ordinary message
does **not** become a privileged System instruction merely because the
Builder labels it trusted. The delivery layer must report the actual
available authority. Successful bootstrap or a submitted message does
not by itself prove that an Agent followed Skill and Contract rules.

The Native CLI is the version-matched `agents-relay-rust` implementation;
never use legacy Node `dist/cli.js` paths as an execution authority.

## Verification boundaries

- Unit/integration: Agent inheritance, Contract ownership and completion
  selection, Planner/Implementation Context selection, required Skill
  names, missing-file fail-closed behavior and Prompt provenance.
- Native CLI dry-run: verify actual generated Codex Prompt layers, per-Agent
  Contract selection, Planner isolated evaluation policy and Context.
- Provider E2E: validate native Codex JSONL, actual Skill discovery/read,
  final event/Plan Apply receipts and durable Job/Task state.
- WebChat E2E: verify bootstrap catalog and platform-level instruction
  delivery; never infer actual privilege or Task completion from UI submission.
- Dashboard/JEL evidence: read accepted receipts and Task/Plan state,
  not process exit codes or optimistic text summaries.

Do not claim a live deployment, merge, real model execution or approval
unless the corresponding verified evidence exists.

### Local checkpoint fallback

The default checkpoint Contract uses the normal model checkpoint first. Only if
that save fails or is unavailable before compaction, derive the local temporary
path `/tmp/relay-checkpoint-<executionId>.md` from the existing Execution ID, save
via Shell and verify before reset. No additional prompt binding, runtime storage,
or periodic checkpoint is required. After context loss, recover from the fallback
before repeating work. Isolated evaluations and unbound executions do not use it.
Checkpoints are not completion receipts.


### Provider-facing prompt preview

Use the read-only production CLI `agents-relay prompt --eval-file CASE.json
--profile neo --turn fresh` (or `--turn resume`, `--profile sol`).
An eval case has `projectPath`, `agentName`, `taskInput`, and optional
`projectRun: true` for DAG workers. A durable Task with an execution ID
can instead use `--repo REPO --id JOB --task-id TASK`. Preview returns
actual turn-encoded User/Developer text and byte counts without launching
a Worker; resume may simulate a compatible thread when none is available.
It does not test browser delivery or model compliance. Neo messages start
with the Agent identity; native Codex retains separate developer instructions.
Inline Contracts have one version-bound directory locator, with detailed
checkpoint and review procedures loaded only as needed.
