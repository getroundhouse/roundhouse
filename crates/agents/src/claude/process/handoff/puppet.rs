#![cfg(test)]
//! A Claude CLI that says only what a test has it say, and whose input the test reads.

use std::sync::Arc;

use protocol::capability::conversation::Start;
use protocol::capability::settings::{Effort, Settings};
use protocol::model::{AgentKind, ModelName};
use protocol::prompt::{ModelSelection, Prompt};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::unix::pipe;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::{AgentError, AgentOptions, AgentOutput, AgentProcess, Handoff, NotHandedOff};

const PUPPET: &str = "mkfifo said heard\ncat said &\nexec cat > heard";

pub(super) struct Cli {
    pub(super) agent: Arc<dyn AgentProcess>,
    pub(super) output: mpsc::Receiver<AgentOutput>,
    /// Read on a blocking thread, since a full named pipe on a Mac doesn't wake a task waiting to read it.
    pub(super) input: BufReader<tokio::fs::File>,
    said: pipe::Sender,
    launched: ModelSelection,
    _dir: tempfile::TempDir,
}

pub(super) fn prompt(id: &str) -> Handoff {
    Handoff { id: id.into(), prompt: Prompt::new(id), context: None }
}

pub(super) fn launched() -> ModelSelection {
    ModelSelection {
        agent: AgentKind::Claude,
        model: ModelName::named("sonnet"),
        effort: Effort::High,
        speed: protocol::capability::settings::Speed::Standard,
    }
}

pub(super) fn with(selection: ModelSelection, id: &str) -> Handoff {
    let mut handoff = prompt(id);
    handoff.prompt = handoff.prompt.with_selection(selection);
    handoff
}

/// Starts a CLI that runs `first` before it's the test's. `resumed` launches it on a conversation from before.
pub(super) async fn started(
    first: &str,
    resumed: bool,
) -> (tempfile::TempDir, Arc<dyn AgentProcess>, mpsc::Receiver<AgentOutput>) {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("claude");
    process::testing::write_program(&bin, format!("#!/bin/sh\n{first}\n{PUPPET}\n")).unwrap();
    let ModelSelection { agent, model, effort, .. } = launched();
    let settings = Settings { model: Some(model), effort: Some(effort), ..Settings::default() };
    let mut spec = crate::testing::agent_spec(dir.path(), agent, settings);
    spec.start = if resumed {
        Start::Resume { conversation: "s".into(), history: Vec::new() }
    } else {
        Start::New { conversation: Some("s".into()) }
    };
    let (sender, output) = mpsc::channel(64);
    let agent = crate::claude::spawn_at(bin, spec, sender, AgentOptions::default()).await.unwrap();
    (dir, agent, output)
}

/// A CLI at rest.
pub(super) async fn open() -> Cli {
    let (dir, agent, output) = started("", false).await;
    let mut cli = Cli::attached(dir, agent, output).await;
    assert_eq!(cli.until("idle, ready").await, ["idle, ready"]);
    cli
}

/// A CLI running a turn, and what it calls it.
pub(super) async fn in_a_turn() -> (Cli, String) {
    let mut cli = open().await;
    let giving = cli.give(prompt("first"));
    let turn = cli.prompted("first").await;
    cli.takes(&turn).await;
    giving.await.unwrap().unwrap();
    let shown = cli.until(&format!("first accepted in {turn}")).await;
    assert_eq!(shown, [format!("running {turn}, ready"), format!("first accepted in {turn}")]);
    (cli, turn)
}

impl Cli {
    pub(super) async fn attached(
        dir: tempfile::TempDir,
        agent: Arc<dyn AgentProcess>,
        output: mpsc::Receiver<AgentOutput>,
    ) -> Self {
        let (said, heard) = (dir.path().join("said"), dir.path().join("heard"));
        waiting::task::wait("the CLI to make its pipes", || said.exists() && heard.exists()).await;
        // Each opens once the script has opened its other end.
        let opening = tokio::task::spawn_blocking(move || {
            (std::fs::File::create(said).unwrap(), std::fs::File::open(heard).unwrap())
        });
        let (said, heard) = waiting::task::for_signal("the CLI to open its pipes", opening).await.unwrap();
        Self {
            agent,
            output,
            input: BufReader::new(tokio::fs::File::from_std(heard)),
            said: pipe::Sender::from_file(said).unwrap(),
            launched: launched(),
            _dir: dir,
        }
    }

    pub(super) fn give(&self, handoff: Handoff) -> JoinHandle<Result<(), NotHandedOff>> {
        let agent = Arc::clone(&self.agent);
        tokio::spawn(async move { agent.hand_off(&handoff).await })
    }

    pub(super) fn control(&self, control: protocol::capability::Control) -> JoinHandle<Result<(), AgentError>> {
        let agent = Arc::clone(&self.agent);
        tokio::spawn(async move { agent.control(&control).await })
    }

    /// The next line the CLI is sent, but for what it's asked of its context and its account after each turn.
    pub(super) async fn read(&mut self) -> Value {
        loop {
            let mut line = String::new();
            waiting::task::for_signal("the CLI's input", self.input.read_line(&mut line)).await.unwrap();
            let line: Value = serde_json::from_str(&line).unwrap();
            let asked = line["request"]["subtype"].as_str();
            if !asked.is_some_and(|asked| ["get_context_usage", "get_usage"].contains(&asked)) {
                return line;
            }
        }
    }

    /// Reads a prompt, and returns the `uuid` it was sent with.
    pub(super) async fn prompted(&mut self, text: &str) -> String {
        let line = self.read().await;
        assert_eq!(line["message"]["content"][0]["text"], text, "{line}");
        line["uuid"].as_str().unwrap().to_owned()
    }

    /// Reads a control request of `subtype` and answers it.
    pub(super) async fn asked(&mut self, subtype: &str, answer: Value) -> Value {
        let line = self.read().await;
        assert_eq!(line["request"]["subtype"], subtype, "{line}");
        let response = json!({"subtype":"success","request_id":line["request_id"],"response":answer});
        self.say(json!({"type":"control_response","response":response})).await;
        line["request"].clone()
    }

    pub(super) async fn say(&mut self, line: Value) {
        self.said.write_all(format!("{line}\n").as_bytes()).await.unwrap();
    }

    pub(super) async fn lifecycle(&mut self, uuid: &str, state: &str) {
        self.say(json!({"type":"command_lifecycle","command_uuid":uuid,"state":state})).await;
    }

    pub(super) async fn begins(&mut self) {
        self.say(json!({"type":"system","subtype":"init","session_id":"s"})).await;
    }

    /// Takes a prompt as the start of a turn.
    pub(super) async fn takes(&mut self, uuid: &str) {
        self.lifecycle(uuid, "queued").await;
        self.lifecycle(uuid, "started").await;
        self.begins().await;
    }

    pub(super) async fn ends(&mut self) {
        self.say(json!({"type":"result","subtype":"success","is_error":false,"result":""})).await;
    }

    pub(super) async fn until(&mut self, last: &str) -> Vec<String> {
        crate::testing::heard(&mut self.output, &self.launched, last).await
    }
}
