#![cfg(test)]

mod computer;
mod environment;
mod git_credential;
mod hellos;
mod holding;
mod logins;
mod scripts;
#[cfg(unix)]
mod terminals;
mod tool_servers;
#[cfg(windows)]
mod windows;

use std::path::{Path, PathBuf};
use std::time::Duration;

use process::Program;
use protocol::model::{AgentKind, RunId, SessionId};
use protocol::worker::{
    AgentSpec, AskAnswer, AskOutcome, AskReply, Hello, RepoSource, RunningAgentsReply, ServeTools, SetupDone,
    SetupWorkspace, ToolsServing, ToolsToken, WORKER_PROTOCOL_VERSION, WorkerAsk, WorkerCall, WorkerFrame,
    WorkerOutcome, WorkerRequest, WorkerResponse,
};
use protocol::{Build, frame};
use serde_json::{Value, json};
use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader, DuplexStream, Lines, ReadHalf, WriteHalf,
};
use tokio::net::TcpStream;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use worker::{Config, CredentialHelper, Deleter, serve};

/// The daemon in the role that starts a terminal's shell, which these tests' own program, where the worker runs, lacks.
const PTY_STARTER: &str = env!("CARGO_BIN_FILE_SESSION_STARTER_session_starter");
/// A chat's helper with pretend apps, as `computer-helper-standin` says.
const COMPUTER_HELPER: &str = env!("CARGO_BIN_FILE_COMPUTER_HELPER_STANDIN_computer_helper_standin");

fn hello() -> WorkerRequest {
    WorkerRequest::Hello(Hello {
        durable_retries_v1: false,
        streams: false,
        protocol_version: WORKER_PROTOCOL_VERSION,
        oldest_protocol_version: Some(WORKER_PROTOCOL_VERSION),
        keep_running_without_hub: false,
    })
}

/// Serving its tools is under way too.
#[tokio::test]
async fn a_start_racing_the_hub_going_away_cannot_leave_the_worker_running() {
    let dir = tempfile::tempdir().unwrap();
    let cli = waiting_cli(dir.path());

    for attempt in 0..8 {
        let Worker { read: mut hub_read, write: mut hub_write, running } =
            start_worker(config(dir.path(), Some(cli.clone())));
        tokio::spawn(async move {
            let mut sink = Vec::new();
            let _ = hub_read.read_to_end(&mut sink).await;
        });

        let calls = [
            hello(),
            WorkerRequest::ServeTools(ServeTools { port: None }),
            WorkerRequest::AgentStart(agent_start(&format!("s{attempt}"), dir.path(), None)),
        ];
        send(&mut hub_write, calls).await;
        // Goes away with the start still in flight.
        hub_write.shutdown().await.unwrap();
        drop(hub_write);

        timeout(Duration::from_secs(10), running)
            .await
            .unwrap_or_else(|_| panic!("attempt {attempt}: the worker didn't exit"))
            .unwrap();
    }
}

/// Each request runs on a spawned task, so the stop could be handled before the setup it follows. On
/// the same runtime as the worker, which tends to run the task it spawned last first.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_right_behind_a_setup_stops_it_even_before_its_script_starts() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(".conductor")).unwrap();
    std::fs::write(dir.path().join(".conductor/settings.toml"), "[scripts]\nsetup = \"sleep 60\"\n").unwrap();
    let Worker { read: hub_read, write: mut hub_write, .. } = start_worker(config(dir.path(), None));
    let path = dir.path().to_string_lossy().into_owned();
    let calls = [
        hello(),
        WorkerRequest::SetupWorkspace(SetupWorkspace {
            script: None,
            source: RepoSource::Checkout { path: path.clone() },
            path,
            env: vec![],
        }),
        WorkerRequest::CancelSetup,
    ];
    let mut lines = Vec::new();
    for (id, request) in calls.into_iter().enumerate() {
        lines.extend(frame::encode(&WorkerCall { id: id as u64, request }).unwrap());
    }

    // In one write, so the worker reads the stop before the setup has done anything.
    hub_write.write_all(&lines).await.unwrap();

    let mut replies = BufReader::new(hub_read).lines();
    let setup = timeout(Duration::from_secs(20), async {
        loop {
            let line = replies.next_line().await.unwrap().expect("a reply to the setup");
            if let WorkerFrame::Reply { id: 1, outcome } = frame::decode(line.as_bytes()).unwrap() {
                return outcome;
            }
        }
    })
    .await
    .expect("the script should have been stopped");
    assert_eq!(setup, WorkerOutcome::Response(WorkerResponse::SetupDone(SetupDone { code: None })));
}

