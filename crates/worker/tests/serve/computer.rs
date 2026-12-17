use std::path::Path;
use std::time::Duration;

use protocol::frame;
use protocol::model::RunId;
use protocol::worker::{
    AgentStop, AskReply, ComputerAllowed, ServeTools, ToolsServing, ToolsToken, UseComputer, WorkerAsk, WorkerCall,
    WorkerOutcome, WorkerRequest, WorkerResponse,
};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, Lines};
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

async fn launch<R: AsyncRead + Unpin>(
    dir: &Path,
    frames: &mut Lines<BufReader<R>>,
    write: &mut (impl AsyncWrite + Unpin),
    id: u64,
    run: u64,
) -> Value {
    let mut spec = agent_start("s", dir, Some(ToolsToken::new("token-s")));
    spec.run = RunId::new(run);
    spec.computer = true;
    let call = WorkerCall { id, request: WorkerRequest::AgentStart(spec) };
    write.write_all(&frame::encode(&call).unwrap()).await.unwrap();
    let WorkerOutcome::Response(WorkerResponse::AgentStarted(agent)) = reply(frames, id).await else {
        panic!("the agent didn't start");
    };
    assert_eq!(agent.run, RunId::new(run));
    assert!(!agent.already_running);

    let told: Value = serde_json::from_str(&given(dir).await.1).unwrap();
    std::fs::remove_file(dir.join("given")).unwrap();
    told["mcpServers"].clone()
}

fn token(servers: &Value) -> &str {
    servers["computer"]["headers"]["Authorization"].as_str().unwrap().strip_prefix("Bearer ").unwrap()
}

async fn open(port: u16, token: &str) -> String {
    let calling = call_tool_at(port, token, "/computer", "open_app", r#"{"app":"TextEdit"}"#);
    timeout(Duration::from_secs(10), calling).await.expect("the call was never answered")
}

fn allowed() -> AskReply {
    AskReply::Computer(ComputerAllowed {})
}

#[tokio::test]
async fn a_chats_first_call_starts_its_helper_and_restarting_its_agent_changes_only_the_computer_token() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path(), Some(cli(dir.path(), KEEPS_ITS_MCP_CONFIG)));
    let agents = config.state_dir.join("agents");
    let Worker { read, mut write, running } = start_worker(config);
    let mut frames = BufReader::new(read).lines();
    send(&mut write, [hello(), WorkerRequest::ServeTools(ServeTools { port: None })]).await;
    let WorkerOutcome::Response(WorkerResponse::ToolsServing(ToolsServing { port })) = reply(&mut frames, 1).await
    else {
        panic!("the tools aren't served");
    };
    let old = launch(dir.path(), &mut frames, &mut write, 2, 1).await;
    assert!(helpers(&agents).is_empty(), "none until the chat first uses an app");
    let (answer, (session_id, ask)) =
        tokio::join!(open(port, token(&old)), hub_answers(&mut frames, &mut write, allowed()));
    assert_eq!((session_id.as_str(), ask), ("s", WorkerAsk::Computer(UseComputer {})));
    assert!(answer.starts_with("HTTP/1.1 200") && answer.contains("Opened TextEdit"), "{answer}");
    let while_running = helpers(&agents);
    assert_eq!(while_running.len(), 1, "{while_running:?}");
    assert!(while_running[0].starts_with("computer-s-"), "{while_running:?}");

    let stop = WorkerCall { id: 3, request: WorkerRequest::AgentStop(AgentStop { session_id: "s".into() }) };
    write.write_all(&frame::encode(&stop).unwrap()).await.unwrap();
    assert_eq!(reply(&mut frames, 3).await, WorkerOutcome::Response(WorkerResponse::Ok));
    waiting::task::until(Duration::from_secs(10), "the chat's helper to end", || helpers(&agents).is_empty()).await;

    let new = launch(dir.path(), &mut frames, &mut write, 4, 2).await;
    assert_eq!(old["roundhouse"], new["roundhouse"]);
    assert_ne!(token(&old), token(&new));
    assert!(open(port, token(&old)).await.starts_with("HTTP/1.1 401"));
    let (opened, _) = tokio::join!(open(port, token(&new)), hub_answers(&mut frames, &mut write, allowed()));
    assert!(opened.contains("Opened TextEdit"), "{opened}");
    let current = helpers(&agents);
    assert_eq!(current.len(), 1);
    assert_ne!(current, while_running);
    write.shutdown().await.unwrap();
    timeout(Duration::from_secs(10), running).await.expect("the worker didn't exit").unwrap();
}
