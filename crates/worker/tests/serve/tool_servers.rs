use std::collections::BTreeSet;
use std::net::Ipv4Addr;
use std::time::Duration;

use protocol::capability::Report;
use protocol::model::{ToolServerHeader, ToolServerName, ToolServerUrl};
use protocol::worker::{
    AgentSpec, ProxiedServer, ServeTools, ServerHeader, ServerHeaderValue, ServerSignIn, ToolServersSet, ToolsToken,
    WorkerFrame, WorkerOutcome, WorkerRequest, WorkerResponse,
};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

use super::{
    KEEPS_ITS_MCP_CONFIG, Worker, agent_start, cli, config, given, hello, next_frame, reply, send, start_worker,
};

async fn one_call(server: TcpListener) -> String {
    let (stream, _) = server.accept().await.unwrap();
    let mut stream = BufReader::new(stream);
    let mut asked = String::new();
    while !asked.ends_with("\r\n\r\n") {
        stream.read_line(&mut asked).await.unwrap();
    }
    let body = r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"lookup","description":"Find an issue.",
        "inputSchema":{"type":"object","properties":{"key":{"type":"string"}},"required":["key"]}}]}}"#;
    let answer = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n", body.len());
    stream.write_all(format!("{answer}{body}").as_bytes()).await.unwrap();
    asked
}

/// What the agent's CLI says of its servers as its first turn starts: that it has the one it was given, and one from
/// its own settings.
const SAYS_ITS_SERVERS: &str = r#"printf '%s\n' '{"type":"system","subtype":"init","session_id":"a","tools":["mcp__linear__lookup"],"mcp_servers":[{"name":"linear","status":"connected"},{"name":"docs","status":"failed"}]}'"#;

