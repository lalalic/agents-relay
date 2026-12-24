//! Claude Code CLI transport for native Model Workers.
//! The Task lease, thread binding, recovery and Graph completion stay in the
//! shared Model Worker path. This module owns only what is Claude-specific:
//! profiles, argv, and translation of `stream-json` into the Worker's
//! provider-neutral turn events.
use crate::agent_prompt_builder::PromptLayers;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const ADAPTER: &str = "claude";
pub const PROVIDER: &str = "anthropic";
/// Claude Code's own alias for "whatever this account defaults to".
const DEFAULT_MODEL: &str = "default";
const PROFILE_SUFFIX: &str = ".settings.json";
const PERMISSION_MODE_ENV: &str = "AGENTS_RELAY_CLAUDE_PERMISSION_MODE";

fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}
/// Adapters executed by the shared native Model Worker path.
pub fn is_model_adapter(adapter: &str) -> bool {
    matches!(adapter, "codex" | ADAPTER)
}
/// `CLAUDE_CONFIG_DIR` belongs to the real user home. A fixture or otherwise
/// relocated Codex home always resolves its own sibling `.claude`.
pub fn claude_home(codex_home: &Path) -> PathBuf {
    if codex_home == crate::model_routing::default_codex_home() {
        if let Some(home) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|v| !v.is_empty()) {
            return PathBuf::from(home);
        }
    }
    codex_home.parent().unwrap_or(codex_home).join(".claude")
}
fn read_settings(path: &Path) -> Option<Value> {
    serde_json::from_slice::<Value>(&fs::read(path).ok()?)
        .ok()
        .filter(Value::is_object)
}
fn valid_profile(name: &str) -> bool {
    (1..=40).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
/// One route per Claude profile, mirroring Codex profiles: `settings.json` is
/// the implicit default and each `<name>.settings.json` defines one more.
pub fn profile_candidates(home: &Path) -> Vec<Value> {
    let candidate = |profile: Option<&str>, settings: &Value| {
        let model = Some(field(settings, "model"))
            .filter(|m| !m.is_empty())
            .unwrap_or(DEFAULT_MODEL);
        let mut value = json!({
            "id": format!("{}:{PROVIDER}/{model}", profile.unwrap_or("default")),
            "provider": PROVIDER, "model": model
        });
        if let Some(profile) = profile {
            value["profile"] = json!(profile);
        }
        if let Ok(Some(effort)) = effort(field(settings, "effortLevel")) {
            value["reasoning"] = json!(effort);
        }
        value
    };
    let base = read_settings(&home.join("settings.json")).unwrap_or_else(|| json!({}));
    let mut result = vec![candidate(None, &base)];
    let mut names = fs::read_dir(home)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.strip_suffix(PROFILE_SUFFIX)?.to_owned();
            valid_profile(&name).then_some(name)
        })
        .collect::<Vec<_>>();
    names.sort();
    for name in names {
        if let Some(settings) = read_settings(&home.join(format!("{name}{PROFILE_SUFFIX}"))) {
            result.push(candidate(Some(&name), &settings));
        }
    }
    result
}
/// Claude ignores unknown efforts with a warning, so reject them here.
/// `minimal` is a Codex-only level; `low` is the nearest Claude equivalent.
pub fn effort(value: &str) -> Result<Option<&str>, String> {
    match value {
        "" => Ok(None),
        "minimal" => Ok(Some("low")),
        "low" | "medium" | "high" | "xhigh" | "max" => Ok(Some(value)),
        _ => Err(format!("Unsupported Claude route reasoning level {value}")),
    }
}
/// Unattended Workers cannot answer prompts. `auto` keeps Claude Code's own
/// safety checks; an operator may choose another mode for the whole daemon.
fn permission_mode() -> Result<String, String> {
    let mode = std::env::var(PERMISSION_MODE_ENV).unwrap_or_default();
    match mode.as_str() {
        "" => Ok("auto".into()),
        "auto" | "acceptEdits" | "dontAsk" | "bypassPermissions" => Ok(mode),
        _ => Err(format!("Unsupported {PERMISSION_MODE_ENV} value")),
    }
}
/// Codex loads the global Agent rules through its own `AGENTS.md` link.
/// Claude receives the same document as trusted system text instead, so
/// Relay never edits the user's `~/.claude`.
pub fn with_global_rules(layers: &PromptLayers, global: &Path) -> Result<PromptLayers, String> {
    let source = crate::codex_context_builder::canonical_source(global)?;
    let rules = fs::read_to_string(source).map_err(|e| e.to_string())?;
    let mut layers = layers.clone();
    layers.system = format!(
        "<global-agent-rules>\n{}\n</global-agent-rules>\n\n{}",
        rules.trim(),
        crate::codex_context_builder::system_with_skill_discovery(&layers, "Claude")
    );
    Ok(layers)
}
pub fn build_turn_args(
    route: &Value,
    home: &Path,
    session: Option<&str>,
    layers: &PromptLayers,
) -> Result<Vec<String>, String> {
    let model = field(route, "model");
    if field(route, "provider") != PROVIDER || model.is_empty() {
        return Err("Claude route must include provider anthropic and a model".into());
    }
    if layers.system.trim().is_empty() || layers.user.trim().is_empty() {
        return Err("Claude requires both trusted Agent and current User Prompt".into());
    }
    let mut args: Vec<String> = ["-p", "--output-format", "stream-json", "--verbose", "--model", model]
        .map(str::to_owned)
        .into();
    if let Some(effort) = effort(field(route, "reasoning"))? {
        args.extend(["--effort".into(), effort.into()]);
    }
    let profile = field(route, "profile");
    if !profile.is_empty() {
        let settings = home.join(format!("{profile}{PROFILE_SUFFIX}"));
        if !valid_profile(profile) || !settings.is_file() {
            return Err(format!("Claude profile {profile} is not configured"));
        }
        args.extend(["--settings".into(), settings.to_string_lossy().into_owned()]);
    }
    if let Some(session) = session {
        if !crate::native_codex_thread::valid_thread_id(session) {
            return Err("Invalid persisted Claude session ID".into());
        }
        args.extend(["--resume".into(), session.into()]);
    }
    args.extend([
        // Otherwise a signed-in Worker inherits the owner's claude.ai connectors
        // (mail, payments, documents), which no Task has been granted.
        "--strict-mcp-config".into(),
        // Project instructions arrive only through the declared Agent Context.
        "--setting-sources".into(),
        "user".into(),
        "--permission-mode".into(),
        permission_mode()?,
        "--permission-prompts".into(),
        "none".into(),
        // By default a resumed session keeps its ORIGINAL system prompt, which
        // holds the previous execution's event binding. Always send the new one.
        "--system-prompt-snapshot".into(),
        "off".into(),
        "--append-system-prompt".into(),
        layers.system.clone(),
        "--".into(),
        layers.user.clone(),
    ]);
    Ok(args)
}

