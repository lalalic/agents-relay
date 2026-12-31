// Chart data for one Job: the Coordinator's Agent Graph, each graph Agent's
// effective Markdown (its optional `## Flow` chart is drawn by the dashboard's
// project-chart.js) and the run's per-Agent step logs. Read-only; nothing here
// decides workflow state, which stays in the Job and its Tasks.
use crate::agent_content_resolver::{agent_source_layers, resolve_agent_markdown};
use crate::agent_graph::parse_agent_graph;
use crate::runtime_resources::bundled_agents_root;
use serde_json::{json, Map, Value};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Largest tail of one step log that is read, and most records returned.
const MAX_STEP_BYTES: u64 = 512 * 1024;
const MAX_STEP_RECORDS: usize = 2000;

fn text<'a>(value: Option<&'a Value>) -> Option<&'a str> {
    value.and_then(Value::as_str).filter(|s| !s.trim().is_empty())
}

/// The run folder a DAG Job writes to: the parent of the Coordinator's file output.
fn run_dir(coordinator: &Value) -> Option<PathBuf> {
    let output = coordinator.get("output")?;
    if text(output.get("kind")) != Some("file") {
        return None;
    }
    let path = Path::new(text(output.get("path"))?);
    if !path.is_absolute() {
        return None;
    }
    path.parent().map(Path::to_path_buf)
}

