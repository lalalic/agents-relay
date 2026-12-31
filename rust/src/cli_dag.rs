//! Detached DAG progress primitive for an Agent Coordinator.
//!
//! The code Coordinator (job create --coordinator-graph-file) stays the
//! default execution engine. This command lets an Agent with the
//! `dag-coordinator` role walk the same canonical graph by hand and resume
//! after a crash: it owns only a small JSON progress file in the run, never
//! a Job, Task or SQLite row.
use crate::agent_graph::{parse_agent_graph, AgentGraph};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_NOTE: usize = 2000;
const STATES: &[&str] = &["pending", "running", "done", "failed", "skipped"];
const USAGE: &str = "Usage:
  agents-relay dag status --graph GRAPH.mmd --progress PROGRESS.json
  agents-relay dag mark --graph GRAPH.mmd --progress PROGRESS.json --node ID --state running|done|failed|skipped|pending [--note TEXT]
  agents-relay dag shortcut --project /abs/project --agent NAME --input-file INPUT.json [--node /abs/node]";

fn flags(args: &[String], allowed: &[&str]) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    for pair in args.chunks(2) {
        let [flag, value] = pair else { return Err(USAGE.into()) };
        if !allowed.contains(&flag.as_str()) || value.is_empty() || out.contains_key(flag) {
            return Err(USAGE.into());
        }
        out.insert(flag.clone(), value.clone());
    }
    Ok(out)
}

fn need<'a>(flags: &'a BTreeMap<String, String>, name: &str) -> Result<&'a str, String> {
    flags.get(name).map(String::as_str).ok_or_else(|| format!("{name} is required\n{USAGE}"))
}

fn read_small(path: &Path, what: &str) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|e| format!("Cannot read {what} {}: {e}", path.display()))?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return Err(format!("{what} must be a regular file under 4 MiB"));
    }
    fs::read_to_string(path).map_err(|e| format!("Cannot read {what}: {e}"))
}

fn load_graph(path: &str) -> Result<(AgentGraph, String), String> {
    let source = read_small(Path::new(path), "graph")?;
    let graph = parse_agent_graph(&source)?;
    let sha = format!("{:x}", Sha256::digest(source.as_bytes()));
    Ok((graph, sha))
}

fn load_progress(path: &Path, graph: &AgentGraph) -> Result<Value, String> {
    if !path.exists() {
        return Ok(json!({"version":1,"nodes":{},"history":[]}));
    }
    let value: Value = serde_json::from_str(&read_small(path, "progress")?)
        .map_err(|e| format!("Progress file is not JSON: {e}"))?;
    let nodes = value.get("nodes").and_then(Value::as_object).ok_or("Progress file has no nodes object")?;
    for (id, record) in nodes {
        if !graph.nodes.iter().any(|(node, _)| node == id) {
            return Err(format!("Progress file names node {id}, which is not in this graph"));
        }
        let state = record.get("state").and_then(Value::as_str).unwrap_or("");
        if !STATES.contains(&state) {
            return Err(format!("Progress file has an invalid state for {id}"));
        }
    }
    Ok(value)
}

fn state_of<'a>(progress: &'a Value, id: &str) -> &'a str {
    progress.pointer(&format!("/nodes/{id}/state")).and_then(Value::as_str).unwrap_or("pending")
}

fn needs(graph: &AgentGraph, id: &str) -> Vec<String> {
    graph.edges.iter().filter(|(_, to)| to == id).map(|(from, _)| from.clone()).collect()
}

fn finished(state: &str) -> bool {
    matches!(state, "done" | "skipped")
}

