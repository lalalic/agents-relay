// Review Graph and execution ownership actions through one authoritative
// SQLite Job, including revision invalidation and stale verdict suppression.
use agents_relay_rust2::{
    reconciler_review_base::{ReconcilerReviewBase,ReviewBaseHost},
    reconciler_runtime_base::RuntimeBaseStore,
    relay_store::SQLiteRelayStore,
};
use serde_json::{json,Value};
use std::{path::{Path,PathBuf},sync::{Arc,Mutex},time::{SystemTime,UNIX_EPOCH}};
struct ReviewSqliteHost{file:PathBuf,emitted:Mutex<Vec<Value>>}
impl ReviewSqliteHost{
    fn store(&self)->SQLiteRelayStore{SQLiteRelayStore::open(&self.file,Some("41")).unwrap()}
}
impl RuntimeBaseStore for ReviewSqliteHost{
    fn load_job(&self,id:&str)->Result<Value,String>{
        self.store().load_job(id)?.ok_or("No SQLite Job".into())
    }
    fn mutate_job(&self,id:&str,mutation:&mut dyn FnMut(Value)->Result<Value,String>)
        ->Result<Value,String>{self.store().mutate_job(id,mutation)}
    fn reconcile(&self,id:&str)->Result<Value,String>{self.load_job(id)}
    fn emit(&self,event:&Value)->Result<(),String>{
        self.emitted.lock().unwrap().push(event.clone());Ok(())
    }
}
impl ReviewBaseHost for ReviewSqliteHost{
    fn launch(&self,_job:&Value,_task:&Value)->Result<(),String>{Ok(())}
}
#[test]
fn stale_premerge_reviewer_is_cancelled_atomically_without_accepting_old_events(){
    let suffix=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir=std::env::temp_dir().join(format!("rust2-review-base-{}-{suffix}",std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let host=Arc::new(ReviewSqliteHost{file:dir.join("review.sqlite"),
        emitted:Mutex::new(vec![])});
    let stamp="2026-11-18T09:00:00Z";
    let job=json!({"id":"41","repository":"fixture","prNumber":0,
        "state":"ACTIVE","headSha":"head-new","createdAt":stamp,"updatedAt":stamp,
        "tasks":[{"id":"review-1","jobId":"41","agentName":"job-acceptance-reviewer",
            "kind":"work","state":"QUEUED","adapter":"codex",
            "executionId":"generation-1",
            "reviewHeadSha":"head-old","createdAt":stamp,"updatedAt":stamp,
            "attempt":1,"maxAttempts":3,"dependencies":[],"capabilities":[]}],
        "plans":[],"reviewEnabled":true,
        "review":{"outcome":"pending","headSha":"head-old","taskId":"review-1",
            "evidence":null,"updatedAt":stamp}});
    host.store().save_job(&job).unwrap();
    let graph=Path::new(env!("CARGO_MANIFEST_DIR")).join("../workflow");
    let runtime=ReconcilerReviewBase::new(graph,&dir,&dir,&dir,&dir,
        vec![],json!({"owner":"relay"}),Arc::clone(&host));
    let invalidated=runtime.invalidate_stale_review("41",Some("head-new")).unwrap();
    assert_eq!(invalidated.job["review"]["outcome"],"stale");
    assert_eq!(invalidated.job["tasks"][0]["state"],"CANCELLED");
    let persisted=host.load_job("41").unwrap();
    assert_eq!(persisted["review"]["outcome"],"stale");
    assert_eq!(persisted["tasks"][0]["state"],"CANCELLED");
    assert!(invalidated.cancel_execution_ids.contains(&"generation-1".to_owned()));
    let stale=json!({"version":1,"type":"review.approved","job_id":"41",
        "task_id":"review-1","timestamp":stamp,"status":"succeeded",
        "message":"Old generation approved","data":{"headSha":"head-old"},
        "source":{"id":"old-worker"}});
    let discarded=runtime.apply_review_event(&stale).unwrap();
    assert_eq!(discarded.job,persisted);
    assert_eq!(host.load_job("41").unwrap(),persisted);
    runtime.runtime.close().unwrap();drop(runtime);drop(host);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn final_review_creation_has_canonical_agent_and_single_durable_task(){
    let suffix=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir=std::env::temp_dir().join(format!("rust2-review-create-{}-{suffix}",std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let host=Arc::new(ReviewSqliteHost{file:dir.join("review.sqlite"),
        emitted:Mutex::new(vec![])});
    let stamp="2026-11-18T09:00:00Z";
    let job=json!({"id":"41","repository":"fixture","prNumber":0,
        "state":"ACTIVE","title":"Native Final Review","objective":"Build test",
        "priority":"P2","headSha":"head-immutable", "createdAt":stamp,
        "updatedAt":stamp,"tasks":[{"id":"task1","jobId":"41",
            "agentName":"worker","kind":"work","state":"SUCCEEDED",
            "adapter":"codex","createdAt":stamp,"updatedAt":stamp,
            "dependencies":[],"capabilities":[]}],"plans":[],"reviewEnabled":true});
    host.store().save_job(&job).unwrap();
    let graph=Path::new(env!("CARGO_MANIFEST_DIR")).join("../workflow");
    let runtime=ReconcilerReviewBase::new(graph,&dir,&dir,&dir,&dir,
        vec![],json!({"owner":"relay"}),Arc::clone(&host));
    let created=runtime.ensure_final_review("41",Some("head-immutable")).unwrap();
    let persisted=host.load_job("41").unwrap();
    assert_eq!(persisted["tasks"].as_array().unwrap().len(),2);
    assert_eq!(persisted["tasks"][1]["agentName"],"job-acceptance-reviewer");
    assert_eq!(persisted["tasks"][1]["reviewHeadSha"],"head-immutable");
    assert_eq!(persisted["tasks"][1]["state"],"QUEUED");
    assert!(persisted["tasks"][1]["routing"].is_null());
    assert!(persisted["tasks"][1]["workerSelection"].is_null());
    assert_eq!(persisted["review"]["outcome"],"pending");
    assert_eq!(persisted["review"]["taskId"],persisted["tasks"][1]["id"]);
    assert_eq!(created.events.len(),1);
    assert_eq!(created.events[0]["type"],"review.created");
    assert_eq!(created.events[0]["data"]["agentName"],"job-acceptance-reviewer");
    assert_eq!(host.emitted.lock().unwrap().len(),1);
    // Reconciliation is idempotent: no duplicate reviewer for the same SHA.
    let subsequent=runtime.ensure_final_review("41",Some("head-immutable")).unwrap();
    assert!(subsequent.events.is_empty());
    assert_eq!(host.load_job("41").unwrap()["tasks"].as_array().unwrap().len(),2);
    runtime.runtime.close().unwrap();drop(runtime);drop(host);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn failed_historical_plan_does_not_block_new_sha_review_after_scoped_fix() {
    let suffix=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir=std::env::temp_dir().join(format!("rust2-review-resume-720-{}-{suffix}",std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let host=Arc::new(ReviewSqliteHost{file:dir.join("review.sqlite"),
        emitted:Mutex::new(vec![])});
    let stamp="2026-11-23T00:00:00Z";
    let job=json!({"id":"41","repository":"fixture","prNumber":0,
        "state":"ACTIVE","title":"Job720 Review after Commit",
        "objective":"Guard voice microphone lifecycle", "priority":"P2",
        "headSha":"c99c51f","createdAt":stamp,"updatedAt":stamp,
        "tasks":[
            {"id":"2242","jobId":"41","agentName":"implementation","kind":"work",
                "state":"SUCCEEDED","adapter":"codex","createdAt":stamp,"updatedAt":stamp},
            {"id":"2244","jobId":"41","agentName":"job-acceptance-reviewer","kind":"work",
                "state":"SUCCEEDED","adapter":"codex","reviewHeadSha":"c0a3dcb",
                "threadId":"38f84f9e-410d-4e36-96e0-a420594a102d",
                "createdAt":stamp,"updatedAt":stamp},
            {"id":"2252","jobId":"41","agentName":"troubleshooter","kind":"work",
                "state":"CANCELLED","attempt":1,"recoveryPlanId":"plan-2",
                "createdAt":stamp,"updatedAt":stamp}],
        "plans":[{"id":"plan-1","round":1,"status":"FAILED"},
                 {"id":"plan-2","round":2,"status":"FAILED"}],
        "reviewEnabled":true,"review":{"outcome":"stale","headSha":"c0a3dcb",
            "taskId":"2244","revisionDisposition":"needs-ownership"},
        "reviewRevisionRounds":[{"reviewTaskId":"2244","status":"changes_required",
            "headSha":"c0a3dcb","requestIds":[]}]
    });
    host.store().save_job(&job).unwrap();
    let graph=Path::new(env!("CARGO_MANIFEST_DIR")).join("../workflow");
    let runtime=ReconcilerReviewBase::new(graph,&dir,&dir,&dir,&dir,
        vec![],json!({"owner":"relay"}),Arc::clone(&host));
    let created=runtime.ensure_final_review("41",Some("c99c51f")).unwrap();
    let saved=host.load_job("41").unwrap();
    assert_eq!(saved["tasks"].as_array().unwrap().len(),4,"{saved}");
    let new_review=&saved["tasks"][3];
    assert_eq!(new_review["agentName"],"job-acceptance-reviewer");
    assert_eq!(new_review["reviewHeadSha"],"c99c51f");
    assert_eq!(new_review["threadId"],"38f84f9e-410d-4e36-96e0-a420594a102d",
        "a new independent review generation should resume the previous Reviewer Codex conversation");
    assert_eq!(saved["review"]["outcome"],"pending");
    assert_eq!(saved["plans"][1]["status"],"FAILED");
    assert_eq!(saved["tasks"][2]["state"],"CANCELLED");
    assert_eq!(saved["tasks"][2]["attempt"],1);
    assert_eq!(created.events.len(),1);
    assert_eq!(created.events[0]["type"],"review.created");
    let duplicate=runtime.ensure_final_review("41",Some("c99c51f")).unwrap();
    assert!(duplicate.events.is_empty(),"second review task for unchanged head");
    runtime.runtime.close().unwrap();drop(runtime);drop(host);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn failed_targeted_revision_does_not_create_duplicate_final_review() {
    let suffix=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir=std::env::temp_dir().join(format!("rust2-review-same-head-{}-{suffix}",std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let host=Arc::new(ReviewSqliteHost{file:dir.join("review.sqlite"),emitted:Mutex::new(vec![])});
    let stamp="2026-11-28T00:00:00Z";
    let mut job=json!({"id":"41","repository":"fixture","state":"ACTIVE","title":"Recovery",
        "objective":"Fix finding","priority":"P2","headSha":"old-head","createdAt":stamp,"updatedAt":stamp,
        "tasks":[{"id":"1","jobId":"41","kind":"work","agentName":"implementation","state":"SUCCEEDED"},
            {"id":"2","jobId":"41","kind":"work","agentName":"job-acceptance-reviewer","state":"SUCCEEDED","reviewHeadSha":"old-head"},
            {"id":"3","jobId":"41","kind":"work","agentName":"implementation","state":"FAILED","attempt":1},
            {"id":"4","jobId":"41","kind":"work","agentName":"troubleshooter","state":"CANCELLED","parentTaskId":"3","recoveryForAttempt":1}],
        "plans":[],"reviewEnabled":true,"review":{"outcome":"changes_required","headSha":"old-head","taskId":"2","revisionDisposition":"targeted"},
        "reviewRevisionRounds":[{"reviewTaskId":"2","status":"changes_required","headSha":"old-head"}]});
    host.store().save_job(&job).unwrap();
    let graph=Path::new(env!("CARGO_MANIFEST_DIR")).join("../workflow");
    let runtime=ReconcilerReviewBase::new(graph,&dir,&dir,&dir,&dir,
        vec![],json!({"owner":"relay"}),Arc::clone(&host));
    for head in ["old-head","new-head"] {
        let effect=runtime.ensure_final_review("41",Some(head)).unwrap();
        assert!(effect.events.is_empty());
        assert_eq!(host.load_job("41").unwrap()["tasks"].as_array().unwrap().len(),4);
    }
    // The graph's settled/stale state is the only targeted re-review path.
    job["review"]["outcome"]=json!("stale");
    job["tasks"][2]["state"]=json!("SUCCEEDED");
    host.store().save_job(&job).unwrap();
    assert!(runtime.ensure_final_review("41",Some("old-head")).unwrap().events.is_empty());
    assert_eq!(runtime.ensure_final_review("41",Some("new-head")).unwrap().events.len(),1);
    runtime.runtime.close().unwrap();drop(runtime);drop(host);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn settled_targeted_revision_queues_rereview_without_any_router() {
    use agents_relay_rust2::reconciler::Reconciler;
    let dir=std::env::temp_dir().join(format!("relay-rereview-unrouted-{}-{}",std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(&dir).unwrap();
    let graph=Path::new(env!("CARGO_MANIFEST_DIR")).join("../workflow");
    let old="1111111111111111111111111111111111111111";
    let new="2222222222222222222222222222222222222222";
    let job=json!({"id":"41","repository":"fixture","projectRoot":dir,
        "state":"ACTIVE","title":"Revision regression","objective":"Correct findings",
        "priority":"P2","headSha":new,"reviewEnabled":true,"plans":[{"id":"plan-1","round":1,"status":"SUCCEEDED","objectiveStatus":"in_progress"}],
        "tasks":[
            {"id":"1","jobId":"41","kind":"work","agentName":"implementation","state":"SUCCEEDED","adapter":"codex","planningDecisionId":"plan-1"},
            {"id":"2","jobId":"41","kind":"work","agentName":"job-acceptance-reviewer","state":"SUCCEEDED","adapter":"codex","reviewHeadSha":old,
                "threadId":"38f84f9e-410d-4e36-96e0-a420594a102d"},
            {"id":"3","jobId":"41","kind":"work","agentName":"implementation","state":"SUCCEEDED","adapter":"codex",
                "attempt":1,"executionId":null,"gitDeliveryRequired":true,
                "gitDelivery":{"commitSha":new,"executionId":"rev-exec","baseSha":old},
                "gitDeliveryBaseline":{"executionId":"rev-exec","sha":old},
                "executionHistory":[{"id":"rev-exec","attempt":1}],
                "revision":{"kind":"targeted","originalTaskId":"1","reviewTaskId":"2","requestIds":["r1"],"basedOnHeadSha":old}}
        ],
        "review":{"outcome":"changes_required","headSha":old,"taskId":"2","revisionDisposition":"targeted"},
        "reviewRevisionRequests":[{"requestId":"r1","reviewTaskId":"2","reviewHeadSha":old,
            "originalTaskId":"1","revisionTaskId":"3","status":"running"}],
        "reviewRevisionRounds":[{"reviewTaskId":"2","headSha":old,"status":"changes_required","requestIds":["r1"]}]});
    // The daemon Pool must admit the all-terminal snapshot before the
    // Reconciler can settle the request; a direct Reconciler test alone
    // misses the admission deadlock seen after a delivered revision.
    use agents_relay_rust2::pool::{needs_lifecycle_reconciliation,RepositoryWorkerPool};
    assert!(needs_lifecycle_reconciliation(&graph,&job,0).unwrap());
    let mut verified=job.clone();
    verified["reviewRevisionRequests"][0]["status"]=json!("verified");
    assert!(needs_lifecycle_reconciliation(&graph,&verified,0).unwrap());
    let mut paused=job.clone();
    paused["pause"]=json!({"generation":1,"requestedAt":"2026-11-28T20:00:00Z"});
    assert!(!needs_lifecycle_reconciliation(&graph,&paused,0).unwrap());
    let mut awaiting=job.clone();
    awaiting["reviewRevisionRequests"][0]["revisionTaskId"]=json!("missing");
    assert!(!needs_lifecycle_reconciliation(&graph,&awaiting,0).unwrap());
    let mut reconciler=Reconciler::new(&graph,&dir,&dir,&dir,&dir,
        json!({"owner":"test","maxConcurrent":0,"reviewer":{"workerId":"codex","adapter":"codex",
            "routing":{"provider":"openai","model":"gpt-6-luna"},"requirements":{"capabilities":["model"]}}}));
    let mut pool=RepositoryWorkerPool::new(1,graph.clone());
    let mut first=None;
    let admitted=pool.reconcile_discovered(&[json!({"job":job})],
        |_|Ok(Some(job.clone())),|id,capacity|{
            assert_eq!(id,"41");
            assert_eq!(capacity,0);
            let result=reconciler.reconcile_snapshot(&job,Some(new),&dir,
                &json!({"workspaceRoot":dir}),&[],&[],None)?;
            let next=result.job.clone();
            first=Some(result);
            Ok(next)
        }).unwrap();
    assert_eq!(admitted.len(),1);
    let first=first.expect("Pool must admit settlement work");
    assert_eq!(first.job["reviewRevisionRequests"][0]["status"],"verified");
    assert_eq!(first.job["review"]["outcome"],"pending");
    assert_eq!(first.job["tasks"].as_array().unwrap().len(),4);
    let review=&first.job["tasks"][3];
    assert_eq!(review["reviewHeadSha"],new);
    assert_eq!(review["state"],"QUEUED");
    assert!(review["routing"].is_null() && review["workerSelection"].is_null());
    assert_eq!(review["threadId"],job["tasks"][1]["threadId"]);
    assert_eq!(review["reviewRoutingConstraints"]["model"],"gpt-6-luna");
    assert_eq!(review["reviewWorkerId"],"codex");
    assert_eq!(first.events.iter().filter(|e|e["type"]=="review.created").count(),1);
    let second=reconciler.reconcile_snapshot(&first.job,Some(new),&dir,
        &json!({"workspaceRoot":dir}),&[],&[],None).unwrap();
    assert_eq!(second.job["tasks"].as_array().unwrap().len(),4);
    assert!(!second.events.iter().any(|e|e["type"]=="review.created"));
    std::fs::remove_dir_all(dir).unwrap();
}
