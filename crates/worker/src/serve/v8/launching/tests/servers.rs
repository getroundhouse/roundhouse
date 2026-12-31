//! How an agent discovers and calls the hub's MCP servers.

use std::collections::BTreeSet;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

use protocol::capability::Report;
use protocol::model::{ToolServerHeader, ToolServerName, ToolServerUrl};
use protocol::worker::executions::WorkerEvent;
use protocol::worker::link_settings::LinkSettingsClient;
use protocol::worker::preparation::LaunchInputs;
use protocol::worker::{ProxiedServer, ServerHeader, ServerHeaderValue, ServerSignIn, ToolServersSet};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{TcpListener, TcpStream};

use super::super::super::running::Hub;
use super::super::super::worker_ending::Recorded;
use super::support::{KEEPS_WHAT_ITS_TOLD, inputs, launch, servers, stop, token, told, worker};

/// What Claude says of its servers as a turn starts: that it has the one it was given, and one from its own settings.
const SAYS_ITS_SERVERS: &str = r#"printf '%s\n' '{"type":"system","subtype":"init","session_id":"a","tools":["mcp__linear__lookup"],"mcp_servers":[{"name":"linear","status":"connected"},{"name":"docs","status":"failed"}]}'"#;

fn proxied(id: &str, name: &str, url: &str) -> ProxiedServer {
    ProxiedServer {
        id: id.into(),
        name: name.into(),
        label: ToolServerName::typed("Linear").unwrap(),
        url: ToolServerUrl::typed(url).unwrap(),
        header: None,
        sign_in: None,
        signed_in_by: None,
    }
}

async fn set(hub: &Hub, servers: Vec<ProxiedServer>) {
    LinkSettingsClient::new(hub.client())
        .set_tool_servers(ToolServersSet { servers, roundhouse: None })
        .await
        .unwrap()
        .unwrap();
}

fn names(servers: &Value) -> BTreeSet<&str> {
    servers.as_object().unwrap().keys().map(String::as_str).collect()
}

/// Lists one tool, and returns the head of the request.
async fn one_call(server: TcpListener) -> String {
    let (stream, _) = server.accept().await.unwrap();
    let (mut stream, mut asked) = (BufReader::new(stream), String::new());
    while !asked.ends_with("\r\n\r\n") {
        stream.read_line(&mut asked).await.unwrap();
    }
    let body = r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"lookup","description":"Find an issue.",
        "inputSchema":{"type":"object","properties":{"key":{"type":"string"}},"required":["key"]}}]}}"#;
    let answer = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n", body.len());
    stream.write_all(format!("{answer}{body}").as_bytes()).await.unwrap();
    asked
}

