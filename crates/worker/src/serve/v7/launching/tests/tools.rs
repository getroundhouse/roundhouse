//! How an agent discovers and calls Roundhouse tools.

use agents_managed::AgentClis;
use protocol::model::RunId;
use protocol::worker::sessions::{PromptFailure, WorkerEvent};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

use super::super::super::running::Starting;
use super::super::super::worker_ending::Recorded;
use super::support::{KEEPS_WHAT_ITS_TOLD, cli, inputs, launch, servers, stop, token, told, worker};
use crate::tools::stand_in_hub::{Answered, Asked};

/// Calls the tool `name` of the worker's server at `path` as the Claude CLI does.
pub(super) async fn call_tool(port: u16, token: &str, path: &str, name: &str, arguments: &str) -> String {
    let meta = r#"{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{"extensions":{"io.modelcontextprotocol/tasks":{}}},"claudecode/toolUseId":"toolu_1"}"#;
    let body = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{name}","arguments":{arguments},"_meta":{meta}}}}}"#
    );
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\n\
         Content-Type: application/json\r\nMCP-Protocol-Version: 2026-07-28\r\nMcp-Method: tools/call\r\n\
         Mcp-Name: {name}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    waiting::task::for_signal("the tool call's answer", stream.read_to_string(&mut response)).await.unwrap();
    response
}

#[tokio::test]
async fn an_agents_tool_files_and_the_call_the_hub_receives_identify_the_run() {
    let (running, mut hub, port) = worker(KEEPS_WHAT_ITS_TOLD).await;
    let worktree = running.worktree();

    launch(&hub, inputs(&worktree), 1).await;
    let given = servers(&worktree).await;
    let agents = running.room.path().join("state/agents");
    assert_eq!(told(&worktree, "given").await.0, agents.join("worktree.s-1.mcp.json"));
    let (file, prompt) = told(&worktree, "prompt").await;
    assert_eq!(file, agents.join("worktree.s-1.instructions.txt"));
    assert!(prompt.contains("`roundhouse`") && prompt.contains("`gh run watch`"), "told to follow with them: {prompt}");
    assert_eq!(given["roundhouse"]["url"], format!("http://127.0.0.1:{port}/mcp"));

    // A tool that only the hub knows.
    let result = json!({"isError":false,"structuredContent":{"future":true},"content":[]});
    let calling = call_tool(port, token(&given, "roundhouse"), "/mcp", "future_tool", "{}");
    let answering = async {
        let call = hub.call().await;
        assert_eq!((call.chat.as_str(), call.run), ("s", RunId::new(1)));
        let Asked::Mcp(asked) = &call.asked else { panic!("{:?}", call.asked) };
        assert_eq!(serde_json::from_str::<Value>(&asked.body).unwrap()["params"]["name"], "future_tool");
        let body = Some(json!({"jsonrpc":"2.0","id":1,"result":result}));
        call.answer(Answered::Mcp(protocol::mcp::Response { status: 200, body }));
    };
    let (response, ()) = tokio::join!(calling, answering);

    let (head, body) = response.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 200"), "{response}");
    let body: Value = serde_json::from_str(body).unwrap();
    assert_eq!(body["result"]["structuredContent"], result["structuredContent"]);
    stop(running, &hub).await;
}

#[tokio::test]
async fn an_agent_starts_only_while_the_tools_are_served_and_the_prompt_says_why_not() {
    let mut starting = Starting::new();
    starting.config.clis = AgentClis::new(None, Some(cli(starting.room.path(), "exit 1")), None, None);
    let running = starting.run().await;
    let (hub, recorded, worktree) = (running.dialed().await, Recorded::default(), running.worktree());

    launch(&hub, inputs(&worktree), 1).await;
    let _watch = recorded.follow(&hub.link, u64::MAX).await;

    let why = waiting::task::wait_ok(|| {
        let events = recorded.0.lock();
        let failed = events.iter().find_map(|event| {
            let WorkerEvent::PromptFailed { failure: PromptFailure::Launch(why), .. } = &event.value else {
                return None;
            };
            Some(why.clone())
        });
        failed.ok_or("the prompt to fail")
    })
    .await;
    assert!(why.contains("doesn't serve Roundhouse's tools"), "{why}");
    stop(running, &hub).await;
}