/// Status in canonical graph order. `next` resumes an interrupted (still
/// running) node before starting any newly ready one.
pub fn status(graph: &AgentGraph, sha: &str, progress: &Value) -> Value {
    let order: Vec<&String> = graph.waves.iter().flatten().collect();
    let agent = |id: &str| graph.nodes.iter().find(|(n, _)| n == id).map(|(_, a)| a.clone()).unwrap_or_default();
    let (mut running, mut ready, mut failed, mut nodes) = (vec![], vec![], vec![], vec![]);
    for id in &order {
        let state = state_of(progress, id);
        let deps = needs(graph, id);
        let open = deps.iter().all(|d| finished(state_of(progress, d)));
        match state {
            "running" => running.push(id.to_string()),
            "failed" => failed.push(id.to_string()),
            "pending" if open => ready.push(id.to_string()),
            _ => {}
        }
        let record = progress.pointer(&format!("/nodes/{id}")).cloned().unwrap_or(json!({}));
        nodes.push(json!({"id":id,"agent":agent(id),"state":state,"needs":deps,
            "at":record.get("at").cloned().unwrap_or(Value::Null),
            "note":record.get("note").cloned().unwrap_or(Value::Null)}));
    }
    let complete = order.iter().all(|id| finished(state_of(progress, id)));
    let next = running.first().map(|id| json!({"node":id,"agent":agent(id),"resume":true}))
        .or_else(|| ready.first().map(|id| json!({"node":id,"agent":agent(id),"resume":false})))
        .unwrap_or(Value::Null);
    let graph_changed = progress.get("graphSha").and_then(Value::as_str).is_some_and(|old| old != sha);
    json!({"complete":complete,"next":next,"running":running,"ready":ready,"failed":failed,
        "graphChanged":graph_changed,"nodes":nodes,"waves":graph.waves})
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Validated transition. Returns the new progress document.
pub fn mark(graph: &AgentGraph, sha: &str, progress: &Value, node: &str, to: &str, note: Option<&str>)
    -> Result<Value, String> {
    if !graph.nodes.iter().any(|(id, _)| id == node) {
        return Err(format!("Node {node} is not in this graph"));
    }
    if !STATES.contains(&to) {
        return Err(format!("State must be one of {}", STATES.join("|")));
    }
    let note = note.map(str::trim).filter(|n| !n.is_empty());
    if note.is_some_and(|n| n.chars().count() > MAX_NOTE) {
        return Err(format!("Note is longer than {MAX_NOTE} characters"));
    }
    let from = state_of(progress, node);
    let allowed = match to {
        "running" => matches!(from, "pending" | "failed" | "running"),
        "done" | "failed" => from == "running" || from == to,
        "skipped" => matches!(from, "pending" | "skipped"),
        "pending" => matches!(from, "running" | "failed" | "pending"),
        _ => false,
    };
    if !allowed {
        return Err(format!("Cannot mark {node} {to} while it is {from}"));
    }
    if to == "running" {
        let open: Vec<String> = needs(graph, node).into_iter()
            .filter(|d| !finished(state_of(progress, d))).collect();
        if !open.is_empty() {
            return Err(format!("{node} still waits on {}", open.join(", ")));
        }
    }
    if matches!(to, "skipped" | "failed" | "pending") && note.is_none() && from != to {
        return Err(format!("Marking {node} {to} needs --note with the reason"));
    }
    let at = now();
    let mut next = progress.clone();
    let mut record = Map::new();
    record.insert("state".into(), json!(to));
    record.insert("at".into(), json!(at));
    if let Some(n) = note { record.insert("note".into(), json!(n)); }
    next["version"] = json!(1);
    next["graphSha"] = json!(sha);
    next["nodes"][node] = Value::Object(record.clone());
    if from != to {
        record.insert("node".into(), json!(node));
        let history = next["history"].as_array_mut().ok_or("Progress history is not a list")?;
        history.push(Value::Object(record));
        let excess = history.len().saturating_sub(5000);
        history.drain(..excess);
    }
    Ok(next)
}

fn write_atomic(path: &Path, value: &Value) -> Result<(), String> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).ok_or("Progress file needs a directory")?;
    let tmp = dir.join(format!(".{}.{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("progress"), std::process::id()));
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())? + "\n";
    fs::write(&tmp, text).map_err(|e| format!("Cannot write progress: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Cannot replace progress: {e}")
    })
}

fn absolute(path: &str, what: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(path);
    if !p.is_absolute() { return Err(format!("{what} must be an absolute path")); }
    Ok(p)
}

fn shortcut(f: &BTreeMap<String, String>) -> Result<Value, String> {
    let project = absolute(need(f, "--project")?, "--project")?;
    let project = project.canonicalize().map_err(|e| format!("Cannot open project: {e}"))?;
    let agent = need(f, "--agent")?;
    let project_text = project.to_str().ok_or("Project path is not UTF-8")?;
    let Some(script) = crate::agent_script_discovery::discover_script_agent(agent, project_text, None, None)? else {
        return Ok(json!({"agent":agent,"shortcut":false,
            "message":"This agent has no Shortcut; follow its flowchart or its text."}));
    };
    let mut input: Value = serde_json::from_str(&read_small(&absolute(need(f, "--input-file")?, "--input-file")?, "input")?)
        .map_err(|e| format!("Shortcut input is not JSON: {e}"))?;
    let object = input.as_object_mut().ok_or("Shortcut input must be a JSON object")?;
    object.entry("projectPath").or_insert(json!(project_text));
    object.insert("source".into(), json!("relay-dag-coordinator"));
    let node = match f.get("--node") {
        Some(path) => absolute(path, "--node")?.to_string_lossy().into_owned(),
        None => crate::native_script_worker::configured_script_interpreter()?,
    };
    let cancelled = AtomicBool::new(false);
    let result = crate::native_script_worker::invoke_trusted_script(
        Path::new(&node), Path::new(&script), &input, &cancelled)?;
    Ok(json!({"agent":agent,"shortcut":true,"script":script,"result":result}))
}

