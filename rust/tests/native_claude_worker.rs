//! Claude Workers use the same lease, thread and Graph rules as Codex.
//! The disposable fake CLI replays events recorded from Claude Code 2.1.358.
#![cfg(unix)]
use agents_relay_rust2::{
    events::event_for,
    execution_event_identity::execution_event_source,
    execution_routing::{discover_execution_routes, route_execution_with_choice},
    native_codex_execution::{execute_claimed_codex, native_codex_managed_prompt},
    native_worker_event_ingress::apply_verified_worker_event,
    reconciler_context::WorkerContextRoots,
    reconciler_review::route_task_for_execution,
    relay_store::SQLiteRelayStore,
    worker_routing::{native_claude_worker, native_codex_worker},
};
use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
const SESSION: &str = "38f84f9e-410d-4e36-96e0-a420594a102d";
const EXECUTION: &str = "claude-generation-1";

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn fixture() -> Fixture {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "claude-worker-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(root.join("agents")).unwrap();
    fs::create_dir_all(root.join(".codex")).unwrap();
    fs::create_dir_all(root.join(".claude")).unwrap();
    fs::write(root.join("AGENTS.md"), "Fixture GLOBAL AGENTS").unwrap();
    fs::write(root.join(".codex/config.toml"), "model = \"gpt-6-luna\"\n").unwrap();
    fs::write(root.join(".claude/settings.json"), r#"{"model":"opus"}"#).unwrap();
    fs::write(
        root.join("agents/fixture.agent.md"),
        "---\nname: fixture\nextends: worker\ncapabilities: [model, local_repo]\n---\n# Test Agent\n",
    )
    .unwrap();
    Fixture(root)
}
fn job(root: &Path) -> Value {
    json!({"id":"9001","repository":"fixture","projectRoot":root,"title":"Claude Worker",
        "state":"ACTIVE","prNumber":0,"plans":[],
        "createdAt":"2026-12-24T00:00:00Z","updatedAt":"2026-12-24T00:00:00Z",
        "tasks":[{"id":"9002","jobId":"9001","kind":"work","adapter":"claude",
            "agentName":"fixture","state":"QUEUED","attempt":1,"maxAttempts":3,
            "executionId":EXECUTION,"leaseOwner":"unit","leaseExpiresAt":"2099-01-01T00:00:00Z",
            "executionHistory":[{"id":EXECUTION,"attempt":1}],
            "routing":{"provider":"anthropic","model":"opus"},
            "input":"Fixture work","output":{"kind":"file","path":root.join("out.json")},
            "createdAt":"2026-12-24T00:00:00Z","updatedAt":"2026-12-24T00:00:00Z"}]})
}
fn save(db: &Path, record: &Value) {
    let store = SQLiteRelayStore::open(db, Some("9001")).unwrap();
    store.save_job(record).unwrap();
    store.close().unwrap();
}
fn load(db: &Path) -> Value {
    let store = SQLiteRelayStore::open_without_claim_reset(db, Some("9001")).unwrap();
    store.load_job("9001").unwrap().unwrap()
}
fn fake(root: &Path, body: &str) -> PathBuf {
    let bin = root.join("fake-claude");
    fs::write(&bin, format!(
        "#!/bin/sh\nset -e\nprintf '%s\\n' \"$@\" >> '{0}/argv'\nemit() {{ printf '%s\\n' \"$1\"; }}\nemit '{{\"type\":\"active_goal\",\"value\":null}}'\nemit '{{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"{SESSION}\"}}'\n{body}\n",
        root.display())).unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).unwrap();
    bin
}
const DONE: &str = r#"emit '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#;