#[tokio::test]
async fn an_agents_call_to_the_tools_is_asked_of_the_hub_and_answered_with_its_answer() {
    let dir = tempfile::tempdir().unwrap();
    let cli = cli(dir.path(), KEEPS_ITS_MCP_CONFIG);
    let config = config(dir.path(), Some(cli));
    let state = config.state_dir.clone();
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
    let (path, told) = given(dir.path()).await;
    let (file, prompt) = prompt(dir.path()).await;
    let worktree = dir.path().file_name().unwrap().to_string_lossy();
    assert_eq!(Path::new(&path), state.join(format!("agents/{worktree}.s-1.mcp.json")), "named for its worktree");
    assert_eq!(Path::new(&file), state.join(format!("agents/{worktree}.s-1.instructions.txt")));
    assert!(prompt.contains("`roundhouse`") && prompt.contains("`gh run watch`"), "told to follow with them: {prompt}");
    let told: Value = serde_json::from_str(&told).unwrap();
    let server = &told["mcpServers"]["roundhouse"];
    assert_eq!(server["url"], format!("http://127.0.0.1:{port}/mcp"));
    let token = server["headers"]["Authorization"].as_str().unwrap().strip_prefix("Bearer ").unwrap().to_string();

    let calling = tokio::spawn(async move { call_tool(port, &token).await });
    let expected = json!({"future":true});
    let response = json!({"jsonrpc":"2.0","id":1,"result":{"isError":false,"structuredContent":expected,
        "content":[{"type":"text","text":expected.to_string()}]}});
    let answer = AskReply::Mcp(protocol::mcp::Response { status: 200, body: Some(response) });
    let (session_id, ask) = hub_answers(&mut frames, &mut hub_write, answer).await;
    let response = timeout(Duration::from_secs(10), calling).await.expect("the call was never answered").unwrap();

    assert_eq!(session_id.as_str(), "s");
    let WorkerAsk::ForwardMcp(asked) = ask else { panic!("expected one forwarded request") };
    assert_eq!(asked.headers.name, protocol::mcp::Said::Value("future_tool".into()));
    assert_eq!(serde_json::from_str::<Value>(&asked.body).unwrap()["params"]["name"], "future_tool");
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    let (_, body) = response.split_once("\r\n\r\n").unwrap();
    let reply: Value = serde_json::from_str(body).unwrap();
    let result = &reply["result"];
    assert_eq!(result["isError"], false);
    assert_eq!(result["structuredContent"], expected);
    assert_eq!(result["content"], json!([{"type":"text","text":expected.to_string()}]));
    hub_write.shutdown().await.unwrap();
    timeout(Duration::from_secs(10), running).await.expect("the worker didn't exit").unwrap();
}

struct Worker {
    read: ReadHalf<DuplexStream>,
    write: WriteHalf<DuplexStream>,
    running: JoinHandle<()>,
}

fn start_worker(mut config: Config) -> Worker {
    let scratch = tempfile::tempdir_in(&config.scratch_dir).unwrap();
    config.scratch_dir = scratch.path().to_owned();
    let (hub_end, worker_end) = tokio::io::duplex(64 * 1024);
    let (worker_read, worker_write) = tokio::io::split(worker_end);
    let (read, write) = tokio::io::split(hub_end);
    let running = tokio::spawn(async move {
        serve(worker_read, worker_write, config).await;
        drop(scratch);
    });
    Worker { read, write, running }
}

