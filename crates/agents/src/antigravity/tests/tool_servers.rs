#![cfg(test)]
use protocol::capability::Control;
use protocol::capability::conversation::Start;
use protocol::event::EventBody;
use protocol::model::Seq;
use protocol::prompt::Prompt;
use protocol::worker::ToolsToken;
use serde_json::{Value, json};

use super::harness::Harness;
use crate::testing::Asking;
use crate::{AgentError, AgentOutput, AgentProcess, HubToolServer, ToolServers};

#[tokio::test]
async fn a_server_is_never_asked_to_be_connected_to_again() {
    let mut h = Harness::on_model(&json!([]), "gemini-4-carbon");
    let agent = h.started().await;

    let setup = agent.capabilities().setup;
    assert_eq!((setup.tool_server_reconnect, setup.tool_server_reload), (None, None));
    for control in [Control::Reconnect { server: "docs".into() }, Control::Reload { server: "docs".into() }] {
        let refused = agent.control(&control).await;
        assert!(matches!(refused, Err(AgentError::UnknownRequest(_))), "{refused:?}");
    }

    agent.stop().await;
}

fn hub(id: &str, name: &str) -> HubToolServer {
    HubToolServer { id: id.into(), name: name.into(), url: format!("http://127.0.0.1:1/{id}") }
}

/// Between turns the session is resumed with the servers in the same process. Mid-turn a resume would end the turn, so
/// none is sent.
#[tokio::test]
async fn a_set_resumes_the_session_between_turns_and_waits_for_a_turn_to_end() {
    let rules = json!([
        {"on": "session/prompt", "at": 1, "actions": [{"result": {"stopReason": "end_turn"}}]},
        {"on": "session/prompt", "at": 2, "actions": []},
    ]);
    let (tools_url, token) = ("http://127.0.0.1:1/mcp".into(), ToolsToken::new("the-token"));
    let tools = ToolServers {
        tools_url,
        browser_url: None,
        computer_url: None,
        hubs: vec![hub("t-1", "Linear")],
        token,
        config: "mcp.json".into(),
    };
    let full_access = super::super::claims::full_access();
    let mut h = Harness::with_tools(&rules, full_access, Start::New { conversation: None }, Some(tools));
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("Look it up")).await.unwrap();
    while !matches!(h.next().await, AgentOutput::Event { body: EventBody::TurnEnded { .. }, .. }) {}

    agent.set_tool_servers(vec![hub("t-2", "Sentry")]).await.unwrap();
    agent.prompt(Seq::new(2), &Prompt::new("And again")).await.unwrap();
    h.request("session/prompt").await;
    let mid_turn = agent.set_tool_servers(Vec::new()).await;

    assert!(matches!(mid_turn, Err(AgentError::AfterTheTurn)), "{mid_turn:?}");
    agent.stop().await;
    let sent = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();
    let sent: Vec<Value> = sent.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    let resumes: Vec<&Value> = sent.iter().filter(|request| request["method"] == "session/resume").collect();
    let names = |resume: &Value| -> Vec<String> {
        let servers = resume["params"]["mcpServers"].as_array().unwrap().iter();
        servers.map(|server| server["name"].as_str().unwrap().to_owned()).collect()
    };
    let given: Vec<Vec<String>> = resumes.iter().map(|resume| names(resume)).collect();
    assert_eq!(given, [["roundhouse", "Linear"], ["roundhouse", "Sentry"]], "at launch, then only the set's servers");
    let sentry = &resumes[1]["params"]["mcpServers"][1];
    assert_eq!(sentry["url"], "http://127.0.0.1:1/t-2");
    assert_eq!(sentry["headers"], json!([{"name": "Authorization", "value": "Bearer the-token"}]));
    let methods: Vec<&str> = sent.iter().filter_map(|request| request["method"].as_str()).collect();
    let after_the_set = methods.iter().rposition(|method| *method == "session/resume").unwrap();
    assert_eq!(methods.iter().rposition(|method| *method == "session/prompt"), Some(after_the_set + 1));
}
