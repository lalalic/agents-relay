# Execution Router

All model-backed execution entry points (Planner, Implementation, Reviewer, standalone Outcome/Preflight Review and detached CLI) use the shared Router. Profile discovery supplies configured model routes; usage observations and hard constraints gate eligibility. Never manufacture a candidate or let an advisory preference override hard eligibility. One decision selects worker/provider/model/profile. Managed Final Review is created as an unrouted queued Task by the Review Graph, exactly like normal work; its independent-review constraints and diversity preference are applied by the shared Router at dispatch, not during Job reconciliation. Effective reasoning is applied once after selection: exact Task constraint, Job reasoning, Agent reasoning, then selected profile default. Validate Codex effort syntax and known model catalog support; when a custom provider has no catalog evidence, the provider must accept or reject the explicit effort. Preserve the original decision and effective effort in the route receipt. Use verified provider facts; do not silently omit required observations.

`[routing-instruction]` is opaque user guidance, not code. The current configured routes, rules, explicit constraints and Agent/Job preferences are inputs to the shared policy. Job preferences are advisory and apply to eligible unpinned normal work; independent Final Review does not inherit ordinary Job hints. Exact Task overrides remain constraints. The current decision engine is Jev; when a decision fails, deterministic eligible-route fallback applies, never a second model decision. No eligible route is an error. Confirmed runtime failure can exclude that route and retry safely through the existing Task Graph.

The detached `agents-relay route --input-file request.json` calls the same routing implementation and obtains daemon-owned provider observations unless explicit isolated facts are provided. It selects a route, not an execution, and creates no Job. `agents-relay infer --help` exposes synchronous text/image inference using that same ingress and shared Codex route encoder. It creates no Job or Task; callers must supply a verified vision profile allowlist and authorize external transfer. Consult `agents-relay route --help` and the [Agent Definition Contract](../skills/agents-relay/contracts/agent-contract.md) for input fields.

Implementation: `rust/src/execution_routing.rs` (shared selection), `model_routing.rs` (discovery), `routing_policy.rs`, `router_rules.rs`, `worker_routing.rs`, `usage_registry.rs`, `usage.rs`, `cli_route.rs`, `model_redecision.rs`. Tests: `native_execution_routing_public`, `native_routing_policy`, `native_job_routing_preferences`, `native_codex_thread_routing`. Verify all entry points, hard eligibility, quota observations, advisory preferences and fallback; inspect current code for exact behavior.

All Codex model roles (Planner, managed Workers including Final Reviewer and
Troubleshooter, standalone Outcome Reviewer, and detached inference) share
structured terminal failure classification and a maximum of two provider
route switches. Managed Task/Plan Graphs retain execution fences and durable
route exclusions; these infrastructure switches do not consume logical
attempts. Detached calls have no durable execution/thread binding and recover
only confirmed no-tool-effect failures. All routes still pass the existing
Router's constraints, profile allowlists and health gates. Unknown or pending
tool effects fail closed.