/// A worker's config in `dir`, with its state directory made, as claiming the instance makes it.
fn config(dir: &Path, claude_bin: Option<PathBuf>) -> Config {
    std::fs::create_dir_all(dir.join("state")).unwrap();
    Config {
        build: Build::UNSTAMPED,
        workspaces_root: dir.to_path_buf(),
        state_dir: dir.join("state"),
        clones_dir: dir.join("clones"),
        home: None,
        clis: agents_managed::AgentClis::new(None, claude_bin, None, None),
        scratch_dir: std::env::temp_dir(),
        deleter: Deleter(Program::new("/bin/rm", ["-rf", "--"])),
        // Never run here, since nothing these start asks git for a credential.
        credential_helper: CredentialHelper(Program::new("/bin/false", ["--"])),
        pty_starter: PathBuf::from(PTY_STARTER),
        computer_helper: worker::ComputerHelper(Program::new(COMPUTER_HELPER, ["ready"])),
        machine: process::testing::git_environment().given(),
        refused: None,
        timers: worker::Timers::DEFAULT,
    }
}

async fn replies_to(config: Config, calls: &[Vec<u8>]) -> std::collections::BTreeMap<u64, WorkerOutcome> {
    let Worker { read: hub_read, write: mut hub_write, .. } = start_worker(config);
    for call in calls {
        hub_write.write_all(call).await.unwrap();
    }
    let mut replies = BufReader::new(hub_read).lines();
    let mut answered = std::collections::BTreeMap::new();
    while answered.len() < calls.len() {
        let line = timeout(Duration::from_secs(10), replies.next_line()).await.expect("a reply").unwrap().unwrap();
        if let WorkerFrame::Reply { id, outcome } = frame::decode(line.as_bytes()).unwrap() {
            answered.insert(id, outcome);
        }
    }
    answered
}

fn cli(dir: &Path, body: &str) -> PathBuf {
    let cli = dir.join("fake-cli");
    process::testing::write_program(&cli, format!("#!/bin/sh\n{body}\n")).unwrap();
    cli
}

fn waiting_cli(dir: &Path) -> PathBuf {
    cli(dir, "exec sleep 100")
}

