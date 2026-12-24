// Direct port of src/managed-worker-input.ts: provider-neutral work-prompt
// assembly. The selected Agent Contract and Execution Context come from the
// caller's canonical resolver. No Relay state or GitHub discovery is performed.
use crate::agent_prompt_builder::{build_relay_work_prompt, PromptLayers};
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) => false,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.0),
        _ => true,
    }
}
pub fn managed_worker_input<F>(
    job: &Value,
    task: &Value,
    context: Option<&Value>,
    mode: &str,
    package_root: &Path,
    mut resolve_agent: F,
    reference_directory: Option<&str>,
) -> Result<PromptLayers, String>
where
    F: FnMut(&Value, &str) -> Result<Value, String>,
{
    let adapter = text(task, "adapter");
    if !crate::claude_harness::is_model_adapter(adapter) {
        return Err(format!("Unsupported managed Worker harness: {adapter}"));
    }
    if !truthy(&job["repository"]) {
        return Err("Managed Worker requires a Job repository".into());
    }
    let task_id = text(task, "id");
    if !truthy(&task["output"]) {
        return Err(format!(
            "Task {task_id} requires an explicit output contract"
        ));
    }
    if !truthy(&task["executionId"]) {
        return Err(format!(
            "Task {task_id} requires an executionId before worker input is built"
        ));
    }
    let context =
        context.ok_or_else(|| format!("Task {task_id} requires resolved execution context"))?;
    let name = task["agentName"]
        .as_str()
        .filter(|v| !v.is_empty())
        .unwrap_or("implementation");
    let selected = resolve_agent(context, name)?;
    if mode == "production" {
        let task_runtime = task
            .pointer("/workerRequirements/runtime")
            .and_then(Value::as_str)
            .filter(|runtime| !runtime.is_empty());
        let selected_runtime = selected
            .pointer("/agent/runtime")
            .and_then(Value::as_str)
            .filter(|runtime| !runtime.is_empty());
        if let Some(required) = task_runtime.or(selected_runtime) {
            if required != adapter {
                return Err(format!(
                    "Agent {name} requires {required} runtime; {adapter} cannot launch this Task"
                ));
            }
        }
    }
    let agent = text(&selected, "definition");
    if mode == "evaluation" {
        // Remove event-emission instructions from evaluation-only prompts.
        let regex=Regex::new(r"(?m)^.*(?:task\.started|task\.completed|task\.failed|events__publish|EVENTS_BUS_EMIT).*\n?")
            .map_err(|e|e.to_string())?;
        let safe = regex.replace_all(agent, "");
        let policy = crate::declared_contract_loader::load(
            &selected["metadata"],
            package_root,
            "eval",
            None,
            false,
        )?;
        if !policy.provenance.iter().any(|r| {
            r["kind"] == "startup-contract"
                && r["path"]
                    .as_str()
                    .is_some_and(|p| p.ends_with("/evaluation-safety.md"))
        }) {
            return Err("Eval requires explicit evaluation-safety Contract declaration".into());
        }
        let system = format!("{safe}\n\n{}", policy.system);
        let user = format!(
            "[Isolated prompt evaluation mode]\nTask: {task_id}\n{}",
            text(task, "input")
        );
        return PromptLayers::new(system, user, vec![]);
    }
    // Targeted revision keeps the original Agent's identity, metadata and
    // domain instructions. Only the working procedure is overlaid, from the
    // version-matched package rather than a project-selectable Agent.
    let mut revision_reference = None;
    let agent = if task["revision"]["kind"] == "targeted" {
        let root = package_root.join("skills/agents-relay/agents/procedures");
        let revision = crate::agent_content_resolver::resolve_agent_markdown(
            "revision",
            &root.to_string_lossy(),
            "",
            Some(&json!([])),
        )?;
        let body = text(&revision, "content");
        if body.trim().is_empty() {
            return Err("Revision Agent procedure is empty".into());
        }
        let path = revision["sources"][0].as_str()
            .ok_or("Revision Agent procedure source missing")?;
        revision_reference = Some(json!({"kind":"agent-procedure","name":"revision",
            "path":path,"delivery":"inline-system","loaded":true}));
        format!("{agent}\n\n{body}")
    } else {
        agent.to_owned()
    };
    // Project Run executes the declared DAG and Run artifacts, not the
    // implementation instructions in the project's AGENTS.md. Preserve all
    // explicit Contract and Skill declarations. The same rule covers Run
    // recovery helpers which have no dagNode of their own.
    let mut reference_metadata = selected["metadata"].clone();
    if job["graphStartContext"].is_object() || task["dagNode"].is_object() {
        reference_metadata.as_object_mut()
            .ok_or("Agent metadata must be an object")?.remove("contexts");
    }
    let selected_refs = crate::agent_context::selected_references(
        &reference_metadata,
        context,
        package_root,
        adapter,
    )?;
    let project_root = context
        .pointer("/project/gitRoot")
        .and_then(Value::as_str)
        .or_else(|| context.pointer("/project/path").and_then(Value::as_str))
        .unwrap_or("");
    let terminal = if task.get("dagNode").is_some_and(Value::is_object) {
        "dag"
    } else if task["gitDeliveryRequired"] == true {
        "source"
    } else {
        "event"
    };
    let output_kind = task
        .pointer("/output/kind")
        .and_then(Value::as_str)
        .unwrap_or("");
    let artifact = task["artifactChanging"] == true
        || task["gitDeliveryRequired"] == true
        || task.get("dagNode").is_some_and(Value::is_object)
        || matches!(
            output_kind,
            "file" | "artifact" | "media" | "video" | "image"
        );
    let policy = crate::declared_contract_loader::load(
        &selected["metadata"],
        package_root,
        "worker",
        Some(terminal),
        artifact,
    )?;
    let cli = context.get("nativeRustCli").and_then(Value::as_str).map(str::to_owned)
        .or_else(|| crate::runtime_resources::native_cli().ok().map(|p| p.to_string_lossy().into_owned()));
    let environment = json!(std::env::vars().collect::<std::collections::HashMap<_,_>>());
    let event_runtime = crate::events_bus_runtime::resolve_events_bus_runtime(&environment)?;
    let reviewers = crate::task_reviewers::effective(task, &selected["metadata"])?;
    let assignment = continuation_assignment(task);
    let mut runtime_policy = policy.system;
    if !reviewers.is_empty() {
        runtime_policy.push_str(&format!(
            "\n\n<agent-owned-review>\nEffective reviewers: {}. Before successful completion, follow the shared worker-self-review Contract and invoke the Prompt-pinned Relay CLI: review run --only-agents {} --project-path EXECUTION_CHECKOUT --prompt-file ABSOLUTE_REQUEST. Provide the Task scope, Job objective, exact result/version (for source work, base and committed head), and real validation evidence. Correct actionable findings in this same Task; rerun affected and mandatory checks, and request a fresh review of the revised result until PASS. Resolve BLOCKED or report failure. Record the actual verdict and evidence in the durable result. Do not create Review/Revision Tasks or emit Graph Final Review events.\n</agent-owned-review>",
            reviewers.join(", "), reviewers.join(",")
        ));
    } else if task.get("reviewers").is_some() {
        runtime_policy.push_str("\n\n<agent-owned-review>Effective reviewers: none (Task override). Other mandatory self-review, human and Job gates remain unchanged.</agent-owned-review>");
    }
    let input = json!({
        "relayCli":cli,"eventApi":event_runtime["apiUrl"],
        "executionBootstrap":crate::agent_context::execution_bootstrap_enabled(&selected["metadata"])?,
        "agentName":name,"agentDescription":selected["metadata"]["description"],"suggestedSkills":selected["agent"]["suggestedSkills"],
        "agentContent":agent,"adapter":adapter,
        "references":selected_refs,
        "requiredSkillNames":crate::agent_context::required_skill_names(&selected["metadata"])?,
        "projectPath":project_root,
        "trustedRuntimePolicy":runtime_policy,
        "startupContracts":policy.provenance,
        "taskTitle":task["title"],
        "taskInstructions":assignment,
        "dagNode":task.get("dagNode"),"gitDeliveryRequired":task["gitDeliveryRequired"],
        "repository":job["repository"],
        "interactiveReviewEnabled":crate::interactive_review_policy::enabled(job,task),
        "jobId":job["id"],"taskId":task["id"],"executionId":task["executionId"]
    });
    let mut layers = build_relay_work_prompt(&input, reference_directory)?;
    if let Some(reference) = revision_reference {
        layers.references.push(reference);
    }
    Ok(layers)
}
/// Derive the current assignment from Relay's durable execution and revision
/// facts. Project-specific work belongs in Task input, not this builder.
pub fn continuation_assignment(task:&Value)->Option<String>{
    if let Some(recovery)=recovery_assignment(task){return Some(recovery);}
    let revision=&task["revision"];
    let kind=text(revision,"kind");
    let directive=match kind{
        "rerun"=>"# Rerun assignment\nRevisit your previous work using the current inputs and the new instructions. Inspect the existing result; update it as required and validate the outcome.",
        "targeted"|"revalidate"=>"# Revision assignment\nReview the current feedback, dependency results and relevant Git changes. Revise your previous work as required, preserve unaffected work and validate the outcome.",
        _=>return None,
    };
    let mut assignment=directive.to_owned();
    if let Some(id)=revision["originalTaskId"].as_str(){
        assignment.push_str(&format!("\nOriginal Task: {id}"));
    }
    // Structured input may supply the new instruction independently of its
    // historical context. The entire durable input remains available via CLI.
    if let Ok(input)=serde_json::from_str::<Value>(text(task,"input")){
        if let Some(new_input)=input["instructionInput"].as_str().filter(|s|!s.trim().is_empty()){
            assignment.push_str("\nNew instructions:\n");
            assignment.push_str(new_input);
        }
    }
    assignment.push_str("\nRetrieve the authoritative current Task context and output contract. Use only the current execution binding; do not repeat unrelated work or previously completed external actions.");
    Some(assignment)
}