async fn list_tools(url: &str, token: &str) -> String {
    let (at, path) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    let head = format!("POST /{path} HTTP/1.1\r\nHost: {at}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n");
    let mut stream = TcpStream::connect(at).await.unwrap();
    stream.write_all(format!("{head}Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
    let mut answer = String::new();
    waiting::task::for_signal("the tool server's answer", stream.read_to_string(&mut answer)).await.unwrap();
    answer
}

/// What the agent has said of its servers, the latest last.
fn reports(recorded: &Recorded) -> Vec<Report> {
    let events = recorded.0.lock();
    let reports = events.iter().filter_map(|event| {
        let WorkerEvent::Reported { report, .. } = &event.value else { return None };
        Some((**report).clone())
    });
    reports.filter(|said| matches!(said, Report::ToolServers { .. } | Report::ToolServerDetails { .. })).collect()
}

/// What the agent says of its servers comes with which of them is the hub's, and later with the tools each listed.
#[tokio::test]
async fn an_agent_reaches_a_server_with_its_key_which_the_worker_keeps_in_no_file() {
    let (running, hub, _) = worker(&format!("{KEEPS_WHAT_ITS_TOLD}\nprompted() {{ {SAYS_ITS_SERVERS}; }}")).await;
    let (worktree, recorded) = (running.worktree(), Recorded::default());
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let header =
        ServerHeader { name: ToolServerHeader::typed("X-Key").unwrap(), value: ServerHeaderValue::new("made-up-key") };
    let url = format!("http://{}/mcp", server.local_addr().unwrap());
    set(&hub, vec![ProxiedServer { header: Some(header), ..proxied("t-1", "linear", &url) }]).await;
    launch(&hub, inputs(&worktree), 1).await;
    let _watch = recorded.follow(&hub.link, u64::MAX).await;
    waiting::task::wait("the agent to say its servers", || !reports(&recorded).is_empty()).await;
    let given = servers(&worktree).await;

    let listing = list_tools(given["linear"]["url"].as_str().unwrap(), token(&given, "linear"));
    let (answer, asked) = tokio::join!(listing, one_call(server));
    waiting::task::wait("the server's tools to be told", || reports(&recorded).len() > 1).await;

    let [Report::ToolServers { servers: said }, Report::ToolServerDetails { servers: listed }] =
        &reports(&recorded)[..]
    else {
        panic!("a late list must not say that the servers were loaded again: {:?}", reports(&recorded))
    };
    let hubs: Vec<_> = said.iter().map(|server| (server.name.as_str(), server.hubs.clone())).collect();
    assert_eq!(hubs, [("linear", Some("t-1".into())), ("docs", None)]);
    assert!(said[0].catalog[0].description.is_none());
    let [tool] = &*listed[0].catalog else { panic!("{listed:?}") };
    assert_eq!((tool.name.as_str(), tool.description.as_deref()), ("lookup", Some("Find an issue.")));
    assert!(tool.inputs[0].name == "key" && tool.inputs[0].required);
    assert!(listed[1].catalog.is_empty());
    assert!(answer.starts_with("HTTP/1.1 200") && answer.contains(r#""name":"lookup""#), "{answer}");
    let asked = asked.to_ascii_lowercase();
    assert!(asked.contains("x-key: made-up-key\r\n") && !asked.contains("token-s"), "{asked}");
    let files = files_in(running.room.path());
    assert!(files.contains(&told(&worktree, "given").await.0));
    for file in files.iter().filter(|file| file.is_file()) {
        assert!(!String::from_utf8_lossy(&std::fs::read(file).unwrap()).contains("made-up-key"), "{}", file.display());
    }
    stop(running, &hub).await;
}

/// Every file under `dir`, which is all a worker in it writes to.
fn files_in(dir: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap());
    let files = entries.flat_map(|entry| {
        if entry.file_type().unwrap().is_dir() { files_in(&entry.path()) } else { vec![entry.path()] }
    });
    files.collect()
}

#[tokio::test]
async fn an_agent_is_given_the_hubs_servers_signed_in_to_or_not_and_the_browser_and_the_computer_when_told_to() {
    let mut all = Vec::new();
    for (browser, computer) in [(true, false), (false, true), (false, false)] {
        let (running, hub, _) = worker(KEEPS_WHAT_ITS_TOLD).await;
        let worktree = running.worktree();
        let sign_in = Some(ServerSignIn::NeedsSignIn);
        let linear = ProxiedServer { sign_in, ..proxied("t-1", "linear", "https://mcp.example.com/mcp") };
        set(&hub, vec![linear, proxied("t-2", "docs", "https://docs.example.com/mcp")]).await;
        launch(&hub, LaunchInputs { browser, computer, ..inputs(&worktree) }, 1).await;
        all.push(servers(&worktree).await);
        stop(running, &hub).await;
    }

    let [browsers, computers, neither] = &all[..] else { unreachable!() };
    assert_eq!(names(neither), BTreeSet::from(["docs", "linear", "roundhouse"]));
    assert_eq!(names(browsers), &names(neither) | &BTreeSet::from(["browser"]));
    assert_eq!(names(computers), &names(neither) | &BTreeSet::from(["computer"]));
    for (given, name) in [(browsers, "browser"), (computers, "computer")] {
        let roundhouse = given["roundhouse"]["url"].as_str().unwrap();
        assert_eq!(given[name]["url"], roundhouse.replace("/mcp", &format!("/{name}")));
        assert_eq!(token(given, "roundhouse"), "token-s");
    }
    assert_eq!(token(browsers, "browser"), "token-s");
    assert_ne!(token(computers, "computer"), "token-s");
}
