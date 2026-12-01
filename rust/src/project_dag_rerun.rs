//! Graph-authorized Project Run node revision intake. This is an ingress
//! reducer only: normal Task reconciliation dispatches and completes it.
use crate::{
    agent_graph::{parse_agent_graph, AgentGraph},
    local_merge_lock::iso8601_now,
    workflow::{entity_creation::create_task_entity, lifecycle::dispatch_job_lifecycle_sync},
};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}
fn tasks(job: &Value) -> &[Value] {
    job.get("tasks")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}
fn hash(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn coordinator(t: &Value) -> bool {
    s(t, "title") == "Coordinator"
        && t.get("parentTaskId").is_none_or(Value::is_null)
        && !s(t, "agentGraph").is_empty()
}
fn parse_input(task: &Value) -> Result<Value, String> {
    serde_json::from_str(s(task, "input"))
        .map_err(|e| format!("DAG Task input is not structured JSON: {e}"))
}
fn run_binding(
    job: &Value,
    project: &Path,
    parent: &Value,
) -> Result<(PathBuf, Value, Value), String> {
    let root =
        fs::canonicalize(project).map_err(|e| format!("Project Run root unavailable: {e}"))?;
    if job.get("private") == Some(&Value::Bool(false)) {
        return Err("Only private Project Run Jobs can rerun DAG nodes".into());
    }
    if job
        .get("projectRoot")
        .and_then(Value::as_str)
        .is_some_and(|bound| fs::canonicalize(bound).ok().as_ref() != Some(&root))
    {
        return Err("Job projectRoot differs from the canonical Run binding".into());
    }
    let bound = job
        .pointer("/graphStartContext/projectRoot")
        .and_then(Value::as_str)
        .ok_or("Job has no Project Run root binding")?;
    if fs::canonicalize(bound).map_err(|e| e.to_string())? != root {
        return Err("Project root differs from immutable Job binding".into());
    }
    let workspace = job
        .pointer("/graphStartContext/workspaceRoot")
        .and_then(Value::as_str)
        .ok_or("Project Run workspace binding missing")?;
    if root.parent()
        != Some(
            fs::canonicalize(workspace)
                .map_err(|e| e.to_string())?
                .as_path(),
        )
    {
        return Err("Project Run is not an independent workspace child".into());
    }
    let manifest_path = root.join("project.run.json");
    let manifest: Value = serde_json::from_slice(
        &fs::read(&manifest_path).map_err(|e| format!("Project Run manifest unavailable: {e}"))?,
    )
    .map_err(|e| format!("Invalid Project Run manifest: {e}"))?;
    if manifest["schemaVersion"] != 1
        || manifest["rerunEnabled"] != true
        || manifest.pointer("/reviewEnabled") == Some(&json!(true))
        || manifest.pointer("/autoMerge") == Some(&json!(false))
    {
        return Err(
            "Project Run must explicitly opt in and use the safe review/merge policy".into(),
        );
    }
    if job["reviewEnabled"] != false
        || job.get("localMerge").is_some_and(|v| !v.is_null())
        || job
            .get("delegatedFinalReviewTaskId")
            .is_some_and(|v| !v.is_null())
        || tasks(job).iter().any(|t| t["gitDeliveryRequired"] == true)
    {
        return Err(
            "Project Run rerun is disabled when review, publication, or merge policy is configured"
                .into(),
        );
    }
    let run_output = PathBuf::from(s(&parent["output"], "path"));
    let run_dir = fs::canonicalize(
        run_output
            .parent()
            .ok_or("Coordinator receipt path has no directory")?,
    )
    .map_err(|e| e.to_string())?;
    let runs = fs::canonicalize(root.join("runs"))
        .map_err(|e| format!("Private Project Run runs/ directory unavailable: {e}"))?;
    if !run_dir.starts_with(&runs) || run_dir == runs {
        return Err("Canonical Run directory is outside private runs/".into());
    }
    let canonical_receipt = fs::canonicalize(&run_output)
        .map_err(|e| format!("Canonical Run receipt unavailable: {e}"))?;
    if !canonical_receipt.starts_with(&run_dir) || !canonical_receipt.is_file() {
        return Err("Canonical Run receipt escaped its bound Run directory".into());
    }
    let receipt: Value = serde_json::from_slice(
        &fs::read(&run_output).map_err(|e| format!("Canonical Run receipt unavailable: {e}"))?,
    )
    .map_err(|e| format!("Canonical Run receipt is invalid JSON: {e}"))?;
    if receipt["status"] != "COMPLETED"
        || receipt["jobId"] != job["id"]
        || receipt["coordinatorTaskId"] != parent["id"]
        || receipt
            .pointer("/output/dag/graphHash")
            .and_then(Value::as_str)
            != Some(hash(s(parent, "agentGraph").as_bytes()).as_str())
    {
        return Err(
            "Canonical Run receipt does not match the bound Job, Coordinator and graph".into(),
        );
    }
    Ok((run_dir, manifest, receipt))
}
fn descendants(graph: &AgentGraph, node: &str) -> Result<HashSet<String>, String> {
    if !graph.nodes.iter().any(|(id, _)| id == node) {
        return Err(format!("Unknown Project Run DAG node {node}"));
    }
    let mut found = HashSet::from([node.to_owned()]);
    let mut todo = VecDeque::from([node.to_owned()]);
    while let Some(from) = todo.pop_front() {
        for (a, b) in &graph.edges {
            if a == &from && found.insert(b.clone()) {
                todo.push_back(b.clone());
            }
        }
    }
    Ok(found)
}
pub(crate) fn output(task: &Value, project: &Path) -> Result<Value, String> {
    if s(task, "state") != "SUCCEEDED"
        || task.pointer("/output/kind").and_then(Value::as_str) != Some("file")
    {
        return Err("Latest DAG node result is not a successful file-backed Task".into());
    }
    let file = PathBuf::from(s(&task["output"], "path"));
    let project = fs::canonicalize(project).map_err(|e| e.to_string())?;
    let path = fs::canonicalize(file).map_err(|e| format!("DAG result unavailable: {e}"))?;
    if !path.starts_with(&project) {
        return Err("DAG result escaped its Project root".into());
    }
    let bytes = fs::read(&path).map_err(|e| e.to_string())?;
    let doc: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if doc["status"] != "COMPLETED"
        || !doc["output"].is_object()
        || !(doc["artifacts"].is_array() || doc["artifacts"].is_object())
    {
        return Err("DAG result failed structured output validation".into());
    }
    // Completed Run artifacts are intentionally editable. A revision reads the
    // current Run, not a reconstructed immutable snapshot of prior work.
    // Normal pre-completion validation still protects each new Task result.
    Ok(doc["output"].clone())
}
fn lineage<'a>(job: &'a Value, original_id: &str) -> Option<&'a Value> {
    tasks(job)
        .iter()
        .filter(|t| {
            t.pointer("/revision/originalTaskId")
                .and_then(Value::as_str)
                == Some(original_id)
                && s(t, "state") == "SUCCEEDED"
        })
        .max_by(|a, b| {
            s(a, "createdAt")
                .cmp(s(b, "createdAt"))
                .then_with(|| s(a, "id").cmp(s(b, "id")))
        })
}
fn current_node<'a>(
    job: &'a Value,
    parent: &Value,
    original_id: &str,
    node: &str,
    graph_hash: &str,
) -> Result<&'a Value, String> {
    if let Some(t) = lineage(job, original_id) {
        return Ok(t);
    }
    let t = tasks(job)
        .iter()
        .find(|t| s(t, "id") == original_id)
        .ok_or("Coordinator receipt references missing original node Task")?;
    if t.pointer("/dagNode/parentTaskId").and_then(Value::as_str) != Some(s(parent, "id"))
        || t.pointer("/dagNode/nodeId").and_then(Value::as_str) != Some(node)
        || t.pointer("/dagNode/graphHash").and_then(Value::as_str) != Some(graph_hash)
    {
        return Err("Original DAG Task binding does not match Coordinator receipt".into());
    }
    Ok(t)
}
fn validate(
    job: &Value,
    repo: &str,
    project: &Path,
    node: &str,
) -> Result<(Value, Value, PathBuf, HashMap<String, String>, String), String> {
    if s(job, "repository") != repo {
        return Err("Job repository does not match --repo".into());
    }
    if s(job, "state") != "COMPLETED" {
        return Err("Project Run rerun requires a settled COMPLETED Job".into());
    }
    if tasks(job).iter().any(|t| {
        matches!(
            s(t, "state"),
            "RUNNING" | "QUEUED" | "DRAFT" | "BLOCKED" | "AWAITING_DECISION"
        )
    }) {
        return Err("Project Run has active or unsettled work".into());
    }
    let parent = tasks(job)
        .iter()
        .find(|t| coordinator(t) && s(t, "state") == "SUCCEEDED")
        .ok_or("Completed Project Run Coordinator is missing")?
        .clone();
    if tasks(job).iter().filter(|t| coordinator(t)).count() != 1 {
        return Err("Project Run must retain exactly one canonical root Coordinator".into());
    }
    let graph_text = s(&parent, "agentGraph");
    let graph = parse_agent_graph(graph_text)?;
    let gh = hash(graph_text.as_bytes());
    if parent
        .pointer("/result/data/dag/version")
        .and_then(Value::as_u64)
        != Some(1)
        || parent
            .pointer("/result/data/dag/graphHash")
            .and_then(Value::as_str)
            != Some(gh.as_str())
    {
        return Err("Canonical Coordinator DAG proof does not match its graph".into());
    }
    let (run_dir, manifest, receipt) = run_binding(job, project, &parent)?;
    let graph_path = PathBuf::from(s(&parent, "graphPath"));
    let root = fs::canonicalize(project).map_err(|e| e.to_string())?;
    let mut declared = HashSet::new();
    let default = root.join("graph.mmd");
    if let Ok(p) = fs::canonicalize(default) {
        declared.insert(p);
    }
    if let Some(graphs) = manifest["graphs"].as_object() {
        for value in graphs.values().filter_map(Value::as_str) {
            if !value.contains('/') && !value.contains('\\') && value.ends_with(".mmd") {
                if let Ok(p) = fs::canonicalize(root.join(value)) {
                    if p.starts_with(&root) {
                        declared.insert(p);
                    }
                }
            }
        }
    }
    if graph_path.as_os_str().is_empty() {
        if !declared
            .iter()
            .any(|p| fs::read_to_string(p).is_ok_and(|v| v == graph_text))
        {
            return Err("Coordinator graph is not declared by project.run.json".into());
        }
    } else if !fs::canonicalize(graph_path).is_ok_and(|p| declared.contains(&p)) {
        return Err("Coordinator graph path is not declared by project.run.json".into());
    }
    descendants(&graph, node)?;
    let claimed = parent
        .pointer("/result/data/nodes")
        .and_then(Value::as_object)
        .ok_or("Canonical Coordinator receipt has no node map")?;
    if claimed.len() != graph.nodes.len() {
        return Err("Canonical Coordinator receipt is incomplete".into());
    }
    let receipt_nodes = receipt
        .pointer("/output/nodes")
        .and_then(Value::as_object)
        .ok_or("Canonical Run receipt has no node results")?;
    if receipt_nodes.len() != claimed.len() {
        return Err("Canonical Run receipt does not cover the original DAG nodes".into());
    }
    let mut originals = HashMap::new();
    for (n, _) in &graph.nodes {
        let id = claimed
            .get(n)
            .and_then(Value::as_str)
            .ok_or("Coordinator receipt has invalid original Task ID")?
            .to_string();
        if receipt_nodes
            .get(n)
            .and_then(|v| v.get("taskId"))
            .and_then(Value::as_str)
            != Some(id.as_str())
        {
            return Err("Canonical Run receipt original Task IDs disagree with SQLite".into());
        }
        let original = tasks(job)
            .iter()
            .find(|t| s(t, "id") == id)
            .ok_or("Coordinator receipt references missing original Task")?;
        if original
            .pointer("/dagNode/parentTaskId")
            .and_then(Value::as_str)
            != Some(s(&parent, "id"))
            || original.pointer("/dagNode/nodeId").and_then(Value::as_str) != Some(n)
            || original
                .pointer("/dagNode/graphHash")
                .and_then(Value::as_str)
                != Some(gh.as_str())
        {
            return Err("Coordinator receipt node binding is invalid".into());
        }
        originals.insert(n.clone(), id.clone());
        let current = current_node(job, &parent, &id, n, &gh)?;
        // Validate identity and structured results, not historical artifact bytes.
        output(current, &root)?;
    }
    let before_head = std::process::Command::new("git")
        .arg("-C")
        .arg(&run_dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    Ok((parent, manifest, run_dir, originals, before_head))
}
fn fingerprint(repo: &str, job: &str, node: &str, input: &str) -> String {
    hash(format!("{repo}\0{job}\0{node}\0{input}"))
}

/// Validate / preview without mutating. Commit path repeats all validation
/// against the fresh SQLite candidate inside `mutate_job`.
pub fn prepare(
    graph_dir: &Path,
    job: &Value,
    repo: &str,
    project: &Path,
    node: &str,
    request_id: &str,
    input: &str,
    dry_run: bool,
    allocated_id: Option<&str>,
) -> Result<Value, String> {
    if request_id.is_empty()
        || request_id.len() > 128
        || !request_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(
            "--request-id must be 1-128 ASCII letters, digits, dot, underscore or hyphen".into(),
        );
    }
    let fp = fingerprint(repo, s(job, "id"), node, input);
    if let Some(old) = job.pointer(&format!("/projectRerunRequests/{request_id}")) {
        if s(old, "fingerprint") != fp {
            return Err(
                "Project rerun request ID is already bound to a different exact payload".into(),
            );
        }
        return Ok(
            json!({"jobId":job["id"],"revisionTaskId":old["revisionTaskId"],"taskId":old["revisionTaskId"],"status":job["state"],"idempotent":true,"outputPath":old["outputPath"]}),
        );
    }
    let (parent, _manifest, run_dir, originals, head) = validate(job, repo, project, node)?;
    let original_id = originals
        .get(node)
        .ok_or("Selected node is absent from canonical receipt")?;
    let selected = tasks(job)
        .iter()
        .find(|t| s(t, "id") == original_id)
        .ok_or("Selected original Task missing")?;
    let input_doc = parse_input(selected)?;
    let id = if dry_run {
        "<allocated-on-commit>".to_string()
    } else {
        allocated_id
            .ok_or("Project rerun Task ID was not reserved")?
            .to_owned()
    };
    let path = run_dir.join(".dag-node-results").join(format!("{id}.json"));
    let mut preview = json!({"jobId":job["id"],"nodeId":node,"revisionTaskId":id,"outputPath":path,"status":if dry_run{"DRY_RUN"}else{"ACTIVE"},"beforeRunHead":head});
    if dry_run {
        return Ok(preview);
    }
    if fs::symlink_metadata(&path).is_ok() {
        return Err("Reserved DAG revision output path already exists".into());
    }
    fs::create_dir_all(path.parent().ok_or("Revision result path has no parent")?)
        .map_err(|e| e.to_string())?;
    let graph_text = s(&parent, "agentGraph");
    let graph_hash = hash(graph_text.as_bytes());
    let dag = parse_agent_graph(graph_text)?;
    let preds = dag
        .edges
        .iter()
        .filter(|(_, to)| to == node)
        .map(|(from, _)| from.clone())
        .collect::<Vec<_>>();
    let mut pred_outputs = Map::new();
    let mut deps = Vec::new();
    let mut revision_vector = Map::new();
    for pred in &preds {
        let original = originals
            .get(pred)
            .ok_or("DAG predecessor absent from canonical receipt")?;
        let current = current_node(job, &parent, original, pred, &graph_hash)?;
        deps.push(json!(s(current, "id")));
        let attempt = current
            .get("attempt")
            .and_then(Value::as_i64)
            .map(|n| n.to_string())
            .unwrap_or_else(|| "undefined".into());
        revision_vector.insert(
            original.clone(),
            json!(format!("{}:{attempt}", s(current, "id"))),
        );
        let current_output = output(current, project)?;
        pred_outputs.insert(pred.clone(),current_output);
    }
    let mut doc = input_doc.clone();
    if let Some(map) = doc.as_object_mut() {
        for key in ["dagRun", "publicationAuthorization", "publishAuthorization"] {
            map.remove(key);
        }
    }
    doc["taskId"] = json!(id);
    doc["predecessorOutputs"] = Value::Object(pred_outputs);
    doc["outputPath"] = json!(path);
    doc["runPath"] = json!(run_dir);
    doc["instructionInput"] = json!(input);
    doc["projectRerun"] = json!({"requestId":request_id,"originalTaskId":original_id,"revisionKind":"rerun","beforeRunHead":if head.is_empty(){Value::Null}else{json!(head)}});
    doc["instruction"]=json!(format!("Re-execute this DAG node using the current predecessorOutputs and current Run directory. Apply this explicit user request: {input}. Write a fresh structured result to outputPath. Use the current work as baseline; preserve unaffected decisions and historical result receipts. Do not inherit publication authorization."));
    let now = iso8601_now();
    let recent = lineage(job, original_id).unwrap_or(selected);
    let mut validity = Map::new();
    for dep in &deps {
        if let Some(id) = dep.as_str() {
            validity.insert(id.to_owned(), json!("revalidate"));
        }
    }
    let mut fields = json!({"jobId":job["id"],"id":id,"title":selected["title"],"kind":"work","parentTaskId":original_id,"agentName":selected["agentName"],"dependencies":deps,"dependencyValidity":validity,"capabilities":selected["capabilities"],"workerRequirements":selected["workerRequirements"],"adapter":selected["adapter"],"input":doc.to_string(),"output":{"kind":"file","path":path},"attempt":0,"maxAttempts":selected["maxAttempts"].as_u64().unwrap_or(3),"timeoutMs":selected["timeoutMs"],"executionId":null,"threadId":null,"result":null,"error":null,"createdAt":now,"updatedAt":now,"revision":{"kind":"rerun","originalTaskId":original_id,"dependencyVector":revision_vector},"dagNode":{"parentTaskId":parent["id"],"nodeId":node,"graphHash":graph_hash,"executor":selected.pointer("/dagNode/executor").cloned().unwrap_or_else(||json!(if s(selected,"adapter")=="script"{"script"}else{"model"})),"revision":true}});
    crate::native_codex_thread::inherit_revision_thread(recent,&mut fields)?;
    for key in ["reviewers","projectName","gitDeliveryRequired"] { if let Some(value)=selected.get(key){fields[key]=value.clone();} }
    // Preserve selected DAG input identity and result contract, but never copy coordinator authorization.
    fields["revision"]["projectRunId"] = job["id"].clone();
    fields["revision"]["requestId"] = json!(request_id);
    fields["revision"]["requestIds"] = json!([request_id]);
    let mut candidate = job.clone();
    let transition = dispatch_job_lifecycle_sync(
        graph_dir,
        &mut candidate,
        "project.rerun",
        &json!({"projectDagRerunEligible":true,"userProjectRerunAuthorized":true}),
        &now,
    )?;
    if transition["accepted"] != true
        || s(&transition, "target") != "ACTIVE"
        || !transition["actions"].as_array().is_some_and(|actions| {
            actions
                .iter()
                .any(|a| a.as_str() == Some("projectRerun.createRevisionTask"))
        })
    {
        return Err(format!(
            "Job Lifecycle rejected the Project Run node rerun: {transition}"
        ));
    }
    fields["state"] = json!("DRAFT");
    let created = create_task_entity(graph_dir, &candidate, &fields, false, &now)?;
    candidate["tasks"]
        .as_array_mut()
        .ok_or("Job Task inventory missing")?
        .push(created.clone());
    let record = json!({"fingerprint":fp,"revisionTaskId":id,"originalTaskId":original_id,"nodeId":node,"outputPath":path,"requestId":request_id});
    candidate["projectRerunRequests"][request_id] = record;
    preview["taskId"] = json!(id);
    preview["state"] = json!("ACTIVE");
    preview["task"] = created;
    preview["job"] = candidate;
    Ok(preview)
}