#[test]
fn missing_terminal_event_resumes_the_session_until_the_graph_completes() {
    let fixture = fixture();
    let root = &fixture.0;
    let db = root.join("relay.sqlite");
    let record = job(root);
    save(&db, &record);
    // First turn ends cleanly without a terminal event. The second waits.
    let bin = fake(root, &format!(
        "if [ ! -f first ]; then touch first; {DONE}; exit 0; fi\ntouch second\ni=0\nwhile [ ! -f done ] && [ \"$i\" -lt 150 ]; do sleep 0.1; i=$((i+1)); done\n{DONE}"));
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            execute_claimed_codex(&db, &record, &record["tasks"][0], &bin, root,
                &WorkerContextRoots::isolated(root))
        });
        let deadline = Instant::now() + Duration::from_secs(15);
        while !root.join("second").exists() {
            assert!(Instant::now() < deadline && !worker.is_finished(), "no corrective turn");
            std::thread::sleep(Duration::from_millis(30));
        }
        let source = json!({"id":execution_event_source("9001","9002",EXECUTION),
            "agent":"fixture","component":"agents-relay"});
        let graph = Path::new(env!("CARGO_MANIFEST_DIR")).join("../workflow");
        for (kind, status) in [("task.started", "started"), ("task.completed", "completed")] {
            let event = event_for("9001", "9002", None, kind, status, "fixture", None, None,
                Some(source.clone()));
            apply_verified_worker_event(&db, &graph, "9001", "9002", EXECUTION, &event).unwrap();
        }
        fs::write(root.join("done"), "").unwrap();
        worker.join().unwrap().expect("durable completion");
    });
    let task = load(&db)["tasks"][0].clone();
    assert_eq!(task["state"], "SUCCEEDED");
    assert_eq!(task["threadId"], SESSION);
    let argv = fs::read_to_string(root.join("argv")).unwrap();
    assert_eq!(argv.matches("--resume\n").count(), 1, "only the second turn resumes");
    assert!(argv.contains(&format!("--resume\n{SESSION}")));
    assert_eq!(argv.matches("Fixture GLOBAL AGENTS").count(), 2);
    assert!(argv.contains("--permission-mode\nauto\n"));
    // Relay must not edit either harness home for a Claude Task.
    assert!(!root.join(".codex/AGENTS.md").exists());
    assert_eq!(fs::read_dir(root.join(".claude")).unwrap().count(), 1);
}
#[test]
fn usage_limit_becomes_a_recoverable_provider_failure() {
    let fixture = fixture();
    let root = &fixture.0;
    let db = root.join("relay.sqlite");
    let record = job(root);
    save(&db, &record);
    let bin = fake(root, r#"emit '{"type":"assistant","error":"rate_limit","message":{"content":[{"type":"text","text":"limit"}]}}'
emit '{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"result":"limit"}'
exit 1"#);
    let error = execute_claimed_codex(&db, &record, &record["tasks"][0], &bin, root,
        &WorkerContextRoots::isolated(root)).unwrap_err();
    assert_eq!(agents_relay_rust2::native_codex_thread::recovery_classification(&error, SESSION),
        Some("quota_exhausted"), "{error}");
}
fn route(root: &Path, workers: &[Value], requirements: Value, preferences: Value) -> Result<Value, String> {
    let options = json!({"taskFacts":{"task":{"kind":"work"},"routingPreferences":preferences}});
    let found = discover_execution_routes(workers, &requirements, &options, &root.join(".codex"),
        &root.join("policy.json"), &root.join("rules.md"), 0)?;
    route_execution_with_choice(&found, &requirements, workers, &options, None, None, &[], None)
}
#[test]
fn claude_is_selectable_without_changing_the_codex_fallback() {
    let fixture = fixture();
    let root = &fixture.0;
    let both = [native_codex_worker(), native_claude_worker()];
    let adapter = |routed: Value| routed["candidate"]["adapter"].as_str().unwrap().to_owned();
    assert_eq!(adapter(route(root, &both, json!({}), Value::Null).unwrap()), "codex");
    let preferred = route(root, &both, json!({}), json!({"adapter":"claude"})).unwrap();
    assert_eq!(preferred["routing"]["provider"], "anthropic");
    assert_eq!(preferred["routing"]["model"], "opus");
    assert_eq!(adapter(preferred), "claude");
    assert_eq!(adapter(route(root, &both, json!({"runtime":"claude"}), Value::Null).unwrap()), "claude");
    assert_eq!(adapter(route(root, &both[1..], json!({}), Value::Null).unwrap()), "claude");
    assert!(route(root, &both[..1], json!({"runtime":"claude"}), Value::Null).is_err());
}
#[test]
fn agent_declared_codex_runtime_is_never_routed_to_claude() {
    let fixture = fixture();
    let root = &fixture.0;
    fs::write(root.join("agents/fixture.agent.md"),
        "---\nname: fixture\nextends: worker\nruntime: codex\ncapabilities: [model]\n---\n# Pinned\n").unwrap();
    let mut record = job(root);
    record["routingPreferences"] = json!({"adapter":"claude"});
    record["tasks"][0]["adapter"] = json!("codex");
    record["tasks"][0]["routing"] = Value::Null;
    let routed = |record: &Value| route_task_for_execution(root, &root.join(".codex"),
        &root.join("policy.json"), &root.join("rules.md"), record, &record["tasks"][0],
        &[native_codex_worker(), native_claude_worker()], &[], None,
        &json!({"workspaceRoot":root,"globalRoot":root})).unwrap().job["tasks"][0].clone();
    assert_eq!(routed(&record)["adapter"], "codex");
    fs::write(root.join("agents/fixture.agent.md"),
        "---\nname: fixture\nextends: worker\ncapabilities: [model]\n---\n# Free\n").unwrap();
    let task = routed(&record);
    assert_eq!(task["adapter"], "claude");
    assert_eq!(task["routing"]["provider"], "anthropic");
}
#[test]
fn claude_worker_keeps_project_agents_md_context() {
    let fixture = fixture();
    let root = &fixture.0;
    let db = root.join("relay.sqlite");
    let mut record = job(root);
    record["tasks"][0]["agentName"] = json!("implementation");
    save(&db, &record);
    // Project Context requires a canonical Git root, as for Codex.
    assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(root).status().unwrap().success());
    let layers = native_codex_managed_prompt(&db, &record, &record["tasks"][0], root,
        &WorkerContextRoots::isolated(root)).unwrap();
    assert!(layers.references.iter().any(|r| r["kind"] == "context"
        && r["path"].as_str().is_some_and(|p| p.ends_with("/AGENTS.md"))), "{:?}", layers.references);
}
