//! Agent-owned independent review; not a new Graph review lifecycle.
use serde_json::{json, Value};
use std::collections::HashSet;

pub fn validate_names(names: &[String]) -> Result<(), String> {
    let mut seen = HashSet::new();
    for name in names {
        if !name.starts_with(|c: char| c.is_ascii_lowercase())
            || !name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            || !seen.insert(name)
        {
            return Err(format!("Invalid or duplicate reviewer Agent name: {name}"));
        }
    }
    Ok(())
}

pub fn validate_override(task: &Value) -> Result<Option<Vec<String>>, String> {
    let Some(value) = task.get("reviewers") else {
        return Ok(None);
    };
    let names = value
        .as_array()
        .ok_or("Task reviewers must be an array")?
        .iter()
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(|| "Task reviewers must contain Agent names".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    validate_names(&names)?;
    Ok(Some(names))
}

pub fn effective(task: &Value, metadata: &Value) -> Result<Vec<String>, String> {
    let names = match validate_override(task)? {
        Some(names) => names,
        None => crate::agent_context::list(metadata, "reviewers")?,
    };
    validate_names(&names)?;
    if names
        .iter()
        .any(|name| task["agentName"].as_str() == Some(name.as_str()))
    {
        return Err("A Task cannot name its own Agent as an independent reviewer".into());
    }
    Ok(names)
}

pub fn cli_override(raw: &str) -> Result<Value, String> {
    let value = if raw == "[]" {
        json!([])
    } else {
        if raw.trim().is_empty() {
            return Err("Use --reviewers [] to clear reviewers".into());
        }
        json!(raw.split(',').map(str::trim).collect::<Vec<_>>())
    };
    validate_override(&json!({"reviewers": value}))?;
    Ok(value)
}

/// Only plan application changes the placement of an explicitly enabled Job
/// Final Review. Persist the transformed spec along with the Job/Task so
/// recovery cannot reconstruct the original, non-delegated definition.
/// A later plan that creates more work restores the original Job review
/// policy; a user policy edit clears the provenance.
pub fn apply_plan_policy(job: &mut Value, result: &mut Value) {
    let has_unblocks = result["unblocks"].as_array().is_some_and(|u| !u.is_empty());
    let Some(specs) = result["next_tasks"].as_array_mut() else {
        return;
    };
    if specs.is_empty() {
        return;
    }
    if job
        .get("delegatedFinalReviewTaskId")
        .is_some_and(|v| !v.is_null())
    {
        job["reviewEnabled"] = json!(true);
        job.as_object_mut()
            .unwrap()
            .remove("delegatedFinalReviewTaskId");
        return;
    }
    if job["reviewEnabled"] != true
        || specs.len() != 1
        || job.get("review").is_some_and(|v| !v.is_null())
        || job["tasks"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|t| t["kind"] != "planner")
        || job["plans"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|p| p["status"] == "SUCCEEDED")
        || has_unblocks
    {
        return;
    }
    let spec = &mut specs[0];
    if spec["agentName"] != "implementation"
        || spec["output"]["kind"] != "task_pr"
        || spec.get("resolution").is_some_and(|v| !v.is_null())
        || spec.get("parentTaskId").is_some_and(|v| !v.is_null())
        || spec["dependencies"]
            .as_array()
            .is_some_and(|d| !d.is_empty())
        || spec
            .get("adapter")
            .is_some_and(|v| !v.is_null() && v != "codex")
    {
        return;
    }
    let Some(id) = spec["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
    else {
        return;
    };
    spec["reviewers"] = json!([crate::final_review_role::FINAL_REVIEW_AGENT]);
    job["reviewEnabled"] = json!(false);
    job["delegatedFinalReviewTaskId"] = json!(id);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn override_inherits_replaces_and_clears() {
        let agent = json!({"reviewers":"[director, market]"});
        assert_eq!(
            effective(&json!({}), &agent).unwrap(),
            ["director", "market"]
        );
        assert_eq!(
            effective(&json!({"reviewers":["qa"]}), &agent).unwrap(),
            ["qa"]
        );
        assert!(effective(&json!({"reviewers":[]}), &agent)
            .unwrap()
            .is_empty());
        assert!(effective(&json!({"reviewers":null}), &agent).is_err());
        assert!(effective(&json!({"reviewers":["qa","qa"]}), &agent).is_err());
        assert!(effective(&json!({"agentName":"qa","reviewers":["qa"]}), &agent).is_err());
    }
    #[test]
    fn delegation_and_later_expansion() {
        let original = json!({"reviewEnabled":true,"tasks":[],"plans":[{"status":"PLANNING"}]});
        let task = json!({"id":"1","agentName":"implementation","output":{"kind":"task_pr"}});
        let mut job = original.clone();
        let mut plan = json!({"next_tasks":[task.clone()]});
        apply_plan_policy(&mut job, &mut plan);
        assert_eq!(job["reviewEnabled"], false);
        assert_eq!(job["delegatedFinalReviewTaskId"], "1");
        assert_eq!(
            plan["next_tasks"][0]["reviewers"],
            json!(["job-acceptance-reviewer"])
        );
        apply_plan_policy(&mut job, &mut json!({"next_tasks":[]}));
        assert_eq!(job["reviewEnabled"], false);
        apply_plan_policy(&mut job, &mut json!({"next_tasks":[task.clone()]}));
        assert_eq!(job["reviewEnabled"], true);
        assert!(job.get("delegatedFinalReviewTaskId").is_none());
        for (mut job, mut plan) in [
            (
                json!({"reviewEnabled":false,"tasks":[]}),
                json!({"next_tasks":[task.clone()]}),
            ),
            (
                original.clone(),
                json!({"next_tasks":[task.clone(),task.clone()]}),
            ),
            (
                json!({"reviewEnabled":true,"tasks":[{"kind":"work"}]}),
                json!({"next_tasks":[task.clone()]}),
            ),
            (
                original.clone(),
                json!({"next_tasks":[{"id":"1","agentName":"editor","output":{"kind":"file"}}]}),
            ),
        ] {
            let before = (job.clone(), plan.clone());
            apply_plan_policy(&mut job, &mut plan);
            assert_eq!((job, plan), before);
        }
    }
}
