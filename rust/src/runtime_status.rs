// Direct head-to-head port of Node src/runtime-status.ts. All status decisions derive from the durable Job/Task view, never an external PR state.
use crate::final_review_role::is_final_review_agent;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        _ => true,
    }
}
fn task_rows(job: &Value) -> Vec<&Value> {
    job.get("tasks")
        .and_then(Value::as_array)
        .map(|items| items.iter().collect())
        .unwrap_or_default()
}
fn stale_targeted_revision_ids(job: &Value) -> HashSet<String> {
    job.get("reviewRevisionRequests")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|row| text(row, "status") == "stale")
        .filter_map(|row| row.get("revisionTaskId"))
        .filter(|id| truthy(Some(id)))
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

pub fn is_superseded(task: &Value, by_id: &HashMap<String, Value>) -> bool {
    let state = text(task, "state");
    if state == "CANCELLED"
        && task.pointer("/resolution/path") == Some(&Value::String("cancel_supersede".into()))
        && task.pointer("/resolution/state") == Some(&Value::String("resolved".into()))
    {
        return true;
    }
    if state != "FAILED"
        || task
            .pointer("/resolutionClassification/kind")
            .and_then(Value::as_str)
            != Some("superseded")
    {
        return false;
    }
    let Some(classification) = task.get("resolutionClassification") else {
        return false;
    };
    let target = text(classification, "targetTaskId");
    if target.trim().is_empty()
        || text(classification, "evidence").trim().is_empty()
        || text(classification, "reason").trim().is_empty()
    {
        return false;
    }
    by_id
        .get(target)
        .is_some_and(|success| text(success, "state") == "SUCCEEDED")
}

/// Project Run identity is the durable root Coordinator, not an arbitrary
/// child Agent Graph or an optional Planner record.
fn is_coordinator(task: &Value) -> bool {
    text(task, "title") == "Coordinator"
        && task.get("parentTaskId").is_none_or(Value::is_null)
        && truthy(task.get("agentGraph"))
}

pub fn coordinator_task(job: &Value) -> Option<&Value> {
    task_rows(job).into_iter().find(|task| is_coordinator(task))
}

pub fn implementation_tasks(job: &Value) -> Vec<Value> {
    let tasks = task_rows(job);
    let mut by_id = HashMap::new();
    for task in &tasks {
        if let Some(id) = task.get("id").and_then(Value::as_str) {
            by_id.insert(id.to_owned(), (*task).clone());
        }
    }
    let stale = stale_targeted_revision_ids(job);
    tasks
        .into_iter()
        .filter(|task| {
            let name = task.get("agentName").and_then(Value::as_str);
            text(task, "kind") != "planner"
                && !is_final_review_agent(name)
                && name != Some("troubleshooter")
                && !is_superseded(task, &by_id)
                && !stale.contains(text(task, "id"))
                && (text(task, "state") != "DRAFT" || truthy(task.get("revision")))
        })
        .cloned()
        .collect()
}
pub fn implementation_complete(job: &Value) -> bool {
    let tasks = implementation_tasks(job);
    !tasks.is_empty() && tasks.iter().all(|task| text(task, "state") == "SUCCEEDED")
        && project_rerun_descendants_settled(job)
}

