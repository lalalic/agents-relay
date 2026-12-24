# Execution Router

All model-backed execution entry points (Planner, Implementation, Reviewer, standalone Outcome/Preflight Review and detached CLI) use the shared Router. Profile discovery supplies configured model routes; usage observations and hard constraints gate eligibility. Never manufacture a candidate or let an advisory preference override hard eligibility. One decision selects worker/provider/model/profile. Managed Final Review is created as an unrouted queued Task by the Review Graph, exactly like normal work; its independent-review constraints and diversity preference are applied by the shared Router at dispatch, not during Job reconciliation. Effective reasoning is applied once after selection: exact Task constraint, Job reasoning, Agent reasoning, then selected profile default. Validate Codex effort syntax and known model catalog support; when a custom provider has no catalog evidence, the provider must accept or reject the explicit effort. Preserve the original decision and effective effort in the route receipt. Use verified provider facts; do not silently omit required observations.

`[routing-instruction]` is opaque user guidance, not code. The current configured routes, rules, explicit constraints and Agent/Job preferences are inputs to the shared policy. Job preferences are advisory and apply to eligible unpinned normal work; independent Final Review does not inherit ordinary Job hints. Exact Task overrides remain constraints. Standalone Relay defaults to deterministic code routing, without API keys or external services. Neo-managed installations may opt into the same hard-gated Jev decision contract through an authenticated managed provider. A failed managed decision returns to deterministic eligible-route fallback, never a second decision model. No eligible route is an error. Confirmed runtime failure can exclude that route and retry safely through the existing Task Graph.

The detached `agents-relay route --input-file request.json` calls the same routing implementation and obtains daemon-owned provider observations unless explicit isolated facts are provided. It selects a route, not an execution, and creates no Job. `agents-relay infer --help` exposes synchronous text/image inference using that same ingress and shared Codex route encoder. Actual infer route decisions and terminal outcomes use the same canonical `decision-audit.jsonl` as managed Workers, linked by decision ID and a detached inference ID. Inspection (`route`) does not append. Inference audit evidence excludes model input/output and raw provider errors; terminal outcomes use bounded reason codes and elapsed time. Audit I/O errors are reported on stderr without resubmitting work. It creates no Job or Task; callers must supply a verified vision profile allowlist and authorize external transfer. Consult `agents-relay route --help` and the [Agent Definition Contract](../skills/agents-relay/contracts/agent-contract.md) for input fields.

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

### Claude Code Worker

`rust/src/claude_harness.rs` adds adapter `claude` (provider `anthropic`) to
managed Tasks, including Final Review. It shares the Codex Worker lease,
thread binding, corrective turn, quota recovery and Graph completion; only
profiles, argv and `stream-json` translation are Claude-specific. Planner,
Troubleshooter, standalone Outcome Review and detached `infer` remain on Codex.

- **Enable:** start the live daemon with `--live-claude-executable ABSOLUTE_PATH`
  or `AGENTS_RELAY_LIVE_CLAUDE_EXECUTABLE`. Without it no Claude route exists.
  Claude Code owns sign-in; Relay never reads its credentials.
- **Profiles:** `~/.claude/settings.json` is the default route and each
  `~/.claude/<name>.settings.json` adds one, using its `model` and `effortLevel`.
- **Selection:** pin with `task create --adapter claude [--model opus]`, prefer
  with `job create --prefer-adapter claude`, or write Router rules. The managed
  Decision Engine may also select it. The deterministic fallback stays Codex
  while any Codex route is eligible. An Agent declaring `runtime: codex` is
  never routed to Claude.
- **Permissions:** Workers run in Claude Code's `auto` mode and unanswered
  prompts are denied. The Codex full-access authorization does not extend to
  Claude; set `AGENTS_RELAY_CLAUDE_PERMISSION_MODE` on the daemon to change it.
- **Tools:** Workers load no MCP servers, so the owner's claude.ai connectors
  (mail, payments, documents) are never exposed to a Task.
- **Context:** global `AGENTS.md` is sent as system text, and a project that
  declares only `AGENTS.md` keeps it. Resumed sessions pass
  `--system-prompt-snapshot off`; otherwise Claude reuses the first turn's
  prompt and its stale execution binding.