/// Translates Claude `stream-json` lines to the turn events consumed by
/// `CodexTurnFacts`, so quota, resume and pending-tool safety have one owner.
#[derive(Default)]
pub struct StreamTranslator {
    error: Option<String>,
}
impl StreamTranslator {
    pub fn translate(&mut self, line: &str) -> Vec<String> {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            // Preserve unparseable output: the shared parser fails closed.
            return vec![line.to_owned()];
        };
        let blocks = || {
            event
                .pointer("/message/content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        };
        let translated: Vec<Value> = match field(&event, "type") {
            "system" if field(&event, "subtype") == "init" => {
                vec![json!({"type":"thread.started","thread_id":event["session_id"]})]
            }
            "assistant" => {
                if let Some(error) = event.get("error").and_then(Value::as_str) {
                    self.error = Some(error.to_owned());
                }
                blocks()
                    .map(|block| match field(block, "type") {
                        "text" => json!({"type":"item.completed","item":{"type":"agent_message"}}),
                        "thinking" | "redacted_thinking" => {
                            json!({"type":"item.completed","item":{"type":"reasoning"}})
                        }
                        // tool_use, server tools and anything newer may have effects.
                        kind => json!({"type":"item.started","item":{"type":kind,"id":block["id"]}}),
                    })
                    .collect()
            }
            "user" => blocks()
                .filter(|block| field(block, "type") == "tool_result")
                .map(|block| {
                    json!({"type":"item.completed","item":{
                        "type":"tool_result","id":block["tool_use_id"],"status":"completed"}})
                })
                .collect(),
            // `subtype` stays "success" for API failures; only is_error is reliable.
            "result" if event["is_error"] == false => vec![json!({"type":"turn.completed"})],
            "result" => {
                let status = event["api_error_status"].as_u64();
                let kind = self.error.as_deref().unwrap_or("");
                let code = if status == Some(429) || matches!(kind, "rate_limit" | "billing_error") {
                    "quota_exceeded".to_owned()
                } else {
                    [status.map(|s| s.to_string()), Some(kind.to_owned())]
                        .into_iter()
                        .flatten()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                let message = event
                    .get("result")
                    .and_then(Value::as_str)
                    .or_else(|| event.pointer("/errors/0").and_then(Value::as_str))
                    .unwrap_or("Claude turn failed");
                let mut error = json!({ "message": message });
                if !code.is_empty() {
                    error["code"] = json!(code);
                }
                vec![json!({"type":"turn.failed","error":error})]
            }
            _ => Vec::new(),
        };
        translated.iter().map(Value::to_string).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_codex_thread::CodexTurnFacts;
    const SESSION: &str = "11111111-1111-4111-8111-111111111111";

    fn facts(lines: &[&str]) -> (CodexTurnFacts, Vec<String>) {
        let (mut facts, mut stream) = (CodexTurnFacts::new(), StreamTranslator::default());
        let mut ids = Vec::new();
        for line in lines {
            for event in stream.translate(line) {
                ids.extend(facts.observe(&event));
            }
        }
        (facts, ids)
    }
    // Shapes recorded from Claude Code 2.1.358.
    const INIT: &str = r#"{"type":"system","subtype":"init","session_id":"11111111-1111-4111-8111-111111111111","tools":["Bash"],"model":"claude-opus-5-6"}"#;
    const NOISE: &str = r#"{"type":"active_goal","value":null,"session_id":"11111111-1111-4111-8111-111111111111"}"#;
    const TOOL: &str = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_1","name":"Bash","input":{"command":"true"}}]},"parent_tool_use_id":null}"#;
    const TOOL_DONE: &str = r#"{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_1","type":"tool_result","content":"ok","is_error":false}]}}"#;
    const TEXT: &str = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hello world"}]}}"#;
    const DONE: &str = r#"{"type":"result","subtype":"success","is_error":false,"api_error_status":null,"result":"Hello world"}"#;
    const LIMIT_TEXT: &str = r#"{"type":"assistant","error":"rate_limit","message":{"model":"<synthetic>","content":[{"type":"text","text":"API Error: Request rejected (429)"}]}}"#;
    const LIMIT: &str = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"api_error_type":"rate_limit_error","result":"API Error: Request rejected (429)"}"#;

    #[test]
    fn clean_turn_binds_session_and_allows_a_corrective_turn() {
        let (facts, ids) = facts(&[NOISE, INIT, TOOL, TOOL_DONE, TEXT, DONE]);
        assert_eq!(ids, [SESSION]);
        assert!(facts.safe_terminal_continuation(SESSION));
        assert!(facts.terminal_failure().is_none());
    }
    #[test]
    fn unfinished_tool_never_allows_a_corrective_turn() {
        assert!(!facts(&[INIT, TOOL, TEXT, DONE]).0.safe_terminal_continuation(SESSION));
    }
    #[test]
    fn rate_limit_reported_as_success_subtype_is_a_quota_failure() {
        let (clean, _) = facts(&[INIT, LIMIT_TEXT, LIMIT]);
        assert!(clean.quota_failure_without_effects().is_some());
        assert_eq!(clean.resumable_provider_failure(SESSION).unwrap().0, "quota_exhausted");
        let (after_tool, _) = facts(&[INIT, TOOL, TOOL_DONE, LIMIT_TEXT, LIMIT]);
        assert!(after_tool.quota_failure_without_effects().is_none());
        assert!(after_tool.resumable_provider_failure(SESSION).is_some());
    }
    #[test]
    fn authentication_failure_is_terminal_but_not_quota() {
        let (facts, _) = facts(&[INIT,
            r#"{"type":"assistant","error":"authentication_failed","message":{"content":[{"type":"text","text":"Not logged in"}]}}"#,
            r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":401,"result":"Not logged in"}"#]);
        assert_eq!(facts.terminal_failure(), Some("401 authentication_failed: Not logged in"));
        assert!(facts.quota_failure_without_effects().is_none());
    }
    #[test]
    fn required_skills_come_with_the_shared_discovery_instructions() {
        let root = std::env::temp_dir().join(format!("claude-rules-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("AGENTS.md"), "GLOBAL RULES").unwrap();
        let system = |references| {
            let layers = PromptLayers::new("Agent".into(), "Task".into(), references).unwrap();
            with_global_rules(&layers, &root).unwrap().system
        };
        let with = system(vec![json!({"kind":"required-skill-name","name":"ponytail"})]);
        assert!(with.contains("GLOBAL RULES") && with.contains("neo skill list"), "{with}");
        assert!(!system(vec![]).contains("neo skill list"));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn unparseable_output_fails_closed() {
        assert!(!facts(&[INIT, "not json", TEXT, DONE]).0.safe_terminal_continuation(SESSION));
    }
    #[test]
    fn profiles_and_arguments_follow_the_selected_route() {
        let root = std::env::temp_dir().join(format!("claude-harness-{}", std::process::id()));
        let home = root.join(".claude");
        fs::create_dir_all(&home).unwrap();
        assert_eq!(claude_home(&root.join(".codex")), home);
        assert_eq!(profile_candidates(&home)[0]["id"], "default:anthropic/default");
        fs::write(home.join("settings.json"), r#"{"model":"opus"}"#).unwrap();
        fs::write(home.join("settings.local.json"), "{}").unwrap();
        fs::write(home.join("broken.settings.json"), "{").unwrap();
        fs::write(home.join("fast.settings.json"), r#"{"model":"haiku","effortLevel":"low"}"#).unwrap();
        let routes = profile_candidates(&home);
        assert_eq!(routes.len(), 2, "{routes:?}");
        assert_eq!(routes[0]["model"], "opus");
        assert!(routes[0].get("profile").is_none());
        assert_eq!(routes[1]["id"], "fast:anthropic/haiku");
        assert_eq!(routes[1]["reasoning"], "low");

        let layers = PromptLayers::new("Agent".into(), "--do it".into(), vec![]).unwrap();
        let fresh = build_turn_args(&routes[1], &home, None, &layers).unwrap();
        let after = |args: &[String], flag: &str| {
            args.iter().position(|a| a == flag).map(|i| args[i + 1].clone())
        };
        assert_eq!(after(&fresh, "--model").as_deref(), Some("haiku"));
        assert_eq!(after(&fresh, "--effort").as_deref(), Some("low"));
        assert!(after(&fresh, "--settings").unwrap().ends_with("fast.settings.json"));
        assert_eq!(fresh[fresh.len() - 2..], ["--".to_owned(), "--do it".to_owned()]);
        assert!(!fresh.contains(&"--resume".to_owned()));
        assert!(fresh.contains(&"--strict-mcp-config".to_owned()));
        let resumed = build_turn_args(&routes[0], &home, Some(SESSION), &layers).unwrap();
        assert_eq!(after(&resumed, "--resume").as_deref(), Some(SESSION));
        assert_eq!(after(&resumed, "--system-prompt-snapshot").as_deref(), Some("off"));
        assert!(build_turn_args(&routes[0], &home, Some("--continue"), &layers).is_err());
        let mut bad = routes[0].clone();
        bad["profile"] = json!("../x");
        assert!(build_turn_args(&bad, &home, None, &layers).is_err());
        bad = routes[0].clone();
        bad["reasoning"] = json!("ludicrous");
        assert!(build_turn_args(&bad, &home, None, &layers).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
