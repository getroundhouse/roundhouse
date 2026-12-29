use std::path::Path;

use agents::conformance::capture::Tap;
use agents::{AgentOptions, AgentOutput, BinaryLookup};
use protocol::capability::conversation::Start;
use protocol::capability::settings::{Effort, Settings};
use protocol::model::{AgentLogin, LoginToken};
use protocol::prompt::Prompt;
use protocol::worker::AgentSpec;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::process::{give, spec};

const PROGRAM: &str = env!("CARGO_BIN_FILE_LOGIN_STANDIN_login_standin");

const TOKEN: &str = "sentinel-selected-token";

/// The credential settings a real `get_settings` reply has, with a synthetic token.
fn settings() -> Value {
    json!({"effective":{"apiKeyHelper":"", "env":{
        "CLAUDE_CODE_USE_BEDROCK":"", "CLAUDE_CODE_USE_VERTEX":"", "CLAUDE_CODE_USE_FOUNDRY":"",
        "CLAUDE_CODE_USE_MANTLE":"", "CLAUDE_CODE_USE_ANTHROPIC_AWS":"", "CLAUDE_CODE_USE_ANTHROPIC_GOOGLE_CLOUD":"",
        "ANTHROPIC_AUTH_TOKEN":"", "ANTHROPIC_API_KEY":"", "ANTHROPIC_CUSTOM_HEADERS":"",
        "ANTHROPIC_BASE_URL":"https://api.anthropic.com", "CLAUDE_CODE_OAUTH_TOKEN":TOKEN}},
        "applied":{"model":"opus", "effort":"high"}, "sources":{"user":"sentinel-private-settings"}})
}

fn options(dir: &Path, settings: &Value) -> AgentOptions {
    let bin = dir.join(format!("login-cli{}", std::env::consts::EXE_SUFFIX));
    process::testing::install_program(Path::new(PROGRAM), &bin).unwrap();
    std::fs::write(dir.join("login-script.json"), json!({"settings":settings}).to_string()).unwrap();
    AgentOptions {
        binary: BinaryLookup { explicit: Some(bin), ..BinaryLookup::default() },
        login: Some(AgentLogin { token: LoginToken::new(TOKEN) }),
        ..AgentOptions::default()
    }
}

#[tokio::test]
async fn a_prompt_and_a_later_effort_read_use_the_checked_login_without_capturing_its_token() {
    let dir = tempfile::tempdir().unwrap();
    let options = options(dir.path(), &settings());
    let (output, mut received) = mpsc::channel(32);
    let (tap, mut capture) = Tap::new();
    let agent =
        agents::claude::spawn_tapped(options.binary.explicit.clone().unwrap(), spec(dir.path()), output, options, tap)
            .await
            .unwrap();
    let high = Settings { effort: Some(Effort::High), ..Settings::default() };
    agent.control(&protocol::capability::Control::Change(high)).await.unwrap();
    give(&agent, "hello");
    waiting::task::for_signal("agent init event", async {
        while let Some(item) = received.recv().await {
            if matches!(item, AgentOutput::Event { body: protocol::event::EventBody::AgentInit { .. }, .. }) {
                break;
            }
        }
    })
    .await;
    agent.stop().await;
    let entries: Vec<_> = std::iter::from_fn(|| capture.try_recv().ok()).collect();
    let captured = format!("{entries:?}");
    assert!(!captured.contains("sentinel-"), "{captured}");
    let input = std::fs::read_to_string(dir.path().join("received")).unwrap();
    let lines: Vec<Value> = input.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(lines[0]["request"]["subtype"], "apply_flag_settings");
    assert_eq!(lines[0]["request"]["settings"]["env"]["CLAUDE_CODE_OAUTH_TOKEN"], TOKEN);
    assert_eq!(lines[1]["request"]["subtype"], "initialize");
    assert_eq!(lines[2]["request"]["subtype"], "get_settings");
    assert!(lines.iter().any(|line| line["type"] == "user"));
}

#[tokio::test]
async fn unconfirmed_settings_refuse_session_and_title_before_either_receives_a_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let options = options(dir.path(), &json!({"effective":{}}));
    let (output, _) = mpsc::channel(32);
    let error = agents::claude::spawn(spec(dir.path()), output, options.clone()).await.err().expect("refused");
    assert!(!error.to_string().contains(TOKEN));
    let input = std::fs::read_to_string(dir.path().join("received")).unwrap();
    assert!(!input.contains("\"type\":\"user\""));
    let title = check_title(&options, dir.path()).await;
    assert!(title.is_err());
    let input = std::fs::read_to_string(dir.path().join("received")).unwrap();
    assert!(!input.contains("\"type\":\"user\""));
}

async fn check_title(options: &AgentOptions, dir: &Path) -> Result<String, agents::AgentError> {
    let selection = protocol::prompt::ModelSelection::execution(&protocol::fixtures::session("title"));
    agents::check_title(selection, "Name this".into(), Prompt::new("hello"), options, dir).await
}