/// The last records of `<run>/steps/<agent>.jsonl`; unreadable or malformed lines are skipped.
fn step_log(run: &Path, agent: &str) -> Vec<Value> {
    let path = run.join("steps").join(format!("{agent}.jsonl"));
    let Ok(mut file) = std::fs::File::open(&path) else { return Vec::new() };
    let size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let start = size.saturating_sub(MAX_STEP_BYTES);
    if start > 0 && file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut raw = String::new();
    if file.read_to_string(&mut raw).is_err() {
        return Vec::new();
    }
    // A tail read can start mid-line: drop that partial first line.
    let body = if start > 0 { raw.split_once('\n').map(|(_, rest)| rest).unwrap_or("") } else { &raw };
    let mut records: Vec<Value> = body
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|record| text(record.get("node")).is_some())
        .map(|record| {
            let keep = ["at", "node", "state", "exit", "note"];
            Value::Object(record.as_object().map(|o| o.iter().filter(|(k, _)| keep.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default())
        })
        .collect();
    if records.len() > MAX_STEP_RECORDS {
        records.drain(..records.len() - MAX_STEP_RECORDS);
    }
    records
}

/// The resolver returns the body without frontmatter; put back the two fields
/// the chart shows (`title`, the stage's display name, and `description`).
fn with_display_fields(name: &str, agent: &Value, body: &str) -> String {
    let metadata = agent.get("metadata");
    let mut head = format!("---\nname: {name}\n");
    for key in ["title", "description"] {
        if let Some(value) = text(metadata.and_then(|m| m.get(key))) {
            let line: String = value.chars().filter(|c| !c.is_control()).take(300).collect();
            head.push_str(&format!("{key}: {line}\n"));
        }
    }
    format!("{head}---\n{body}")
}

/// `<run>/coordinator-progress.json`, written by `agents-relay dag mark` for
/// an Agent Coordinator: the project graph it walks (which must be inside the
/// project) and each node's state.
fn coordinator_progress(run: &Path, project: &str) -> Option<(String, Map<String, Value>)> {
    let raw = std::fs::read_to_string(run.join("coordinator-progress.json")).ok()?;
    let value: Value = serde_json::from_str(&raw).ok()?;
    let graph = std::fs::canonicalize(text(value.get("graph"))?).ok()?;
    let root = std::fs::canonicalize(project).ok()?;
    if !graph.starts_with(&root) || std::fs::metadata(&graph).ok()?.len() > 1024 * 1024 {
        return None;
    }
    let source = std::fs::read_to_string(&graph).ok()?;
    let states = value.get("nodes")?.as_object()?.iter()
        .filter_map(|(id, record)| Some((id.clone(), json!(text(record.get("state"))?))))
        .collect();
    Some((source, states))
}

/// The project DAG that a not-yet-started Agent Coordinator will walk, named by
/// the comment line Relay writes into its one-node graph (inside the project only).
fn walked_graph(agent_graph: &str, project: &str) -> Option<String> {
    let path = agent_graph.lines()
        .find_map(|line| line.trim().strip_prefix(crate::cli::AGENT_COORDINATOR_WALKS))?;
    let graph = std::fs::canonicalize(path.trim()).ok()?;
    let root = std::fs::canonicalize(project).ok()?;
    if !graph.starts_with(&root) || std::fs::metadata(&graph).ok()?.len() > 1024 * 1024 {
        return None;
    }
    std::fs::read_to_string(&graph).ok()
}

/// `{jobId, graph, graphError, agents: {name: markdown|null}, runDir, steps: {agent: [records]}}`.
/// `graph` is null for a Job without an Agent Graph.
pub fn job_chart(job: &Value) -> Value {
    let tasks = job.get("tasks").and_then(Value::as_array).cloned().unwrap_or_default();
    let Some(coordinator) = tasks.iter().find(|task| text(task.get("agentGraph")).is_some()) else {
        return json!({"jobId": job.get("id"), "graph": null});
    };
    let context = job.get("graphStartContext");
    let project = text(context.and_then(|c| c.get("projectRoot"))).or_else(|| text(job.get("projectRoot"))).unwrap_or("");
    let run = run_dir(coordinator);
    // An Agent Coordinator walks the project graph itself; draw that graph.
    let coordinated = run.as_deref().and_then(|run| coordinator_progress(run, project));
    let walked = match &coordinated {
        Some(_) => None,
        None => walked_graph(text(coordinator.get("agentGraph")).unwrap_or_default(), project),
    };
    let graph = match (&coordinated, &walked) {
        (Some((source, _)), _) => source.as_str(),
        (None, Some(source)) => source.as_str(),
        (None, None) => text(coordinator.get("agentGraph")).unwrap_or_default(),
    };
    let parsed = parse_agent_graph(graph);
    let workspace = text(context.and_then(|c| c.get("workspaceRoot")));
    let builtins = bundled_agents_root().ok();
    let layers = agent_source_layers(project, &json!({"workspaceRoot": workspace}));
    let names: Vec<String> = match &parsed {
        Ok(g) => {
            let mut seen = Vec::new();
            for (_, agent) in &g.nodes {
                if !seen.contains(agent) {
                    seen.push(agent.clone());
                }
            }
            seen
        }
        Err(_) => Vec::new(),
    };
    let mut agents = Map::new();
    for name in &names {
        let content = match (&builtins, Path::new(project).is_absolute()) {
            (Some(root), true) => resolve_agent_markdown(name, root, project, Some(&layers))
                .ok()
                .and_then(|agent| agent.get("content").and_then(Value::as_str).map(|body| with_display_fields(name, &agent, body))),
            _ => None,
        };
        agents.insert(name.clone(), content.map(Value::String).unwrap_or(Value::Null));
    }
    let mut steps = Map::new();
    if let Some(run) = &run {
        for name in &names {
            let log = step_log(run, name);
            if !log.is_empty() {
                steps.insert(name.clone(), Value::Array(log));
            }
        }
    }
    json!({
        "jobId": job.get("id"),
        "graph": graph,
        "graphError": parsed.err(),
        "agents": agents,
        "runDir": run.map(|p| p.to_string_lossy().into_owned()),
        "steps": steps,
        "progress": coordinated.map(|(_, progress)| Value::Object(progress)).unwrap_or(Value::Null),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_graph_agents_and_step_logs() {
        let root = std::env::temp_dir().join(format!("relay-job-chart-{}", std::process::id()));
        let project = root.join("project");
        let run = project.join("runs").join("2026-12-31");
        std::fs::create_dir_all(project.join("agents")).unwrap();
        std::fs::create_dir_all(run.join("steps")).unwrap();
        std::fs::write(project.join("agents").join("scout.agent.md"), "---\nname: scout\ntitle: 选品\ndescription: finds\n---\n# Scout\n\n## Flow\n\n```mermaid\nflowchart TD\n  start([start]) --> pick[model: pick]\n```\n").unwrap();
        std::fs::write(run.join("steps").join("scout.jsonl"), "{\"node\":\"start\",\"state\":\"done\",\"secret\":1}\nnot json\n{\"state\":\"done\"}\n{\"node\":\"pick\",\"state\":\"running\"}\n").unwrap();
        let job = json!({
            "id": "9",
            "graphStartContext": {"projectRoot": project.to_string_lossy(), "workspaceRoot": root.to_string_lossy()},
            "tasks": [
                {"id": "1", "title": "Coordinator", "agentGraph": "flowchart TD\n  intake[agent:scout] --> next[agent:missing-agent]\n",
                 "output": {"kind": "file", "path": run.join("neo-project-run.result.json").to_string_lossy()}},
                {"id": "2", "dagNode": "intake", "agentName": "scout", "state": "RUNNING"}
            ]
        });
        let chart = job_chart(&job);
        assert_eq!(chart["graphError"], Value::Null);
        assert!(chart["agents"]["scout"].as_str().unwrap().contains("## Flow"));
        assert!(chart["agents"]["scout"].as_str().unwrap().starts_with("---\nname: scout\ntitle: 选品\ndescription: finds\n---\n"));
        assert_eq!(chart["agents"]["missing-agent"], Value::Null);
        let steps = chart["steps"]["scout"].as_array().unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[1]["node"], "pick");
        assert!(steps[0].get("secret").is_none());
        assert_eq!(chart["runDir"], run.to_string_lossy().as_ref());
        assert_eq!(job_chart(&json!({"id": "8", "tasks": [{"id": "1"}]}))["graph"], Value::Null);
        assert_eq!(chart["progress"], Value::Null);
        // An Agent Coordinator Job: one coordinator node, project graph in the progress file.
        std::fs::write(project.join("graph.mmd"), "flowchart TD\n  a[agent:scout] --> b[agent:helper]\n").unwrap();
        std::fs::write(run.join("coordinator-progress.json"), json!({"graph": project.join("graph.mmd").to_string_lossy(),
            "nodes": {"a": {"state": "done"}, "b": {"state": "running"}}}).to_string()).unwrap();
        let mut agentic = job.clone();
        agentic["tasks"][0]["agentGraph"] = json!("flowchart TD\n  run[agent:dag-coordinator]\n");
        let chart = job_chart(&agentic);
        assert!(chart["graph"].as_str().unwrap().contains("b[agent:helper]"));
        assert_eq!(chart["progress"], json!({"a": "done", "b": "running"}));
        assert!(chart["agents"].as_object().unwrap().contains_key("helper"));
        // Before any progress, the one-node graph Relay writes names the DAG it walks.
        std::fs::remove_file(run.join("coordinator-progress.json")).unwrap();
        agentic["tasks"][0]["agentGraph"] = json!(crate::cli::agent_coordinator_graph(&project.join("graph.mmd")));
        let fresh = job_chart(&agentic);
        assert!(fresh["graph"].as_str().unwrap().contains("b[agent:helper]"), "{fresh}");
        assert_eq!(fresh["progress"], Value::Null);
        // A graph outside the project is ignored.
        std::fs::write(run.join("coordinator-progress.json"), json!({"graph": "/etc/hosts", "nodes": {}}).to_string()).unwrap();
        assert_eq!(job_chart(&agentic)["progress"], Value::Null);
        std::fs::remove_dir_all(&root).ok();
    }
}
