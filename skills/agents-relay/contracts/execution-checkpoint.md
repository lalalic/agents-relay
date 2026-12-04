# Execution Checkpoint Fallback Contract

- Isolated evaluations and unbound executions do not use this fallback. Managed executions use normal runtime checkpoints; no periodic or normal-path extra calls.
- Only when normal checkpoint save fails before explicit reset/compaction, or normal recovery is unavailable after context loss, read `execution-checkpoint-procedure.md` from the version-bound Contract directory. Use the existing Execution ID and `/tmp/relay-checkpoint-<executionId>.md`; follow the secure save/recovery procedure before continuing.
- Do not voluntarily reset context if both checkpoint methods failed. Recover accepted lifecycle state and unfinished work; never repeat accepted events or invent evidence.
