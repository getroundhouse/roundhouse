#![cfg(test)]
use std::path::Path;
use std::time::Duration;

use protocol::capability::settings::{Effort, EffortOffer};
use protocol::model::ModelName;
use serde_json::json;

use super::super::catalog::{default_effort_for, models_for, models_for_until, parse_effort_offers};
use crate::{AgentOptions, BinaryLookup, acp};

#[cfg(unix)]
fn write_script(dir: &Path, body: &str) -> std::path::PathBuf {
    let path = dir.join("fake-agy");
    process::testing::write_program(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    path
}

#[cfg(unix)]
fn options_for(bin: std::path::PathBuf, home: &Path) -> AgentOptions {
    AgentOptions {
        binary: BinaryLookup { explicit: Some(bin), home: Some(home.to_path_buf()), ..BinaryLookup::default() },
        environment: process::testing::WholeEnvironment::for_a_test(home).given(),
        ..AgentOptions::default()
    }
}

#[cfg(unix)]
fn session_new_reply(session_id: &str) -> serde_json::Value {
    json!({
        "jsonrpc": "2.0", "id": 2,
        "result": {
            "sessionId": session_id,
            "models": {
                "currentModelId": "gemini-4-neon-high",
                "availableModels": [
                    {"modelId": "gemini-4-neon-high", "name": "Gemini Neon (High)"},
                    {"modelId": "gemini-4-neon-xhigh", "name": "Gemini Neon (XHigh)"},
                    {"modelId": "gemini-4-carbon-medium", "name": "Gemini Carbon (Medium)"},
                    {"modelId": "gemini-4-carbon-high", "name": "Gemini Carbon (High)"},
                    {"modelId": "gemini-pro-orchestrator", "name": "Orchestrator (Carbon)"},
                    {"modelId": "claude-opus-5-5-low", "name": "Claude Opus 5.5 (Low)"},
                    {"modelId": "claude-opus-5-5-medium", "name": "Claude Opus 5.5 (Medium)"},
                    {"modelId": "claude-opus-5-5-high", "name": "Claude Opus 5.5 (High)"}
                ]
            },
            "configOptions": [
                {"id": "model", "currentValue": "gemini-4-neon", "options": [
                    {"value": "gemini-4-neon", "name": "Gemini Neon"},
                    {"value": "gemini-4-carbon", "name": "Gemini Carbon"},
                    {"value": "gemini-pro-orchestrator", "name": "Orchestrator (Carbon)"},
                    {"value": "claude-opus-5-5", "name": "Claude Opus 5.5"}
                ]},
                {"id": "thought_level", "currentValue": "high", "options": [
                    {"value": "low", "name": "Low"}, {"value": "medium", "name": "Medium"},
                    {"value": "high", "name": "High"}, {"value": "xhigh", "name": "Extra"}
                ]}
            ]
        }
    })
}

#[cfg(unix)]
fn fake_catalog_script(dir: &Path, root: &Path, session_id: &str, close_marker: &Path) -> std::path::PathBuf {
    let init_reply = json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentInfo":{"name":"Antigravity ACP Server","version":"1.6.1"}}});
    let session_reply = session_new_reply(session_id);
    let three_efforts = |id| json!({"jsonrpc":"2.0","id":id,"result":{"configOptions":[{"id":"thought_level","currentValue":"high","options":[{"value":"low","name":"Low"},{"value":"medium","name":"Medium"},{"value":"high","name":"High"}]}]}});
    let orch_reply = json!({"jsonrpc":"2.0","id":4,"result":{"configOptions":[{"id":"model","currentValue":"gemini-pro-orchestrator","options":[]}]}});
    let close_reply = json!({"jsonrpc": "2.0", "id": 6, "result": {}});
    write_script(
        dir,
        &format!(
            r#"mkdir -p '{root}/conversations' '{root}/annotations' '{root}/brain/{sid}'
printf 'db' > '{root}/conversations/{sid}.db'
printf 'ann' > '{root}/annotations/{sid}.pbtxt'
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*) printf '%s\n' '{init}' ;;
    *'"method":"session/new"'*) printf '%s\n' '{sess}' ;;
    *'"value":"gemini-4-carbon"'*) printf '%s\n' '{carbon}' ;;
    *'"value":"gemini-pro-orchestrator"'*) printf '%s\n' '{orch}' ;;
    *'"value":"claude-opus-5-5"'*) printf '%s\n' '{claude}' ;;
    *'"method":"session/close"'*) touch '{close}'; printf '%s\n' '{closed}' ;;
  esac
