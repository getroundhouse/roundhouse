#![cfg(test)]
use protocol::worker::ToolsToken;
use serde_json::json;

use super::harness::Harness;
use crate::{AgentOptions, AgentOutput, AgentProcess, HubToolServer, ToolServers};

#[tokio::test]
async fn abandoning_initialization_kills_the_process_group_and_removes_its_record() {
    let mut h = Harness::new(&json!([{"on":"initialize","actions":[
        "descendant",{"method":"test/ready","params":{}}
    ]}]));
    loop {
        if let AgentOutput::Event { body: protocol::event::EventBody::AgentOther { kind, .. }, .. } = h.next().await
            && kind == "test/ready"
        {
            break;
        }
    }
    let pid_path = h.room.path().join("pid");
    let pid = process::ProcessRecord::read(&pid_path).unwrap();
    let child: u32 = std::fs::read_to_string(h.room.path().join("descendant")).unwrap().trim().parse().unwrap();
    assert!(pid.is_running());
    assert!(process::start_time(child).is_some());
    h.launch.abort();
    let _ = (&mut h.launch).await;
    loop {
        if matches!(h.next().await, AgentOutput::Exited { .. }) {
            break;
        }
    }
    assert!(!pid.is_running());
    // Killed with its group, the descendant still has its PID until something reaps it, so wait for it to go.
    waiting::task::until(std::time::Duration::from_secs(5), "the descendant outlived its process group", || {
        !process::testing::is_running(child)
    })
    .await;
    assert!(!pid_path.exists());
}

#[tokio::test]
async fn a_thread_is_started_with_each_tool_server_under_its_name_and_the_environment_its_commands_require() {
    let servers = ToolServers {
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
        token: ToolsToken::new("token-s"),
        config: "/no/file".into(),
    };
    let variables =
        [("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", "push.autoSetupRemote"), ("GIT_CONFIG_VALUE_0", "true")];
    let required_environment = variables.map(|(name, value)| (name.to_string(), value.to_string())).to_vec();
    let options = AgentOptions { tools: Some(servers), required_environment, ..AgentOptions::default() };
    let mut h = Harness::with_options(&json!([]), options);

    let agent = h.started().await;
    let claims = agent.capabilities().account;
    assert!(claims.credential_requests.is_none());
    assert!(claims.credential_delivery.is_none());
    let started = h.request("thread/start").await;

    let headers = json!({ "Authorization": "Bearer token-s" });
    let config = &started["params"]["config"];
    let tools = json!({ "url": "http://127.0.0.1:50123/mcp", "http_headers": headers });
    assert_eq!(config["mcp_servers.roundhouse"], tools);
    let browser = json!({ "url": "http://127.0.0.1:50123/browser", "http_headers": headers });
    assert_eq!(config["mcp_servers.browser"], browser);
    let computer =
        json!({ "url": "http://127.0.0.1:50123/computer", "http_headers": {"Authorization":"Bearer launch"} });
    assert_eq!(config["mcp_servers.computer"], computer);
    let linear = json!({ "url": "http://127.0.0.1:50123/tool-servers/t-1", "http_headers": headers });
    assert_eq!(config["mcp_servers.linear"], linear);
    for (name, value) in variables {
        assert_eq!(config[format!("shell_environment_policy.set.{name}")], value, "{name}");
    }
    agent.stop().await;
}

#[tokio::test]
async fn cancelling_an_account_call_stops_its_native_process() {
    use crate::BinaryLookup;
    let mut h = Harness::new(&json!([{"on":"account/read","actions":["account-ready"]}]));
    h.started().await.stop().await;
    let room = h.room.path().to_owned();
    let pid_path = room.join("account-pid");
    let options = AgentOptions {
        binary: BinaryLookup { explicit: Some(super::harness::program()), ..Default::default() },
        pid_file: Some(pid_path.clone()),
        ..Default::default()
    };
    let call_room = room.clone();
    let call = tokio::spawn(async move { crate::codex::account(&options, &call_room).await });
    let ready = room.join("account-ready");
    waiting::task::until(std::time::Duration::from_secs(10), "the account call never started Codex", || ready.exists())
        .await;
    let record = process::ProcessRecord::read(&pid_path).unwrap();
    assert!(record.is_running());
    call.abort();
    let _ = call.await;
    let failure = "cancelling the call never took its process's record away";
    waiting::task::until(std::time::Duration::from_secs(10), failure, || !pid_path.exists()).await;
    assert!(!record.is_running());
}

#[tokio::test]
async fn a_plan_login_pins_the_provider_without_putting_a_credential_in_the_launch_or_thread_arguments() {
    use protocol::model::{AgentLogin, LoginToken};

    let provider = "roundhouse_chatgpt";
    let login = Some(AgentLogin { token: LoginToken::new("synthetic-access") });
    let rules =
        json!([{"on":"thread/start","actions":[{"result":{"thread":{"id":"thread"},"modelProvider":provider}}]}]);
    let (renewal, _requests) = tokio::sync::mpsc::channel(1);
    let mut h =
        Harness::with_options(&rules, AgentOptions { login, renewal: Some(renewal), ..AgentOptions::default() });
    let agent = h.started().await;
    let started = h.request("thread/start").await;
    assert_eq!(started["params"]["modelProvider"], provider);
    let calls = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();
    assert!(calls.contains("codex-credential"));
    let claims = agent.capabilities().account;
    let interval = claims.credential_requests.unwrap().refresh_interval_ms.unwrap();
    assert_eq!(interval, 300_000);
    assert!(claims.credential_delivery.is_some());
    assert_eq!(claims, crate::codex::description().capabilities.account);
    assert!(calls.contains(&format!("refresh_interval_ms={interval}")));
    assert!(!calls.contains("synthetic-access"));
    let mut wrong = started["params"].clone();
    wrong["modelProvider"] = json!("openai");
    let opened = agent.shared.opened.lock().clone().unwrap();
    assert!(crate::codex::launch::check_provider(&opened, &wrong).is_err());
    agent.stop().await;
}

