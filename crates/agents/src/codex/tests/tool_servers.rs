use std::collections::BTreeMap;

use protocol::capability::setup::{ServerState, ServerTool, ToolServerState};
use protocol::capability::{Control, Report};
use protocol::event::EventBody;
use protocol::model::Seq;
use protocol::prompt::Prompt;
use protocol::worker::ToolsToken;
use serde_json::{Value, json};

use super::harness::Harness;
use super::script::{item, turn};
use crate::testing::Asking;
use crate::{AgentError, AgentOutput, AgentProcess, HubToolServer, ToolServers};

fn moved(thread: &str, name: &str, status: &str, error: Option<&str>) -> Value {
    json!({"method":"mcpServer/startupStatus/updated",
        "params":{"threadId":thread,"name":name,"status":status,"error":error,"failureReason":null}})
}

fn answers(name: &str, status: &str, tools: &Value) -> Value {
    json!({"on":"mcpServerStatus/list",
        "params":{"threadId":"thread","serverName":name,"detail":"toolsAndAuthOnly"},
        "actions":[{"result":{"data":[{"name":name,"runtimeStatus":status,"tools":tools,"toolsError":null}]}}]})
}

fn turn_saying(id: &str, said: Vec<Value>) -> Vec<Value> {
    let mut actions = vec![
        json!({"result":{"turn":{"id":id}}}),
        turn("thread", id, "inProgress"),
        item("thread", id, json!({"type":"userMessage"}), true),
    ];
    actions.extend(said);
    actions.push(turn("thread", id, "completed"));
    actions
}

async fn reported(h: &mut Harness) -> Vec<ToolServerState> {
    loop {
        if let AgentOutput::Report(Report::ToolServers { servers } | Report::ToolServerDetails { servers }) =
            h.next().await
        {
            return servers;
        }
    }
}

/// Whole each time, and again as each of the agent's turns starts. What a subagent's thread says is left out.
#[tokio::test]
async fn the_agents_servers_are_reported_as_codex_says_them_and_with_what_it_answers() {
    let child = json!({"type":"subAgentActivity","id":"call","kind":"started","agentThreadId":"child",
        "agentPath":"/root/child","model":"gpt-6-luna","reasoningEffort":"low"});
    let said = vec![
        item("thread", "first", child, true),
        moved("thread", "tickets", "starting", None),
        moved("thread", "roundhouse", "ready", None),
        moved("thread", "docs", "ready", None),
        moved("thread", "gone", "failed", Some("sending to https://mcp.example.com/?key=secret")),
        moved("thread", "tickets", "failed", Some("The tickets MCP server is not logged in.")),
        moved("child", "docs", "failed", Some("refused")),
    ];
    let mut h = Harness::new(&json!([
        {"on":"turn/start","at":1,"actions":turn_saying("first", said)},
        {"on":"turn/start","at":2,"actions":turn_saying("second", Vec::new())},
        answers("docs", "connected", &json!({"find":{},"read":{}})),
        answers("gone", "failed", &json!({})),
        answers("roundhouse", "connected", &json!({"propose":{}})),
        answers("tickets", "authenticationRequired", &json!({})),
    ]));
    let agent = h.started().await;

    agent.prompt(Seq::FIRST, &Prompt::new("Look it up")).await.unwrap();

    assert_eq!(reported(&mut h).await, [], "none, as the turn starts");
    assert_eq!(reported(&mut h).await, [is("tickets", ServerState::Starting, None, None)]);
    let whole = [
        is("docs", ServerState::Connected, None, Some(&["find", "read"])),
        is("gone", ServerState::Failed, Some("sending to https://mcp.example.com"), None),
        is("roundhouse", ServerState::Connected, None, Some(&["propose"])),
        is("tickets", ServerState::NeedsSignIn, None, None),
    ];
    while reported(&mut h).await != whole {}

    agent.prompt(Seq::new(2), &Prompt::new("And again")).await.unwrap();

    assert_eq!(reported(&mut h).await, whole, "again, as the next turn starts");
    agent.stop().await;
    let sent = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();
    let mut asked: Vec<String> = sent
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|request| request["method"] == "mcpServerStatus/list")
        .map(|request| request["params"]["serverName"].as_str().unwrap().to_owned())
        .collect();
    asked.sort();
    assert_eq!(asked, ["docs", "gone", "roundhouse", "tickets"], "each once, in its own thread");
}

fn is(name: &str, state: ServerState, error: Option<&str>, names: Option<&[&str]>) -> ToolServerState {
    ToolServerState {
        error: error.map(str::to_owned),
        tools: names.map(|names| u32::try_from(names.len()).unwrap()),
        catalog: names.unwrap_or_default().iter().map(|name| ServerTool::named(name).unwrap()).collect(),
        ..ToolServerState::new(name.into(), state)
    }
}