/// Render only the recovery attached to this execution, never stale queued
/// input or the original conversation. The current binding/bootstrap remains
/// mandatory and retrieves the unchanged original Task input from Relay.
pub fn recovery_assignment(task:&Value)->Option<String>{
    let execution=task["executionId"].as_str()?;
    let entry=task["executionHistory"].as_array()?.last()?;
    if entry["id"].as_str()!=Some(execution){return None;}
    let recovery=entry.get("recovery")?.as_object()?;
    let resumed=recovery.get("source").and_then(Value::as_str)==Some("resume");
    let mut assignment=String::from(if resumed {
        "# Resume assignment\nContinue from where you stopped. Do not repeat completed work."
    } else {
        "# Retry assignment\nInvestigate the previous failure, resolve it, and complete the remaining work."
    });
    assignment.push_str("\nRead the authoritative current Task context and prior execution evidence. Verify existing results and uncertain side effects; satisfy the current output and completion contracts.");
    // JSON framing keeps historical failure evidence and operator/agent input
    // distinct from the trusted System contract.
    assignment.push_str("\nRecovery context (previous execution evidence): ");
    assignment.push_str(&json!({"source":recovery.get("source"),"previousAttempt":recovery.get("previousAttempt"),
        "previousExecutionId":recovery.get("previousExecutionId"),"failureReason":recovery.get("failureReason"),
        "recoveryTaskId":recovery.get("recoveryTaskId"),"diagnosis":recovery.get("diagnosis")}).to_string());
    let recovery_input=recovery.get("input").and_then(Value::as_str).filter(|s|!s.trim().is_empty());
    if let Some(input)=recovery_input{
        assignment.push_str("\nContinuation instructions from authorized recovery requester (subject to existing contracts):\n");
        assignment.push_str(input);
    }
    if let Ok(input)=serde_json::from_str::<Value>(text(task,"input")){
        if task["revision"].is_object(){
            if let Some(new_input)=input["instructionInput"].as_str().filter(|s|!s.trim().is_empty() && recovery_input.is_none_or(|r|r.trim()!=s.trim())){
                assignment.push_str("\nCurrent revision instructions:\n");
                assignment.push_str(new_input);
            }
        }
    }
    Some(assignment)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_assignment_is_fenced_and_keeps_new_binding_authoritative(){
        let mut t=json!({"input":"original assignment","executionId":"new",
            "executionHistory":[{"id":"old","recovery":{"input":"stale"}},
                {"id":"new","recovery":{"source":"operator","previousExecutionId":"old",
                    "failureReason":"interrupted","input":"finish the remaining review"}}]});
        let p=recovery_assignment(&t).unwrap();
        assert!(p.contains("finish the remaining review")&&p.contains("interrupted"));
        assert!(!p.contains("stale")&&!p.contains("original assignment"));
        t["executionId"]=json!("unrelated");
        assert!(recovery_assignment(&t).is_none());
    }
    #[test]
    fn revision_retry_deduplicates_identical_instruction_and_retains_distinct_input(){
        let mut t=json!({"executionId":"new","revision":{"kind":"rerun"},
            "input":json!({"instructionInput":"NEW_REQUEST"}).to_string(),
            "executionHistory":[{"id":"new","recovery":{"source":"operator","input":" NEW_REQUEST "}}]});
        assert_eq!(recovery_assignment(&t).unwrap().matches("NEW_REQUEST").count(),1);
        t["executionHistory"][0]["recovery"]["input"]=json!("RETRY_REQUEST");
        let p=recovery_assignment(&t).unwrap();
        assert_eq!(p.matches("NEW_REQUEST").count(),1);
        assert_eq!(p.matches("RETRY_REQUEST").count(),1);
    }
    #[test]
    fn rejects_missing_execution_binding_before_resolution() {
        let job = json!({"repository":"local"});
        let task = json!({"id":"23","adapter":"codex","input":"task"});
        let root = Path::new("/tmp/none");
        assert_eq!(
            managed_worker_input(
                &job,
                &task,
                None,
                "production",
                root,
                |_, _| panic!("not reached"),
                None
            )
            .unwrap_err(),
            "Task 23 requires an explicit output contract"
        );
        let task = json!({"id":"23","adapter":"codex","input":"task","output":{"kind":"file"}});
        assert_eq!(
            managed_worker_input(
                &job,
                &task,
                None,
                "production",
                root,
                |_, _| panic!("not reached"),
                None
            )
            .unwrap_err(),
            "Task 23 requires an executionId before worker input is built"
        );
        assert!(managed_worker_input(
            &job,
            &json!({"adapter":"script","input":"plain"}),
            None,
            "production",
            root,
            |_, _| panic!("not reached"),
            None
        )
        .unwrap_err()
        .contains("Unsupported managed Worker harness"));
    }
    #[test]
    fn evaluation_cannot_emit_events_or_use_tools() {
        let context = json!({"project":{"path":"/tmp"}});
        let selected = json!({"definition":"You are a worker.\ntask.completed should publish\nDo test.\n",
            "agent":{"runtime":"codex"},
            "metadata":{"eval_contracts":"[relay:skills/agents-relay/contracts/evaluation-safety.md]"}});
        let task = json!({"id":"23","adapter":"codex","input":"task",
            "output":{"kind":"file"},"executionId":"one"});
        let prompt = managed_worker_input(
            &json!({"repository":"local"}),
            &task,
            Some(&context),
            "evaluation",
            Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(),
            |_, _| Ok(selected.clone()),
            None,
        )
        .unwrap();
        assert!(!prompt.system.contains("task.completed"));
        assert!(prompt
            .system
            .contains("Isolated Evaluation Safety Contract"));
    }
}

