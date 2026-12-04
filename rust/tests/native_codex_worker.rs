use agents_relay_rust2::reconciler_context::WorkerContextRoots;
// Disposable fake Codex provider: successful exit is not Graph success.
use agents_relay_rust2::{
    native_codex_execution::{execute_claimed_codex, native_codex_managed_prompt},
    relay_store::SQLiteRelayStore,
};
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
fn fixture() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "r2-owned-codex-{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        NEXT.fetch_add(1, Ordering::Relaxed),
    ));
    fs::create_dir_all(root.join("agents")).unwrap();
    fs::create_dir_all(root.join(".codex")).unwrap();
    fs::write(root.join("AGENTS.md"), "Fixture GLOBAL AGENTS").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("AGENTS.md"), root.join(".codex/AGENTS.md")).unwrap();
    fs::write(root.join("agents/fixture.agent.md"),
         "---\nname: fixture\nextends: worker\ncapabilities: [model, local_repo]\n---\n# Test-only real Agent contract\n").unwrap();
    root
}
fn job(root: &PathBuf) -> Value {
    json!({"id":"9001","repository":"fixture","projectRoot":root,
        "title":"Owned Codex false success regression","state":"ACTIVE",
        "prNumber":0,"createdAt":"2026-11-21T00:00:00Z",
        "updatedAt":"2026-11-21T00:00:00Z",
        "plans":[],"tasks":[{
            "id":"9002","jobId":"9001","kind":"work","adapter":"codex",
            "agentName":"fixture","state":"QUEUED","attempt":1,"maxAttempts":3,
            "executionId":"test-source-generation-1","leaseOwner":"unit-lease",
            "leaseExpiresAt":"2099-01-01T00:00:00Z",
            "executionHistory":[{"id":"test-source-generation-1","attempt":1}],
            "routing":{"provider":"openai","model":"test-owned"},
            "input":"Test-only Worker prompt; do not modify any source",
            "output":{"kind":"file","path":root.join("out.json")},
            "createdAt":"2026-11-21T00:00:00Z",
            "updatedAt":"2026-11-21T00:00:00Z"}]})
}
#[test]
fn codex_port_refuses_to_launch_without_authentic_leased_graph_generation() {
    let root = fixture();
    let db = root.join("relay.sqlite");
    let mut record = job(&root);
    let store = SQLiteRelayStore::open(&db, Some("9001")).unwrap();
    store.save_job(&record).unwrap();
    store.close().unwrap();
    let executable = PathBuf::from("/bin/sh");
    record["tasks"][0]["executionId"] = Value::Null;
    let error = execute_claimed_codex(
        &db,
        &record,
        &record["tasks"][0],
        &executable,
        &root,
        &WorkerContextRoots::isolated(&root),
    )
    .unwrap_err();
    assert!(error.contains("committed Task lease"), "{error}");
    let store = SQLiteRelayStore::open_without_claim_reset(&db, Some("9001")).unwrap();
    let saved = store.load_job("9001").unwrap().unwrap();
    assert_eq!(saved["tasks"][0]["state"], "QUEUED");
    assert_eq!(saved["tasks"][0]["attempt"], 1);
    drop(store);
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn native_codex_uses_trusted_managed_prompt_and_correlated_event_contract() {
    let root = fixture();
    let db = root.join("relay.sqlite");
    let record = job(&root);
    let store = SQLiteRelayStore::open(&db, Some("9001")).unwrap();
    store.save_job(&record).unwrap();
    store.close().unwrap();
    let layers = native_codex_managed_prompt(
        &db,
        &record,
        &record["tasks"][0],
        &root,
        &WorkerContextRoots::isolated(&root),
    )
    .expect("managed prompt must resolve real Agent and task binding");
    let prompt = layers.user.clone();
    assert!(prompt.contains("job/9001/task/9002/execution/test-source-generation-1"));
    assert!(prompt.contains("Follow the trusted System <execution-bootstrap> block"));
    assert!(!prompt.contains("Load Task Context:"));
    assert!(!prompt.contains("Start (initial execution only):"));
    assert!(layers.system.contains("<execution-bootstrap>\n"));
    assert!(layers.system.contains("Load Task Context:"));
    assert!(layers.system.contains("Start (initial execution only):"));
    assert!(!prompt.contains("reply.completed"));
    assert!(layers.system.contains("task.started"));
    assert!(layers.system.contains("task.progress"));
    assert!(layers.system.contains("Event Task Completion Contract"));
    assert!(layers.system.contains("# Test-only real Agent contract"));
    assert!(!prompt.contains("# Test-only real Agent contract"));
    assert!(layers
        .references
        .iter()
        .all(|r| r["kind"] == "startup-contract"
            || r["kind"] == "contract"
            || r["kind"] == "context"
            || r["kind"] == "skill"));
    assert!(layers
        .references
        .iter()
        .any(|r| r["kind"] == "startup-contract"
            && r["path"]
                .as_str()
                .is_some_and(|p| p.ends_with("/worker-lifecycle.md"))));
    assert!(layers.references.iter().any(|r| r["path"]
        .as_str()
        .is_some_and(|p| p.ends_with("/event-task-completion.md"))));
    assert!(!prompt.starts_with("Test-only Worker prompt"));
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn implementation_worker_loads_declared_project_agents_md_but_fixture_worker_does_not() {
    let root = fixture();
    let db = root.join("relay.sqlite");
    let mut record = job(&root);
    let store = SQLiteRelayStore::open(&db, Some("9001")).unwrap();
    store.save_job(&record).unwrap();
    store.close().unwrap();

    // The ordinary fixture Agent explicitly extends Worker; that is not an
    // instruction to load directory Context on every Task.
    let fixture_prompt = native_codex_managed_prompt(
        &db,
        &record,
        &record["tasks"][0],
        &root,
        &WorkerContextRoots::isolated(&root),
    )
    .unwrap();
    assert!(!fixture_prompt
        .references
        .iter()
        .any(|r| r["kind"] == "context"));
    assert!(!fixture_prompt.user.contains("Fixture GLOBAL AGENTS"));

    // Default Implementation declares project AGENTS.md by name.
    record["tasks"][0]["agentName"] = json!("implementation");
    let implementation = native_codex_managed_prompt(
        &db,
        &record,
        &record["tasks"][0],
        &root,
        &WorkerContextRoots::isolated(&root),
    )
    .unwrap();
    assert!(implementation.user.contains("Fixture GLOBAL AGENTS"));
    assert!(!implementation.system.contains("Fixture GLOBAL AGENTS"));
    assert!(implementation
        .references
        .iter()
        .any(|r| r["kind"] == "context"
            && r["path"]
                .as_str()
                .is_some_and(|p| p.ends_with("/AGENTS.md"))));

    fs::remove_file(root.join("AGENTS.md")).unwrap();
    let missing = native_codex_managed_prompt(
        &db,
        &record,
        &record["tasks"][0],
        &root,
        &WorkerContextRoots::isolated(&root),
    )
    .unwrap_err();
    assert!(
        missing.contains("Missing required project Context"),
        "{missing}"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(unix)]
fn native_codex_worker_gets_unrestricted_access_without_approval_prompts() {
    use std::os::unix::fs::PermissionsExt;
    let root = fixture();
    let db = root.join("relay.sqlite");
    let capture = root.join("codex-argv.txt");
    let executable = root.join("fake-codex-argv");
    fs::write(&executable,format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nprintf '{{\"type\":\"turn.completed\"}}\\n'\nexit 0\n",capture.display())).unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    let record = job(&root);
    let store = SQLiteRelayStore::open(&db, Some("9001")).unwrap();
    store.save_job(&record).unwrap();
    store.close().unwrap();
    let failure = execute_claimed_codex(
        &db,
        &record,
        &record["tasks"][0],
        &executable,
        &root,
        &WorkerContextRoots::isolated(&root),
    )
    .expect_err("provider exit without terminal Graph event is not success");
    assert!(
        failure.contains("without verified Task terminal event"),
        "{failure}"
    );
    let args = fs::read_to_string(&capture).unwrap();
    let argv: Vec<&str> = args.lines().collect();
    assert_eq!(argv.first(), Some(&"exec"));
    assert!(argv.contains(&"--json"), "{argv:?}");
    assert_eq!(
        argv.iter()
            .filter(|&&v| v == "--dangerously-bypass-approvals-and-sandbox")
            .count(),
        1,
        "{argv:?}"
    );
    assert!(!argv.contains(&"--sandbox"), "{argv:?}");
    assert!(!argv.contains(&"workspace-write"), "{argv:?}");
    assert!(
        !argv.contains(&"sandbox_workspace_write.network_access=true"),
        "{argv:?}"
    );
    assert_eq!(argv.iter().filter(|&&v| v == "-m").count(), 1, "{argv:?}");
    drop(failure);
    fs::remove_dir_all(root).unwrap();
}
#[test]
#[cfg(unix)]
fn successful_codex_cli_exit_cannot_fabricate_graph_task_completion() {
    use std::os::unix::fs::PermissionsExt;
    let root = fixture();
    let db = root.join("relay.sqlite");
    let script = root.join("fake-native-codex");
    fs::write(
        &script,
        "#!/bin/sh\nprintf '{\"type\":\"turn.completed\"}\\n'\nexit 0\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let record = job(&root);
    let store = SQLiteRelayStore::open(&db, Some("9001")).unwrap();
    store.save_job(&record).unwrap();
    store.close().unwrap();
    let failure = execute_claimed_codex(
        &db,
        &record,
        &record["tasks"][0],
        &script,
        &root,
        &WorkerContextRoots::isolated(&root),
    )
    .unwrap_err();
    assert!(
        failure.contains("without verified Task terminal event"),
        "{failure}"
    );
    let store = SQLiteRelayStore::open_without_claim_reset(&db, Some("9001")).unwrap();
    let persisted = store.load_job("9001").unwrap().unwrap();
    assert_eq!(persisted["tasks"][0]["state"], "QUEUED");
    assert_eq!(
        persisted["tasks"][0]["executionId"],
        "test-source-generation-1"
    );
    assert_eq!(persisted["tasks"][0]["attempt"], 1);
    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn codex_review_handoff_requires_exact_live_host_binding_not_completion() {
    use agents_relay_rust2::native_codex_execution::valid_codex_review_handoff;
    use serde_json::json;
    let run = "actual-model-generation";
    let valid = json!({"state":"AWAITING_DECISION",
        "interactiveInvocation":{"status":"awaiting_decision",
          "executionId":run,"invocationId":run,"revision":run}});
    assert!(valid_codex_review_handoff(&valid, run));
    assert!(!valid_codex_review_handoff(&valid, "different-generation"));
    for state in ["RUNNING", "QUEUED", "SUCCEEDED", "FAILED"] {
        let mut changed = valid.clone();
        changed["state"] = json!(state);
        assert!(!valid_codex_review_handoff(&changed, run));
    }
    for field in ["status", "executionId", "invocationId", "revision"] {
        let mut changed = valid.clone();
        changed["interactiveInvocation"][field] = json!("unknown");
        assert!(!valid_codex_review_handoff(&changed, run));
    }
}

#[test]
#[cfg(unix)]
fn long_stdout_preserves_real_graph_completion_and_thread_identity() {
    use agents_relay_rust2::{
        events::event_for, execution_event_identity::execution_event_source,
        native_worker_event_ingress::apply_verified_worker_event,
    };
    use std::{
        os::unix::fs::PermissionsExt,
        path::Path,
        time::{Duration, Instant},
    };
    let root = fixture();
    let db = root.join("relay.sqlite");
    let script = root.join("fake-native-codex");
    let thread_id = "38f84f9e-410d-4e36-96e0-a420594a102d";
    let execution = "test-source-generation-1";
    fs::write(&script,format!(r#"#!/bin/sh
set -e
printf '%s\n' '{{"type":"thread.started","thread_id":"{thread_id}"}}'
awk 'BEGIN {{printf "{{\"type\":\"item.completed\",\"item\":{{\"type\":\"agent_message\",\"text\":\""; for(i=0;i<3100000;i++)printf "x"; print "\"}}}}"}}'
touch ready
i=0
while [ ! -f done ] && [ "$i" -lt 150 ]; do sleep 0.1; i=$((i+1)); done
[ -f done ]
printf '%s\n' '{{"type":"turn.completed"}}'
"#)).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let record = job(&root);
    let store = SQLiteRelayStore::open(&db, Some("9001")).unwrap();
    store.save_job(&record).unwrap();
    store.close().unwrap();
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            execute_claimed_codex(
                &db,
                &record,
                &record["tasks"][0],
                &script,
                &root,
                &WorkerContextRoots::isolated(&root),
            )
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let store = SQLiteRelayStore::open_without_claim_reset(&db, Some("9001")).unwrap();
            let saved = store.load_job("9001").unwrap().unwrap();
            if root.join("ready").exists() && saved["tasks"][0]["threadId"] == thread_id {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Worker did not drain long stdout"
            );
            std::thread::sleep(Duration::from_millis(30));
        }
        let source = json!({"id":execution_event_source("9001","9002",execution),
            "agent":"fixture","component":"agents-relay"});
        let graph = Path::new(env!("CARGO_MANIFEST_DIR")).join("../workflow");
        let started = event_for(
            "9001",
            "9002",
            None,
            "task.started",
            "started",
            "fixture Graph start",
            None,
            None,
            Some(source.clone()),
        );
        let completed = event_for(
            "9001",
            "9002",
            None,
            "task.completed",
            "completed",
            "fixture Graph completion",
            None,
            None,
            Some(source),
        );
        apply_verified_worker_event(&db, &graph, "9001", "9002", execution, &started).unwrap();
        apply_verified_worker_event(&db, &graph, "9001", "9002", execution, &completed).unwrap();
        fs::write(root.join("done"), "done").unwrap();
        worker
            .join()
            .unwrap()
            .expect("long stdout must not override durable completion");
    });
    let store = SQLiteRelayStore::open_without_claim_reset(&db, Some("9001")).unwrap();
    let saved = store.load_job("9001").unwrap().unwrap();
    assert_eq!(saved["tasks"][0]["state"], "SUCCEEDED");
    assert_eq!(saved["tasks"][0]["threadId"], thread_id);
    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(unix)]
fn missing_terminal_resumes_same_thread_and_original_execution_then_accepts_graph_completion() {
    use agents_relay_rust2::{
        events::event_for, execution_event_identity::execution_event_source,
        native_worker_event_ingress::apply_verified_worker_event,
    };
    use std::{
        os::unix::fs::PermissionsExt,
        path::Path,
        time::{Duration, Instant},
    };
    let root = fixture();
    let db = root.join("relay.sqlite");
    let script = root.join("fake-native-codex");
    let thread_id = "38f84f9e-410d-4e36-96e0-a420594a102d";
    let execution = "test-source-generation-1";
    fs::write(
        &script,
        format!(
            r#"#!/bin/sh
set -e
printf '%s\n' '{{"type":"thread.started","thread_id":"{thread_id}"}}'
if [ ! -f first ]; then
  touch first
else
  printf '%s\n' "$@" > resume-argv
  touch resumed
  i=0
  while [ ! -f done ] && [ "$i" -lt 150 ]; do sleep 0.1; i=$((i+1)); done
  [ -f done ]
fi
printf '%s\n' '{{"type":"turn.completed"}}'
"#
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let record = job(&root);
    let store = SQLiteRelayStore::open(&db, Some("9001")).unwrap();
    store.save_job(&record).unwrap();
    store.close().unwrap();
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            execute_claimed_codex(
                &db,
                &record,
                &record["tasks"][0],
                &script,
                &root,
                &WorkerContextRoots::isolated(&root),
            )
        });
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let store = SQLiteRelayStore::open_without_claim_reset(&db, Some("9001")).unwrap();
            let saved = store.load_job("9001").unwrap().unwrap();
            let process = store
                .load_execution_process("9001", "9002", execution)
                .unwrap();
            if root.join("resumed").exists()
                && saved["tasks"][0]["threadId"] == thread_id
                && process.is_some_and(|p| p["endedAt"].is_null())
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Worker did not resume original thread"
            );
            std::thread::sleep(Duration::from_millis(30));
        }
        let args = fs::read_to_string(root.join("resume-argv")).unwrap();
        assert!(args.lines().any(|a| a == "resume"));
        assert!(args.lines().any(|a| a == thread_id));
        assert!(args.contains("ORIGINAL execution identity"));
        assert!(!args.contains("## Verified references (no hash validation)"));
        assert!(args.contains("# Execution binding"));
        assert!(args.contains("agents-relay task complete"));
        assert!(args.contains(execution));
        let source = json!({"id":execution_event_source("9001","9002",execution),
            "agent":"fixture","component":"agents-relay"});
        let graph = Path::new(env!("CARGO_MANIFEST_DIR")).join("../workflow");
        for (kind, stage) in [("task.started", "started"), ("task.completed", "completed")] {
            let event = event_for(
                "9001",
                "9002",
                None,
                kind,
                stage,
                "fixture Graph event",
                None,
                None,
                Some(source.clone()),
            );
            apply_verified_worker_event(&db, &graph, "9001", "9002", execution, &event).unwrap();
        }
        fs::write(root.join("done"), "done").unwrap();
        worker
            .join()
            .unwrap()
            .expect("corrective turn should accept verified Graph result");
    });
    let store = SQLiteRelayStore::open_without_claim_reset(&db, Some("9001")).unwrap();
    let saved = store.load_job("9001").unwrap().unwrap();
    assert_eq!(saved["tasks"][0]["state"], "SUCCEEDED");
    assert_eq!(saved["tasks"][0]["attempt"], 1);
    assert_eq!(saved["tasks"][0]["threadId"], thread_id);
    assert!(store
        .load_execution_process("9001", "9002", execution)
        .unwrap()
        .unwrap()["endedAt"]
        .is_string());
    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(unix)]
fn terminal_recovery_is_bounded_and_never_fabricates_completion() {
    use std::os::unix::fs::PermissionsExt;
    let root = fixture();
    let db = root.join("relay.sqlite");
    let script = root.join("fake-native-codex");
    fs::write(
        &script,
        r#"#!/bin/sh
set -e
echo run >> launches
printf '%s\n' '{"type":"thread.started","thread_id":"38f84f9e-410d-4e36-96e0-a420594a102d"}'
printf '%s\n' '{"type":"turn.completed"}'
"#,
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let record = job(&root);
    let store = SQLiteRelayStore::open(&db, Some("9001")).unwrap();
    store.save_job(&record).unwrap();
    store.close().unwrap();
    let failure = execute_claimed_codex(
        &db,
        &record,
        &record["tasks"][0],
        &script,
        &root,
        &WorkerContextRoots::isolated(&root),
    )
    .unwrap_err();
    assert!(
        failure.contains("without verified Task terminal event"),
        "{failure}"
    );
    assert_eq!(
        fs::read_to_string(root.join("launches"))
            .unwrap()
            .lines()
            .count(),
        3
    );
    let store = SQLiteRelayStore::open_without_claim_reset(&db, Some("9001")).unwrap();
    let saved = store.load_job("9001").unwrap().unwrap();
    assert_eq!(saved["tasks"][0]["state"], "QUEUED");
    assert_eq!(saved["tasks"][0]["attempt"], 1);
    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn corrective_turn_requires_clean_thread_bound_normal_completion() {
    use agents_relay_rust2::native_codex_thread::CodexTurnFacts;
    let thread = "38f84f9e-410d-4e36-96e0-a420594a102d";
    for (events, eligible) in [
        (vec![json!({"type":"turn.completed"})], true),
        (
            vec![
                json!({"type":"item.started","item":{"id":"tool","type":"command_execution"}}),
                json!({"type":"turn.completed"}),
            ],
            false,
        ),
        (
            vec![json!({"type":"turn.failed","error":{"message":"failed"}})],
            false,
        ),
        (vec![], false),
        (
            vec![
                json!({"type":"turn.completed"}),
                json!({"type":"turn.completed"}),
            ],
            false,
        ),
    ] {
        let mut facts = CodexTurnFacts::new();
        facts.observe(&json!({"type":"thread.started","thread_id":thread}).to_string());
        for event in events {
            facts.observe(&event.to_string());
        }
        assert_eq!(facts.safe_terminal_continuation(thread), eligible);
        assert!(!facts.safe_terminal_continuation("wrong-thread"));
    }
}

#[test]
#[cfg(unix)]
fn terminal_arriving_after_process_exit_prevents_corrective_turn() {
    use agents_relay_rust2::{
        events::event_for, execution_event_identity::execution_event_source,
        native_worker_event_ingress::apply_verified_worker_event,
    };
    use std::{
        os::unix::fs::PermissionsExt,
        path::Path,
        time::{Duration, Instant},
    };
    let root = fixture();
    let db = root.join("relay.sqlite");
    let script = root.join("fake-native-codex");
    let execution = "test-source-generation-1";
    fs::write(
        &script,
        r#"#!/bin/sh
set -e
echo run >> launches
printf '%s\n' '{"type":"thread.started","thread_id":"38f84f9e-410d-4e36-96e0-a420594a102d"}'
printf '%s\n' '{"type":"turn.completed"}'
"#,
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let record = job(&root);
    let store = SQLiteRelayStore::open(&db, Some("9001")).unwrap();
    store.save_job(&record).unwrap();
    store.close().unwrap();
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            execute_claimed_codex(
                &db,
                &record,
                &record["tasks"][0],
                &script,
                &root,
                &WorkerContextRoots::isolated(&root),
            )
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let store = SQLiteRelayStore::open_without_claim_reset(&db, Some("9001")).unwrap();
            if store
                .load_execution_process("9001", "9002", execution)
                .unwrap()
                .is_some_and(|p| p["endedAt"].is_string())
            {
                break;
            }
            assert!(Instant::now() < deadline, "original process never ended");
            std::thread::sleep(Duration::from_millis(20));
        }
        let source = json!({"id":execution_event_source("9001","9002",execution),
            "agent":"fixture","component":"agents-relay"});
        let graph = Path::new(env!("CARGO_MANIFEST_DIR")).join("../workflow");
        for (kind, stage) in [("task.started", "started"), ("task.completed", "completed")] {
            let event = event_for(
                "9001",
                "9002",
                None,
                kind,
                stage,
                "delayed Graph event",
                None,
                None,
                Some(source.clone()),
            );
            apply_verified_worker_event(&db, &graph, "9001", "9002", execution, &event).unwrap();
        }
        worker
            .join()
            .unwrap()
            .expect("late correlated terminal should settle normally");
    });
    assert_eq!(
        fs::read_to_string(root.join("launches"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(unix)]
fn corrective_quota_without_thread_cannot_claim_execution_had_no_effects() {
    use std::os::unix::fs::PermissionsExt;
    let root = fixture();
    let db = root.join("relay.sqlite");
    let script = root.join("fake-native-codex");
    fs::write(&script,r#"#!/bin/sh
set -e
if [ ! -f first ]; then
  touch first
  printf '%s\n' '{"type":"thread.started","thread_id":"38f84f9e-410d-4e36-96e0-a420594a102d"}'
  printf '%s\n' '{"type":"item.completed","item":{"id":"a","type":"command_execution","status":"completed"}}'
  printf '%s\n' '{"type":"turn.completed"}'
else
  printf '%s\n' '{"type":"turn.failed","error":{"message":"rate limit exceeded"}}'
  exit 1
fi
"#).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let record = job(&root);
    let store = SQLiteRelayStore::open(&db, Some("9001")).unwrap();
    store.save_job(&record).unwrap();
    store.close().unwrap();
    let failure = execute_claimed_codex(
        &db,
        &record,
        &record["tasks"][0],
        &script,
        &root,
        &WorkerContextRoots::isolated(&root),
    )
    .unwrap_err();
    assert_eq!(failure, "rate limit exceeded");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn recovered_model_worker_delivers_new_assignment_and_binding_on_both_thread_routes(){
    use agents_relay_rust2::native_codex_thread::{build_codex_turn_args,compatible_thread,worker_turn_layers,thread_route};
    let root=fixture();let db=root.join("relay.sqlite");
    let mut record=job(&root);
    let route=json!({"provider":"neo-local","model":"neo","profile":"neo"});
    let thread="11111111-2222-4333-8444-555555555555";
    let task=&mut record["tasks"][0];
    task["routing"]=route.clone();
    task["threadId"]=json!(thread);
    task["threadRoute"]=thread_route(&route);
    task["attempt"]=json!(2);
    task["executionId"]=json!("new-execution");
    task["executionHistory"]=json!([{"id":"old-execution","attempt":1},
       {"id":"new-execution","attempt":2,"recovery":{"source":"operator","input":"Continue from existing cut",
       "previousExecutionId":"old-execution","failureReason":"review interrupted"}}]);
    let store=SQLiteRelayStore::open(&db,Some("9001")).unwrap();
    store.save_job(&record).unwrap();store.close().unwrap();
    let task=&record["tasks"][0];
    let layers=native_codex_managed_prompt(&db,&record,task,&root,&WorkerContextRoots::isolated(&root)).unwrap();
    assert!(layers.user.contains("Continue from existing cut"));
    assert!(layers.user.contains("job/9001/task/9002/execution/new-execution"));
    assert!(!layers.user.contains("Test-only Worker prompt; do not modify any source"));
    for r in [route.clone(),json!({"provider":"neo-local","model":"another-model","profile":"neo"})]{
        let resume=compatible_thread(task,&r);
        let current=worker_turn_layers(task,&r,&root,&layers,None);
        let args=build_codex_turn_args(&r,root.to_str().unwrap(),resume,&current).unwrap();
        let prompt=args.last().unwrap();
        assert!(prompt.contains("Continue from existing cut"));
        assert!(prompt.contains("job/9001/task/9002/execution/new-execution"));
        assert_eq!(prompt.contains("# Test-only real Agent contract"),resume.is_none());
        assert_eq!(args.iter().any(|a|a=="resume"),resume.is_some());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn compatible_worker_recovery_compacts_every_profile_without_context_receipt() {
    use agents_relay_rust2::native_codex_thread::{build_codex_turn_args,worker_turn_layers,thread_route};
    let root=fixture();let db=root.join("relay.sqlite");
    let mut record=job(&root);
    let thread="11111111-2222-4333-8444-555555555555";
    let task=&mut record["tasks"][0];
    task["title"]=json!("INITIAL_ASSIGNMENT_TITLE");
    task["threadId"]=json!(thread);
    task["attempt"]=json!(2);
    task["executionId"]=json!("new-execution");
    task["executionHistory"]=json!([{"id":"old-execution","attempt":1},
       {"id":"new-execution","attempt":2,"recovery":{"source":"operator","input":"Continue from existing cut",
       "previousExecutionId":"old-execution","failureReason":"review interrupted"}}]);
    let store=SQLiteRelayStore::open(&db,Some("9001")).unwrap();
    store.save_job(&record).unwrap();store.close().unwrap();
    let roots=WorkerContextRoots::isolated(&root);
    let layers=native_codex_managed_prompt(&db,&record,&record["tasks"][0],&root,&roots).unwrap();
    for route in [json!({"provider":"neo-local","model":"neo","profile":"neo"}),
                  json!({"provider":"openai","model":"gpt-6-sol","profile":"sol"}),
                  json!({"provider":"openai","model":"gpt-6-luna"}),
                  json!({"provider":"custom","model":"local","profile":"local"})] {
        let task=&mut record["tasks"][0];
        task["threadRoute"]=thread_route(&route);
        task["routing"]=route.clone();
        let current=worker_turn_layers(task,&route,&root,&layers,None);
        let args=build_codex_turn_args(&route,root.to_str().unwrap(),Some(thread),&current).unwrap();
        let prompt=args.last().unwrap();
        assert!(prompt.contains("Continue from existing cut"));
        assert!(prompt.contains("job/9001/task/9002/execution/new-execution"));
        assert!(!prompt.contains("INITIAL_ASSIGNMENT_TITLE"));
        assert!(!prompt.contains("## Verified references"));
        assert!(!prompt.contains("Test-only real Agent contract"));
        if route["profile"]=="neo"{
            assert!(prompt.contains("<execution-bootstrap>"));
            assert!(prompt.contains("task.started"));
            assert!(prompt.contains("NEW execution binding"));
            assert!(prompt.len()<layers.system.len()+layers.user.len());
        }else{
            assert!(args.iter().any(|a|a.starts_with("developer_instructions=")&&a.contains("Test-only real Agent contract")&&a.contains("new-execution")));
        }
        let corrective=worker_turn_layers(task,&route,&root,&layers,Some("Corrective terminal turn"));
        assert!(corrective.user.contains("Corrective terminal turn"));
        assert!(!corrective.user.contains("Continue from existing cut"));
        assert!(corrective.user.contains("new-execution"));
        // Missing or stale legacy receipts do not alter the resume prompt.
        for receipt in [Value::Null,json!({"threadId":thread,"route":thread_route(&route),"fingerprint":"old-policy"})]{
            task["promptContextReceipt"]=receipt;
            let same=worker_turn_layers(task,&route,&root,&layers,None);
            assert_eq!(same.system,current.system);
            assert_eq!(same.user,current.user);
        }
        task["threadRoute"]=json!({"provider":"other","model":"other","profile":""});
        let fresh=worker_turn_layers(task,&route,&root,&layers,None);
        assert!(fresh.user.contains("NEW Codex thread"));
        assert!(fresh.user.contains("INITIAL_ASSIGNMENT_TITLE"));
        assert_eq!(fresh.system,layers.system);
    }
    // Changed on-disk agent content is re-resolved, not frozen by a receipt.
    fs::write(root.join("agents/fixture.agent.md"),"---\nname: fixture\nextends: worker\ncapabilities: [model, local_repo]\n---\n# REVISED_ROLE\n").unwrap();
    let changed=native_codex_managed_prompt(&db,&record,&record["tasks"][0],&root,&roots).unwrap();
    assert!(changed.system.contains("REVISED_ROLE"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn all_continuation_operations_use_generic_assignment_on_every_profile(){
    use agents_relay_rust2::native_codex_thread::{build_codex_turn_args,worker_turn_layers,thread_route};
    let root=fixture();let db=root.join("relay.sqlite");let record=job(&root);
    let store=SQLiteRelayStore::open(&db,Some("9001")).unwrap();
    store.save_job(&record).unwrap();store.close().unwrap();
    let roots=WorkerContextRoots::isolated(&root);
    let thread="11111111-2222-4333-8444-555555555555";
    let original=&record["tasks"][0];
    for (kind,heading) in [("rerun","Rerun"),("targeted","Revision"),("revalidate","Revision"),("retry","Retry"),("resume","Resume")] {
        let mut task=original.clone();
        task["executionId"]=json!("new-continuation");
        task["title"]=json!("FIRST_ASSIGNMENT_TITLE");
        task["input"]=json!(json!({"taskInput":"ORIGINAL_OBJECTIVE_DO_NOT_REPLAY","instructionInput":"NEW_REQUEST_SENTINEL"}).to_string());
        task["threadId"]=json!(thread);
        if matches!(kind,"rerun"|"targeted"|"revalidate"){
            task["revision"]=json!({"kind":kind,"originalTaskId":"123"});
        }else{
            task["executionHistory"]=json!([{"id":"old-execution","recovery":{"input":"STALE_REQUEST"}},{"id":"new-continuation","recovery":{"source":if kind=="resume"{"resume"}else{"operator"},"input":"NEW_REQUEST_SENTINEL","failureReason":"previous interrupted execution"}}]);
        }
        for route in [json!({"provider":"neo-local","model":"neo","profile":"neo"}),json!({"provider":"openai","model":"gpt-6-sol","profile":"sol"}),json!({"provider":"openai","model":"gpt-6-luna"})]{
            task["routing"]=route.clone();task["threadRoute"]=thread_route(&route);
            let layers=native_codex_managed_prompt(&db,&record,&task,&root,&roots).unwrap();
            for receipt in [Value::Null,json!({"threadId":thread,"route":thread_route(&route),"fingerprint":"stale"})]{
                task["promptContextReceipt"]=receipt;
                let current=worker_turn_layers(&task,&route,&root,&layers,None);
                let args=build_codex_turn_args(&route,root.to_str().unwrap(),Some(thread),&current).unwrap();
                let prompt=args.last().unwrap();
                assert!(prompt.contains(&format!("# {heading} assignment")));
                assert_eq!(prompt.matches("NEW_REQUEST_SENTINEL").count(),1);
                assert!(!prompt.contains("ORIGINAL_OBJECTIVE_DO_NOT_REPLAY"));
                assert!(!prompt.contains("FIRST_ASSIGNMENT_TITLE"));
                assert!(!prompt.contains("STALE_REQUEST"));
                assert!(prompt.contains("job/9001/task/9002/execution/new-continuation"));
            }
        }
    }
    // The actual pause->resume mutation must feed the same assignment builder.
    let paused=json!({"id":"1","state":"ACTIVE","pause":{"generation":1},"tasks":[{"id":"2","attempt":1,"maxAttempts":3,"pausedExecution":{"id":"old","attempt":1},"state":"QUEUED"}]});
    let mut resumed=agents_relay_rust2::job_pause::resume_job(&paused).unwrap();
    let task=&mut resumed["tasks"][0]; let mut entry=json!({"id":"new","attempt":2});
    agents_relay_rust2::task_actions::claim_recovery(task,&mut entry);
    task["executionId"]=json!("new");task["executionHistory"]=json!([entry]);
    assert!(agents_relay_rust2::managed_worker_input::continuation_assignment(task).unwrap().starts_with("# Resume assignment"));
    fs::remove_dir_all(root).unwrap();
}


#[test]
fn project_run_workers_and_recovery_helpers_do_not_load_implementation_context() {
    let root=fixture();let db=root.join("relay.sqlite");
    fs::write(root.join("AGENTS.md"),"IMPLEMENTATION_ONLY_CONTEXT_SENTINEL").unwrap();
    fs::write(root.join("agents/fixture.agent.md"),
        "---\nname: fixture\nextends: worker\ncontexts: [AGENTS.md]\ncapabilities: [model, local_repo]\n---\n# Test-only real Agent contract\n").unwrap();
    let mut record=job(&root);
    let store=SQLiteRelayStore::open(&db,Some("9001")).unwrap();
    store.save_job(&record).unwrap();store.close().unwrap();
    let roots=WorkerContextRoots::isolated(&root);
    let implementation=native_codex_managed_prompt(&db,&record,&record["tasks"][0],&root,&roots).unwrap();
    assert!(implementation.user.contains("IMPLEMENTATION_ONLY_CONTEXT_SENTINEL"));
    assert!(implementation.references.iter().any(|r|r["kind"]=="context"));
    record["graphStartContext"]=json!({"projectRoot":root,"workspaceRoot":root.parent()});
    let run=native_codex_managed_prompt(&db,&record,&record["tasks"][0],&root,&roots).unwrap();
    assert!(!run.user.contains("IMPLEMENTATION_ONLY_CONTEXT_SENTINEL"));
    assert!(!run.references.iter().any(|r|r["kind"]=="context"));
    assert!(run.system.contains("Test-only real Agent contract"));
    assert!(run.system.contains("<contracts>"));
    fs::remove_dir_all(root).unwrap();
}
