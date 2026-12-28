#![cfg(test)]

use agents::claude::spawn_at;
use agents::{AgentOptions, AgentOutput, HubToolServer, ToolServers};
use protocol::capability::setup::{ListsTools, ServerState, ServerTool, ToolServerState};
use protocol::capability::{Control, Report};
use protocol::event::EventBody;
use protocol::worker::ToolsToken;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::process::{script, spec, until_exit};

/// It says nothing the log keeps, so it's beside the event `init` is, and after it.
#[tokio::test]
async fn the_servers_init_lists_are_a_report_after_its_event() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, mut rx) = mpsc::channel(16);
    let line = r#"{"type":"system","subtype":"init","session_id":"s","tools":["mcp__docs__find"],"mcp_servers":[{"name":"docs","status":"connected"}]}"#;
    let body = format!("printf '%s\\n' '{line}'");
    spawn_at(script(dir.path(), &body), spec(dir.path()), tx, AgentOptions::default()).await.unwrap();

    let seen = until_exit(&mut rx).await;

    let opened = |item: &AgentOutput| matches!(item, AgentOutput::Event { body: EventBody::AgentInit { .. }, .. });
    let foreground = |item: &&AgentOutput| matches!(item, AgentOutput::Execution(_));
    let after: Vec<_> = seen.iter().filter(|item| !foreground(item)).skip_while(|item| !opened(item)).collect();
    let [_, AgentOutput::Report(Report::ToolServers { servers }), ..] = after[..] else { panic!("{seen:?}") };
    assert_eq!(servers.iter().map(|one| (one.name.as_str(), one.tools)).collect::<Vec<_>>(), [("docs", Some(1))]);
}

/// The adapter doesn't wait for the answer, since the CLI can take a while to give it. What each answer makes of either
/// server is `ToolServers`' own tests'.
#[tokio::test]
async fn connecting_to_a_server_again_is_asked_of_the_cli_and_what_it_answers_is_reported() {
    let works = (r#""subtype":"success","request_id":"%s""#, ServerState::Connected);
    let fails = (r#""subtype":"error","request_id":"%s","error":"Sign in to it in Settings.""#, ServerState::Failed);
    let reconnect = Control::Reconnect { server: "linear".into() };
    let reload = Control::Reload { server: "docs".into() };

    for (asks, (answer, came_to)) in [(reconnect, works), (reload, fails)] {
        let dir = tempfile::tempdir().unwrap();
        let (tx, mut rx) = mpsc::channel(16);
        let init = r#"{"type":"system","subtype":"init","session_id":"s","tools":["mcp__docs__find"],"mcp_servers":[{"name":"docs","status":"connected"},{"name":"linear","status":"failed"}]}"#;
        let body = format!(
            r#"printf '%s\n' '{init}'
while read -r line; do case "$line" in *mcp_reconnect*) break;; esac; done
printf '%s' "$line" > asked
id=$(printf '%s' "$line" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
printf '{{"type":"control_response","response":{{{answer}}}}}\n' "$id""#
        );
        let agent = spawn_at(script(dir.path(), &body), spec(dir.path()), tx, AgentOptions::default()).await.unwrap();

        let init = servers_said(&mut rx).await;
        agent.control(&asks).await.unwrap();

        let seen = until_exit(&mut rx).await;
        let asked: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.path().join("asked")).unwrap()).unwrap();
        let (Control::Reconnect { server } | Control::Reload { server }) = &asks else { panic!("{asks:?}") };
        let expected = serde_json::json!({"subtype": "mcp_reconnect", "serverName": server});
        assert_eq!((&asked["type"], &asked["request"]), (&"control_request".into(), &expected));
        let docs = ToolServerState {
            tools: Some(1),
            catalog: [ServerTool::named("find").unwrap()].into(),
            ..ToolServerState::new("docs".into(), ServerState::Connected)
        };
        let listed = vec![docs, ToolServerState::new("linear".into(), ServerState::Failed)];
        // The one asked for has no tools known from then on, and the other is as it was.
        let with_it = |state| {
            let one = |one: &ToolServerState| {
                if one.name != *server {
                    return one.clone();
                }
                let lists_tools = (state == ServerState::Connected).then_some(ListsTools::NextTurn);
                ToolServerState { lists_tools, ..ToolServerState::new(server.clone(), state) }
            };
            listed.iter().map(one).collect::<Vec<_>>()
        };
        let mut reported = vec![init];
        reported.extend(seen.into_iter().filter_map(servers_of));
        assert_eq!(reported, [listed.clone(), with_it(ServerState::Starting), with_it(came_to)], "{asks:?} {answer}");
    }
}