Requires Claude Code 2.1.259 or later. Tests: `native_claude_worker` and the
`claude_harness` unit tests replay recorded CLI events; a signed-in live Task is
a separate gate.

### Detached CLI live E2E (explicit, no Relay Job)

The native `agents-relay route` command is the supported standalone
Execution Router ingress; it does not create a Job, execute a model, or
write a Decision Audit. A managed Jev 429 is **not** a successful Jev
selection; routing falls back to an eligible deterministic route. The
same hard eligibility still applies to every fallback.

On a host with the configured `neo` and `zai` Codex profiles and a
running Relay daemon, run the bounded acceptance script:

```sh
node scripts/verify-route-cli-e2e.mjs
# Opt-in only: execute one real Z.ai model request and record correlated
# Decision Audit + terminal outcome in a disposable, isolated store.
node scripts/verify-route-cli-e2e.mjs --infer
# Exercise a newly compiled binary without activating it or restarting Relay:
AGENTS_RELAY_CLI_BIN="$PWD/rust/target/debug/agents-relay-rust" node scripts/verify-route-cli-e2e.mjs --infer
```

The default script exercises file/stdin CLI ingress, advisory preferences,
hard profile eligibility, route exclusion, invalid identifiers, fallback,
read-only audit behavior and unchanged live Job count. It always sets a
new isolated `AGENTS_RELAY_STORE_DIR` for its child CLI processes and
cleans it after completion; no production SQLite records are created.
`--infer` additionally makes an external provider request, so run it
only when the caller authorizes that transfer/cost. The script asserts an
exact response, two matching audit receipts, no prompt/output in audit,
and no new Job. This is live CLI verification, not production Managed
Jev inference certification; a quota-exhausted Jev remains a separate gate.

Rust CI now compiles `owned-process-supervisor` before any lib tests
that spawn Git child processes and supplies the absolute trusted Node path
for Script integration tests. Tests that simulate an active Decision Engine
explicitly inject test-only mode instead of depending on a personal
`~/.agents-relay/managed-decision.json` credential. Production still
uses `decision_mode()` and the same `QILI_API_KEY` precedence rules.

### Optional managed decision provider

Standalone Relay defaults to code routing without external credentials. A Neo
installation opts in through `~/.agents-relay/managed-decision.json`:

```json
{"endpoint":"https://api.qili2.com/decision/v1/decisions","tokenFile":"/home/user/.neo/data/identity/api-key"}
```

Neo.app creates this file from an **already registered** Neo installation
identity. The bearer `QILI_API_KEY` environment variable takes first
precedence, with `NEO_API_KEY` accepted as a read-only, temporary legacy
client fallback, then the same private installation key file. No key rotation
is performed by this configuration rename. A managed provider can alternatively set
`AGENTS_RELAY_DECISION_ENDPOINT` and `AGENTS_RELAY_DECISION_TOKEN_FILE`.
Configuration without a valid credential fails closed to deterministic routing.

Relay sends the existing 0600 Neo key directly to the HTTPS
`/decision/v1/decisions` endpoint with `X-Neo-Decision-Scope: relay`. No
separate session token, invitation or enrollment workflow is required. The
Worker validates the key hash using the existing operator-maintained
`DECISION_CLIENTS` allowlist and applies quotas. No OpenRouter provider key
is stored locally. Removing the hash from the allowlist revokes that key.
Hard constraints and fallback remain owned by the Relay Routing Engine.

### Relay configuration home

Relay-owned configuration files live under `~/.agents-relay/`:

- `managed-decision.json` — optional Neo-managed provider URL and Neo-owned
  installation key **path**, not the key material.
- `execution-router-rules.md` — optional natural language routing preferences.
- `routing-policy.json` — optional hard routing policy; absent means defaults.
- `secrets/github-app.{json,env,pem}` — protected GitHub App credentials.
- `github-webhook-secret` — existing 0600 webhook credential.

`node scripts/migrate-config-home.mjs` moves previous
`~/.config/agents-relay/` credential files into private
`~/.agents-relay/secrets/` and leaves compatibility symlinks for external
readers. It archives an obsolete legacy Decision config without replacing the
currently active one. This migration is idempotent and refuses to overwrite
conflicting or exposed credentials. Live release state remains in SQLite and
installed package paths; the separate Codex profile directory belongs to Codex.