/// Bind the shared managed-input assembly to the same layered Rust Agent
/// resolver used by other execution-context consumers. No caller-supplied
/// fake selected Agent object is necessary.
pub fn resolve_agent_contract_native(
    context: &Value,
    name: &str,
    package_root: &Path,
) -> Result<Value, String> {
    let agent = context["agents"]
        .as_array()
        .and_then(|agents| agents.iter().find(|a| a["name"] == name))
        .ok_or_else(|| format!("Agent {name} is not visible in the resolved execution context"))?;
    if !agent["path"].as_str().is_some_and(|p| !p.is_empty()) {
        return Err(format!("Agent {name} has no readable Markdown contract"));
    }
    let project = context
        .pointer("/project/path")
        .and_then(Value::as_str)
        .unwrap_or("");
    let layers = crate::agent_content_resolver::agent_source_layers(project, &context["project"]);
    let builtin = package_root.join("skills/agents-relay/agents");
    let resolved = crate::agent_content_resolver::resolve_agent_markdown(
        name,
        &builtin.to_string_lossy(),
        project,
        Some(&layers),
    )?;
    let definition = resolved["content"].as_str().unwrap_or("");
    if definition.trim().is_empty() {
        return Err(format!("Agent {name} Markdown contract is empty"));
    }
    Ok(json!({"agent":agent,"definition":definition,
        "metadata":resolved["metadata"],
        "hash":resolved["hash"],"sources":resolved["sources"]}))
}

