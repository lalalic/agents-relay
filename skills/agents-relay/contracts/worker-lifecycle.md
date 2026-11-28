# Managed Worker Lifecycle Contract

- Publish `task.started` immediately on the initial start, exactly once per Execution ID. A resumed turn, context-window reset/compaction, checkpoint recovery or continuation of the same Execution ID is not a new start.
- On continuation, recover the checkpoint and existing execution state before doing any work. Never repeat an accepted start. If startup acceptance is uncertain, read the authoritative Task state for the assigned execution: RUNNING means start was accepted; skip publication and continue unfinished work. If still QUEUED, verify that no prior start is pending or accepted before publishing; if the execution identity changed or state is terminal, stop rather than emit a stale event. Do not add a state lookup to the normal initial-start path.
- Publish `task.progress` for meaningful progress.
- Report exactly one terminal outcome through the declared Task Completion Contract: `task.completed` or `task.failed`.
- Use the execution-bound Bootstrap publication commands for routine Worker-owned lifecycle events; consult the `events-bus` Skill only when publication or recovery needs additional guidance.
- Use the exact assigned Job, Task and Execution source for every event.
- Report only verified outcomes and evidence; failure includes phase, reason and evidence.
- Verify Relay acceptance of lifecycle events. Process exit and transport acknowledgement alone do not establish success.
- Relay owns durable state and blocked/unblocked transitions; never publish Relay-owned lifecycle events or fabricate approval.
