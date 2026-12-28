use std::path::{Path, PathBuf};

use agents_managed::AgentClis;
use protocol::capability::conversation::Start;
use protocol::model::{AgentKind, CliSource, RunId};
use protocol::worker::ToolsToken;
use protocol::worker::preparation::{ChatPreparation, LaunchInputs, PreparationClient};
use protocol::worker::sessions::{Opening, PromptDelivery, StopRequest, WorkerEvent};
use serde_json::Value;

use super::super::super::running::{Hub, Running, Starting};
use super::super::super::worker_ending::{Recorded, delivery};

/// Writes the path and contents of its system prompt file to `prompt`, and of its `--mcp-config` to `given`.
pub(super) const KEEPS_WHAT_ITS_TOLD: &str = r#": > prompt; prev=
for arg in "$@"; do [ "$prev" = --append-system-prompt-file ] && { printf '%s\n' "$arg"; cat "$arg"; } > prompt; prev=$arg; done
while [ $# -gt 0 ] && [ "$1" != --mcp-config ]; do shift; done
{ printf '%s\n' "$2"; [ $# -gt 0 ] && cat "$2"; } > given.tmp; mv given.tmp given"#;

/// Takes each prompt, after which it runs `prompted`, and says yes to whatever else it's asked.
const ANSWERS: &str = r#"while read -r line; do case "$line" in
*'"type":"user"'*) uuid=${line#*\"uuid\":\"}; printf '{"type":"command_lifecycle","command_uuid":"%s","state":"started"}\n' "${uuid%%\"*}"; prompted ;;
*) id=${line#*\"request_id\":\"}; printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":{}}}\n' "${id%%\"*}" ;;
esac; done"#;

/// A Claude that runs `script` first, which can say what `prompted` does.
pub(super) fn cli(room: &Path, script: &str) -> PathBuf {
    let cli = room.join("fake-cli");
    process::testing::write_program(&cli, format!("#!/bin/sh\nprompted() {{ :; }}\n{script}\n{ANSWERS}\n")).unwrap();
    cli
}

/// A worker that serves its tools, with [`cli`]'s Claude.
pub(super) async fn worker(script: &str) -> (Running, Hub, u16) {
    let mut starting = Starting::new();
    let claude = cli(starting.room.path(), script);
    starting.config.clis = AgentClis::new(None, Some(claude), None, None);
    let running = starting.run().await;
    let hub = running.dialed().await;
    let port = hub.tools().await;
    (running, hub, port)
}

pub(super) fn inputs(worktree: &Path) -> LaunchInputs {
    LaunchInputs {
        cwd: worktree.to_str().unwrap().to_owned(),
        env: Vec::new(),
        cli_source: CliSource::Managed,
        login: None,
        tools_token: ToolsToken::new("token-s"),
        repository: None,
        browser: false,
        computer: false,
        codex_apps: false,
    }
}

/// Claude is told what to call its conversation.
pub(super) fn delivery_to(run: u64) -> PromptDelivery {
    let delivery = delivery(&format!("p{run}"));
    let start = Start::New { conversation: Some("a".into()) };
    let opening = Opening { run: RunId::new(run), start, ..delivery.opening };
    PromptDelivery { opening, ..delivery }
}

/// Prepares the chat `s` and prompts it, as run `run`.
pub(super) async fn launch(hub: &Hub, inputs: LaunchInputs, run: u64) {
    prepare(hub, AgentKind::Claude, inputs, run).await;
    hub.link.deliver("s".into(), delivery_to(run)).await.unwrap();
}

pub(super) async fn prepare(hub: &Hub, agent: AgentKind, inputs: LaunchInputs, revision: u64) {
    let chat = ChatPreparation { revision, agent, launch: Ok(inputs), files: Vec::new() };
    PreparationClient::new(hub.client()).prepare("s".into(), chat).await.unwrap().unwrap();
}

/// Ends the chat's agent, so the chat can have another.
pub(super) async fn end(hub: &Hub, run: u64) {
    let (recorded, run) = (Recorded::default(), RunId::new(run));
    let _watch = recorded.follow(&hub.link, u64::MAX).await;
    hub.link.stop("s".into(), StopRequest::End(run)).await.unwrap();
    waiting::task::wait("the run to end", || {
        let events = recorded.0.lock();
        events
            .iter()
            .any(|event| matches!(&event.value, WorkerEvent::EndRunCompleted { run: ended, .. } if *ended == run))
    })
    .await;
}

/// A file that [`KEEPS_WHAT_ITS_TOLD`] was started with, and what it says.
pub(super) async fn told(worktree: &Path, kept: &str) -> (PathBuf, String) {
    // It's the last it writes.
    let given = worktree.join("given");
    waiting::task::wait("the CLI to start", || given.exists()).await;
    let kept = std::fs::read_to_string(worktree.join(kept)).unwrap();
    let (path, says) = kept.split_once('\n').unwrap();
    (path.into(), says.to_owned())
}

pub(super) async fn servers(worktree: &Path) -> Value {
    let config: Value = serde_json::from_str(&told(worktree, "given").await.1).unwrap();
    config["mcpServers"].clone()
}

pub(super) fn token<'a>(servers: &'a Value, name: &str) -> &'a str {
    servers[name]["headers"]["Authorization"].as_str().unwrap().strip_prefix("Bearer ").unwrap()
}

pub(super) async fn stop(running: Running, hub: &Hub) -> tempfile::TempDir {
    hub.stops_the_worker().await;
    // Nobody records its last events.
    hub.rpc.close(rrpc::Error::Disconnected);
    running.ended().await
}