#[tokio::test]
async fn titles_use_the_same_checked_login() {
    let dir = tempfile::tempdir().unwrap();
    let options = options(dir.path(), &settings());
    let title = check_title(&options, dir.path()).await.unwrap();
    assert_eq!(title.as_str(), "Checked login");
}

fn scripted_spec(dir: &Path, mode: &str) -> AgentSpec {
    std::fs::write(dir.join("login-script.json"), json!({"settings":settings(), "mode":mode}).to_string()).unwrap();
    let mut spec = spec(dir);
    if matches!(mode, "retry-before" | "retry-stop") {
        spec.start = Start::Resume { conversation: "s".into(), history: Vec::new() };
    }
    spec
}

async fn ready(path: &Path) {
    waiting::task::wait(format!("{} to exist", path.display()), || path.exists()).await;
}

#[tokio::test]
async fn a_corrected_launch_is_checked_again_and_startup_output_survives_the_check() {
    for scenario in ["retry-before", "startup-output"] {
        let dir = tempfile::tempdir().unwrap();
        let options = options(dir.path(), &settings());
        let spec = scripted_spec(dir.path(), scenario);
        let (output, mut received) = mpsc::channel(32);
        let agent = agents::claude::spawn(spec, output, options).await.unwrap();
        give(&agent, "hello");
        let mut seen = Vec::new();
        waiting::task::for_signal("agent init event", async {
            while let Some(item) = received.recv().await {
                let initialized =
                    matches!(item, AgentOutput::Event { body: protocol::event::EventBody::AgentInit { .. }, .. });
                seen.push(item);
                if initialized {
                    break;
                }
            }
        })
        .await;
        agent.stop().await;
        let attempts = std::fs::read_to_string(dir.path().join("attempts")).unwrap();
        assert_eq!(attempts, if scenario == "retry-before" { "2" } else { "1" });
        if scenario == "startup-output" {
            assert!(format!("{seen:?}").contains("buffered-startup"));
        }
    }
}

#[tokio::test]
async fn stopping_during_replacement_verification_cancels_it_without_replaying_the_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let options = options(dir.path(), &settings());
    let spec = scripted_spec(dir.path(), "retry-stop");
    let (output, _received) = mpsc::channel(32);
    let agent = agents::claude::spawn(spec, output, options).await.unwrap();
    give(&agent, "hello");
    ready(&dir.path().join("guard-ready")).await;
    waiting::task::for_signal("stop to reach the unverified replacement", agent.stop()).await;
    let input = std::fs::read_to_string(dir.path().join("received")).unwrap();
    let users = input.lines().filter(|line| serde_json::from_str::<Value>(line).unwrap()["type"] == "user").count();
    assert_eq!(users, 1, "nothing replays into the stopped replacement");
}

#[tokio::test]
async fn cancelling_startup_stops_the_unverified_process_and_removes_its_record() {
    let dir = tempfile::tempdir().unwrap();
    let mut options = options(dir.path(), &settings());
    let record = dir.path().join("pid");
    options.pid_file = Some(record.clone());
    let spec = scripted_spec(dir.path(), "hold-start");
    let (output, _received) = mpsc::channel(32);
    let starting = tokio::spawn(async move { agents::claude::spawn(spec, output, options).await });
    ready(&dir.path().join("guard-ready")).await;
    let process = process::ProcessRecord::read(&record).unwrap();
    starting.abort();
    assert!(starting.await.err().unwrap().is_cancelled());
    assert!(!record.exists());
    waiting::task::wait("the cancelled process to be reaped", || !process.is_running()).await;
}

/// The first process has exited. Its replacement has started but hasn't finished verifying the login.
#[cfg(unix)]
#[tokio::test]
async fn a_stop_during_verification_needs_the_replacements_own_exit() {
    for seen in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let record = dir.path().join("pid");
        let mut options = options(dir.path(), &settings());
        options.pid_file = Some(record.clone());
        let spec = scripted_spec(dir.path(), "retry-stop");
        let (output, mut received) = mpsc::channel(32);
        let agent = agents::claude::spawn(spec, output, options).await.unwrap();
        give(&agent, "hello");
        ready(&dir.path().join("guard-ready")).await;
        let pid = process::ProcessRecord::read(&record).unwrap().pid;
        let mut stopping = std::pin::pin!(agent.stop());
        assert!(agents::testing::waits(&mut stopping).await);
        if !seen {
            process::testing::reap(pid);
        }
        let mut exits = 0;
        while let Some(said) = waiting::task::for_signal("Claude's output to end", received.recv()).await {
            if matches!(said, AgentOutput::Exited { .. }) {
                exits += 1;
            }
        }
        assert_eq!(exits, usize::from(seen));
        assert_eq!(record.exists(), !seen);
        assert_eq!(waiting::task::for_signal("Stop to answer", stopping).await, seen);
    }
}