/// A reopened Project Job is complete only after the selected revision and
/// every reachable node have current successful dependency evidence.
pub(crate) fn project_rerun_descendants_settled(job:&Value)->bool{
    let Some(requests)=job.get("projectRerunRequests").and_then(Value::as_object) else{return true;};
    if requests.is_empty(){return true;}
    let rows=task_rows(job);
    let Some(parent)=rows.iter().copied().find(|task|is_coordinator(task)) else{return false;};
    let Some(nodes)=parent.pointer("/result/data/nodes").and_then(Value::as_object) else{return false;};
    let Ok(graph)=crate::agent_graph::parse_agent_graph(text(parent,"agentGraph")) else{return false;};
    let mut affected=HashSet::new();
    for (request_id, request) in requests {
        let Some(revision)=rows.iter().copied().find(|task|task.get("id")==request.get("revisionTaskId")) else{return false;};
        if text(revision,"state")!="SUCCEEDED"
            || revision.pointer("/revision/projectRunId")!=job.get("id")
            || revision.pointer("/revision/requestId").and_then(Value::as_str)!=Some(request_id.as_str()) {return false;}
        let Some(from)=request.get("nodeId").and_then(Value::as_str) else{return false;};
        if nodes.get(from)!=request.get("originalTaskId"){return false;}
        affected.insert(from.to_owned());
    }
    loop{
        let old=affected.len();
        for (a,b) in &graph.edges{if affected.contains(a){affected.insert(b.clone());}}
        if affected.len()==old{break;}
    }
    for node in affected{
        let Some(original)=nodes.get(&node).and_then(Value::as_str) else{return false;};
        let Some(candidate)=rows.iter().copied().filter(|task|
            task.pointer("/revision/originalTaskId").and_then(Value::as_str)==Some(original)
                && text(task,"state")!="CANCELLED")
            .max_by(|a,b|text(a,"createdAt").cmp(text(b,"createdAt"))
                .then_with(||text(a,"id").parse::<u64>().unwrap_or(0).cmp(&text(b,"id").parse::<u64>().unwrap_or(0)))) else{return false;};
        if text(candidate,"state")!="SUCCEEDED"
            ||candidate.pointer("/revision/projectRunId")!=job.get("id")
            ||!crate::dependency_revision_execution::dependency_revision_still_current(job,candidate){return false;}
    }
    true
}

pub fn derive_job_runtime_status(job: &Value, _pr_state: &str) -> &'static str {
    match text(job, "state") {
        "CANCELLED" => return "CANCELLED",
        "COMPLETED" => return "COMPLETED",
        "DRAFT" => return "IDLE",
        _ => {}
    }
    let tasks = task_rows(job);
    let waiting = tasks
        .iter()
        .any(|task| text(task, "state") == "AWAITING_DECISION");
    let leased = tasks.iter().any(|task| {
        !is_coordinator(task) && text(task, "state") == "RUNNING"
            && truthy(task.get("executionId"))
    });
    if waiting && !leased {
        return "WAITING";
    }
    let plan = job
        .get("plans")
        .and_then(Value::as_array)
        .and_then(|rows| rows.last());
    let planner_failed = coordinator_task(job).is_none() && plan.is_some_and(|plan| text(plan, "status") == "FAILED")
        && !tasks
            .iter()
            .any(|task| !is_coordinator(task) && matches!(text(task, "state"), "QUEUED" | "RUNNING"));
    let planner_running = plan.is_some_and(|plan| text(plan, "status") == "PLANNING");
    let implementation = implementation_tasks(job);
    if implementation
        .iter()
        .any(|task| !is_coordinator(task) && text(task, "state") == "RUNNING")
    {
        return "RUNNING";
    }
    if implementation
        .iter()
        .any(|task| !is_coordinator(task) && text(task, "state") == "QUEUED")
    {
        return "QUEUED";
    }
    let review_running = tasks.iter().any(|task| {
        !is_coordinator(task) && is_final_review_agent(task.get("agentName").and_then(Value::as_str))
            && text(task, "state") == "RUNNING"
    });
    if job.pointer("/review/outcome").and_then(Value::as_str) == Some("approved") {
        return "MERGE_PENDING";
    }
    if review_running {
        return "REVIEWING";
    }
    if tasks.iter().any(|task| !is_coordinator(task) && text(task, "state") == "RUNNING") {
        return "RUNNING";
    }
    if tasks.iter().any(|task| !is_coordinator(task) && text(task, "state") == "QUEUED") {
        return "QUEUED";
    }
    if tasks.iter().any(|task| text(task, "state") == "BLOCKED") {
        return "BLOCKED";
    }
    let stale = stale_targeted_revision_ids(job);
    if tasks
        .iter()
        .any(|task| text(task, "state") == "FAILED" && !stale.contains(text(task, "id")))
    {
        return "FAILED";
    }
    if tasks
        .iter()
        .any(|task| matches!(text(task, "state"), "AWAITING_DECISION" | "DRAFT"))
    {
        return "WAITING";
    }
    if planner_failed {
        return "FAILED";
    }
    if planner_running {
        return "PLANNING";
    }
    if job.get("reviewEnabled") == Some(&Value::Bool(false)) && implementation_complete(job) {
        return "MERGE_PENDING";
    }
    "IDLE"
}