#[tokio::test]
async fn recovering_history_injects_only_into_a_new_thread_after_a_missing_rollout() {
    use protocol::capability::conversation::{HistoryItem, Start};
    use protocol::event::EventBody;

    for (method, message) in [("thread/goal/get", "thread not found"), ("thread/resume", "no rollout found")] {
        let failure = json!({"error":{"code":-32600, "message":message}});
        let goal = if method == "thread/goal/get" { failure.clone() } else { json!({"result":{"goal":null}}) };
        let script = json!([
            {"on":"thread/goal/get","actions":[goal]},
            {"on":"thread/resume","actions":[failure]},
            {"on":"thread/start","actions":[{"result":{"thread":{"id":"replacement"}}}]},
            {"on":"thread/inject_items","actions":[{"result":{}}]}
        ]);
        let history = crate::HistoryRequest::new(async {
            let items = vec![HistoryItem::User { text: "plan".into() }];
            Ok(protocol::worker::RecentHistory { items })
        });
        let options = AgentOptions { history: Some(history), ..Default::default() };
        let mut h = Harness::starting(&script, options, Start::Resume { conversation: "missing".into() });
        let agent = h.started().await;
        h.request(method).await;
        let notice = loop {
            if let AgentOutput::Event { body: EventBody::Notice { message, .. }, .. } = h.next().await {
                break message;
            }
        };
        assert!(notice.contains("with recent chat history"));
        let injection = h.request("thread/inject_items").await;
        assert_eq!(injection["params"]["threadId"], "replacement");
        assert_eq!(injection["params"]["items"][0]["content"][0]["text"], "plan");
        loop {
            if let AgentOutput::Event { body: EventBody::AgentInit { recovered, .. }, .. } = h.next().await {
                assert!(recovered);
                break;
            }
        }
        agent.stop().await;
    }
}

#[tokio::test]
async fn a_successful_resume_never_requests_or_injects_history() {
    use protocol::capability::conversation::Start;
    let script = json!([
        {"on":"thread/goal/get","actions":[{"result":{"goal":null}}]},
        {"on":"thread/resume","actions":[{"result":{"thread":{"id":"native"}}}]}
    ]);
    let history = crate::HistoryRequest::new(async { panic!("the conversation was found") });
    let options = AgentOptions { history: Some(history), ..Default::default() };
    let mut h = Harness::starting(&script, options, Start::Resume { conversation: "native".into() });
    let agent = h.started().await;
    let requests = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();
    let sent = requests.lines().map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap());
    let methods: Vec<_> = sent.filter_map(|request| request["method"].as_str().map(str::to_owned)).collect();
    let threads: Vec<_> = methods.iter().filter(|name| name.starts_with("thread/")).map(String::as_str).collect();
    assert_eq!(threads, ["thread/goal/get", "thread/resume"]);
    agent.stop().await;
}

#[tokio::test]
async fn only_machine_logins_can_use_subagents_and_they_need_to_opt_in_to_codex_apps() {
    use protocol::capability::conversation::Start;
    use protocol::model::{AgentLogin, LoginToken};

    let cases = [
        ("off by default", false, false, true),
        ("opted in on ambient login", true, false, false),
        ("opted in under a plan login", true, true, true),
        ("plan login with apps off", false, true, true),
    ];

    for (label, codex_apps, with_login, apps_off) in cases {
        let provider = if with_login { "roundhouse_chatgpt" } else { "openai" };
        for (method, start) in [
            ("thread/start", Start::New { conversation: None }),
            ("thread/resume", Start::Resume { conversation: "thread".into() }),
        ] {
            let rules = json!([
                {"on":"thread/goal/get","actions":[{"result":{"goal":null}}]},
                {"on":method,"actions":[{"result":{"thread":{"id":"thread"},"modelProvider":provider}}]}
            ]);
            let options = AgentOptions {
                login: with_login.then(|| AgentLogin { token: LoginToken::new("synthetic-access") }),
                instructions: Some(crate::Instructions { text: "Workspace rules".into(), file: "rules.txt".into() }),
                ..Default::default()
            };
            let mut h = Harness::with_spec(&rules, options, |spec| {
                spec.codex_apps = codex_apps;
                spec.start = start;
            });
            let agent = h.started().await;
            let request = h.request(method).await;
            let calls = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();

            assert_eq!(calls.contains("features.apps=false"), apps_off, "{label}: launch args");
            let config = &request["params"]["config"];
            assert_eq!(config.get("features.apps"), apps_off.then_some(&json!(false)), "{label}: {method}");
            for key in ["agents.enabled", "features.multi_agent_v2"] {
                assert_eq!(config.get(key), with_login.then_some(&json!(false)), "{label}: {method} {key}");
            }
            assert_eq!(agent.capabilities().background.subagents.is_none(), with_login);
            let instructions = request["params"]["developerInstructions"].as_str().unwrap();
            assert!(instructions.starts_with("Workspace rules"));
            assert_eq!(instructions.contains("another Codex chat"), with_login);
            agent.stop().await;
        }
    }
}
