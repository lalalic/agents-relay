// Run Git is an independently reviewed artifact, not a replacement for the
// parent project's identity or normal model-worker checkout.
use crate::local_git_merge::{git, local_working_head};
use serde_json::Value;
use std::{fs, path::{Path, PathBuf}};

pub fn target(job: &Value, project: &Path) -> Result<Option<PathBuf>, String> {
    let Some(bound) = job.get("projectRun").filter(|v| !v.is_null()) else {
        if job.get("graphStartContext").is_some_and(|v| !v.is_null()) {
            return Err("Legacy Project Run Job has no durable Run Git review target".into());
        }
        return Ok(None); // ordinary Relay Jobs retain their parent Git review
    };
    let optional_target = bound["reviewTarget"].as_str().filter(|v| !v.is_empty());
    let optional_sha = bound["initialHeadSha"].as_str().filter(|v| !v.is_empty());
    if optional_target.is_none() && optional_sha.is_none() &&
        job["reviewEnabled"] == false {
        return Ok(None); // a no-review Project Run may have no local Git
    }
    let raw = optional_target.ok_or("Project Run reviewTarget is required")?;
    let original = Path::new(raw);
    if !original.is_absolute() {
        return Err("Project Run reviewTarget must be an absolute path".into());
    }
    let sha = bound["initialHeadSha"].as_str().unwrap_or("");
    if sha.len() != 40 || !sha.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Project Run initialHeadSha must be a full Git SHA-1".into());
    }
    let root = fs::canonicalize(project).map_err(|e| e.to_string())?;
    let runs = fs::canonicalize(root.join("runs"))
        .map_err(|e| format!("Project Run root is unavailable: {e}"))?;
    let run = fs::canonicalize(original)
        .map_err(|e| format!("Project Run reviewTarget is unavailable: {e}"))?;
    // A symlink or lexical alias would let immutable metadata change meaning.
    if run != original || !runs.starts_with(&root) || !run.starts_with(&runs)
        || run == runs || !run.is_dir() || !run.join(".git").is_dir() {
        return Err("Project Run reviewTarget must be an independent canonical Git root beneath project/runs".into());
    }
    let reported = git(&run, &["rev-parse", "--show-toplevel"])?;
    if Path::new(&reported) != run {
        return Err("Project Run reviewTarget does not identify its independent Git root".into());
    }
    if !git(&run, &["remote"])?.trim().is_empty() {
        return Err("Project Run reviewTarget must not have configured remotes".into());
    }
    git(&run, &["cat-file", "-e", &format!("{sha}^{{commit}}")])?;
    git(&run, &["merge-base", "--is-ancestor", sha, "HEAD"])?;
    Ok(Some(run))
}

/// The Final Reviewer runs inside the Run Git checkout, while normal
/// Tasks and ordinary Job reviewers retain the parent repository checkout.
pub fn reviewer_checkout(job: &Value, task: &Value, project: &Path)
    -> Result<Option<PathBuf>, String> {
    if !crate::final_review_role::is_final_review_agent(
        task.get("agentName").and_then(Value::as_str)) {
        return Ok(None);
    }
    if job.get("projectRun").is_none_or(Value::is_null) &&
        job.get("graphStartContext").is_none_or(Value::is_null) {
        return Ok(None);
    }
    if task["gitDeliveryRequired"] == true {
        return Err("Project Run Final Review must not require Git delivery".into());
    }
    let run = target(job, project)?
        .ok_or("Project Run Final Review has no bound Git target")?;
    Ok(Some(run))
}

