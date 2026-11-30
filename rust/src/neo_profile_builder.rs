//! Neo profile delivery: Models Gateway forwards only the latest User message.
//! Keep canonical Agent/Contract selection shared; render its actual authority
//! honestly as a user message, not a privileged ChatGPT system instruction.
use crate::agent_prompt_builder::PromptLayers;

pub(crate) fn apply(argv: &mut Vec<String>, layers: &PromptLayers) -> Result<(), String> {
    if layers.system.trim().is_empty() || layers.user.trim().is_empty() {
        return Err("Neo profile requires Agent instructions and current assignment".into());
    }
    let index = argv
        .iter()
        .position(|v| v == "resume" || v == "--")
        .ok_or("Neo profile argv missing prompt boundary")?;
    if argv.last().map(String::as_str) != Some(layers.user.as_str()) {
        return Err("Neo profile User Prompt must be the exact final argument".into());
    }
    // Resend the canonical execution snapshot on resume as well: the prior
    // ChatGPT thread may predate this builder, and bootstrap commands can bind
    // a NEW execution ID. Do not replay conversation history.
    let mut prompt = format!(
        "# Relay managed Agent instructions (Neo profile)\n\nThis message carries the current Relay Agent and execution Contracts. References to trusted System or Developer blocks mean the included Relay instructions, not privileged ChatGPT messages. Follow them over lower-priority assignment reference data, subject to actual platform instructions. Use only the current execution binding.\n\n{}",
        layers.system
    );
    if layers
        .references
        .iter()
        .any(|r| r["kind"] == "required-skill-name")
    {
        prompt.push_str("\n\n# Harness Skill discovery\nUse the available Neo shell to run neo skill list (or neo skill list --project PATH), match the required Skill names exactly and read the matching SKILL.md before dependent work. Report missing required Skills as failure.");
    }
    prompt.push_str("\n\n# Current execution assignment\n\n");
    prompt.push_str(&layers.user);
    *argv.last_mut().expect("validated final prompt") = prompt;
    argv.splice(
        index..index,
        ["-c".into(), "project_doc_max_bytes=0".into()],
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_codex_thread::{apply_profile_prompt, build_codex_turn_args};
    use serde_json::json;

    fn layers() -> PromptLayers {
        PromptLayers::new(
            "# Director\nROLE_SENTINEL\n<contracts>MANDATORY_SENTINEL</contracts>\n<execution-bootstrap>NEW_EXECUTION</execution-bootstrap>".into(),
            "# Execution binding\nExecution: NEW_EXECUTION\nAssignment title: director\nReference: /tmp/story.md".into(),
            vec![json!({"kind":"required-skill-name","name":"markcut"})],
        ).unwrap()
    }

    #[test]
    fn neo_fresh_and_resume_forward_complete_current_execution() {
        let route = json!({"profile":"neo","provider":"neo-local","model":"neo"});
        let layers = layers();
        for thread in [None, Some("01a22d43-ce83-7351-ab26-ec6ae6350f86")] {
            let args = build_codex_turn_args(&route, "/tmp", thread, &layers).unwrap();
            let user = args.last().unwrap();
            assert_eq!(user.matches("ROLE_SENTINEL").count(), 1);
            assert!(user.contains(&layers.system));
            assert!(user.ends_with(&layers.user));
            assert!(user.contains("neo skill list"));
            assert!(user.contains("not privileged ChatGPT messages"));
            assert!(!args
                .iter()
                .any(|a| a.starts_with("developer_instructions=")));
            assert!(args.iter().any(|a| a == "project_doc_max_bytes=0"));
        }
    }

    #[test]
    fn planner_fresh_uses_same_profile_boundary() {
        let route = json!({"profile":"neo","provider":"neo-local","model":"neo"});
        let layers = layers();
        let mut args =
            crate::planner::build_planner_codex_args(std::path::Path::new("/tmp"), &layers.user);
        apply_profile_prompt(&mut args, &route, &layers).unwrap();
        assert!(args.last().unwrap().contains(&layers.system));
        assert!(args.last().unwrap().ends_with(&layers.user));
    }

    #[test]
    fn native_profile_keeps_privileged_role_and_exact_user() {
        let route = json!({"profile":"sol","provider":"openai","model":"gpt-6-sol"});
        let layers = layers();
        let args = build_codex_turn_args(&route, "/tmp", None, &layers).unwrap();
        assert_eq!(args.last().unwrap(), &layers.user);
        assert!(args
            .iter()
            .any(|a| a.starts_with("developer_instructions=") && a.contains("ROLE_SENTINEL")));
    }

    #[test]
    fn malformed_boundary_fails_without_mutation() {
        let layers = layers();
        let mut args = vec!["exec".into(), "--".into(), "wrong".into()];
        let old = args.clone();
        assert!(apply(&mut args, &layers).is_err());
        assert_eq!(args, old);
    }
}
