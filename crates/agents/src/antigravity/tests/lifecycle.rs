#![cfg(test)]
use std::path::{Path, PathBuf};

use protocol::capability::conversation::Start;
use protocol::capability::settings::{Effort, Speed};
use protocol::event::EventBody;
use protocol::model::{AgentKind, ModelName};
use protocol::prompt::{ModelSelection, Prompt};
use protocol::worker::ToolsToken;
use serde_json::{Value, json};

use super::harness::{Harness, program};
use crate::{AgentOptions, AgentOutput, AgentProcess, BinaryLookup, HubToolServer, ToolServers};

#[tokio::test]
async fn title_for_returns_title_in_plan_mode_without_asking_and_cleans_up_session_files() {
    let room = tempfile::tempdir().unwrap();
    let home = room.path().join("home");
    let cli_root = seed_title_session_files(&home, "title-sess");
    let script = json!([
        {"on": "session/new", "actions": [{"result": {"sessionId": "title-sess", "configOptions": []}}]},
        {
            "on": "session/prompt",
            "actions": [
                {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "title-sess", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "**Title: Fix login redirect.**\n"}}}},
                {"result": {"stopReason": "end_turn"}}
            ]
        }
    ]);
    std::fs::write(room.path().join("native-script.json"), serde_json::to_vec(&script).unwrap()).unwrap();

    let options = AgentOptions {
        binary: BinaryLookup { explicit: Some(program()), home: Some(home), ..Default::default() },
        tools: Some(ToolServers {
            tools_url: "http://127.0.0.1:9/mcp".into(),
            browser_url: None,
            computer: None,
            hubs: vec![HubToolServer {
                id: "t-1".into(),
                name: "linear".into(),
                url: "http://127.0.0.1:9/tool-servers/t-1".into(),
            }],
            token: ToolsToken::new("secret-token"),
            config: room.path().join("mcp.json"),
        }),
        ..Default::default()
    };
    let title =
        crate::title_for(AgentKind::Antigravity, &Prompt::new("Fix the broken login redirect"), &options, room.path())
            .await
            .unwrap();
    assert_eq!(title.as_str(), "Fix login redirect");

    let recorded: Vec<Value> = std::fs::read_to_string(room.path().join("native-requests.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(
        recorded[0]["launch_args"],
        json!(["acp", "--disable-telemetry", "--include-default-customizations=false"])
    );
    let session_new = recorded.iter().find(|entry| entry["method"] == "session/new").expect("session/new");
    assert_eq!(session_new["params"]["mcpServers"], json!([]));
    assert!(
        session_new["params"]["_meta"]["antigravity"]["systemPrompt"]["append"]
            .as_str()
            .is_some_and(|s| s.contains("You name tasks"))
    );
    let session_close = recorded.iter().find(|entry| entry["method"] == "session/close").expect("session/close");
    assert_eq!(session_close["params"]["sessionId"], "title-sess");

    assert!(!cli_root.join("conversations").join("title-sess.db").exists());
    assert!(!cli_root.join("annotations").join("title-sess.pbtxt").exists());
    assert!(!cli_root.join("brain").join("title-sess").exists());

    let next = AgentOptions { binary: options.binary, ..Default::default() };
    let answer = check_title(&next, room.path()).await.unwrap();
    assert_eq!(answer.trim(), "**Title: Fix login redirect.**");
}

#[tokio::test]
async fn cancelling_a_title_check_removes_the_conversation() {
    let room = tempfile::tempdir().unwrap();
    let home = room.path().join("home");
    let cli_root = seed_title_session_files(&home, "session-1");
    let options = AgentOptions {
        binary: BinaryLookup { explicit: Some(program()), home: Some(home), ..Default::default() },
        ..Default::default()
    };
    let requests = room.path().join("native-requests.jsonl");
    std::fs::write(room.path().join("native-script.json"), "[]").unwrap();
    let check = check_title(&options, room.path());
    tokio::select! {
        result = check => panic!("expected the check to wait, got {result:?}"),
        () = waiting::task::wait("title prompt", || std::fs::read_to_string(&requests).is_ok_and(|s| s.contains("session/prompt"))) => {}
    }
    waiting::task::wait("cancelled title session to be removed", || !cli_root.join("brain/session-1").exists()).await;
}