/// The set holds for an agent whose start was sent right behind it, and the worker keeps what it was set in no file.
/// What the agent says of its servers comes with which of them is the hub's.
#[tokio::test]
async fn an_agent_is_launched_with_the_servers_set_before_it_and_reaches_one_with_its_key() {
    let dir = tempfile::tempdir().unwrap();
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let set = ProxiedServer {
        header: Some(ServerHeader {
            name: ToolServerHeader::typed("X-Key").unwrap(),
            value: ServerHeaderValue::new("made-up-key"),
        }),
        ..proxied("t-1", "linear", &format!("http://{}/mcp", server.local_addr().unwrap()))
    };
    let (worktree, Worker { read: hub_read, write: mut hub_write, running }) = reporting_worker(dir.path());
    let mut frames = BufReader::new(hub_read).lines();
    send(&mut hub_write, [hello(), WorkerRequest::ServeTools(ServeTools { port: None })]).await;
    reply(&mut frames, 1).await;
    let calls = [
        WorkerRequest::ToolServersSet(ToolServersSet { servers: vec![set] }),
        WorkerRequest::AgentStart(agent_start("s", &worktree, Some(ToolsToken::new("token-s")))),
    ];
    send(&mut hub_write, calls).await;
    let applied = reply(&mut frames, 0).await;
    let Report::ToolServers { servers: said } = servers_said(&mut frames).await else {
        panic!("expected the agent's server list")
    };
    let (config_file, contents) = given(&worktree).await;
    let told: Value = serde_json::from_str(&contents).unwrap();
    let url = told["mcpServers"]["linear"]["url"].as_str().unwrap().strip_prefix("http://").unwrap().to_string();
    let authorization = told["mcpServers"]["linear"]["headers"]["Authorization"].as_str().unwrap();
    let (at, path) = url.split_once('/').unwrap();

    let asked = tokio::spawn(one_call(server));
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    let mut stream = TcpStream::connect(at).await.unwrap();
    let call =
        format!("POST /{path} HTTP/1.1\r\nHost: {at}\r\nAuthorization: {authorization}\r\nConnection: close\r\n");
    stream.write_all(format!("{call}Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
    let mut answer = String::new();
    timeout(Duration::from_secs(10), stream.read_to_string(&mut answer)).await.expect("an answer").unwrap();

    assert_eq!(applied, WorkerOutcome::Response(WorkerResponse::Ok));
    let hubs: Vec<_> = said.iter().map(|server| (server.name.as_str(), server.hubs.clone())).collect();
    assert_eq!(hubs, [("linear", Some("t-1".into())), ("docs", None)]);
    assert!(answer.starts_with("HTTP/1.1 200") && answer.contains(r#""name":"lookup""#), "{answer}");
    assert!(said[0].catalog[0].description.is_none());
    let Report::ToolServerDetails { servers: listed } = servers_said(&mut frames).await else {
        panic!("a late tools/list response must not complete a reload")
    };
    let [tool] = &*listed[0].catalog else { panic!("{listed:?}") };
    assert_eq!(listed[0].tools, Some(1));
    assert_eq!(tool.name, "lookup");
    assert_eq!(tool.description.as_deref(), Some("Find an issue."));
    assert_eq!(tool.inputs[0].name, "key");
    assert!(tool.inputs[0].required);
    assert!(listed[1].catalog.is_empty());
    let asked = asked.await.unwrap().to_ascii_lowercase();
    assert!(asked.contains("x-key: made-up-key\r\n") && !asked.contains("token-s"), "{asked}");
    assert_key_not_saved(dir.path(), &config_file);
    hub_write.shutdown().await.unwrap();
    timeout(Duration::from_secs(10), running).await.expect("the worker didn't exit").unwrap();
}

async fn servers_said<R: AsyncRead + Unpin>(frames: &mut Lines<BufReader<R>>) -> Report {
    let said = async {
        loop {
            if let WorkerFrame::AgentReport {
                report: report @ (Report::ToolServers { .. } | Report::ToolServerDetails { .. }),
                ..
            } = next_frame(frames).await
            {
                return report;
            }
        }
    };
    timeout(Duration::from_secs(10), said).await.expect("a report")
}

#[tokio::test]
async fn an_agent_is_given_each_server_whether_or_not_its_signed_in_to() {
    let dir = tempfile::tempdir().unwrap();
    let Worker { read: hub_read, write: mut hub_write, running } =
        start_worker(config(dir.path(), Some(cli(dir.path(), KEEPS_ITS_MCP_CONFIG))));
    let mut frames = BufReader::new(hub_read).lines();
    let linear = ProxiedServer {
        sign_in: Some(ServerSignIn::NeedsSignIn),
        ..proxied("t-1", "linear", "https://mcp.example.com/mcp")
    };
    let docs = proxied("t-2", "docs", "https://docs.example.com/mcp");
    let calls = [
        hello(),
        WorkerRequest::ServeTools(ServeTools { port: None }),
        WorkerRequest::ToolServersSet(ToolServersSet { servers: vec![linear, docs] }),
        WorkerRequest::AgentStart(agent_start("s", dir.path(), Some(ToolsToken::new("token-s")))),
    ];
    send(&mut hub_write, calls).await;
    reply(&mut frames, 3).await;

    let told: Value = serde_json::from_str(&given(dir.path()).await.1).unwrap();
    let names: BTreeSet<_> = told["mcpServers"].as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(names, BTreeSet::from(["docs", "linear", "roundhouse"]));
    hub_write.shutdown().await.unwrap();
    timeout(Duration::from_secs(10), running).await.expect("the worker didn't exit").unwrap();
}

/// Each at its own path of the worker's, so the agent sees each as a separate server.
#[tokio::test]
async fn an_agent_is_given_the_browsers_and_the_computers_servers_beside_roundhouses_only_if_the_hub_says_so() {
    let mut given_servers = Vec::new();
    for (browser, computer) in [(true, false), (false, true), (false, false)] {
        let dir = tempfile::tempdir().unwrap();
        let Worker { read: hub_read, write: mut hub_write, running } =
            start_worker(config(dir.path(), Some(cli(dir.path(), KEEPS_ITS_MCP_CONFIG))));
        let mut frames = BufReader::new(hub_read).lines();
        let start = AgentSpec { browser, computer, ..agent_start("s", dir.path(), Some(ToolsToken::new("token-s"))) };
        let calls = [hello(), WorkerRequest::ServeTools(ServeTools { port: None }), WorkerRequest::AgentStart(start)];
        send(&mut hub_write, calls).await;
        reply(&mut frames, 2).await;

        let told: Value = serde_json::from_str(&given(dir.path()).await.1).unwrap();
        given_servers.push(told["mcpServers"].clone());
        hub_write.shutdown().await.unwrap();
        timeout(Duration::from_secs(10), running).await.expect("the worker didn't exit").unwrap();
    }

    let [browsers, computers, neither] = &given_servers[..] else { unreachable!() };
    let names = |servers: &Value| servers.as_object().unwrap().keys().cloned().collect::<BTreeSet<_>>();
    assert_eq!(names(browsers), BTreeSet::from(["browser".to_string(), "roundhouse".to_string()]));
    assert_eq!(names(computers), BTreeSet::from(["computer".to_string(), "roundhouse".to_string()]));
    assert_eq!(names(neither), BTreeSet::from(["roundhouse".to_string()]));
    for (given, name) in [(browsers, "browser"), (computers, "computer")] {
        let roundhouse = given["roundhouse"]["url"].as_str().unwrap();
        assert_eq!(given[name]["url"], roundhouse.replace("/mcp", &format!("/{name}")));
        assert_eq!(given["roundhouse"]["headers"]["Authorization"], "Bearer token-s");
    }
    assert_eq!(browsers["browser"]["headers"], browsers["roundhouse"]["headers"]);
    let computer = computers["computer"]["headers"]["Authorization"].as_str().unwrap();
    assert!(computer.starts_with("Bearer ") && computer != "Bearer token-s");
}

fn proxied(id: &str, name: &str, url: &str) -> ProxiedServer {
    ProxiedServer {
        id: id.into(),
        name: name.into(),
        label: ToolServerName::typed("Linear").unwrap(),
        url: ToolServerUrl::typed(url).unwrap(),
        header: None,
        sign_in: None,
    }
}

/// The worktree, the worker's state and its temporary files are all under the folder the test checks.
fn reporting_worker(root: &std::path::Path) -> (std::path::PathBuf, Worker) {
    let worktree = root.join("worktree");
    std::fs::create_dir(&worktree).unwrap();
    let agent = cli(root, &format!("{SAYS_ITS_SERVERS}\n{KEEPS_ITS_MCP_CONFIG}"));
    let mut config = config(root, Some(agent));
    config.scratch_dir = root.to_owned();
    (worktree, start_worker(config))
}

fn assert_key_not_saved(dir: &std::path::Path, config_file: &str) {
    let files = files_in(dir);
    assert!(files.contains(&std::path::PathBuf::from(config_file)));
    for kept in files {
        let kept = std::fs::read(kept).unwrap();
        assert!(!String::from_utf8_lossy(&kept).contains("made-up-key"));
    }
}

/// Every file under `dir`, which is all a worker in it writes to.
fn files_in(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().map(Result::unwrap) {
        if entry.file_type().unwrap().is_dir() {
            files.extend(files_in(&entry.path()));
        } else {
            files.push(entry.path());
        }
    }
    files
}