#[tokio::test]
async fn asking_for_one_server_retries_every_failure_and_keeps_connected_tools() {
    let refused = Some("MCP startup failed: Sign in to it in Settings.");
    let said = vec![
        moved("thread", "docs", "ready", None),
        moved("thread", "gone", "failed", refused),
        moved("thread", "tickets", "failed", refused),
    ];
    let reload = [
        json!({"result":{}}),
        moved("thread", "gone", "starting", None),
        moved("thread", "tickets", "starting", None),
        moved("thread", "gone", "failed", refused),
        moved("thread", "tickets", "ready", None),
        moved("thread", "docs", "ready", None),
        json!({"method":"test/ready","params":{}}),
    ];
    let mut h = Harness::new(&json!([
        {"on":"turn/start","at":1,"actions":turn_saying("first", said)},
        {"on":"config/mcpServer/reload","at":1,"actions":reload},
        {"on":"config/mcpServer/reload","at":2,"actions":[
            {"error":{"code":-32603,"message":"config.toml doesn't parse"}},
            {"method":"test/ready","params":{}},
        ]},
        answers("docs", "connected", &json!({"find":{},"read":{}})),
        answers("gone", "failed", &json!({})),
        answers("tickets", "failed", &json!({})),
    ]));
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("Look it up")).await.unwrap();
    let failed = |name| is(name, ServerState::Failed, Some("Sign in to it in Settings."), None);
    let (docs, gone) = (is("docs", ServerState::Connected, None, Some(&["find", "read"])), failed("gone"));
    let before = [docs.clone(), gone.clone(), failed("tickets")];
    while reported(&mut h).await != before {}

    agent.control(&Control::Reconnect { server: "tickets".into() }).await.unwrap();

    let (reports, lines) = until_ready(&mut h, &before).await;
    let starting = |name| is(name, ServerState::Starting, None, None);
    let connected = is("tickets", ServerState::Connected, None, None);
    let both = vec![docs.clone(), starting("gone"), starting("tickets")];
    let tickets = |state| vec![docs.clone(), gone.clone(), state];
    assert_eq!(reports, [both, tickets(starting("tickets")), tickets(connected.clone())]);
    assert!(lines.is_empty(), "progress stays out of the conversation: {lines:?}");

    assert!(agent.control(&Control::Reconnect { server: "gone".into() }).await.is_err());
    let (mut reports, lines) = until_ready(&mut h, &before).await;
    assert!(lines.is_empty(), "a refusal is only answered: {lines:?}");
    if reports.len() == 1 {
        reports.push(reported(&mut h).await);
    }
    let of = |gone: &ToolServerState| vec![docs.clone(), gone.clone(), connected.clone()];
    assert_eq!(reports, [of(&starting("gone")), of(&gone)], "it's as it was");
    assert!(agent.control(&Control::Reload { server: "docs".into() }).await.is_err(), "it claims no such thing");
    let sent = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();
    let mut sent = sent.lines().map(|line| serde_json::from_str::<Value>(line).unwrap());
    let reload = sent.find(|request| request["method"] == "config/mcpServer/reload").unwrap();
    assert_eq!(reload.get("params"), Some(&Value::Null), "spelled out, as it was when it was taken");
    agent.stop().await;
}

async fn until_ready(h: &mut Harness, before: &[ToolServerState]) -> (Vec<Vec<ToolServerState>>, Vec<EventBody>) {
    let (mut reports, mut lines) = (Vec::new(), Vec::new());
    loop {
        let next = h.next().await;
        if let AgentOutput::Report(Report::ToolServers { servers }) = next {
            reports.extend((servers != before).then_some(servers));
        } else if let AgentOutput::Event { body, .. } = next {
            let of_the_stand_in = if let EventBody::AgentOther { kind, .. } = &body { kind.as_str() } else { "" };
            if of_the_stand_in == "test/ready" {
                return (reports, lines);
            }
            if of_the_stand_in != "test/request" {
                lines.push(body);
            }
        }
    }
}

fn hub(id: &str, name: &str) -> HubToolServer {
    HubToolServer { id: id.into(), name: name.into(), url: format!("http://127.0.0.1:1/{id}") }
}

fn launched_with(hubs: Vec<HubToolServer>) -> ToolServers {
    let (tools_url, token) = ("http://127.0.0.1:1/mcp".into(), ToolsToken::new("the-token"));
    ToolServers { tools_url, browser_url: None, computer: None, hubs, token, config: "mcp.json".into() }
}