pub fn reviewed_head(job: &Value, project: &Path) -> Result<Option<String>, String> {
    let Some(run) = target(job, project)? else { return Ok(None) };
    let sha = local_working_head(&run)?;
    if sha.is_empty() { return Err("Project Run Git has no valid HEAD".into()); }
    Ok(Some(sha))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reconciler_git_head::verified_local_head;
    use serde_json::json;
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn git(root:&Path, args:&[&str]) -> String {
        let run=Command::new("git").arg("-C").arg(root).args(args).output().unwrap();
        assert!(run.status.success(), "git {args:?}: {}",String::from_utf8_lossy(&run.stderr));
        String::from_utf8(run.stdout).unwrap().trim().to_owned()
    }
    fn commit(root:&Path, message:&str) -> String {
        git(root,&["-c","user.name=Fixture","-c","user.email=fixture@example.invalid",
            "commit","--allow-empty","--quiet","-m",message]);
        git(root,&["rev-parse","HEAD"])
    }
    #[test]
    fn project_run_review_uses_own_git_head_and_never_falls_back_to_parent() {
        let id=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let base=std::env::temp_dir().join(format!("relay-run-review-{}-{id}",std::process::id()));
        let project=base.join("market");
        let run=project.join("runs/webhelm/2026-12-14-test");
        fs::create_dir_all(&run).unwrap();
        // macOS /tmp is a symlink to /private/tmp; use the canonical identity.
        let project=fs::canonicalize(&project).unwrap();
        let run=fs::canonicalize(&run).unwrap();
        git(&project,&["init","--quiet"]);
        git(&run,&["init","--quiet"]);
        let parent=commit(&project,"parent");
        let first=commit(&run,"first");
        assert_ne!(parent,first);
        let ordinary=json!({"id":"1","projectRoot":project,
            "repository":"market","headSha":parent});
        assert_eq!(target(&ordinary,&project).unwrap(),None);
        assert_eq!(verified_local_head(&ordinary,&project,true).unwrap(),Some(parent.clone()));
        let mut null_optional=ordinary.clone();
        null_optional["projectRun"]=Value::Null;
        assert_eq!(verified_local_head(&null_optional,&project,true).unwrap(),Some(parent.clone()));
        let legacy=json!({"id":"2","projectRoot":project,
            "repository":"market","headSha":parent,"graphStartContext":{"projectRoot":project}});
        assert!(verified_local_head(&legacy,&project,true).unwrap_err().contains("Legacy Project Run"));
        let mut run_job=json!({"id":"3","projectRoot":project,
            "repository":"market","headSha":parent,"graphStartContext":{"projectRoot":project},
            "projectRun":{"reviewTarget":run,"initialHeadSha":first}});
        assert_eq!(target(&run_job,&project).unwrap(),Some(run.clone()));
        assert_eq!(verified_local_head(&run_job,&project,true).unwrap(),Some(first.clone()));
        let reviewer=json!({"agentName":"job-acceptance-reviewer","gitDeliveryRequired":false});
        assert_eq!(reviewer_checkout(&run_job,&reviewer,&project).unwrap(),Some(run.clone()));
        let ordinary_task=json!({"agentName":"implementation"});
        assert_eq!(reviewer_checkout(&run_job,&ordinary_task,&project).unwrap(),None);
        let git_delivery=json!({"agentName":"job-acceptance-reviewer","gitDeliveryRequired":true});
        assert!(reviewer_checkout(&run_job,&git_delivery,&project).is_err());
        let second=commit(&run,"second");
        assert_ne!(first,second);
        assert_eq!(verified_local_head(&run_job,&project,true).unwrap(),Some(second.clone()));

        // Never substitute the parent Git HEAD, even if it matches an old cache.
        run_job["projectRun"]["reviewTarget"]=json!(project);
        assert!(verified_local_head(&run_job,&project,true).is_err());
        run_job["projectRun"]["reviewTarget"]=json!(run);
        run_job["projectRun"]["initialHeadSha"]=json!(parent);
        assert!(verified_local_head(&run_job,&project,true).is_err());
        run_job["projectRun"]["initialHeadSha"]=json!(first);
        git(&run,&["remote","add","origin","https://example.invalid/private.git"]);
        assert!(verified_local_head(&run_job,&project,true).unwrap_err().contains("remotes"));
        git(&run,&["remote","remove","origin"]);
        assert_eq!(verified_local_head(&run_job,&project,true).unwrap(),Some(second));
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn project_run_target_requires_complete_valid_binding() {
        let root=Path::new("/tmp");
        let job=json!({"projectRun":{"reviewTarget":"/tmp","initialHeadSha":"bad"}});
        assert!(target(&job,root).unwrap_err().contains("Git SHA-1"));
        let empty=json!({"projectRun":null});
        assert!(target(&empty,root).unwrap().is_none());
        let legacy=json!({"projectRun":null,"graphStartContext":{"projectRoot":"/tmp/market"}});
        assert!(target(&legacy,root).is_err());
        let no_git=json!({"projectRun":{"reviewTarget":null,"initialHeadSha":null},"reviewEnabled":false});
        assert!(target(&no_git,root).unwrap().is_none());
        assert!(reviewed_head(&no_git,root).unwrap().is_none());
        let review_enabled=json!({"projectRun":{"reviewTarget":null,"initialHeadSha":null},"reviewEnabled":true});
        assert!(target(&review_enabled,root).is_err());
        let task=json!({"agentName":"job-acceptance-reviewer"});
        assert!(reviewer_checkout(&no_git,&task,root).is_err());
    }
}
