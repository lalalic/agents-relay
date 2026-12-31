//! What of the Relay console a remote, authenticating gateway may reach.
//!
//! Relay publishes this list itself at `GET /gateway-routes.json` (loopback,
//! never through a gateway), so a gateway such as Neo.app stays a plain proxy:
//! it signs people in and forwards only what this list names, and a Relay
//! change never needs a gateway release. Relay keeps no knowledge of who the
//! gateway is.
use regex::Regex;
use serde_json::{json, Map, Value};
use std::sync::OnceLock;

/// Console files served at the UI prefix. Each must exist in `dashboard::static_response`.
pub const DASHBOARD_ASSETS: &[&str] = &[
    "", "index.html", "dashboard.css", "dashboard.js", "dashboard-config.js",
    "pwa.js", "service-worker.js", "manifest.webmanifest", "vendor/markdown-it.min.js",
    "project-chart.js", "project-chart.css",
    "icons/icon-180.png", "icons/icon-192.png", "icons/icon-512.png",
];

/// API names under `/api/` a signed-in browser may call, by method.
pub const BROWSER_READS: &[&str] = &[
    "version", "jobs", "job", "job-chart", "events", "runtime-summary", "status", "usage",
    "graphs", "graph-symbol", "decision-audit", "execution-router-rules", "troubleshooter-qa",
];
pub const BROWSER_POSTS: &[&str] = &[
    "job-action", "task-action", "job-state", "task-state", "control", "task-command",
    "execution-report", "router-test",
];
pub const BROWSER_PUTS: &[&str] = &["execution-router-rules", "troubleshooter-qa"];
/// API names a device Bearer credential may call.
pub const BEARER_READS: &[&str] = &[
    "events", "mobile/jobs", "mobile/job-jel", "mobile/job-tasks", "mobile/job-activity", "mobile/events",
];
pub const BEARER_POSTS: &[&str] = &["mobile/job-cancel", "mobile/job-pause", "mobile/job-resume"];

/// The list a gateway reads. `rewrite` maps a public API name to the Relay
/// route that serves it for Bearer callers (the redacted Job history).
pub fn gateway_routes() -> Value {
    json!({
        "schemaVersion": 1,
        "service": "agents-relay",
        "ui": {"prefix": "/dashboard/", "upstream": "/", "assets": DASHBOARD_ASSETS,
               "jobLink": "/dashboard/#/jel/{scope}"},
        "api": {
            "prefix": "/relay/api/", "upstream": "/api/",
            "browser": {"GET": BROWSER_READS, "POST": BROWSER_POSTS, "PUT": BROWSER_PUTS},
            "bearer": {"GET": BEARER_READS, "POST": BEARER_POSTS},
            "bearerRewrite": {"events": "mobile/job-history"},
            "historyOnly": ["events"],
            "csrfAlways": ["execution-report"],
            "streaming": ["mobile/events"]
        },
        "events": {"path": "/relay/events", "upstream": "/events"}
    })
}

fn job_pattern() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[1-9][0-9]*$").unwrap())
}
fn repo_pattern() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]*(/[A-Za-z0-9][A-Za-z0-9._-]*){0,3}$").unwrap())
}

/// `job`, `repo` and `limit=60`, exactly once each and nothing else.
pub fn history_query(pairs: &[(String, String)]) -> Option<(String, String)> {
    let one = |name: &str| {
        let found: Vec<&String> = pairs.iter().filter(|(k, _)| k == name).map(|(_, v)| v).collect();
        (found.len() == 1).then(|| found[0].clone())
    };
    if pairs.len() != 3 { return None; }
    let job = one("job")?;
    let repo = one("repo")?;
    if one("limit")? != "60" || !job_pattern().is_match(&job) || !repo_pattern().is_match(&repo) {
        return None;
    }
    Some((job, repo))
}