done"#,
            root = root.display(),
            sid = session_id,
            init = init_reply,
            sess = session_reply,
            carbon = three_efforts(3),
            orch = orch_reply,
            claude = three_efforts(5),
            close = close_marker.display(),
            closed = close_reply,
        ),
    )
}

#[cfg(unix)]
#[tokio::test]
async fn discovers_models_efforts_no_effort_orchestrators_and_cleans_up_scratch_files() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let root = home.join(".gemini").join("antigravity-cli");
    let session_id = "probe-session-1";
    let close_marker = dir.path().join("closed");
    let script = fake_catalog_script(dir.path(), &root, session_id, &close_marker);

    let catalog = models_for(&options_for(script, &home), dir.path()).await.unwrap();

    assert_eq!(catalog.default_model, Some(ModelName::named("gemini-4-neon")));
    assert_eq!(catalog.offered.len(), 4);
    assert_eq!(catalog.offered[0].default_effort, Some(Effort::High));
    assert_eq!(
        catalog.efforts_for(&ModelName::named("gemini-4-neon")),
        [Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh]
    );
    assert_eq!(
        catalog.offered[1].default_effort,
        Some(Effort::Medium),
        "carbon uses availableModels default despite carried high"
    );
    assert_eq!(catalog.efforts_for(&ModelName::named("gemini-4-carbon")), [Effort::Low, Effort::Medium, Effort::High]);
    assert!(catalog.offered[2].efforts.is_empty(), "orchestrator exposes no thought_level");
    assert_eq!(catalog.offered[2].default_effort, None);
    assert_eq!(catalog.offered[3].default_effort, Some(Effort::Medium), "claude defaults to medium");
    assert!(close_marker.exists(), "preflight closes the scratch session");
    assert!(!root.join("conversations").join(format!("{session_id}.db")).exists());
    assert!(!root.join("annotations").join(format!("{session_id}.pbtxt")).exists());
    assert!(!root.join("brain").join(session_id).exists());
}

#[cfg(unix)]
#[tokio::test]
async fn cancelling_discovery_stops_the_cli_process_group_before_returning() {
    cancel_during("acp").await;
    if cfg!(target_os = "macos") {
        cancel_during("login").await;
    }
}

#[cfg(unix)]
async fn cancel_during(command: &str) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let pid_file = dir.path().join("agy.pid");
    let script = write_script(
        dir.path(),
        &format!("[ \"$1\" = {command} ] || exit 1\nprintf '%s\\n' \"$$\" > '{}'\nexec sleep 60", pid_file.display()),
    );

    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let opts = options_for(script, &home);
    let cwd = dir.path().to_path_buf();
    let task = tokio::spawn(async move {
        models_for_until(&opts, &cwd, async {
            let _ = rx.await;
        })
        .await
    });

    waiting::task::until(Duration::from_secs(5), "fake agy pid", || {
        std::fs::read_to_string(&pid_file).ok().and_then(|s| s.trim().parse::<u32>().ok()).is_some()
    })
    .await;
    let pid: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    assert!(process::group_running(pid));

    let _ = tx.send(());
    let outcome = task.await.unwrap();
    assert!(outcome.is_err(), "cancelled future should return Err(())");
    assert!(!process::group_running(pid), "CLI process group must have exited before returning");
}

#[cfg(unix)]
#[tokio::test]
async fn unauthenticated_session_new_surfaces_the_error() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let script = write_script(
        dir.path(),
        r#"while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}\n' ;;
    *'"method":"session/new"'*)
      printf '{"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"Authentication required"}}\n' ;;
  esac
done"#,
    );

    let err = models_for(&options_for(script, &home), dir.path()).await.unwrap_err();
    assert!(err.to_string().contains("Authentication required"), "{err}");
}

#[test]
fn default_effort_handles_custom_named_efforts_without_panicking() {
    let tl: acp::ConfigOption = serde_json::from_value(json!({
        "id": "thought_level",
        "currentValue": "deep",
        "options": [{ "value": "deep", "name": "Deep Think" }]
    }))
    .unwrap();
    let offers = parse_effort_offers(&tl);
    assert_eq!(offers, vec![EffortOffer::Named { id: Effort::parse("deep").unwrap(), label: "Deep Think".into() }]);
    assert_eq!(default_effort_for("custom-model", true, &tl, &offers, &[]), Effort::parse("deep"));
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "runs against the installed agy binary"]
async fn real_agy_discovers_a_nonempty_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let options = AgentOptions { binary: BinaryLookup { home, ..BinaryLookup::default() }, ..AgentOptions::default() };
    let catalog = models_for(&options, dir.path()).await.unwrap();
    assert!(!catalog.offered.is_empty(), "expected real agy to return models");
    assert!(catalog.default_model.is_some());
}
