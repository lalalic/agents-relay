//! Opt-in live test of Codex -> Models Gateway -> WebHelm -> ChatGPT -> Events Bus.
//! Synthetic prompt only; no Relay Job, lifecycle events or project writes.
use agents_relay_rust2::{
    agent_prompt_builder::PromptLayers,
    native_codex_thread::{build_codex_turn_args, parse_thread_started},
};
use serde_json::{json, Value};
use std::{path::PathBuf, process::Command};

#[test]
#[ignore = "requires configured live neo profile and ChatGPT session"]
fn live_neo_profile_delivers_role_and_new_execution_on_resume() {
    let codex =
        PathBuf::from(std::env::var("NEO_PROFILE_E2E_CODEX").expect("absolute Codex executable"));
    assert!(codex.is_absolute() && codex.is_file());
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let route = json!({"profile":"neo","provider":"neo-local","model":"neo","reasoning":"low"});
    let mut previous = None;
    for execution in ["FIRST_8173", "SECOND_9264"] {
        // Approximate the real Director prompt length to exercise attachment
        // delivery. The task never gives away the role/contract tokens.
        let body = format!(
            "# Synthetic role\nReturn the exact Agent name from the visible You are declaration, followed by the role token ROLE_4718, followed by the mandatory contract token and current execution token, joined by underscores. No tools except the Gateway reply Events Bus. No filesystem operations.\n{}\n<contracts>Mandatory token CONTRACT_6259. No other output.</contracts>\n<execution-bootstrap>Current execution token: {execution}.</execution-bootstrap>",
            "Synthetic filler, not an instruction.\n".repeat(470)
        );
        let layers = PromptLayers::new(body, "Execute the synthetic role's verification now. Read any prompt attachment. Follow the reply event protocol.".into(), vec![]).unwrap().with_agent("synthetic-verifier", "Verify the current synthetic execution.");
        let mut args =
            build_codex_turn_args(&route, dir.to_str().unwrap(), previous.as_deref(), &layers)
                .unwrap();
        if let Ok(url) = std::env::var("NEO_PROFILE_E2E_BASE_URL") {
            assert!(url.starts_with("http://127.0.0.1:") && url.ends_with("/v1"));
            args.splice(
                2..2,
                [
                    "-c".to_string(),
                    format!(
                        "model_providers.neo-local.base_url={}",
                        serde_json::to_string(&url).unwrap()
                    ),
                ],
            );
        }
        let result = Command::new(&codex)
            .args(&args)
            .current_dir(&dir)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let id = stdout
            .lines()
            .find_map(parse_thread_started)
            .expect("verified thread.started");
        if let Some(ref old) = previous {
            assert_eq!(&id, old);
        }
        let expected = format!("synthetic-verifier_ROLE_4718_CONTRACT_6259_{execution}");
        let messages: Vec<String> = stdout
            .lines()
            .filter_map(|line| {
                let event: Value = serde_json::from_str(line).ok()?;
                if event["type"] == "item.completed" && event["item"]["type"] == "agent_message" {
                    event["item"]["text"].as_str().map(str::to_owned)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            messages.last().map(|s| s.trim()),
            Some(expected.as_str()),
            "{stdout}"
        );
        println!("verified {execution}: Codex thread {id}, exact result {expected}");
        previous = Some(id);
    }
}