pub fn managed_worker_input_resolved(
    job: &Value,
    task: &Value,
    context: Option<&Value>,
    mode: &str,
    package_root: &Path,
    reference_directory: Option<&str>,
) -> Result<PromptLayers, String> {
    managed_worker_input(
        job,
        task,
        context,
        mode,
        package_root,
        |context, name| resolve_agent_contract_native(context, name, package_root),
        reference_directory,
    )
}

#[cfg(test)]
mod native_resolver_tests {
    use super::*;
    use std::fs;
    #[test]
    fn resolves_actual_layered_agent_and_fails_closed_for_invisible_contract() {
        let root =
            std::env::temp_dir().join(format!("rust2-wave3-resolver-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("agents")).unwrap();
        fs::write(
            root.join("agents/implementation.agent.md"),
             "---\nname: implementation\nextends: worker\n---\nYou are the fixture implementation agent.\n",
        )
        .unwrap();
        let context = json!({"project":{"path":root},"agents":[
            {"name":"implementation","path":root.join("agents/implementation.agent.md"),"runtime":"codex"}
        ]});
        let package = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let resolved = resolve_agent_contract_native(&context, "implementation", package).unwrap();
        assert!(resolved["definition"]
            .as_str()
            .unwrap()
            .contains("fixture implementation"));
        assert!(resolved["hash"].as_str().unwrap().len() >= 32);
        assert_eq!(
            resolve_agent_contract_native(&context, "missing", package).unwrap_err(),
            "Agent missing is not visible in the resolved execution context"
        );
        let task = json!({"id":"51","adapter":"codex","executionId":"e51","input":"evaluate locally",
            "output":{"kind":"file"}});
        let prompt = managed_worker_input_resolved(
            &json!({"repository":"myrepo"}),
            &task,
            Some(&context),
            "evaluation",
            package,
            None,
        )
        .unwrap();
        assert!(prompt.system.contains("fixture implementation"));
        assert!(prompt.system.contains("Do not use tools"));
        let _ = fs::remove_dir_all(root);
    }
}
