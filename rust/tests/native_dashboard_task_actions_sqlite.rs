//! Native Dashboard retry/cancel/state routes must persist Graph-owned Task
//! transitions in the shared SQLite file, not return a no-op acknowledgement.
//! Includes isolated Git paths, negative mutations, and process recreation.
use agents_relay_rust2::{
    relayd::{DaemonConfig,DaemonServices},relayd_sqlite_write::IsolatedSQLiteWriteHost,
    relay_store::SQLiteRelayStore,relay_store_discovery::relay_unified_store_path,
};
use serde_json::{json,Value};
use std::{fs,path::PathBuf,process::Command,time::{SystemTime,UNIX_EPOCH}};
fn graph()->PathBuf{PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../workflow")}
struct Fixture{root:PathBuf,config:DaemonConfig}
impl Fixture{
 fn new()->Self{
  let root=std::env::temp_dir().join(format!("rust2-dash-task-real-{}-{}",
   std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
  let stores=root.join("stores");let project=root.join("mockrepo");
  fs::create_dir_all(&stores).unwrap();fs::create_dir_all(&project).unwrap();
  assert!(Command::new("git").args(["init","-q","--initial-branch=main"])
   .arg(&project).status().unwrap().success());
  let mut config=DaemonConfig::from_argv(&[],&json!({})).unwrap();
  config.graph_directory=graph();config.store_directory=stores.clone();
  config.workspace_root=root.clone();config.repositories=vec!["mockrepo".into()];
  let store=SQLiteRelayStore::open(&relay_unified_store_path(&stores),Some("15")).unwrap();
  store.save_job(&json!({"id":"15","title":"Dashboard task job",
   "repository":"mockrepo","prNumber":0,"projectRoot":project,
   "state":"ACTIVE","plans":[],"createdAt":"2026-11-19T00:00:00.000Z",
   "updatedAt":"2026-11-19T00:00:00.000Z",
   "tasks":[{"id":"7","jobId":"15","title":"Retry target",
    "kind":"work","adapter":"script","state":"FAILED",
    "attempt":2,"maxAttempts":2,"dependencies":[],
    "routing":{"provider":"old"},"workerSelection":{"worker":"old"},
    "createdAt":"2026-11-19T00:00:00.000Z",
    "updatedAt":"2026-11-19T00:00:00.000Z"}]})).unwrap();
  store.close().unwrap();Self{root,config}
 }
 fn job(&self)->Value{
  let store=SQLiteRelayStore::open_without_claim_reset(
   &relay_unified_store_path(&self.config.store_directory),Some("15")).unwrap();
  store.load_job("15").unwrap().unwrap()
 }
}
impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.root);}}
#[test]
fn dashboard_retry_and_cancel_are_graph_sqlite_commits_and_survive_restart(){
 let f=Fixture::new();
 let store=SQLiteRelayStore::open_without_claim_reset(
  &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
 let mut initial=f.job();
 let task=&mut initial["tasks"][0];
 task["routingExclusions"]=json!([{"provider":"openai","model":"gpt","reason":"old incompatible thread"}]);
 task["threadId"]=json!("38f84f9e-410d-4e36-96e0-a420594a102d");
 task["threadRoute"]=json!({"provider":"old","model":"old","profile":"old"});
 task["threadHistory"]=json!([{"threadId":"38f84f9e-410d-4e36-96e0-a420594a102e"}]);
 task["error"]=json!("worker failed");
 store.save_job(&initial).unwrap();store.close().unwrap();
 let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let retry=DaemonServices::task_action(&mut host,"15","7","retry").unwrap();
 assert_eq!(retry["tasks"][0]["state"],"QUEUED");
 assert_eq!(retry["tasks"][0]["maxAttempts"],3);
 assert!(retry["tasks"][0].get("routing").is_none());
 assert!(retry["tasks"][0].get("workerSelection").is_none());
 assert!(retry["tasks"][0].get("routingExclusions").is_none());
 assert_eq!(retry["tasks"][0]["lastManualRetry"]["previousExclusions"][0]["provider"],"openai");
 assert_eq!(retry["tasks"][0]["lastManualRetry"]["error"],"worker failed");
 assert_eq!(retry["tasks"][0]["threadId"],"38f84f9e-410d-4e36-96e0-a420594a102d");
 assert_eq!(retry["tasks"][0]["threadRoute"]["provider"],"old");
 assert_eq!(retry["tasks"][0]["threadHistory"][0]["threadId"],"38f84f9e-410d-4e36-96e0-a420594a102e");
 assert_eq!(retry,f.job());
 drop(host);
 let mut restarted=IsolatedSQLiteWriteHost::new(f.config.clone());
 let cancelled=DaemonServices::task_set_state(&mut restarted,"15","7","CANCELLED",
  &json!({"repository":"mockrepo","prNumber":0})).unwrap();
 assert_eq!(cancelled["tasks"][0]["state"],"CANCELLED");
 assert_eq!(cancelled,f.job());
 let repeated=DaemonServices::task_set_state(&mut restarted,"15","7","CANCELLED",
  &json!({"repository":"mockrepo"})).unwrap();
 assert_eq!(repeated,cancelled);
}
#[test]
fn dashboard_failed_actions_never_overwrite_stored_worker_state(){
 let f=Fixture::new();let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let prior=f.job();
 assert!(DaemonServices::task_action(&mut host,"15","missing","retry").is_err());
 assert!(DaemonServices::task_action(&mut host,"15","7","unsupported").is_err());
 assert!(DaemonServices::task_set_state(&mut host,"15","7","RUNNING",
  &json!({"repository":"mockrepo"})).is_err());
 assert!(DaemonServices::task_set_state(&mut host,"15","7","CANCELLED",
  &json!({"repository":"another"})).is_err());
 assert_eq!(f.job(),prior);
}
#[test]
fn dashboard_task_command_uses_same_graph_action_and_rejects_malformed_create(){
 let f=Fixture::new();let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let updated=DaemonServices::task_command(&mut host,
  &json!({"jobId":"15","taskId":"7","action":"retry"})).unwrap();
 assert_eq!(updated["tasks"][0]["state"],"QUEUED");
 assert_eq!(updated,f.job());
 assert!(DaemonServices::task_command(&mut host,
  &json!({"jobId":"15","action":"create","task":{"title":"new"}})).is_err());
 assert_eq!(updated,f.job());
}

#[test]
fn dashboard_task_create_allocates_one_numeric_id_is_idempotent_and_rejects_conflicting_definition(){
 let f=Fixture::new();let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let before=f.job();
 let task=json!({"id":"","jobId":"15","title":"New task",
   "kind":"work","agentName":"developer","state":"DRAFT","attempt":0,
   "maxAttempts":3,"adapter":"script","input":"create once",
   "output":{"kind":"file","path":"out.txt"},"dependencies":[],
   "createdAt":"2026-11-19T00:00:00.000Z",
   "updatedAt":"2026-11-19T00:00:00.000Z"});
 let request=json!({"jobId":"15","action":"create","task":task,
   "idempotencyKey":"same-task-definition"});
 let first=DaemonServices::task_command(&mut host,&request).unwrap();
 let id=first["createdTaskId"].as_str().unwrap().to_owned();
 assert!(id.parse::<u64>().is_ok());
 assert_eq!(first["tasks"].as_array().unwrap().len(),2);
 assert_eq!(first["tasks"][1]["id"],id);
 assert_ne!(f.job(),before);
 drop(host);
 let mut restarted=IsolatedSQLiteWriteHost::new(f.config.clone());
 let second=DaemonServices::task_command(&mut restarted,&request).unwrap();
 assert_eq!(second,first);
 assert_eq!(second["createdTaskId"],id);
 let mut conflicting=request.clone();
 conflicting["task"]["input"]=json!("different definition");
 assert!(DaemonServices::task_command(&mut restarted,&conflicting).unwrap_err()
   .contains("different definition"));
 let mut manual=request.clone();manual["task"]["id"]=json!("123456");
 assert!(DaemonServices::task_command(&mut restarted,&manual).is_err());
 assert_eq!(f.job()["tasks"].as_array().unwrap().len(),2);
}
#[test]
fn dashboard_task_update_uses_original_task_version_and_never_overwrites_stale_state(){
 let f=Fixture::new();let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let original=f.job();let mut updated_task=original["tasks"][0].clone();
 updated_task["input"]=json!("Edited task via Dashboard");
 let request=json!({"jobId":"15","taskId":"7","action":"update",
  "task":updated_task,"expectedUpdatedAt":"2026-11-19T00:00:00.000Z"});
 let committed=DaemonServices::task_command(&mut host,&request).unwrap();
 assert_eq!(committed["tasks"][0]["input"],"Edited task via Dashboard");
 assert_eq!(committed,f.job());
 assert!(DaemonServices::task_command(&mut host,&request).unwrap_err()
  .contains("Task changed since update preflight"));
 let mut self_dependency=request.clone();
 self_dependency["expectedUpdatedAt"]=committed["tasks"][0]["updatedAt"].clone();
 self_dependency["task"]["dependencies"]=json!(["7"]);
 assert!(DaemonServices::task_command(&mut host,&self_dependency).is_err());
 assert_eq!(f.job(),committed);
}

#[test]
fn dashboard_job_cancel_is_graph_sqlite_durable_and_invalid_actions_fail_closed(){
 let f=Fixture::new();let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let reconciled=DaemonServices::job_action(&mut host,"15","reconcile").unwrap();
 assert_eq!(reconciled,f.job(),"explicit reconcile must return committed SQLite snapshot");
 let before=f.job();
 assert!(DaemonServices::job_action(&mut host,"15","invalid").is_err());
 assert!(DaemonServices::job_action(&mut host,"missing","cancel").is_err());
 assert_eq!(f.job(),before);
 let cancelled=DaemonServices::job_action(&mut host,"15","cancel").unwrap();
 assert_eq!(cancelled["state"],"CANCELLED");
 assert_eq!(cancelled,f.job());
 drop(host);
 let mut restarted=IsolatedSQLiteWriteHost::new(f.config.clone());
 assert!(DaemonServices::job_action(&mut restarted,"15","cancel").unwrap_err()
  .contains("not cancellable"));
 assert_eq!(cancelled,f.job());
 assert!(DaemonServices::job_action(&mut restarted,"15","start").is_err());
 assert_eq!(f.job(),cancelled);
}

#[test]
fn dashboard_job_start_uses_canonical_activation_and_persists_restart(){
 let f=Fixture::new();
 {
  let db=SQLiteRelayStore::open_without_claim_reset(
   &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
  db.mutate_job("15",|mut job|{
   job["state"]=json!("DRAFT");Ok(job)
  }).unwrap();
 }
 let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let started=DaemonServices::job_action(&mut host,"15","start").unwrap();
 assert_eq!(started["state"],"ACTIVE");
 assert_eq!(started,f.job());
 drop(host);
 let mut restarted=IsolatedSQLiteWriteHost::new(f.config.clone());
 assert_eq!(DaemonServices::load(&mut restarted,"15").unwrap(),started);
}

#[test]
fn dashboard_reconcile_executes_canonical_graph_with_real_git_head_and_durable_restart(){
 let f=Fixture::new();
 let project=f.root.join("mockrepo");
 let commit=Command::new("git").args(["-C"]).arg(&project).args([
  "-c","user.name=Rust Test","-c","user.email=rust-test@example.invalid",
  "commit","--allow-empty","-m","head for reconciler"]).output().unwrap();
 assert!(commit.status.success(),"{}",String::from_utf8_lossy(&commit.stderr));
 let head=Command::new("git").arg("-C").arg(&project).args([
  "rev-parse","HEAD"]).output().unwrap();
 assert!(head.status.success());
 let head=String::from_utf8_lossy(&head.stdout).trim().to_owned();
 {
  let store=SQLiteRelayStore::open_without_claim_reset(
   &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
  store.mutate_job("15",|mut job|{
   job["state"]=json!("DRAFT");
   job["tasks"]=json!([]);
   job["headSha"]=json!("stale-cached-sha");
   job["reviewEnabled"]=json!(false);
   Ok(job)
  }).unwrap();
 }
 let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let first=DaemonServices::job_action(&mut host,"15","reconcile").unwrap();
 assert_eq!(first["headSha"],head);
 assert_eq!(first["state"],"DRAFT");
 assert_eq!(first,f.job());
 drop(host);
 let mut restarted=IsolatedSQLiteWriteHost::new(f.config.clone());
 let second=DaemonServices::job_action(&mut restarted,"15","reconcile").unwrap();
 assert_eq!(second,first,"repeated Graph pass should preserve terminal facts");
}

#[test]
fn dashboard_reconcile_never_rewrites_completed_job_review_sha_after_git_moves(){
 let f=Fixture::new();
 let project=f.root.join("mockrepo");
 let commit=Command::new("git").args(["-C"]).arg(&project).args([
  "-c","user.name=Rust Test","-c","user.email=rust-test@example.invalid",
  "commit","--allow-empty","-m","new unapproved head after completion"]).output().unwrap();
 assert!(commit.status.success(),"{}",String::from_utf8_lossy(&commit.stderr));
 let store=SQLiteRelayStore::open_without_claim_reset(
  &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
 store.mutate_job("15",|mut job|{
  job["state"]=json!("COMPLETED");
  job["headSha"]=json!("immutable-approved-head");
  job["reviewEnabled"]=json!(true);
  job["review"]=json!({"outcome":"approved","headSha":"immutable-approved-head",
   "taskId":"review-previous"});
  job["tasks"][0]["state"]=json!("SUCCEEDED");
  job["tasks"][0]["executionId"]=Value::Null;
  job["tasks"][0]["leaseOwner"]=Value::Null;
  job["tasks"][0]["leaseExpiresAt"]=Value::Null;
  Ok(job)
 }).unwrap();
 drop(store);
 let before=f.job();
 let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let after=DaemonServices::job_action(&mut host,"15","reconcile").unwrap();
 assert_eq!(after,before,"completed Job/review must remain immutable");
 assert_eq!(f.job(),before,"Dashboard reconcile must not rewrite terminal SHA");
 drop(host);
 let mut restarted=IsolatedSQLiteWriteHost::new(f.config.clone());
 assert_eq!(DaemonServices::job_action(&mut restarted,"15","reconcile").unwrap(),
  before,"restart cannot reopen an approved terminal Job");
}

#[test]
fn daemon_reconciler_exhausted_troubleshooter_creates_one_durable_human_gate(){
 let f=Fixture::new();
 let db=SQLiteRelayStore::open_without_claim_reset(
  &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
 db.mutate_job("15",|mut job|{
  job["reviewEnabled"]=json!(false);
  job["autoMerge"]=json!(false);
  job["plans"]=json!([{
    "id":"plan-1","round":1,"status":"SUCCEEDED","objectiveStatus":"satisfied",
    "createdAt":"2026-11-19T00:00:00.000Z",
    "updatedAt":"2026-11-19T00:00:00.000Z"
  }]);
  job["tasks"][0]["agentName"]=json!("implementation");
  job["tasks"][0]["error"]=json!("Original provider failed");
  job["tasks"][0]["input"]=json!("Original task input");
  job["tasks"][0]["routing"]=Value::Null;
  job["tasks"][0]["workerSelection"]=Value::Null;
  job["tasks"].as_array_mut().unwrap().push(json!({
   "id":"8","jobId":"15","title":"Recovery diagnosis",
   "agentName":"troubleshooter","adapter":"codex","kind":"work",
   "parentTaskId":"7","recoveryForAttempt":2,
   "state":"FAILED","attempt":3,"maxAttempts":3,
   "dependencies":[],"input":"diagnostic [Relay execution fallback attempted]",
   "error":"provider permanently unavailable","executionId":null,
   "leaseOwner":null,"leaseExpiresAt":null,
   "createdAt":"2026-11-19T00:00:00.000Z",
   "updatedAt":"2026-11-19T00:00:00.000Z"
  }));
  Ok(job)
 }).unwrap();
 drop(db);
 let before=f.job();
 assert_eq!(before["tasks"][1]["state"],"FAILED");
 let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let first=DaemonServices::job_action(&mut host,"15","reconcile").unwrap();
 assert_eq!(first,f.job(),"human escalation must be an actual SQLite commit");
 assert_eq!(first["tasks"][1]["state"],"BLOCKED");
 assert_eq!(first["tasks"][1]["escalation"]["status"],"pending");
 assert!(first.get("recoveryFailures").is_none_or(Value::is_null),
  "human gate must not also log a false independent recovery.exhausted");
 assert_eq!(first["tasks"][0]["resolution"]["path"],"escalation_gate");
 assert_eq!(first["tasks"][0]["resolution"]["state"],"waiting");
 assert_eq!(first["tasks"][1]["escalation"]["notification"]["status"],"pending");
 assert!(first["tasks"][1]["escalation"]["fingerprint"].as_str()
   .is_some_and(|value|value.len()==64));
 drop(host);
 let mut restarted=IsolatedSQLiteWriteHost::new(f.config.clone());
 let again=DaemonServices::job_action(&mut restarted,"15","reconcile").unwrap();
 assert_eq!(again["tasks"][1]["escalation"]["id"],
  first["tasks"][1]["escalation"]["id"],
  "restart must not create a second human escalation identity");
 assert_eq!(again["tasks"][1]["escalation"]["fingerprint"],
  first["tasks"][1]["escalation"]["fingerprint"]);
 assert_eq!(again["tasks"][1]["escalation"]["notification"]["lastError"],
  "Notification delivery channel is not configured",
  "no notifier must persist pending/no-channel, not fake delivered");
 assert_eq!(again["tasks"][1]["escalation"]["notification"]["status"],"pending");
 assert_eq!(again["tasks"][0]["resolution"],first["tasks"][0]["resolution"]);
 assert_eq!(again,f.job());
 let third=DaemonServices::job_action(&mut restarted,"15","reconcile").unwrap();
 assert_eq!(third,again,"missing-channel ledger must not churn across passes");
 assert_eq!(third,f.job());
}

#[test]
fn daemon_reconciler_one_shot_troubleshooter_escalates_without_retry(){
 let f=Fixture::new();
 let job_store=SQLiteRelayStore::open_without_claim_reset(
  &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
 let job=job_store.mutate_job("15",|mut job|{
  job["reviewEnabled"]=json!(false);
  job["plans"]=json!([{"id":"plan-1","round":1,"status":"SUCCEEDED",
   "objectiveStatus":"satisfied",
   "createdAt":"2026-11-19T00:00:00.000Z",
   "updatedAt":"2026-11-19T00:00:00.000Z"}]);
  job["tasks"][0]["agentName"]=json!("implementation");
  job["tasks"][0]["error"]=json!("Original provider unavailable");
  job["tasks"][0]["input"]=json!("Original task input");
  job["tasks"][0]["routing"]=Value::Null;
  job["tasks"][0]["workerSelection"]=Value::Null;
  job["tasks"].as_array_mut().unwrap().push(json!({
   "id":"8","jobId":"15","title":"Recovery diagnosis",
   "agentName":"troubleshooter","adapter":"codex","kind":"work",
   "parentTaskId":"7","recoveryForAttempt":2,
   "state":"FAILED","attempt":3,"maxAttempts":3,
   "dependencies":[],"input":"Investigate provider failure",
   "error":"worker_process_failed: provider unavailable","executionId":null,
   "leaseOwner":null,"leaseExpiresAt":null,
   "createdAt":"2026-11-19T00:00:00.000Z",
   "updatedAt":"2026-11-19T00:00:00.000Z"
  }));
  Ok(job)
 }).unwrap();
 drop(job_store);
 let mut reconciler=agents_relay_rust2::reconciler::Reconciler::new(
  graph(),f.config.store_directory.clone(),f.config.profile_home.clone(),
  f.config.policy_path.clone(),f.config.router_rules_path.clone(),
  json!({"owner":"isolated-probe","maxConcurrent":0}));
 let adapters:Vec<Value>=vec![];
 let first=reconciler.reconcile_snapshot(&job,None,&f.root.join("mockrepo"),
  &json!({"workspaceRoot":f.root}),&adapters,&[],None).unwrap();
 assert_eq!(first.job["tasks"][1]["state"],"FAILED");
 assert_eq!(first.job["tasks"][1]["maxAttempts"],3,
  "historical budget is preserved but never extended or retried");
 assert_eq!(first.job["tasks"][1]["input"],"Investigate provider failure");
 assert!(first.job["tasks"][1]["routing"].is_null());
 assert!(!first.events.iter().any(|event|
  event["type"]=="troubleshooter.retry_queued"),
  "one-shot Troubleshooter never schedules an alternate model retry");
 assert_eq!(agents_relay_rust2::troubleshooter_fallback::
  exhausted_troubleshooter_escalations(&first.job).len(),1,
  "one failed Troubleshooter execution is immediately escalation eligible");
 assert_eq!(f.job(),job,"snapshot must never mutate SQLite before CAS");
}

#[test]
fn isolated_reconciler_notification_requires_verified_loopback_receipt_and_sqlite_fence(){
 use std::io::{Read,Write};
 use std::net::TcpListener;
 use std::thread;
 use std::time::Duration;
 for (mode,verified) in [("valid",true),("missing-receipt",false)]{
  let f=Fixture::new();
  let database=SQLiteRelayStore::open_without_claim_reset(
   &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
  database.mutate_job("15",|mut job|{
   job["tasks"][0]["agentName"]=json!("implementation");
   job["tasks"][0]["error"]=json!("provider rejected");
   job["tasks"].as_array_mut().unwrap().push(json!({
    "id":"8","jobId":"15","agentName":"troubleshooter","kind":"work",
    "adapter":"codex","parentTaskId":"7","input":"diagnose",
    "state":"FAILED","attempt":3,"maxAttempts":3,
    "error":"provider failed","executionId":null,
    "leaseOwner":null,"leaseExpiresAt":null,
    "createdAt":"2026-11-19T00:00:00.000Z",
    "updatedAt":"2026-11-19T00:00:00.000Z"
   }));
   Ok(job)
  }).unwrap();
  drop(database);
  let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
  let gate=DaemonServices::control(&mut host,&json!({
   "command":"task.escalate","jobId":"15","taskId":"8",
   "requiredAction":"Provide verified restoration action",
   "resolutionCondition":"Owner decision with evidence",
   "context":"The external runtime could not start"
  })).unwrap();
  let original_id=gate["tasks"][1]["escalation"]["id"].as_str().unwrap().to_owned();
  assert_eq!(gate["tasks"][1]["escalation"]["status"],"pending");
  let listener=TcpListener::bind("127.0.0.1:0").unwrap();
  let port=listener.local_addr().unwrap().port();
  let server=thread::spawn(move||{
   let (mut conn,_)=listener.accept().unwrap();
   conn.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
   let mut content=Vec::new();
   let request=loop {
    let mut chunk=[0u8;2048];
    let size=conn.read(&mut chunk).unwrap();
    assert!(size>0,"missing notifier HTTP POST body");
    content.extend_from_slice(&chunk[..size]);
    if let Some(index)=content.windows(4).position(|entry|entry==b"\r\n\r\n"){
     let headers=String::from_utf8_lossy(&content[..index]);
     let declared=headers.lines().find_map(|line|{
      let (k,v)=line.split_once(':')?;
      (k.eq_ignore_ascii_case("Content-Length")).then(||v.trim().parse::<usize>().ok()).flatten()
     }).unwrap_or(0);
     if content.len()>=index+4+declared{
      break String::from_utf8(content).unwrap();
     }
    }
   };
   let payload=if verified{
    json!({"delivered":true,"channel":"test-loopback",
     "deliveryId":"receipt-native-15",
     "deliveredAt":"2026-11-20T12:00:00.000Z"})
   }else{
    json!({"delivered":true,"channel":"test-loopback",
     "deliveredAt":"2026-11-20T12:00:00.000Z"})
   };
   let body=payload.to_string();
   write!(conn,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
    body.len(),body).unwrap();
   conn.flush().unwrap();
   request
  });
  assert!(host.set_test_loopback_escalation_notifier(
   agents_relay_rust2::escalation_notifier::EscalationNotifierConfig{
    url:url::Url::parse("https://notify.example.invalid/").unwrap(),token:None
   }).is_err(),"isolation must reject external HTTPS before provider I/O");
  host.set_test_loopback_escalation_notifier(
   agents_relay_rust2::escalation_notifier::EscalationNotifierConfig{
    url:url::Url::parse(&format!("http://127.0.0.1:{port}/receipt")).unwrap(),
    token:Some("isolated-test-token".into())
   }).unwrap();
  DaemonServices::deliver_pending_escalations(&mut host,"15").unwrap();
  let recorded=server.join().unwrap();
  assert!(recorded.starts_with("POST /receipt HTTP/1.1"),"{mode}: {recorded}");
  assert!(recorded.contains(&format!("Idempotency-Key: escalation/{original_id}"))
   ||recorded.to_ascii_lowercase().contains(&format!("idempotency-key: escalation/{original_id}")),
   "{mode}: expected immutable HTTP Idempotency-Key");
  assert!(recorded.contains("Authorization: Bearer isolated-test-token")
   ||recorded.contains("authorization: Bearer isolated-test-token"));
  let stored=f.job();
  assert_eq!(stored["tasks"][1]["escalation"]["id"],original_id);
  if verified{
   assert_eq!(stored["tasks"][1]["escalation"]["notification"]["status"],"delivered");
   assert_eq!(stored["tasks"][1]["escalation"]["notification"]["deliveryId"],
    "receipt-native-15");
   // Reconciliation cannot replay a delivered notification or invent a
   // different escalation fingerprint after native daemon recreation.
   let mut restarted=IsolatedSQLiteWriteHost::new(f.config.clone());
   DaemonServices::deliver_pending_escalations(&mut restarted,"15").unwrap();
   assert_eq!(f.job(),stored);
  }else{
   assert_eq!(stored["tasks"][1]["escalation"]["notification"]["status"],"pending");
   assert_eq!(stored["tasks"][1]["escalation"]["notification"]["attempts"],1);
   assert_eq!(stored["tasks"][1]["escalation"]["notification"]["lastError"],
    "Notification endpoint did not provide a verified delivery ID");
   assert!(stored["tasks"][1]["escalation"]["notification"]["nextAttemptAt"].is_string());
  }
 }
}

#[test]
fn concurrent_isolated_daemon_human_escalations_preserve_one_sqlite_identity(){
 use std::sync::{Arc,Barrier};
 use std::thread;
 let f=Fixture::new();
 let db=SQLiteRelayStore::open_without_claim_reset(
  &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
 db.mutate_job("15",|mut job|{
  job["tasks"][0]["agentName"]=json!("implementation");
  job["tasks"][0]["error"]=json!("Provider unavailable");
  job["tasks"].as_array_mut().unwrap().push(json!({
   "id":"8","jobId":"15","agentName":"troubleshooter","kind":"work",
   "adapter":"codex","parentTaskId":"7","input":"diagnose",
   "state":"FAILED","attempt":3,"maxAttempts":3,
   "error":"worker delivery failed","executionId":null,
   "leaseOwner":null,"leaseExpiresAt":null,
   "createdAt":"2026-11-19T00:00:00.000Z",
   "updatedAt":"2026-11-19T00:00:00.000Z"
  }));
  Ok(job)
 }).unwrap();
 drop(db);
 let request=json!({"command":"task.escalate","jobId":"15","taskId":"8",
   "requiredAction":"Inspect failed provider and approve repair",
   "resolutionCondition":"Verified corrective action",
   "context":"No owned task execution can be started"});
 let gate=Arc::new(Barrier::new(2));
 let mut threads=Vec::new();
 for _ in 0..2{
  let config=f.config.clone();
  let barrier=Arc::clone(&gate);
  let payload=request.clone();
  threads.push(thread::spawn(move||{
   let mut host=IsolatedSQLiteWriteHost::new(config);
   barrier.wait();
   DaemonServices::control(&mut host,&payload)
  }));
 }
 let results=threads.into_iter().map(|task|task.join().unwrap())
  .collect::<Vec<_>>();
 assert!(results.iter().any(Result::is_ok),
  "at least one authorized atomic escalation must commit: {results:?}");
 let saved=f.job();
 let id=saved["tasks"][1]["escalation"]["id"].as_str()
  .expect("one committed human escalation").to_owned();
 assert_eq!(saved["tasks"][1]["state"],"BLOCKED");
 assert_eq!(saved["tasks"][0]["resolution"]["state"],"waiting");
 for result in results.iter().filter_map(|v|v.as_ref().ok()){
  assert_eq!(result["tasks"][1]["escalation"]["id"],id,
   "parallel callers must never create different human gate IDs");
 }
 let mut restarted=IsolatedSQLiteWriteHost::new(f.config.clone());
 let replay=DaemonServices::control(&mut restarted,&request).unwrap();
 assert_eq!(replay["tasks"][1]["escalation"]["id"],id);
 assert_eq!(replay,f.job());
 assert_eq!(replay["tasks"][1]["escalation"]["status"],"pending");
}

#[test]
fn automatic_planner_graph_effect_executes_real_isolated_script_and_commits_sqlite_once(){
 use std::{thread,time::{Duration,Instant}};
 let f=Fixture::new();
 let project=f.root.join("mockrepo");
 let script_directory=project.join("agents/.shortcut");
 fs::create_dir_all(&script_directory).unwrap();
 fs::write(script_directory.join("planner.agent.mjs"),r#"export async function run({input}) {
  if (input.objective !== 'Verify automatic Planner Graph execution')
    throw Error('Unexpected objective');
  return {objective_status:'satisfied',assessment:'Fixture objective verified',next_tasks:[],unblocks:[]};
}"#).unwrap();
 let database=SQLiteRelayStore::open_without_claim_reset(
  &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
 database.mutate_job("15",|mut job|{
  job["title"]=json!("Automatic Planner isolated E2E");
  job["objective"]=json!("Verify automatic Planner Graph execution");
  job["reviewEnabled"]=json!(false);
  job["autoMerge"]=json!(false);
  job["tasks"][0]["state"]=json!("SUCCEEDED");
  job["tasks"][0]["error"]=Value::Null;
  job["tasks"][0]["result"]=json!({"summary":"Completed setup"});
  job["tasks"][0]["attempt"]=json!(1);
  job["tasks"][0]["agentName"]=json!("setup");
  Ok(job)
 }).unwrap();
 drop(database);
 let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let started=DaemonServices::job_action(&mut host,"15","reconcile").unwrap();
 assert_eq!(started["plans"][0]["status"],"PLANNING",
  "Graph must commit the Planner round before launching an owned Worker: {started}");
 let begin=Instant::now();
 let completed=loop{
  let latest=f.job();
  if latest["plans"][0]["status"]=="SUCCEEDED"{break latest;}
  assert!(begin.elapsed()<Duration::from_secs(20),
   "Native Planner did not settle via Graph/SQLite: {latest}");
  thread::sleep(Duration::from_millis(80));
 };
 assert_eq!(completed["plans"][0]["objectiveStatus"],"satisfied");
 assert_eq!(completed["plans"][0]["generatedTaskIds"],json!([]));
 assert_eq!(completed["tasks"].as_array().unwrap().len(),1);
 let execution=completed["plans"][0]["appliedExecutionId"].as_str().unwrap();
 assert!(!execution.is_empty());
 let db=SQLiteRelayStore::open_without_claim_reset(
  &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
 let identity=db.load_execution_process("15","plan-1",execution).unwrap()
  .expect("Planner must record an owned PID/PGID before running its script");
 assert!(identity["endedAt"].is_string());
 drop(db);
 drop(host);
 let mut restarted=IsolatedSQLiteWriteHost::new(f.config.clone());
 let replay=DaemonServices::job_action(&mut restarted,"15","reconcile").unwrap();
 assert_eq!(replay["plans"].as_array().unwrap().len(),1,
  "Reconcile restart cannot create a second Plan after satisfied objective");
 assert_eq!(replay["plans"][0]["appliedExecutionId"],execution,
  "Reconcile restart cannot rerun the settled generation");
 assert_eq!(replay,f.job());
}

#[test]
fn automatic_planner_without_installed_script_fails_closed_before_provider_spawn(){
 let f=Fixture::new();
 let db=SQLiteRelayStore::open_without_claim_reset(
  &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
 db.mutate_job("15",|mut job|{
  job["objective"]=json!("Automatic Planner unavailable");
  job["reviewEnabled"]=json!(false);
  job["autoMerge"]=json!(false);
  job["tasks"][0]["state"]=json!("SUCCEEDED");
  job["tasks"][0]["error"]=Value::Null;
  job["tasks"][0]["agentName"]=json!("setup");
  job["tasks"][0]["result"]=json!({"summary":"setup"});
  Ok(job)
 }).unwrap();
 drop(db);
 let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let result=DaemonServices::job_action(&mut host,"15","reconcile");
 assert!(result.is_err(),"Missing trusted Planner must not be a fake success");
 let saved=f.job();
 assert_ne!(saved["plans"][0]["status"],"SUCCEEDED");
 assert!(saved["plans"][0]["appliedExecutionId"].is_null());
 assert_eq!(saved["tasks"].as_array().unwrap().len(),1);
}

#[test]
fn automatic_planner_recovers_pending_round_after_daemon_recreation_without_duplicate_plan(){
 use std::{thread,time::{Duration,Instant}};
 let f=Fixture::new();
 let project=f.root.join("mockrepo");
 let script_root=project.join("agents/.shortcut");
 fs::create_dir_all(&script_root).unwrap();
 fs::write(script_root.join("planner.agent.mjs"),r#"export async function run({input}) {
  return {objective_status:'satisfied',assessment:'Recovered after lost daemon',next_tasks:[],unblocks:[]};
}"#).unwrap();
 let database=SQLiteRelayStore::open_without_claim_reset(
  &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
 database.mutate_job("15",|mut job|{
  job["objective"]=json!("Recover existing Planner round");
  job["reviewEnabled"]=json!(false);
  job["autoMerge"]=json!(false);
  job["tasks"][0]["state"]=json!("SUCCEEDED");
  job["tasks"][0]["error"]=Value::Null;
  job["tasks"][0]["agentName"]=json!("setup");
  job["tasks"][0]["result"]=json!({"summary":"setup"});
  let plan=agents_relay_rust2::planner::create_plan_round(
    &graph(),&job,None,false,Some(6000),None)?;
  assert_eq!(plan["status"],"PLANNING");
  job["plans"]=json!([plan]);
  Ok(job)
 }).unwrap();
 drop(database);
 let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let recovered=DaemonServices::job_action(&mut host,"15","reconcile").unwrap();
 assert_eq!(recovered["plans"].as_array().unwrap().len(),1);
 let begun=Instant::now();
 let committed=loop{
  let latest=f.job();
  if latest["plans"][0]["status"]=="SUCCEEDED"{break latest;}
  assert!(begun.elapsed()<Duration::from_secs(20),
   "Pending Planner cannot recover via Graph/SQLite: {latest}");
  thread::sleep(Duration::from_millis(90));
 };
 assert_eq!(committed["plans"][0]["assessment"],"Recovered after lost daemon");
 let applied=committed["plans"][0]["appliedExecutionId"].clone();
 assert!(applied.is_string());
 drop(host);
 let mut restarted=IsolatedSQLiteWriteHost::new(f.config.clone());
 let replay=DaemonServices::job_action(&mut restarted,"15","reconcile").unwrap();
 assert_eq!(replay["plans"].as_array().unwrap().len(),1);
 assert_eq!(replay["plans"][0]["appliedExecutionId"],applied);
 assert_eq!(replay,f.job());
}

#[test]
fn native_daemon_reconciler_retries_pending_planner_cross_job_unblock_after_late_job_registration(){
 let f=Fixture::new();
 let db=SQLiteRelayStore::open_without_claim_reset(
   &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
 db.mutate_job("15",|mut job|{
  job["reviewEnabled"]=json!(false);
  job["autoMerge"]=json!(false);
  job["objective"]=json!("Honor late cross-Job dependent registration");
  job["tasks"][0]["state"]=json!("SUCCEEDED");
  job["tasks"][0]["error"]=Value::Null;
  job["tasks"][0]["agentName"]=json!("setup");
  job["tasks"][0]["result"]=json!({"summary":"setup"});
  job["plans"]=json!([{
   "id":"plan-1","round":1,"status":"SUCCEEDED",
   "objectiveStatus":"satisfied","assessment":"Completed work",
   "pendingUnblocks":[{"repository":"dependent","prNumber":0,
     "jobId":"41","taskId":"71","resolutionMode":"merge"}],
   "createdAt":"2026-11-20T00:00:00.000Z",
   "updatedAt":"2026-11-20T00:00:00.000Z"
  }]);
  Ok(job)
 }).unwrap();
 drop(db);
 let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let missing=DaemonServices::job_action(&mut host,"15","reconcile").unwrap();
 assert_eq!(missing["plans"][0]["pendingUnblocks"].as_array().unwrap().len(),1,
  "target Job not yet registered: do not acknowledge its dependent");
 assert!(missing.get("unblocks").is_none_or(Value::is_null));
 let project=f.root.join("dependent");
 fs::create_dir_all(&project).unwrap();
 assert!(Command::new("git").arg("init").arg("-q").arg(&project)
  .status().unwrap().success());
 let related=SQLiteRelayStore::open_without_claim_reset(
  &relay_unified_store_path(&f.config.store_directory),Some("41")).unwrap();
 related.save_job(&json!({
  "id":"41","repository":"dependent","prNumber":0,
  "projectRoot":project,"state":"ACTIVE","title":"Dependent Job",
  "createdAt":"2026-11-20T00:00:00.000Z",
  "updatedAt":"2026-11-20T00:00:00.000Z","plans":[],
  "tasks":[{"id":"71","jobId":"41","kind":"work",
    "agentName":"development","state":"DRAFT",
    "attempt":0,"maxAttempts":3,"dependencies":[],
    "input":"Await upstream fixture",
    "createdAt":"2026-11-20T00:00:00.000Z",
    "updatedAt":"2026-11-20T00:00:00.000Z"}]
 })).unwrap();
 let recovered=DaemonServices::job_action(&mut host,"15","reconcile").unwrap();
 assert!(recovered["plans"][0].get("pendingUnblocks").is_none_or(Value::is_null),
  "only the transactionally confirmed registration can clear pending intent");
 assert_eq!(recovered["unblocks"][0]["jobId"],"41");
 assert_eq!(recovered["unblocks"][0]["taskId"],"71");
 assert_eq!(related.load_job("41").unwrap().unwrap()["tasks"][0]["blockedBy"]["jobId"],"15");
 assert_eq!(recovered["plans"].as_array().unwrap().len(),1);
 drop(host);
 let mut restarted=IsolatedSQLiteWriteHost::new(f.config.clone());
 let replay=DaemonServices::job_action(&mut restarted,"15","reconcile").unwrap();
 assert_eq!(replay["unblocks"].as_array().unwrap().len(),1,
   "repeated daemon reconcile must not create duplicate Blocker relation");
 assert_eq!(replay["plans"].as_array().unwrap().len(),1);
 assert_eq!(replay,f.job());
}

#[test]
fn installed_events_bus_history_reads_actual_loopback_http_and_never_mutates_sqlite(){
    use std::{io::{Read,Write},net::TcpListener,thread};
    let fixture=Fixture::new();
    let mut host=IsolatedSQLiteWriteHost::new(fixture.config.clone());
    // The isolated daemon must NEVER open the global/user EventBus runtime
    // without the caller explicitly binding a loopback source.
    assert!(DaemonServices::event_history(&mut host,"15",Some("7"),8)
        .unwrap().is_empty());
    for invalid in ["http://example.com:4223/","https://127.0.0.1:4223/",
        "http://127.0.0.1:4223/private","http://127.0.0.1:4223/?token=secret"]{
        assert!(host.set_loopback_event_history_api(invalid).is_err(),"{invalid}");
    }
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();
    let api=format!("http://127.0.0.1:{}/",listener.local_addr().unwrap().port());
    host.set_loopback_event_history_api(&api).unwrap();
    let server=thread::spawn(move ||{
        let (mut stream,_)=listener.accept().unwrap();
        stream.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
        let mut request=String::new();
        let mut buf=[0u8;1024];
        while !request.contains("\r\n\r\n"){
            let n=stream.read(&mut buf).unwrap();
            assert!(n>0,"EventsBus API client closed before HTTP request");
            request.push_str(&String::from_utf8_lossy(&buf[..n]));
            assert!(request.len()<4096);
        }
        assert!(request.starts_with("GET /events?"),"{request}");
        assert!(request.contains("job=15"),"{request}");
        assert!(request.contains("task=7"),"{request}");
        assert!(request.contains("order=desc"),"{request}");
        let body=json!({"job_id":"15","order":"desc",
            "events":[{
                "cursor":54,"event":{
                    "event_id":"worker_event_0001","job_id":"15",
                    "task_id":"7","type":"task.progress",
                    "message":"Provider reported real progress"}}],
            "next_cursor":54}).to_string();
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),body).unwrap();
    });
    let prior=fixture.job();
    let events=DaemonServices::event_history(&mut host,"15",Some("7"),8).unwrap();
    server.join().unwrap();
    assert_eq!(events.len(),1);
    assert_eq!(events[0]["event_id"],"worker_event_0001");
    assert_eq!(events[0]["type"],"task.progress");
    assert_eq!(fixture.job(),prior,
        "historical events can never mutate Graph/SQLite Task state");
    assert!(DaemonServices::event_history(&mut host,"15",Some("unrelated"),8)
        .is_err(),"other Tasks cannot be used to query external history");
    assert!(DaemonServices::event_history(&mut host,"other",None,8).is_err(),
        "unknown Jobs cannot trigger external history reads");
}

#[test]
fn invalid_events_bus_history_falls_back_to_empty_not_fabricated_progress(){
    use std::{io::{Read,Write},net::TcpListener,thread};
    let fixture=Fixture::new();
    let mut host=IsolatedSQLiteWriteHost::new(fixture.config.clone());
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();
    host.set_loopback_event_history_api(&format!(
        "http://127.0.0.1:{}/",listener.local_addr().unwrap().port())).unwrap();
    let server=thread::spawn(move ||{
        let (mut stream,_)=listener.accept().unwrap();
        let mut request=[0u8;2048];let _=stream.read(&mut request).unwrap();
        // The Events Bus service must never forge this Job identity.
        let body=json!({"job_id":"different-job","order":"desc",
            "events":[{"cursor":1,"event":{"event_id":"false",
                "job_id":"different-job","task_id":"7","type":"task.completed"}}],
            "next_cursor":1}).to_string();
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),body).unwrap();
    });
    let before=fixture.job();
    let history=DaemonServices::event_history(&mut host,"15",None,20).unwrap();
    server.join().unwrap();
    assert!(history.is_empty(),
        "wrong-Job EventsBus response is not authoritative Worker evidence");
    assert_eq!(fixture.job(),before);
}

#[test]
fn trusted_loopback_model_events_commit_graph_sqlite_and_reject_forged_start(){
    use agents_relay_rust2::{
        events::event_for,execution_event_identity::execution_event_source,
    };
    use std::{io::{Read,Write},net::TcpListener,thread};
    let fixture=Fixture::new();
    let execution="isolate_model_exec_0001";
    let store=SQLiteRelayStore::open_without_claim_reset(
        &relay_unified_store_path(&fixture.config.store_directory),Some("15")).unwrap();
    store.mutate_job("15",|mut job|{
        job["tasks"][0]["adapter"]=json!("chatgpt");
        job["tasks"][0]["state"]=json!("QUEUED");
        job["tasks"][0]["attempt"]=json!(1);
        job["tasks"][0]["executionId"]=json!(execution);
        job["tasks"][0]["leaseOwner"]=json!("isolated-worker-owner");
        job["tasks"][0]["leaseExpiresAt"]=json!("2026-11-21T23:59:59.000Z");
        job["tasks"][0]["error"]=Value::Null;
        Ok(job)
    }).unwrap();
    drop(store);
    let source=json!({"id":execution_event_source("15","7",execution),
        "agent":"fixture","component":"agents-relay"});
    let forged=json!({"id":"job/15/task/7/execution/forged",
        "agent":"attacker","component":"agents-relay"});
    let events=vec![
        event_for("15","7",None,"task.started","started",
            "FORGED start",None,None,Some(forged)),
        event_for("15","7",None,"task.started","started",
            "Real leased Worker start",None,None,Some(source.clone())),
        event_for("15","7",None,"task.completed","completed",
            "Real leased Worker terminal",None,Some(json!({"output":"verified"})),
            Some(source)),
    ];
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();
    let api=format!("http://127.0.0.1:{}/",listener.local_addr().unwrap().port());
    let server=thread::spawn(move ||{
        let (mut stream,_)=listener.accept().unwrap();
        stream.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
        let mut request=String::new();let mut buf=[0u8;1024];
        while !request.contains("\r\n\r\n"){
            let n=stream.read(&mut buf).unwrap();assert!(n>0);
            request.push_str(&String::from_utf8_lossy(&buf[..n]));
        }
        assert!(request.starts_with("GET /events?"),"{request}");
        assert!(request.contains("order=asc"),"{request}");
        assert!(request.contains("after=0"),"{request}");
        let payload=json!({"job_id":"15","order":"asc",
            "events":events.into_iter().enumerate().map(|(i,event)|
                json!({"cursor":i+1,"event":event})).collect::<Vec<_>>(),
            "next_cursor":3}).to_string();
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),payload).unwrap();
    });
    let mut host=IsolatedSQLiteWriteHost::new(fixture.config.clone());
    assert!(host.enable_isolated_model_event_ingress().is_err());
    host.set_loopback_event_history_api(&api).unwrap();
    // Reading external history without trusted model-ingress opt-in
    // cannot advance even an already-leased Task.
    assert_eq!(host.poll_isolated_model_worker_events("15").unwrap(),0);
    assert_eq!(fixture.job()["tasks"][0]["state"],"QUEUED");
    host.enable_isolated_model_event_ingress().unwrap();
    assert_eq!(host.poll_isolated_model_worker_events("15").unwrap(),2);
    server.join().unwrap();
    let committed=fixture.job();
    assert_eq!(committed["tasks"][0]["state"],"SUCCEEDED");
    assert_eq!(committed["tasks"][0]["attempt"],1);
    assert!(committed["tasks"][0]["executionId"].is_null());
    let path=relay_unified_store_path(&fixture.config.store_directory);
    let sqlite=SQLiteRelayStore::open_without_claim_reset(&path,Some("15")).unwrap();
    let rows:i64=sqlite.db.query_row(
        "SELECT COUNT(*) FROM workflow_event_outbox WHERE event_key LIKE 'model-event/15/7/%'",
        [],|row|row.get(0)).unwrap();
    assert_eq!(rows,2,"only two real Graph-authorized model events are persisted");
    drop(sqlite);drop(host);
    let mut restarted=IsolatedSQLiteWriteHost::new(fixture.config.clone());
    restarted.set_loopback_event_history_api(&api).unwrap();
    restarted.enable_isolated_model_event_ingress().unwrap();
    assert_eq!(restarted.poll_isolated_model_worker_events("15").unwrap(),0,
        "no active execution after terminal: daemon restart cannot replay old events");
    assert_eq!(fixture.job(),committed);
}

#[test]
fn opt_in_loopback_nats_push_commits_only_graph_authorized_model_worker_events(){
    use agents_relay_rust2::{
        events::event_for,execution_event_identity::execution_event_source,
    };
    use std::{io::{BufRead,BufReader,Write},net::TcpListener,thread,time::{Duration,Instant}};
    let f=Fixture::new();
    let execution="isolated-nats-generation-1";
    let store=SQLiteRelayStore::open_without_claim_reset(
        &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
    store.mutate_job("15",|mut job|{
        job["tasks"][0]["adapter"]=json!("chatgpt");
        job["tasks"][0]["state"]=json!("QUEUED");
        job["tasks"][0]["executionId"]=json!(execution);
        job["tasks"][0]["leaseOwner"]=json!("isolated-owned-model");
        job["tasks"][0]["leaseExpiresAt"]=json!("2027-11-21T23:59:59.000Z");
        job["tasks"][0]["attempt"]=json!(1);
        Ok(job)
    }).unwrap();
    drop(store);
    let expected_source=json!({
        "id":execution_event_source("15","7",execution),
        "agent":"fixture","component":"agents-relay",
    });
    let events=vec![
        event_for("15","7",None,"task.started","started","forged nats worker",
            None,None,Some(json!({"id":"job/15/task/7/execution/unrelated"}))),
        event_for("15","7",None,"task.started","started","real nats worker",
            None,None,Some(expected_source.clone())),
        event_for("15","7",None,"task.completed","completed","real nats completion",
            None,None,Some(expected_source)),
    ];
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();
    let api=format!("nats://127.0.0.1:{}/",listener.local_addr().unwrap().port());
    let server=thread::spawn(move||{
        let (mut socket,_)=listener.accept().unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        socket.write_all(b"INFO {}\r\n").unwrap();
        let mut reader=BufReader::new(socket.try_clone().unwrap());
        let mut saw_sub=false;
        for _ in 0..8{
            let mut line=String::new();
            let bytes=reader.read_line(&mut line).unwrap();
            if bytes==0{break;}
            if line.starts_with("SUB "){
                assert!(line.contains("relay.events.job.> 1"),"{line}");
                saw_sub=true;break;
            }
        }
        assert!(saw_sub,"Rust NATS client failed to subscribe to its local Job event subject");
        for event in events{
            let subject=format!("relay.events.job.15.{}",event["type"].as_str().unwrap());
            let payload=event.to_string();
            write!(socket,"MSG {} 1 {}\r\n{}\r\n",subject,payload.len(),payload).unwrap();
        }
        socket.flush().unwrap();
        thread::sleep(Duration::from_millis(300));
    });
    let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
    for value in ["nats://example.com:4222/","https://127.0.0.1:4222/",
        "nats://127.0.0.1:4222/private","nats://127.0.0.1:4222/?x=1"]{
        assert!(host.set_loopback_model_nats(value).is_err(),"{value}");
    }
    assert!(host.enable_isolated_model_event_ingress().is_err(),
        "NATS and history may not be implicitly enabled");
    host.set_loopback_model_nats(&api).unwrap();
    assert_eq!(host.poll_isolated_model_worker_events("15").unwrap(),0,
        "NATS subscription alone cannot bypass explicit trust opt-in");
    host.enable_isolated_model_event_ingress().unwrap();
    let started=Instant::now();
    let accepted=loop{
        let count=host.poll_isolated_model_worker_events("15").unwrap();
        if count>0{break count;}
        assert!(started.elapsed()<Duration::from_secs(6),
            "Native NATS events were never admitted into Graph/SQLite");
        thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(accepted,2,"forged NATS source cannot advance a Task");
    server.join().unwrap();
    let saved=f.job();
    assert_eq!(saved["tasks"][0]["state"],"SUCCEEDED");
    assert_eq!(saved["tasks"][0]["attempt"],1);
    assert!(saved["tasks"][0]["executionId"].is_null());
    let store=SQLiteRelayStore::open_without_claim_reset(
        &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
    let count:i64=store.db.query_row(
        "SELECT COUNT(*) FROM workflow_event_outbox WHERE event_key LIKE 'model-event/15/7/%'",
        [],|row|row.get(0)).unwrap();
    assert_eq!(count,2);
    drop(store);drop(host);
    let mut restarted=IsolatedSQLiteWriteHost::new(f.config.clone());
    assert_eq!(restarted.poll_isolated_model_worker_events("15").unwrap(),0);
    assert_eq!(saved,f.job());
}

#[test]
fn nats_disconnection_recovers_same_execution_and_never_duplicates_durable_completion(){
    use agents_relay_rust2::{
        events::event_for,execution_event_identity::execution_event_source,
    };
    use std::{io::{BufRead,BufReader,Write},net::TcpListener,
        sync::{Arc,atomic::{AtomicBool,Ordering}},thread,time::{Duration,Instant}};
    let fixture=Fixture::new();
    let generation="nats-reconnect-generation-001";
    let store=SQLiteRelayStore::open_without_claim_reset(
        &relay_unified_store_path(&fixture.config.store_directory),Some("15")).unwrap();
    store.mutate_job("15",|mut job|{
        let task=&mut job["tasks"][0];
        task["adapter"]=json!("chatgpt");
        task["state"]=json!("QUEUED");
        task["attempt"]=json!(1);
        task["executionId"]=json!(generation);
        task["leaseOwner"]=json!("isolated-reconnect-owner");
        task["leaseExpiresAt"]=json!("2027-11-21T23:59:59.000Z");
        Ok(job)
    }).unwrap();
    drop(store);
    let source=json!({"id":execution_event_source("15","7",generation),
        "agent":"fixture","component":"agents-relay"});
    let started=event_for("15","7",None,"task.started","started",
        "initial NATS subscription",None,None,Some(source.clone()));
    let completed=event_for("15","7",None,"task.completed","completed",
        "recovered NATS subscription",None,None,Some(source));
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();
    let nats_url=format!("nats://127.0.0.1:{}/",listener.local_addr().unwrap().port());
    let allow_disconnect=Arc::new(AtomicBool::new(false));
    let gate=Arc::clone(&allow_disconnect);
    let server=thread::spawn(move||{
        for round in 0..2{
            let (mut socket,_)=listener.accept().unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(6))).unwrap();
            socket.write_all(b"INFO {}\r\n").unwrap();
            let mut reader=BufReader::new(socket.try_clone().unwrap());
            let mut subscribed=false;
            for _ in 0..8{
                let mut line=String::new();
                assert!(reader.read_line(&mut line).unwrap()>0);
                if line.starts_with("SUB "){
                    assert!(line.contains("relay.events.job.> 1"),"{line}");
                    subscribed=true;break;
                }
            }
            assert!(subscribed,"native EventBus failed to re-SUB after disconnect");
            let events=if round==0{vec![&started]}else{vec![&started,&completed]};
            for event in events{
                let topic=format!("relay.events.job.15.{}",event["type"].as_str().unwrap());
                let json=event.to_string();
                write!(socket,"MSG {topic} 1 {}\r\n{json}\r\n",json.len()).unwrap();
            }
            socket.flush().unwrap();
            if round==0{
                let deadline=Instant::now()+Duration::from_secs(7);
                while !gate.load(Ordering::Acquire){
                    assert!(Instant::now()<deadline,"initial event never reached SQLite");
                    thread::sleep(Duration::from_millis(10));
                }
                // Both socket clones must close; reader detects EOF.
                drop(reader);
            }else{
                thread::sleep(Duration::from_millis(180));
            }
        }
    });
    let mut host=IsolatedSQLiteWriteHost::new(fixture.config.clone());
    host.set_loopback_model_nats(&nats_url).unwrap();
    host.enable_isolated_model_event_ingress().unwrap();
    let deadline=Instant::now()+Duration::from_secs(12);
    let mut applied=0;
    loop{
        applied+=host.poll_isolated_model_worker_events("15").unwrap();
        let current=fixture.job();
        if current["tasks"][0]["state"]=="RUNNING"{
            allow_disconnect.store(true,Ordering::Release);
        }
        if current["tasks"][0]["state"]=="SUCCEEDED"{break;}
        assert!(Instant::now()<deadline,
            "Native NATS never reconnected to deliver leased Worker terminal: {current}");
        thread::sleep(Duration::from_millis(25));
    }
    server.join().unwrap();
    let final_job=fixture.job();
    assert_eq!(applied,2,"resubmitted duplicate started event must be idempotent");
    assert_eq!(final_job["tasks"][0]["state"],"SUCCEEDED");
    assert_eq!(final_job["tasks"][0]["attempt"],1);
    let store=SQLiteRelayStore::open_without_claim_reset(
        &relay_unified_store_path(&fixture.config.store_directory),Some("15")).unwrap();
    let accepted:i64=store.db.query_row(
        "SELECT COUNT(*) FROM workflow_event_outbox WHERE event_key LIKE 'model-event/15/7/%'",
        [],|row|row.get(0)).unwrap();
    assert_eq!(accepted,2,"disconnect/reconnect never duplicates durable receipts");
    drop(store);drop(host);
    assert_eq!(final_job,fixture.job(),"post-disconnect Job must remain immutable");
}

#[test]
fn node_dashboard_sse_envelopes_only_contain_graph_sqlite_committed_snapshots(){
    use std::sync::mpsc::TryRecvError;
    let fixture=Fixture::new();
    let mut host=IsolatedSQLiteWriteHost::new(fixture.config.clone());
    let observer=DaemonServices::subscribe_events(&mut host);
    assert!(matches!(observer.try_recv(),Err(TryRecvError::Empty)));
    let initial=fixture.job();
    assert!(DaemonServices::task_action(&mut host,"15","missing","retry").is_err());
    assert_eq!(fixture.job(),initial);
    assert!(matches!(observer.try_recv(),Err(TryRecvError::Empty)),
        "Graph denied Task must never send fabricated SSE progress");
    let saved=DaemonServices::task_action(&mut host,"15","7","retry").unwrap();
    assert_eq!(saved["tasks"][0]["state"],"QUEUED");
    assert_eq!(saved,fixture.job());
    let relay=observer.try_recv().expect("canonical wake should be an SSE relay frame");
    assert!(relay.starts_with("event: relay\ndata: "),"{relay}");
    assert!(relay.ends_with("\n\n"));
    let wake:Value=serde_json::from_str(
        relay.strip_prefix("event: relay\ndata: ").unwrap().trim()).unwrap();
    assert_eq!(wake["event"]["type"],"relay.wake");
    assert_eq!(wake["event"]["jobId"],"15");
    let snapshot=observer.try_recv().expect("committed Task snapshot must reach EventSource");
    assert!(snapshot.starts_with("data: "),"{snapshot}");
    let decoded:Value=serde_json::from_str(
        snapshot.strip_prefix("data: ").unwrap().trim()).unwrap();
    assert_eq!(decoded["job"],saved);
    assert!(matches!(observer.try_recv(),Err(TryRecvError::Empty)),
        "one changed SQLite revision must not cause duplicate SSE snapshots");
}

#[test]
fn isolated_daemon_plan_apply_uses_exact_generation_and_durable_graph_sqlite(){
    let f=Fixture::new();
    let store=SQLiteRelayStore::open_without_claim_reset(
        &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
    store.mutate_job("15",|mut job|{
        job["tasks"][0]["state"]=json!("SUCCEEDED");
        job["autoMerge"]=json!(false);
        job["reviewEnabled"]=json!(false);
        job["plans"]=json!([{
            "id":"plan-1","jobId":"15","status":"PLANNING",
            "round":1,"source":"model-planner",
            "executionId":"isolated-plan-generation-1",
            "leaseOwner":"isolated-plan-owner",
            "leaseExpiresAt":"2027-11-20T00:00:00Z",
            "attempt":1,"maxAttempts":3,"manualPlanning":true,
            "createdAt":"2026-11-19T00:00:00.000Z",
            "updatedAt":"2026-11-19T00:00:00.000Z",
            "trigger":{"source":"manual"},"forceRestate":false,
            "generatedTaskIds":[]
        }]);
        Ok(job)
    }).unwrap();drop(store);
    let candidate=json!({"objective_status":"satisfied",
        "assessment":"Task verified by original Graph",
        "next_tasks":[],"unblocks":[]});
    let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
    let original=f.job();
    let command=|generation:&str,candidate:&Value|json!({
        "command":"plan.apply","jobId":"15","planId":"plan-1",
        "executionId":generation,"proposal":candidate
    });
    assert!(DaemonServices::control(&mut host,
        &command("foreign-generation",&candidate)).is_err());
    assert_eq!(f.job(),original,"forged Plan generation cannot mutate Job");
    let invalid=json!({"objective_status":"satisfied",
        "assessment":"Malformed child cannot enter Task Graph",
        "next_tasks":[{"id":"bad-child","title":"Unbound Worker"}],
        "unblocks":[]});
    assert!(DaemonServices::control(&mut host,
        &command("isolated-plan-generation-1",&invalid)).is_err());
    assert_eq!(f.job(),original,"invalid candidate cannot mutate Job");
    let accepted=DaemonServices::control(&mut host,
        &command("isolated-plan-generation-1",&candidate)).unwrap();
    assert_eq!(accepted["status"],"SUCCEEDED");
    assert_eq!(accepted["appliedExecutionId"],"isolated-plan-generation-1");
    let saved=f.job();
    assert_eq!(saved["plans"][0],accepted);
    assert_eq!(saved["tasks"][0]["state"],"SUCCEEDED");
    let store=SQLiteRelayStore::open_without_claim_reset(
        &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
    let outbox:i64=store.db.query_row(
        "SELECT COUNT(*) FROM workflow_event_outbox WHERE event_key LIKE 'isolated-planner/15/planner.completed/%'",
        [],|row|row.get(0)).unwrap();
    assert_eq!(outbox,1);
    drop(store);drop(host);
    let mut restarted=IsolatedSQLiteWriteHost::new(f.config.clone());
    let replay=DaemonServices::control(&mut restarted,
        &command("isolated-plan-generation-1",&candidate)).unwrap();
    assert_eq!(replay,accepted,"same Plan generation replay idempotent");
    assert_eq!(f.job(),saved,"Plan completed persisted after restart");
}

#[test]
fn background_history_wait_never_blocks_scheduler_and_retains_execution_fence(){
    use agents_relay_rust2::{events::event_for,execution_event_identity::execution_event_source};
    use std::{io::{Read,Write},net::TcpListener,sync::mpsc,thread,time::{Duration,Instant}};
    let f=Fixture::new();let execution="background-codex-generation-1";
    let path=relay_unified_store_path(&f.config.store_directory);
    let store=SQLiteRelayStore::open_without_claim_reset(&path,Some("15")).unwrap();
    store.mutate_job("15",|mut job|{
        let task=&mut job["tasks"][0];task["adapter"]=json!("codex");task["state"]=json!("QUEUED");
        task["executionId"]=json!(execution);task["attempt"]=json!(1);task["error"]=Value::Null;
        task["leaseOwner"]=json!("fixture-owner");task["leaseExpiresAt"]=json!("2027-11-21T23:59:59.000Z");
        task["gitDeliveryRequired"]=json!(false);Ok(job)
    }).unwrap();
    let source=json!({"id":execution_event_source("15","7",execution),"agent":"fixture","component":"agents-relay"});
    let events=vec![event_for("15","7",None,"task.started","started","forged",None,None,
        Some(json!({"id":"job/15/task/7/execution/foreign"}))),
        event_for("15","7",None,"task.started","started","real",None,None,Some(source.clone())),
        event_for("15","7",None,"task.completed","completed","terminal",None,Some(json!({"output":"verified"})),Some(source))];
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();let api=format!("http://{}/",listener.local_addr().unwrap());
    let (seen,request)=mpsc::channel();let (release,gate)=mpsc::channel();
    let server=thread::spawn(move||{
        let (mut stream,_)=listener.accept().unwrap();stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut raw=String::new();let mut buf=[0u8;1024];while !raw.contains("\r\n\r\n"){
            let n=stream.read(&mut buf).unwrap();assert!(n>0);raw.push_str(&String::from_utf8_lossy(&buf[..n]));}
        assert!(raw.contains("after=0"));seen.send(()).unwrap();gate.recv_timeout(Duration::from_secs(3)).unwrap();
        let body=json!({"job_id":"15","order":"asc","events":events.into_iter().enumerate().map(|(i,event)|json!({"cursor":i+1,"event":event})).collect::<Vec<_>>(),"next_cursor":3}).to_string();
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
    });
    let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());host.set_loopback_event_history_api(&api).unwrap();
    host.enable_isolated_model_event_ingress().unwrap();host.start_background_event_io().unwrap();
    let started=Instant::now();assert_eq!(host.poll_model_events("15").unwrap(),0);
    assert!(started.elapsed()<Duration::from_millis(250),"scheduler waited for HTTP history");
    request.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(f.job()["tasks"][0]["state"],"QUEUED");
    // This independent SQLite commit must wake the scheduler without NATS.
    store.mutate_job("15",|mut job|{job["title"]=json!("External committed edit");Ok(job)}).unwrap();
    let wake=Instant::now();while !host.has_pending_model_events(){assert!(wake.elapsed()<Duration::from_millis(800));thread::sleep(Duration::from_millis(20));}
    assert_eq!(host.load("15").unwrap()["title"],"External committed edit");
    release.send(()).unwrap();server.join().unwrap();
    let started=Instant::now();let mut count=0;while count<2{count+=host.poll_model_events("15").unwrap();assert!(started.elapsed()<Duration::from_secs(3));thread::sleep(Duration::from_millis(10));}
    assert_eq!(count,2);assert_eq!(f.job()["tasks"][0]["state"],"SUCCEEDED");
    assert_eq!(host.poll_model_events("15").unwrap(),0);
    let rows:i64=store.db.query_row("SELECT count(*) FROM workflow_event_outbox WHERE event_key LIKE 'model-event/15/7/%'",[],|r|r.get(0)).unwrap();
    assert_eq!(rows,2);drop(host);
}

fn with_recovery_gate(f:&Fixture)->Value{
 let mut job=f.job();
 job["tasks"][0]["resolution"]=json!({"path":"escalation_gate","owner":"troubleshooter",
   "state":"waiting","targetTaskId":"7","recoveryExecutionId":"recover-1","rootCause":"blocked"});
 job["tasks"].as_array_mut().unwrap().push(json!({"id":"8","jobId":"15","kind":"work",
   "agentName":"troubleshooter","state":"BLOCKED","attempt":1,"maxAttempts":1,
   "parentTaskId":"7","recoveryForAttempt":2,"executionId":null,"dependencies":[],
   "escalation":{"status":"pending","originalTaskId":"7","recoveryExecutionId":"recover-1"}}));
 job
}

#[test]
fn manual_retry_retires_previous_episode_even_when_recovery_already_cancelled(){
 let f=Fixture::new();let mut job=with_recovery_gate(&f);
 job["tasks"][1]["state"]=json!("CANCELLED");
 let store=SQLiteRelayStore::open_without_claim_reset(
   &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
 store.save_job(&job).unwrap();
 let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let next=DaemonServices::task_command(&mut host,&json!({"jobId":"15","taskId":"7","action":"retry"})).unwrap();
 assert_eq!(next["tasks"][0]["state"],"QUEUED");
 assert!(next["tasks"][0].get("resolution").is_none());
 assert_eq!(next["tasks"][0]["resolutionHistory"][0]["resolution"],job["tasks"][0]["resolution"]);
 assert_eq!(next["tasks"][1]["state"],"CANCELLED");
 assert_eq!(next,f.job());
 drop(host);
 let mut failed=f.job();failed["tasks"][0]["state"]=json!("FAILED");
 store.save_job(&failed).unwrap();
 assert_eq!(agents_relay_rust2::runtime_status::derive_job_runtime_status(&f.job(),""),"FAILED");
}

#[test]
fn cancellation_retires_only_the_exact_troubleshooter_gate(){
 use agents_relay_rust2::task_actions::dispatch_task_action_snapshot;
 let f=Fixture::new();let job=with_recovery_gate(&f);
 let request=json!({"id":"task.cancel","taskId":"8"});
 let (next,_)=dispatch_task_action_snapshot(&graph(),&job,&request,None).unwrap();
 assert_eq!(next["tasks"][1]["state"],"CANCELLED");
 assert_eq!(next["tasks"][0]["state"],"FAILED");
 assert!(next["tasks"][0].get("resolution").is_none());
 assert_eq!(next["tasks"][0]["resolutionHistory"][0]["resolution"],job["tasks"][0]["resolution"]);
 for (key,value) in [("recoveryExecutionId",json!("different")),("path",json!("blocker_job_dependency")),
   ("owner",json!("planner"))]{
   let mut unrelated=job.clone();unrelated["tasks"][0]["resolution"][key]=value;
   let (next,_)=dispatch_task_action_snapshot(&graph(),&unrelated,&request,None).unwrap();
   assert_eq!(next["tasks"][0]["resolution"],unrelated["tasks"][0]["resolution"]);
   assert!(next["tasks"][0].get("resolutionHistory").is_none());
 }
 let mut stale=job.clone();stale["tasks"][1]["recoveryForAttempt"]=json!(1);
 let (next,_)=dispatch_task_action_snapshot(&graph(),&stale,&request,None).unwrap();
 assert_eq!(next["tasks"][0]["resolution"],stale["tasks"][0]["resolution"]);
}
#[test]
fn manual_retry_cancels_blocked_troubleshooter_and_preserves_independent_dependency(){
 use agents_relay_rust2::task_actions::dispatch_task_action_snapshot;
 let f=Fixture::new();let job=with_recovery_gate(&f);
 let request=json!({"id":"task.retry","taskId":"7"});
 let (next,_)=dispatch_task_action_snapshot(&graph(),&job,&request,None).unwrap();
 assert!(next["tasks"][0].get("resolution").is_none());
 assert_eq!(next["tasks"][1]["state"],"CANCELLED");
 let mut dependent=job.clone();dependent["tasks"][0]["resolution"]["path"]=json!("same_job_dependency");
 let (next,_)=dispatch_task_action_snapshot(&graph(),&dependent,&request,None).unwrap();
 assert_eq!(next["tasks"][0]["resolution"],dependent["tasks"][0]["resolution"]);
}


#[test]
fn recovery_input_commits_separately_and_is_consumed_by_exact_claim(){
 use agents_relay_rust2::{reconciler::Reconciler,managed_worker_input::recovery_assignment};
 let f=Fixture::new();
 let store=SQLiteRelayStore::open_without_claim_reset(
  &relay_unified_store_path(&f.config.store_directory),Some("15")).unwrap();
 let mut job=f.job();
 job["tasks"][0]["input"]=json!("original task input");
 job["tasks"][0]["error"]=json!("old failure");
 job["tasks"][0]["executionHistory"]=json!([{"id":"old-exec","attempt":2}]);
 store.save_job(&job).unwrap();
 let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let bad=json!({"jobId":"15","taskId":"7","action":"retry","continuationInput":""});
 assert!(DaemonServices::task_command(&mut host,&bad).is_err());
 assert_eq!(f.job(),job);
 let request=json!({"jobId":"15","taskId":"7","action":"retry","continuationInput":"continue review"});
 let queued=DaemonServices::task_command(&mut host,&request).unwrap();
 assert_eq!(queued["tasks"][0]["input"],"original task input");
 assert_eq!(queued["tasks"][0]["pendingRecovery"]["input"],"continue review");
 assert_eq!(queued["tasks"][0]["pendingRecovery"]["failureReason"],"old failure");
 assert_eq!(queued,f.job());
 drop(host);
 let mut rec=Reconciler::new(graph(),f.config.store_directory.clone(),f.root.join("profiles"),
   f.root.join("routing.json"),f.root.join("rules.md"),json!({"owner":"recovery-test"}));
 let claim=rec.claim_task_execution(&f.job(),"7").unwrap().unwrap();
 let t=&claim["tasks"][0];
 assert!(t.get("pendingRecovery").is_none());
 assert_eq!(t["executionHistory"][1]["recovery"]["input"],"continue review");
 assert_eq!(t["executionHistory"][1]["id"],t["executionId"]);
 assert!(recovery_assignment(t).unwrap().contains("continue review"));
 store.save_job(&claim).unwrap();
 let mut next=f.job();
 next["tasks"][0]["state"]=json!("FAILED");
 next["tasks"][0]["executionId"]=Value::Null;
 store.save_job(&next).unwrap();
 let mut host=IsolatedSQLiteWriteHost::new(f.config.clone());
 let no_input=DaemonServices::task_command(&mut host,&json!({"jobId":"15","taskId":"7","action":"retry"})).unwrap();
 let claim2=rec.claim_task_execution(&no_input,"7").unwrap().unwrap();
 let t2=&claim2["tasks"][0];
 assert!(t2["executionHistory"][2]["recovery"].get("input").is_none());
 assert!(!recovery_assignment(t2).unwrap().contains("continue review"));
 assert_eq!(t2["input"],"original task input");
}


#[test]
fn recovery_agent_instruction_uses_graph_authorized_original_task_only(){
 use agents_relay_rust2::{task_actions::dispatch_task_action_snapshot,
   reconciler::Reconciler,managed_worker_input::recovery_assignment};
 let f=Fixture::new();let mut job=f.job();
 job["tasks"][0]["input"]=json!("unchanged assignment");
 job["tasks"][0]["agentName"]=json!("editor");
 job["tasks"][0]["error"]=json!("prior failure");
 job["tasks"][0]["executionHistory"]=json!([{"id":"old","attempt":2}]);
 job["tasks"].as_array_mut().unwrap().push(json!({"id":"8","jobId":"15","kind":"work",
   "state":"RUNNING","agentName":"troubleshooter","parentTaskId":"7","executionId":"repair-exec",
   "attempt":1,"maxAttempts":1,"dependencies":[]}));
 let request=json!({"id":"task.recover","taskId":"7","recoveryTaskId":"8",
   "continuationInput":"Use verified fix, then finish", "recoveryDiagnosis":{
    "failureKind":"task_failure","reason":"fixed prerequisite","evidence":"verified receipt","reroute":false}});
 let (queued,task)=dispatch_task_action_snapshot(&graph(),&job,&request,None).unwrap();
 assert_eq!(task["input"],"unchanged assignment");
 assert_eq!(task["pendingRecovery"]["source"],"agent");
 assert_eq!(task["pendingRecovery"]["recoveryTaskId"],"8");
 assert_eq!(task["pendingRecovery"]["diagnosis"]["reason"],"fixed prerequisite");
 assert_eq!(queued["tasks"][1]["state"],"RUNNING");
 let mut rec=Reconciler::new(graph(),f.config.store_directory.clone(),f.root.join("profiles"),
   f.root.join("routing.json"),f.root.join("rules.md"),json!({"owner":"recovery-agent-test"}));
 // A live Troubleshooter may fence the original claim. Verify the pending
 // instruction on the ordinary claim after the Troubleshooter exits.
 let mut ready=queued;ready["tasks"][1]["state"]=json!("SUCCEEDED");ready["tasks"][1]["executionId"]=Value::Null;
 let claim=rec.claim_task_execution(&ready,"7").unwrap().unwrap();
 let prompt=recovery_assignment(&claim["tasks"][0]).unwrap();
 assert!(prompt.contains("Use verified fix, then finish")&&prompt.contains("verified receipt"));
 let mut unrelated=job.clone();unrelated["tasks"][1]["parentTaskId"]=json!("unrelated");
 assert!(dispatch_task_action_snapshot(&graph(),&unrelated,&request,None).is_err());
}

#[test]
fn recovery_input_survives_provider_fallback_only_within_same_attempt(){
    use agents_relay_rust2::task_actions::claim_recovery;
    let mut task=json!({"executionHistory":[{"id":"old","attempt":2,
        "recovery":{"source":"operator","input":"continue cut"}}]});
    let mut fallback=json!({"id":"replacement","attempt":2});
    claim_recovery(&mut task,&mut fallback);
    assert_eq!(fallback["recovery"]["input"],"continue cut");
    let mut retry=json!({"id":"later","attempt":3});
    claim_recovery(&mut task,&mut retry);
    assert!(retry["recovery"].get("input").is_none());
}