fn sent(h: &Harness) -> Vec<Value> {
    let sent = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();
    sent.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

fn resuming_with_new_tools() -> Value {
    let said = vec![moved("thread", "roundhouse", "ready", None), moved("thread", "Linear", "ready", None)];
    let opened_again = [
        json!({"result":{"thread":{"id":"thread"}}}),
        moved("thread", "roundhouse", "starting", None),
        moved("thread", "Sentry", "starting", None),
        moved("thread", "roundhouse", "ready", None),
        moved("thread", "Sentry", "ready", None),
    ];
    // The two initial status requests can arrive in either order.
    let original = |at: u32| {
        let mut rule = answers("roundhouse", "connected", &json!({"propose":{}}));
        rule["at"] = json!(at);
        rule
    };
    json!([
        {"on":"turn/start","at":1,"actions":turn_saying("first", said)},
        {"on":"thread/backgroundTerminals/list","actions":[{"result":{"data":[],"nextCursor":null}}]},
        {"on":"thread/unsubscribe","actions":[{"result":{"status":"unsubscribed"}}]},
        {"on":"thread/resume","actions":opened_again},
        original(1),
        original(2),
        answers("roundhouse", "connected", &json!({"review":{}})),
        answers("Linear", "connected", &json!({"find":{},"read":{}})),
        answers("Sentry", "connected", &json!({"issues":{},"events":{}})),
    ])
}

/// Codex reconnects every server on resume but says nothing about the ones it no longer has.
#[tokio::test]
async fn a_set_resumes_the_idle_thread_with_the_hubs_servers_and_one_left_out_is_no_longer_reported() {
    let mut h = Harness::with_tools(&resuming_with_new_tools(), Some(launched_with(vec![hub("t-1", "Linear")])));
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("Look it up")).await.unwrap();
    let roundhouse = is("roundhouse", ServerState::Connected, None, Some(&["propose"]));
    let launched = [is("Linear", ServerState::Connected, None, Some(&["find", "read"])), roundhouse.clone()];
    while reported(&mut h).await != launched {}

    agent.set_tool_servers(vec![hub("t-2", "Sentry")]).await.unwrap();

    let starting = is("roundhouse", ServerState::Starting, None, None);
    assert_eq!(reported(&mut h).await, std::slice::from_ref(&starting), "the old thread's tools are gone");
    assert_eq!(reported(&mut h).await, [is("Sentry", ServerState::Starting, None, None), starting]);
    let resumed = [
        is("Sentry", ServerState::Connected, None, Some(&["events", "issues"])),
        is("roundhouse", ServerState::Connected, None, Some(&["review"])),
    ];
    loop {
        let report = reported(&mut h).await;
        assert!(!report.contains(&roundhouse), "an old status answer came through");
        if report == resumed {
            break;
        }
    }
    agent.stop().await;
    let sent = sent(&h);
    let asked: Vec<&str> = sent.iter().filter_map(|request| request["method"].as_str()).collect();
    let resuming = ["thread/backgroundTerminals/list", "thread/unsubscribe", "thread/resume"];
    let in_order: Vec<&str> = asked.iter().copied().filter(|method| resuming.contains(method)).collect();
    assert_eq!(in_order, resuming);
    let resume = &sent.iter().find(|request| request["method"] == "thread/resume").unwrap()["params"];
    assert_eq!((&resume["threadId"], &resume["excludeTurns"]), (&json!("thread"), &json!(true)));
    let config = resume["config"].as_object().unwrap();
    assert_eq!(config["features.mcp_tool_list_changed"], true);
    let servers = config.iter().filter(|(key, _)| key.starts_with("mcp_servers."));
    let server = |url: &str| json!({"url":url,"http_headers":{"Authorization":"Bearer the-token"}});
    let given = [
        ("mcp_servers.Sentry", server("http://127.0.0.1:1/t-2")),
        ("mcp_servers.roundhouse", server("http://127.0.0.1:1/mcp")),
    ];
    let servers: BTreeMap<&str, Value> = servers.map(|(key, server)| (key.as_str(), server.clone())).collect();
    assert_eq!(servers, BTreeMap::from(given));
}

/// Mid-turn Codex ignores the resume, and with a command in the background the resume would kill it, so neither asks
/// for it.
#[tokio::test]
async fn a_set_waits_for_the_turn_to_end_and_for_nothing_to_run_in_the_background() {
    let a_command = json!({"result":{"data":[{"processId":"1001"}],"nextCursor":null}});
    let second = [
        json!({"result":{"turn":{"id":"second"}}}),
        turn("thread", "second", "inProgress"),
        item("thread", "second", json!({"type":"userMessage"}), true),
    ];
    let rules = json!([
        {"on":"turn/start","at":1,"actions":turn_saying("first", Vec::new())},
        {"on":"turn/start","at":2,"actions":second},
        {"on":"thread/backgroundTerminals/list","actions":[a_command]},
    ]);
    let mut h = Harness::with_tools(&rules, Some(launched_with(vec![hub("t-1", "Linear")])));
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("Start the server")).await.unwrap();
    while !matches!(h.next().await, AgentOutput::Event { body: EventBody::TurnEnded { .. }, .. }) {}

    let in_the_background = agent.set_tool_servers(Vec::new()).await;
    agent.prompt(Seq::new(2), &Prompt::new("And look it up")).await.unwrap();
    let mid_turn = agent.set_tool_servers(Vec::new()).await;

    assert!(matches!(in_the_background, Err(AgentError::AfterTheTurn)), "{in_the_background:?}");
    assert!(matches!(mid_turn, Err(AgentError::AfterTheTurn)), "{mid_turn:?}");
    agent.stop().await;
    let sent = sent(&h);
    let asked: Vec<&str> = sent.iter().filter_map(|request| request["method"].as_str()).collect();
    let listed = asked.iter().filter(|method| **method == "thread/backgroundTerminals/list").count();
    assert_eq!(listed, 1, "only once the turn had ended");
    assert!(!asked.iter().any(|method| ["thread/unsubscribe", "thread/resume"].contains(method)), "{asked:?}");
}