pub fn run(args: &[String]) -> Result<Value, String> {
    if args.is_empty() {
        return Err(USAGE.into());
    }
    if args.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        return Ok(json!(crate::cli_help::help_text(Some("dag"), None)));
    }
    let (action, rest) = (args[0].as_str(), &args[1..]);
    match action {
        "status" => {
            let f = flags(rest, &["--graph", "--progress"])?;
            let (graph, sha) = load_graph(need(&f, "--graph")?)?;
            let progress = load_progress(Path::new(need(&f, "--progress")?), &graph)?;
            Ok(status(&graph, &sha, &progress))
        }
        "mark" => {
            let f = flags(rest, &["--graph", "--progress", "--node", "--state", "--note"])?;
            let (graph, sha) = load_graph(need(&f, "--graph")?)?;
            let path = absolute(need(&f, "--progress")?, "--progress")?;
            let progress = load_progress(&path, &graph)?;
            let mut next = mark(&graph, &sha, &progress, need(&f, "--node")?, need(&f, "--state")?,
                f.get("--note").map(String::as_str))?;
            // Lets the dashboard draw the project graph for an Agent Coordinator Job.
            let source = fs::canonicalize(need(&f, "--graph")?).map_err(|e| format!("Cannot resolve graph: {e}"))?;
            next["graph"] = json!(source.to_string_lossy());
            write_atomic(&path, &next)?;
            Ok(status(&graph, &sha, &next))
        }
        "shortcut" => shortcut(&flags(rest, &["--project", "--agent", "--input-file", "--node"])?),
        _ => Err(USAGE.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const G: &str = "flowchart TD\n  a[agent:intake] --> b[agent:scout]\n  a --> c[agent:officer]\n  b --> d[agent:setup]\n  c --> d\n";

    #[test]
    fn walks_resumes_and_refuses_bad_moves() {
        let graph = parse_agent_graph(G).unwrap();
        let empty = json!({"version":1,"nodes":{},"history":[]});
        let s = status(&graph, "x", &empty);
        assert_eq!(s["next"]["node"], "a");
        assert!(mark(&graph, "x", &empty, "b", "running", None).unwrap_err().contains("waits on a"));
        assert!(mark(&graph, "x", &empty, "a", "done", None).is_err());
        let p = mark(&graph, "x", &empty, "a", "running", None).unwrap();
        // A crash here resumes the running node first.
        assert_eq!(status(&graph, "x", &p)["next"], json!({"node":"a","agent":"intake","resume":true}));
        let p = mark(&graph, "x", &p, "a", "done", None).unwrap();
        assert_eq!(status(&graph, "x", &p)["ready"], json!(["b", "c"]));
        assert!(mark(&graph, "x", &p, "c", "skipped", None).unwrap_err().contains("--note"));
        let p = mark(&graph, "x", &p, "c", "skipped", Some("not needed for this run")).unwrap();
        let p = mark(&graph, "x", &p, "b", "running", None).unwrap();
        let p = mark(&graph, "x", &p, "b", "failed", Some("supplier quote missing")).unwrap();
        assert_eq!(status(&graph, "x", &p)["failed"], json!(["b"]));
        assert!(mark(&graph, "x", &p, "d", "running", None).is_err());
        let p = mark(&graph, "x", &p, "b", "running", None).unwrap();
        let p = mark(&graph, "x", &p, "b", "done", None).unwrap();
        let p = mark(&graph, "x", &p, "d", "running", None).unwrap();
        let p = mark(&graph, "x", &p, "d", "done", None).unwrap();
        let s = status(&graph, "y", &p);
        assert_eq!(s["complete"], true);
        assert_eq!(s["graphChanged"], true);
        assert_eq!(p["history"].as_array().unwrap().len(), 9);
    }

    #[test]
    fn cli_round_trip_and_foreign_progress() {
        let dir = std::env::temp_dir().join(format!("relay-dag-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let graph = dir.join("graph.mmd");
        fs::write(&graph, G).unwrap();
        let progress = dir.join("progress.json");
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let g = graph.to_str().unwrap();
        let p = progress.to_str().unwrap();
        let out = run(&s(&["mark", "--graph", g, "--progress", p, "--node", "a", "--state", "running"])).unwrap();
        assert_eq!(out["running"], json!(["a"]));
        let saved: Value = serde_json::from_str(&fs::read_to_string(&progress).unwrap()).unwrap();
        assert_eq!(saved["graph"], fs::canonicalize(&graph).unwrap().to_string_lossy().as_ref());
        let out = run(&s(&["status", "--graph", g, "--progress", p])).unwrap();
        assert_eq!(out["next"]["resume"], true);
        fs::write(&progress, r#"{"version":1,"nodes":{"zz":{"state":"done"}},"history":[]}"#).unwrap();
        assert!(run(&s(&["status", "--graph", g, "--progress", p])).unwrap_err().contains("not in this graph"));
        assert!(run(&s(&["status", "--graph", g, "--bogus", p])).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