const CREDENTIAL_KEYS: &[&str] = &[
    "password", "passwd", "secret", "token", "accesstoken", "refreshtoken", "apikey",
    "authorization", "cookie", "privatekey", "credential",
];
fn secret_patterns() -> &'static [Regex] {
    static R: OnceLock<Vec<Regex>> = OnceLock::new();
    R.get_or_init(|| vec![
        Regex::new(r"(?i)\bBearer\s+[A-Za-z0-9._~+/-]+=*").unwrap(),
        Regex::new(r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----").unwrap(),
        Regex::new(r#"(?i)\b(password|passwd|secret|token|access[_-]?token|refresh[_-]?token|api[_-]?key|authorization|cookie|private[_-]?key|credential)\s*[:=]\s*("[^"]*"|'[^']*'|[^\s,;]+)"#).unwrap(),
    ])
}
fn redact(value: &Value) -> Value {
    match value {
        Value::Object(object) => Value::Object(object.iter().map(|(key, item)| {
            let normalized: String = key.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
            (key.clone(), if CREDENTIAL_KEYS.contains(&normalized.as_str()) { json!("[REDACTED]") } else { redact(item) })
        }).collect()),
        Value::Array(items) => Value::Array(items.iter().map(redact).collect()),
        Value::String(text) => json!(secret_patterns().iter()
            .fold(text.clone(), |acc, re| re.replace_all(&acc, "[REDACTED]").into_owned())),
        other => other.clone(),
    }
}

/// The redacted Job history a device may read: known fields only, credentials
/// removed. `None` when a row belongs to another Job.
pub fn project_history(rows: &[Value], job: &str) -> Option<Vec<Value>> {
    const FIELDS: &[&str] = &["event_id", "job_id", "task_id", "type", "timestamp", "level", "status", "message", "data"];
    let mut output = Vec::new();
    for row in rows {
        let text = |key: &str| row.get(key).and_then(Value::as_str).filter(|s| !s.is_empty());
        let (Some(_), Some(_), Some(timestamp)) = (text("event_id"), text("type"), row.get("timestamp").and_then(Value::as_str)) else { continue };
        if chrono::DateTime::parse_from_rfc3339(timestamp).is_err() { continue; }
        let Some(event_job) = row.get("job_id").and_then(Value::as_str) else { continue };
        if event_job != job { return None; }
        let kept: Map<String, Value> = row.as_object()?.iter()
            .filter(|(key, _)| FIELDS.contains(&key.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
        output.push(redact(&Value::Object(kept)));
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_listed_asset_is_served_and_lists_are_disjoint() {
        for asset in DASHBOARD_ASSETS {
            let target = if asset.is_empty() || *asset == "index.html" { "/".to_string() } else { format!("/{asset}") };
            assert!(crate::dashboard::static_response("GET", &target).is_some(), "{asset} is not served");
        }
        let routes = gateway_routes();
        assert_eq!(routes["api"]["browser"]["GET"].as_array().unwrap().len(), BROWSER_READS.len());
        assert_eq!(routes["ui"]["assets"].as_array().unwrap().len(), DASHBOARD_ASSETS.len());
        let served = crate::dashboard::static_response("GET", "/gateway-routes.json").expect("route list served");
        assert_eq!(serde_json::from_slice::<Value>(&served.body).unwrap(), routes);
    }
    #[test]
    fn history_query_is_exact() {
        let q = |items: &[(&str, &str)]| history_query(&items.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>());
        assert_eq!(q(&[("job", "7"), ("repo", "neox"), ("limit", "60")]), Some(("7".into(), "neox".into())));
        assert_eq!(q(&[("job", "07"), ("repo", "neox"), ("limit", "60")]), None);
        assert_eq!(q(&[("job", "7"), ("repo", "neox"), ("limit", "61")]), None);
        assert_eq!(q(&[("job", "7"), ("repo", "../x"), ("limit", "60")]), None);
        assert_eq!(q(&[("job", "7"), ("job", "8"), ("repo", "neox"), ("limit", "60")]), None);
    }
    #[test]
    fn history_keeps_known_fields_and_redacts_credentials() {
        let rows = vec![
            json!({"event_id":"e1","job_id":"7","type":"task.done","timestamp":"2026-12-31T10:00:00.000Z",
                   "message":"used Bearer abc.def and token=xyz","data":{"apiKey":"k","note":"ok"},"raw":"dropped"}),
            json!({"event_id":"","job_id":"7","type":"x","timestamp":"2026-12-31T10:00:00Z"}),
            json!({"event_id":"e3","job_id":"7","type":"x","timestamp":"not a time"}),
        ];
        let out = project_history(&rows, "7").unwrap();
        assert_eq!(out.len(), 1);
        assert!(out[0].get("raw").is_none());
        assert_eq!(out[0]["data"]["apiKey"], "[REDACTED]");
        assert_eq!(out[0]["data"]["note"], "ok");
        assert_eq!(out[0]["message"], "used [REDACTED] and [REDACTED]");
        assert!(project_history(&[json!({"event_id":"e","job_id":"8","type":"x","timestamp":"2026-12-31T10:00:00Z"})], "7").is_none());
    }
}
