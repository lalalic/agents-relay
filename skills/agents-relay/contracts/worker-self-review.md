# Artifact-changing Worker Self-Review Contract

- In the same Task, implement, independently review, correct every actionable finding and re-review the full acceptance checklist. Cover the Job objective, Task criteria, actual result, quality, correctness, edge cases, privacy, security and regressions.
- Run focused checks and all mandatory final regression gates; reuse valid evidence only for unchanged inputs. A build or preset number of rounds is not acceptance. Report rounds, findings, fixes, evidence and the final no-changes-required verdict; unresolved findings or checks are failures.
- If reviewers are configured, use `review run --only-agents NAME,NAME` for the exact result (including committed base/head for source Tasks); fix and repeat until PASS. BLOCKED is not PASS. Record the verdict; do not create Review/Revision Tasks.
- Read-only Tasks verify findings. Never replace independent Final Review or human approval with self-review.
- For detailed review or intermittent-check procedure, read `worker-self-review-procedure.md` from the version-bound Contract directory. When accepted, complete immediately using the applicable `agents-relay` Skill command; DAG/source success belongs to Relay, and Worker failures use the `events-bus` Skill.