/// Writes the path and contents of its system prompt file to `prompt`, and of its `--mcp-config` to `given`, or an
/// empty line if it has none, then waits.
const KEEPS_ITS_MCP_CONFIG: &str = r#": > prompt; prev=
for arg in "$@"; do [ "$prev" = --append-system-prompt-file ] && { printf '%s\n' "$arg"; cat "$arg"; } > prompt; prev=$arg; done
while [ $# -gt 0 ] && [ "$1" != --mcp-config ]; do shift; done
{ printf '%s\n' "$2"; [ $# -gt 0 ] && cat "$2"; } > given.tmp; mv given.tmp given; exec sleep 100"#;

async fn given(dir: &Path) -> (String, String) {
    let given = dir.join("given");
    waiting::task::until(Duration::from_secs(10), "the CLI to start", || given.exists()).await;
    let given = std::fs::read_to_string(given).unwrap();
    let (path, told) = given.split_once('\n').unwrap();
    (path.to_string(), told.to_string())
}

async fn prompt(dir: &Path) -> (String, String) {
    given(dir).await;
    let prompt = std::fs::read_to_string(dir.join("prompt")).unwrap();
    let (file, told) = prompt.split_once('\n').unwrap_or_default();
    (file.to_string(), told.to_string())
}

/// Starts an agent, and returns how that went and, once one has started, what its CLI was given as `--mcp-config` and
/// told in its system prompt.
async fn at_start(dir: &Path, serving: bool, token: bool) -> (WorkerOutcome, Option<(String, String)>) {
    let Worker { read: hub_read, write: mut hub_write, running } =
        start_worker(config(dir, Some(cli(dir, KEEPS_ITS_MCP_CONFIG))));
    let mut frames = BufReader::new(hub_read).lines();
    let mut calls = vec![hello()];
    calls.extend(serving.then_some(WorkerRequest::ServeTools(ServeTools { port: None })));
    calls.push(WorkerRequest::AgentStart(agent_start("s", dir, token.then(|| ToolsToken::new("token-s")))));
    let last = calls.len() as u64 - 1;
    send(&mut hub_write, calls).await;
    let outcome = reply(&mut frames, last).await;
    let told = if matches!(outcome, WorkerOutcome::Response(WorkerResponse::AgentStarted(_))) {
        Some(((given(dir).await).0, (prompt(dir).await).1))
    } else {
        None
    };
    hub_write.shutdown().await.unwrap();
    timeout(Duration::from_secs(10), running).await.expect("the worker didn't exit").unwrap();
    (outcome, told)
}

fn agent_start(session_id: &str, cwd: &Path, tools_token: Option<ToolsToken>) -> AgentSpec {
    AgentSpec {
        cli_source: protocol::model::CliSource::Managed,
        session_id: session_id.into(),
        run: RunId::new(1),
        agent: AgentKind::Claude,
        cwd: cwd.to_string_lossy().into_owned(),
        start: protocol::capability::conversation::Start::New { conversation: Some("a".into()) },
        settings: claude_defaults(),
        env: vec![],
        tools_token,
        chat_questions: false,
        login: None,
        repository: None,
        interaction: protocol::model::InteractionMode::Typing,
        browser: false,
        computer: false,
        codex_apps: false,
    }
}

fn claude_defaults() -> protocol::capability::settings::Settings {
    agents::claude::description().defaults(Some(&protocol::fixtures::claude_models()))
}

/// Sends each request as a call, numbered from 0.
async fn send(hub_write: &mut WriteHalf<DuplexStream>, calls: impl IntoIterator<Item = WorkerRequest>) {
    for (id, request) in calls.into_iter().enumerate() {
        hub_write.write_all(&frame::encode(&WorkerCall { id: id as u64, request }).unwrap()).await.unwrap();
    }
}

async fn next_frame<R: AsyncRead + Unpin>(frames: &mut Lines<BufReader<R>>) -> WorkerFrame {
    let line = frames.next_line().await.unwrap().expect("the worker went on");
    frame::decode(line.as_bytes()).unwrap()
}

/// Answers the worker's next ask with `answer`, saying which chat asked what.
async fn hub_answers<R: AsyncRead + Unpin>(
    frames: &mut Lines<BufReader<R>>,
    hub_write: &mut WriteHalf<DuplexStream>,
    answer: AskReply,
) -> (SessionId, WorkerAsk) {
    let (id, session_id, ask) = timeout(Duration::from_secs(10), async {
        loop {
            if let WorkerFrame::Ask { id, session_id, ask, .. } = next_frame(frames).await {
                return (id, session_id, ask);
            }
        }
    })
    .await
    .expect("the hub was never asked");
    let answer = AskAnswer { answer: id, outcome: AskOutcome::Response(answer) };
    hub_write.write_all(&frame::encode(&answer).unwrap()).await.unwrap();
    (session_id, ask)
}

async fn reply<R: AsyncRead + Unpin>(frames: &mut Lines<BufReader<R>>, to: u64) -> WorkerOutcome {
    timeout(Duration::from_secs(10), async {
        loop {
            if let WorkerFrame::Reply { id, outcome } = next_frame(frames).await
                && id == to
            {
                return outcome;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("call {to} was never answered"))
}

/// Calls a tool unknown to the worker as the Claude CLI does, offering tasks. The fake agent's
/// `tools/stand-ins/fake-claude/src/mcp.rs` writes the same, so a change goes in both.
async fn call_tool(port: u16, token: &str) -> String {
    call_tool_at(port, token, "/mcp", "future_tool", "{}").await
}

/// Calls the tool `name` of the worker's server at `path` with `arguments`, as [`call_tool`] calls Roundhouse's.
async fn call_tool_at(port: u16, token: &str, path: &str, name: &str, arguments: &str) -> String {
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
    stream.read_to_string(&mut response).await.unwrap();
    response
}

/// One handed none is told of them all the same, since a chat keeps what it was first told.
#[tokio::test]
async fn an_agent_handed_a_token_starts_only_while_the_tools_are_served() {
    let dirs = [(); 3].map(|()| tempfile::tempdir().unwrap());

    let (refused, none) = at_start(dirs[0].path(), false, true).await;
    let (_, served) = at_start(dirs[1].path(), true, true).await;
    let (_, tokenless) = at_start(dirs[2].path(), false, false).await;

    let WorkerOutcome::Error(refused) = refused else { panic!("started: {refused:?}") };
    assert!(refused.message.contains("doesn't serve Roundhouse's tools"), "{refused:?}");
    assert_eq!(none, None, "no agent was started");
    let ((served, told), (tokenless, told_without)) = (served.unwrap(), tokenless.unwrap());
    assert_ne!(served, "", "started with a --mcp-config");
    assert_eq!(tokenless, "", "started without a --mcp-config");
    assert_eq!(told, told_without);
    assert!(told_without.contains("`roundhouse` tools"), "{told_without}");
}
