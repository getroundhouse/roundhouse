use std::path::Path;
use std::time::Duration;

use protocol::frame;
use protocol::worker::{
    AgentStop, AskReply, ComputerAllowed, ServeTools, ToolsServing, ToolsToken, UseComputer, WorkerAsk, WorkerCall,
    WorkerOutcome, WorkerRequest, WorkerResponse,
};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::time::timeout;

use super::{
    KEEPS_ITS_MCP_CONFIG, Worker, agent_start, call_tool_at, cli, config, given, hello, hub_answers, reply, send,
    start_worker,
};

/// The helpers' records among the agents', which last as long as each helper does.
fn helpers(agents: &Path) -> Vec<String> {
    let names =
        std::fs::read_dir(agents).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned());
    names.filter(|name| name.starts_with("computer-")).collect()
}

/// Through the worker's own server, with the hub allowing the call, and by stopping the agent as the hub does.
#[tokio::test]
async fn a_chats_first_call_starts_its_helper_and_stopping_its_agent_ends_it() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path(), Some(cli(dir.path(), KEEPS_ITS_MCP_CONFIG)));
    let agents = config.state_dir.join("agents");
    let Worker { read: hub_read, write: mut hub_write, running } = start_worker(config);
    let mut frames = BufReader::new(hub_read).lines();
    let calls = [
        hello(),
        WorkerRequest::ServeTools(ServeTools { port: None }),
        WorkerRequest::AgentStart(agent_start("s", dir.path(), Some(ToolsToken::new("token-s")))),
    ];
    send(&mut hub_write, calls).await;
    let WorkerOutcome::Response(WorkerResponse::ToolsServing(ToolsServing { port })) = reply(&mut frames, 1).await
    else {
        panic!("the tools aren't served");
    };
    reply(&mut frames, 2).await;
    let told: Value = serde_json::from_str(&given(dir.path()).await.1).unwrap();
    let authorization = told["mcpServers"]["roundhouse"]["headers"]["Authorization"].as_str().unwrap();
    let token = authorization.strip_prefix("Bearer ").unwrap().to_owned();

    let before = helpers(&agents);
    let calling =
        tokio::spawn(async move { call_tool_at(port, &token, "/computer", "open_app", r#"{"app":"TextEdit"}"#).await });
    let allowed = AskReply::Computer(ComputerAllowed {});
    let (session_id, ask) = hub_answers(&mut frames, &mut hub_write, allowed).await;
    let answer = timeout(Duration::from_secs(10), calling).await.expect("the call was never answered").unwrap();
    let while_running = helpers(&agents);
    let stop = WorkerCall { id: 3, request: WorkerRequest::AgentStop(AgentStop { session_id: "s".into() }) };
    hub_write.write_all(&frame::encode(&stop).unwrap()).await.unwrap();
    let stopped = reply(&mut frames, 3).await;
    let ended = || helpers(&agents).is_empty();
    waiting::task::until(Duration::from_secs(10), "the chat's helper to end", ended).await;

    assert_eq!(before, Vec::<String>::new(), "none until the chat first uses an app");
    assert_eq!((session_id.as_str(), ask), ("s", WorkerAsk::Computer(UseComputer {})));
    assert!(answer.starts_with("HTTP/1.1 200") && answer.contains("Opened TextEdit"), "{answer}");
    assert_eq!(while_running.len(), 1, "{while_running:?}");
    assert!(while_running[0].starts_with("computer-s-"), "{while_running:?}");
    assert_eq!(stopped, WorkerOutcome::Response(WorkerResponse::Ok));
    hub_write.shutdown().await.unwrap();
    timeout(Duration::from_secs(10), running).await.expect("the worker didn't exit").unwrap();
}