fn servers_of(said: AgentOutput) -> Option<Vec<ToolServerState>> {
    if let AgentOutput::Report(Report::ToolServers { servers }) = said { Some(servers) } else { None }
}

async fn servers_said(output: &mut mpsc::Receiver<AgentOutput>) -> Vec<ToolServerState> {
    let said = async {
        loop {
            if let Some(servers) = servers_of(output.recv().await.expect("output")) {
                return servers;
            }
        }
    };
    waiting::task::for_signal("tool servers report", said).await
}

/// A CLI that lists Linear, writes each set it's given to `asked`, and answers two, as the CLI does once it has tried
/// what each adds.
fn answering_two_sets(first: &str, second: &str) -> String {
    let init = r#"{"type":"system","subtype":"init","session_id":"s","tools":["mcp__Linear__find"],"mcp_servers":[{"name":"Linear","status":"connected"}]}"#;
    let answer = |id: &str, response: &str| {
        format!(
            r#"printf '{{"type":"control_response","response":{{"subtype":"success","request_id":"%s","response":{response}}}}}\n' "${id}""#
        )
    };
    format!(
        r#"printf '%s\n' '{init}'
asked=0
while read -r line; do
  case "$line" in *mcp_set_servers*)
    asked=$((asked + 1)); printf '%s\n' "$line" >> asked
    id=$(printf '%s' "$line" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
    if [ "$asked" = 2 ]; then break; fi
    first=$id;;
  esac
done
{first}
{second}"#,
        first = answer("first", first),
        second = answer("id", second),
    )
}

/// A set replaces only the servers earlier sets named. So a server the CLI was launched with is named once, and the
/// next set leaves it out to remove it. What the CLI answers says how each it added came out.
#[tokio::test]
async fn the_hubs_servers_are_given_as_a_set_and_one_it_was_launched_with_goes_with_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, mut rx) = mpsc::channel(16);
    let body = answering_two_sets(
        r#"{"added":["Sentry","Linear"],"removed":[],"errors":{}}"#,
        r#"{"added":[],"removed":["Linear"],"errors":{}}"#,
    );
    let hub = |id: &str, name: &str| HubToolServer {
        id: id.into(),
        name: name.into(),
        url: format!("http://127.0.0.1:1/{id}"),
    };
    let tools = ToolServers {
        tools_url: "http://127.0.0.1:1/tools".into(),
        browser_url: None,
        computer: None,
        hubs: vec![hub("t-1", "Linear")],
        token: ToolsToken::new("the-token"),
        config: dir.path().join("mcp.json"),
    };
    let options = AgentOptions { tools: Some(tools), ..AgentOptions::default() };
    let agent = spawn_at(script(dir.path(), &body), spec(dir.path()), tx, options).await.unwrap();

    servers_said(&mut rx).await;
    agent.set_tool_servers(vec![hub("t-2", "Sentry")]).await.unwrap();
    let seen = until_exit(&mut rx).await;

    let asked = std::fs::read_to_string(dir.path().join("asked")).unwrap();
    let asked: Vec<Value> = asked.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    let server = |id: &str| json!({"type": "http", "url": format!("http://127.0.0.1:1/{id}"), "headers": {"Authorization": "Bearer the-token"}});
    let sets: Vec<&Value> = asked.iter().map(|asked| &asked["request"]["servers"]).collect();
    assert_eq!(sets, [&json!({"Sentry": server("t-2"), "Linear": server("t-1")}), &json!({"Sentry": server("t-2")})]);
    let states = |servers: Vec<ToolServerState>| -> Vec<(String, ServerState)> {
        servers.into_iter().map(|server| (server.name.to_string(), server.state)).collect()
    };
    let reported: Vec<_> = seen.into_iter().filter_map(servers_of).map(states).collect();
    let sentry = |state| vec![("Sentry".to_owned(), state)];
    let came_out = [sentry(ServerState::Starting), sentry(ServerState::Connected), sentry(ServerState::Connected)];
    assert_eq!(reported, came_out);
}
