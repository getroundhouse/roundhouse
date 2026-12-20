use std::path::{Path, PathBuf};

use agents::claude::{models_for, models_for_until};
use agents::{AgentOptions, BinaryLookup};
use protocol::capability::settings::Effort;
use protocol::model::{AgentLogin, LoginToken, ModelName};
use serde_json::json;

#[cfg(unix)]
fn write_fake_cli(dir: &Path, body: &str) -> PathBuf {
    let script = dir.join("fake-claude");
    process::testing::write_program(&script, format!("#!/bin/sh\n{body}\n")).unwrap();
    script
}

#[cfg(unix)]
fn options_for(script: PathBuf, login: Option<AgentLogin>) -> AgentOptions {
    AgentOptions {
        binary: BinaryLookup { explicit: Some(script), path: None, home: None },
        login,
        ..AgentOptions::default()
    }
}

#[cfg(unix)]
#[tokio::test]
async fn discovers_models_with_strict_isolation_flags_and_drops_overflow() {
    let dir = tempfile::tempdir().unwrap();
    let args_file = dir.path().join("args.txt");
    let reply = json!({
        "account": {"subscriptionType": "Claude Ultra", "apiProvider": "firstParty"},
        "models": [
            {
                "value": "default",
                "resolvedModel": "claude-opus-5-5",
                "displayName": "Default (recommended)",
                "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]
            },
            {
                "value": "opus",
                "resolvedModel": "claude-opus-5-5",
                "displayName": "Opus 5.5",
                "description": "Complex work",
                "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]
            },
            {
                "value": "claude-opus-4-6",
                "resolvedModel": "claude-opus-4-6",
                "displayName": "Opus 4.6",
                "overflow": true,
                "supportedEffortLevels": ["low", "medium", "high", "max"]
            },
            {
                "value": "us.anthropic.claude-opus-4-1-20250805-v1:0",
                "resolvedModel": "us.anthropic.claude-opus-4-1-20250805-v1:0",
                "displayName": "Opus 4.1"
            }
        ]
    });
    let script = write_fake_cli(
        dir.path(),
        &format!(
            r#"printf '%s\n' "$@" > '{}'
while IFS= read -r line; do
  case "$line" in
    *'"subtype":"initialize"'*)
      printf '{{"type":"control_response","response":{{"subtype":"success","request_id":"roundhouse-login-initialize","response":{}}}}}\n' ;;
  esac
done"#,
            args_file.display(),
            reply
        ),
    );
    let catalog = models_for(&options_for(script, None), dir.path()).await.unwrap();
    let args: Vec<String> = std::fs::read_to_string(&args_file).unwrap().lines().map(str::to_string).collect();
    assert!(args.iter().any(|arg| arg == "--strict-mcp-config"));
    assert!(args.iter().any(|arg| arg == "--no-session-persistence"));
    assert!(args.iter().any(|arg| arg == "--disable-slash-commands"));
    assert!(!args.iter().any(|arg| arg == "--bare"), "--bare disables OAuth and keychain reads");
    assert!(args.windows(2).any(|pair| pair == ["--setting-sources", ""]));

    let ids: Vec<&str> = catalog.offered.iter().map(|offer| offer.model.as_str()).collect();
    assert_eq!(ids, ["opus", "us.anthropic.claude-opus-4-1-20250805-v1:0"]);
    assert_eq!(catalog.default_model, Some(ModelName::named("opus")));
    assert_eq!(catalog.offered[0].default_effort, Some(Effort::Xhigh));
    assert!(catalog.offered[1].efforts.is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn pinned_hub_login_verifies_account_and_refuses_outranked_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let script = write_fake_cli(
        dir.path(),
        r#"while IFS= read -r line; do
  case "$line" in
    *'"subtype":"apply_flag_settings"'*)
      printf '{"type":"control_response","response":{"subtype":"success","request_id":"roundhouse-login-apply_flag_settings","response":null}}\n' ;;
    *'"subtype":"initialize"'*)
      printf '{"type":"control_response","response":{"subtype":"success","request_id":"roundhouse-login-initialize","response":{"account":{"tokenSource":"none","apiKeySource":"ANTHROPIC_API_KEY","apiProvider":"firstParty"},"models":[]}}}\n' ;;
  esac
done"#,
    );
    let login = AgentLogin { token: LoginToken::new("synthetic-token") };
    let error = models_for(&options_for(script, Some(login)), dir.path()).await.unwrap_err();
    assert!(error.to_string().contains("Cannot use the selected account"), "{error}");
}

#[cfg(unix)]
#[tokio::test]
async fn cancellation_stops_and_reaps_the_cli_process_group() {
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("claude.pid");
    let script =
        write_fake_cli(dir.path(), &format!("printf '%s\\n' \"$$\" > '{}'\nexec sleep 60", pid_file.display()));
    let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel::<()>();
    let pid_path = pid_file.clone();
    let trigger = tokio::spawn(async move {
        waiting::task::until(std::time::Duration::from_secs(5), "fake claude pid", || pid_path.exists()).await;
        let _ = cancel_tx.send(());
    });
    let outcome = models_for_until(&options_for(script, None), dir.path(), async {
        let _ = cancel_rx.await;
        "cancelled"
    })
    .await;
    trigger.await.unwrap();
    assert_eq!(outcome.unwrap_err(), "cancelled");
    let pid: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    assert!(!process::group_running(pid), "CLI process group must exit before models_for_until returns");
}

#[tokio::test]
#[ignore = "exercises the real installed `claude` CLI on this machine"]
async fn real_claude_discovers_a_nonempty_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let options = AgentOptions {
        binary: BinaryLookup {
            explicit: None,
            path: std::env::var_os("PATH"),
            home: std::env::var_os("HOME").map(PathBuf::from),
        },
        ..AgentOptions::default()
    };
    let catalog = models_for(&options, dir.path()).await.unwrap();
    assert!(!catalog.offered.is_empty(), "real claude returned empty catalog");
    assert!(catalog.default_model.is_some(), "real claude returned no default model: {catalog:?}");
}