async fn check_title(options: &AgentOptions, scratch: &Path) -> Result<String, crate::AgentError> {
    let selection = ModelSelection {
        agent: AgentKind::Antigravity,
        model: ModelName::named("gemini-4-hydrogen"),
        effort: Effort::Low,
        speed: Speed::Standard,
    };
    crate::check_title(selection, "Check the title".into(), "sample".into(), options, scratch).await
}

fn seed_title_session_files(home: &Path, id: &str) -> PathBuf {
    let cli_root = home.join(".gemini").join("antigravity-cli");
    std::fs::create_dir_all(cli_root.join("conversations")).unwrap();
    std::fs::create_dir_all(cli_root.join("annotations")).unwrap();
    std::fs::create_dir_all(cli_root.join("brain").join(id)).unwrap();
    std::fs::write(cli_root.join("conversations").join(format!("{id}.db")), b"db").unwrap();
    std::fs::write(cli_root.join("annotations").join(format!("{id}.pbtxt")), b"ann").unwrap();
    std::fs::write(cli_root.join("brain").join(id).join("note.md"), b"n").unwrap();
    cli_root
}

/// A server given at `session/new` would be saved with the conversation for good, so each is given by a resume.
#[tokio::test]
async fn agent_launch_gives_each_tool_server_by_a_resume_after_session_new_with_bearer_header() {
    let room = tempfile::tempdir().unwrap();
    let tools = ToolServers {
        tools_url: "http://127.0.0.1:50123/mcp".into(),
        browser_url: Some("http://127.0.0.1:50123/browser".into()),
        computer: Some(crate::ComputerServer {
            url: "http://127.0.0.1:50123/computer".into(),
            token: ToolsToken::new("launch"),
        }),
        hubs: vec![HubToolServer {
            id: "t-1".into(),
            name: "linear".into(),
            url: "http://127.0.0.1:50123/tool-servers/t-1".into(),
        }],
        token: ToolsToken::new("tok-123"),
        config: room.path().join("mcp.json"),
    };
    let mut h = Harness::with_tools(
        &json!([
            {"on": "initialize", "actions": [{"result": {"agentInfo": {"name": "Antigravity ACP Server", "version": "1.0.0"}}}]}
        ]),
        super::super::claims::full_access(),
        Start::New { conversation: None },
        Some(tools),
    );
    let agent = h.started().await;
    let session_new = h.request("session/new").await;
    let resume = h.request("session/resume").await;

    assert_eq!(session_new["params"]["mcpServers"], json!([]));
    assert_eq!(resume["params"]["sessionId"], "session-1");
    assert_eq!(resume["params"]["_meta"], session_new["params"]["_meta"], "it's told the same");
    let server = |name: &str, path: &str, token: &str| {
        let headers = json!([{"name": "Authorization", "value": format!("Bearer {token}")}]);
        json!({"type": "http", "name": name, "url": format!("http://127.0.0.1:50123/{path}"), "headers": headers})
    };
    assert_eq!(
        resume["params"]["mcpServers"],
        json!([
            server("roundhouse", "mcp", "tok-123"),
            server("browser", "browser", "tok-123"),
            server("computer", "computer", "launch"),
            server("linear", "tool-servers/t-1", "tok-123"),
        ])
    );
    let init_version = loop {
        if let AgentOutput::Event { body: EventBody::AgentInit { agent_version, launch_only, .. }, .. } = h.next().await
        {
            assert!(launch_only);
            break agent_version;
        }
    };
    assert_eq!(init_version.as_deref(), Some("1.0.0"));
    agent.stop().await;
}

#[tokio::test]
async fn account_and_model_discovery_use_the_ssh_login_only_when_the_mac_reports_signed_out() {
    let room = tempfile::tempdir().unwrap();
    let cwd = room.path();
    let options = AgentOptions {
        binary: BinaryLookup { explicit: Some(program()), home: Some(cwd.into()), ..Default::default() },
        environment: process::testing::WholeEnvironment::for_a_test(cwd).given(),
        ..Default::default()
    };
    let model = json!({"value": "gemini-4-neon", "name": "Gemini Neon"});
    let session = json!({
        "sessionId": "test",
        "configOptions": [{"id": "model", "currentValue": "gemini-4-neon", "options": [model]}]
    });
    let script = json!([{"on": "session/new", "actions": [{"result": session}]}]);
    std::fs::write(cwd.join("native-script.json"), script.to_string()).unwrap();
    let normal = cwd.join("native-login.txt");
    let file = cwd.join("native-file-login.txt");
    let signed_out = "Error: not signed in; run 'agy login' to sign in";
    std::fs::write(&file, "Signed in as ssh@example.com (Google OAuth).").unwrap();

    let mac = cfg!(target_os = "macos");
    for (status, logged_in, expected, via_file) in [
        (signed_out, mac, mac.then_some("ssh@example.com"), mac),
        ("Signed in as local@example.com (Google OAuth).", true, Some("local@example.com"), false),
        ("Signed in via Gemini API key (GEMINI_API_KEY).", true, None, false),
    ] {
        std::fs::write(&normal, status).unwrap();
        let account = crate::antigravity::account(&options, cwd).await.unwrap();
        assert_eq!(account.logged_in, logged_in);
        assert_eq!(account.email.as_deref(), expected);

        let preflight = crate::antigravity::preflight(&options, cwd).await.unwrap();
        if logged_in {
            assert!(matches!(preflight, crate::AgentPreflight::Ready { .. }));
            let recorded = std::fs::read_to_string(cwd.join("native-requests.jsonl")).unwrap();
            let launch = recorded.lines().rev().find(|line| line.contains("launch_args")).unwrap();
            assert_eq!(serde_json::from_str::<Value>(launch).unwrap()["file_login"], via_file);
        } else {
            assert_eq!(preflight, crate::AgentPreflight::NotLoggedIn);
        }
    }

    std::fs::write(&normal, signed_out).unwrap();
    let explicit = AgentOptions {
        environment: options.environment.clone().with("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "0"),
        ..options.clone()
    };
    assert!(!crate::antigravity::account(&explicit, cwd).await.unwrap().logged_in);
    std::fs::write(&file, signed_out).unwrap();
    assert!(!crate::antigravity::account(&options, cwd).await.unwrap().logged_in);
}

#[tokio::test]
async fn account_reads_models_and_cancelling_kills_its_process_group() {
    let room = tempfile::tempdir().unwrap();
    std::fs::write(
        room.path().join("native-models.json"),
        serde_json::to_vec(&json!({"stdout": "gemini-4-carbon\nclaude-sonnet-4-6\n", "exit": 0})).unwrap(),
    )
    .unwrap();
    let options = AgentOptions {
        binary: BinaryLookup { explicit: Some(program()), ..Default::default() },
        environment: process::testing::WholeEnvironment::for_a_test(room.path()).given(),
        ..Default::default()
    };
    let account = crate::antigravity::account(&options, room.path()).await.unwrap();
    assert!(account.logged_in);
    assert_eq!(account.login.as_deref(), Some("Google OAuth"));
    let status = room.path().join("native-login.txt");
    std::fs::write(&status, "Usage: agy login [--status]").unwrap();
    let fallback = crate::antigravity::account(&options, room.path()).await.unwrap();
    assert_eq!(fallback, account);
    std::fs::write(&status, "Signed in as dev@example.com (Google OAuth).").unwrap();
    let account = crate::antigravity::account(&options, room.path()).await.unwrap();
    assert_eq!(account.email.as_deref(), Some("dev@example.com"));
    std::fs::remove_file(status).unwrap();

    std::fs::write(
        room.path().join("native-models.json"),
        serde_json::to_vec(&json!({"hold": true, "descendant": true})).unwrap(),
    )
    .unwrap();
    let pid_path = room.path().join("account-pid");
    let hold_options = AgentOptions { pid_file: Some(pid_path.clone()), ..options };
    let call_room = room.path().to_owned();
    let call = tokio::spawn(async move { crate::antigravity::account(&hold_options, &call_room).await });
    waiting::task::wait("the models to be ready", || room.path().join("models-ready").exists()).await;
    let record = process::ProcessRecord::read(&pid_path).unwrap();
    let child: u32 = std::fs::read_to_string(room.path().join("descendant")).unwrap().trim().parse().unwrap();
    assert!(record.is_running());
    assert!(process::start_time(child).is_some());
    call.abort();
    let _ = call.await;
    waiting::task::wait("the account call's process and its descendant to go", || {
        !pid_path.exists() && !record.is_running() && process::start_time(child).is_none()
    })
    .await;
}
