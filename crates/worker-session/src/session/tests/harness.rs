#![cfg(test)]
//! A session whose agent is the real Codex adapter, over a scripted app-server.

use std::path::{Path, PathBuf};
use std::time::Duration;

pub(super) use agents::testing::codex_selection as selection;
use agents::{AgentOptions, AgentOutput, BinaryLookup, Handoff};
use protocol::capability::conversation::Start;
use protocol::event::{ContentBlock, EventBody};
use protocol::model::{InteractionMode, RunId};
use protocol::prompt::Prompt;
use protocol::worker::AgentSpec;
use protocol::worker::sessions::{Execution, Foreground, Input, PromptFailure, TurnId, WorkerEvent};
use rrpc::{Cursor, SourceId};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::session::{Connection, Delivery, Fact, Launch, Launching, Session};

/// Skip a deadline, then let the stand-in process run on a real clock again.
pub(super) async fn advance(by: Duration) {
    tokio::time::pause();
    tokio::time::advance(by).await;
    tokio::time::resume();
}

pub(super) struct Chat {
    pub(super) room: tempfile::TempDir,
    pub(super) session: Session,
    pub(super) hub: Connection,
    pub(super) facts: mpsc::UnboundedReceiver<Fact>,
}

impl Chat {
    /// Has read the execution that starts every stream.
    pub(super) async fn new(rules: &Value) -> Self {
        let mut chat = Self::unread(rules);
        assert_eq!(chat.until("idle, ready").await, ["idle, ready"]);
        chat
    }

    /// Capture the session's facts before conversion to stream events.
    pub(super) fn unread(rules: &Value) -> Self {
        let room = tempfile::tempdir().unwrap();
        std::fs::write(room.path().join("native-script.json"), serde_json::to_vec(rules).unwrap()).unwrap();
        let (publish, facts) = mpsc::unbounded_channel();
        let session = Session::open(publish);
        let hub = session.connect();
        Self { room, session, hub, facts }
    }

    /// Keeps the agent at each `hold-while NAME` in its script until it's released.
    pub(super) fn hold(&self, name: &str) {
        std::fs::write(self.room.path().join(name), "").unwrap();
    }

    pub(super) fn release(&self, name: &str) {
        std::fs::remove_file(self.room.path().join(name)).unwrap();
    }

    pub(super) fn deliver(&self, id: &str, run: u64) {
        self.hub.deliver(self.delivery(id, run)).unwrap();
    }

    /// As one the person queued for its own turn.
    pub(super) fn deliver_separately(&self, id: &str, run: u64) {
        let mut delivery = self.delivery(id, run);
        delivery.handoff.prompt.separate_turn = true;
        self.hub.deliver(delivery).unwrap();
    }

    pub(super) fn delivery(&self, id: &str, run: u64) -> Delivery {
        let handoff = Handoff { id: id.into(), prompt: Prompt::new(id), context: None };
        let launch = codex(self.room.path(), RunId::new(run), Start::New { conversation: None });
        Delivery { handoff, compaction: None, launch: launching(launch) }
    }

    pub(super) async fn next(&mut self) -> Fact {
        let fact = waiting::task::for_signal("the session's next fact", self.facts.recv()).await.unwrap();
        // As if it had been published, which is what settles a command.
        let cursor = Cursor { source: SourceId { source: [0; 16], generation: [0; 16] }, through: 0 };
        if let Fact::Event(event) = &fact {
            self.session.lane().settle(event, || Ok(cursor)).unwrap();
        }
        fact
    }

    /// Everything published up to and including `last`.
    pub(super) async fn until(&mut self, last: &str) -> Vec<String> {
        let mut read = Vec::new();
        while read.last().is_none_or(|fact| fact != last) {
            read.extend(in_words(&self.next().await));
        }
        read
    }

    /// Waits until the Stop is over, though its result is still to be read and so no other is let in.
    pub(super) async fn stop_over_unread(&self) {
        waiting::task::wait("the stop to finish unread", || !self.session.lane().ending(None)).await;
        self.hub.stop().unwrap();
        assert!(!self.session.lane().ending(None), "a repeated Stop joined the one awaiting publication");
    }

    /// The method of each request that starts a run, or starts, steers or interrupts a turn.
    pub(super) fn asked(&self) -> Vec<String> {
        const ASKED: [&str; 4] = ["thread/start", "turn/start", "turn/steer", "turn/interrupt"];
        let requests = std::fs::read_to_string(self.room.path().join("native-requests.jsonl")).unwrap_or_default();
        let requests = requests.lines().map(|line| serde_json::from_str::<Value>(line).unwrap());
        let methods = requests.filter_map(|request| request["method"].as_str().map(str::to_owned));
        methods.filter(|method| ASKED.contains(&method.as_str())).collect()
    }
}

pub(super) fn launching(launch: Launch) -> Launching {
    let mode = protocol::fixtures::session("s").mode;
    Launching { launch, mode, interaction: InteractionMode::Typing }
}

pub(super) fn codex(room: &Path, run: RunId, start: Start) -> Launch {
    let spec = AgentSpec { run, start, ..agents::testing::codex_spec(room) };
    let codex = PathBuf::from(env!("CARGO_BIN_FILE_NATIVE_STANDIN_native_standin"));
    let options = AgentOptions {
        binary: BinaryLookup { explicit: Some(codex), ..BinaryLookup::default() },
        pid_file: Some(room.join("pid")),
        environment: process::testing::git_environment().given(),
        ..AgentOptions::default()
    };
    crate::session::testing::cli(spec, options).unwrap()
}

pub(super) fn accepted(turn: &str) -> Value {
    json!({"result":{"turn":{"id":turn}}})
}

pub(super) fn steered(turn: &str) -> Value {
    json!({"result":{"turnId":turn}})
}

pub(super) fn started(turn: &str) -> Value {
    json!({"method":"turn/started","params":{"threadId":"thread","turn":{"id":turn,"status":"inProgress"}}})
}

pub(super) fn ended(turn: &str, status: &str) -> Value {
    json!({"method":"turn/completed","params":{"threadId":"thread","turn":{"id":turn,"status":status}}})
}

pub(super) fn item(turn: &str, item: &Value, done: bool) -> Value {
    json!({"method":if done {"item/completed"} else {"item/started"},
        "params":{"threadId":"thread","turnId":turn,"item":item}})
}

pub(super) fn says(turn: &str, text: &str) -> Value {
    item(turn, &json!({"type":"agentMessage","id":format!("message-{text}"),"text":text}), true)
}

/// A turn that's interrupted when it's asked to be.
pub(super) fn interruptible(turn: &str) -> Value {
    json!({"on":"turn/interrupt","params":{"threadId":"thread","turnId":turn},
        "actions":[{"result":{}}, ended(turn, "interrupted")]})
}

pub(super) fn in_words(fact: &Fact) -> Option<String> {
    Some(match fact {
        Fact::PromptUnsettled { prompt, .. } => format!("{prompt} unsettled"),
        Fact::Event(event) => return describe(event),
        Fact::Live { .. } => return None,
        Fact::Said { output, .. } => {
            let AgentOutput::Event { body: EventBody::Assistant { blocks, .. }, .. } = output.as_ref() else {
                return None;
            };
            let Some(ContentBlock::Text { text, .. }) = blocks.first() else { return None };
            format!("said {text}")
        }
    })
}

/// `None` for what's only for the transcript or an observation, which these tests leave to others.
pub(super) fn describe(event: &WorkerEvent) -> Option<String> {
    Some(match event {
        WorkerEvent::ExecutionChanged(execution) => shown(execution),
        WorkerEvent::PromptAccepted { prompt, turn, .. } => {
            format!("{prompt} accepted in {}", turn.as_ref().map_or("?", |turn| turn.as_str()))
        }
        WorkerEvent::PromptBlocked { prompt } => format!("{prompt} blocked"),
        WorkerEvent::PromptFailed { prompt, failure } => match failure {
            PromptFailure::Rejected(cause) => format!("{prompt} rejected: {cause}"),
            PromptFailure::Launch(_) => format!("{prompt} failed to launch"),
            PromptFailure::Unconfirmed(_) => format!("{prompt} unconfirmed"),
        },
        WorkerEvent::TurnEnded { turn, end, .. } => {
            format!("{} ended: {:?}", turn.as_ref().map_or("?", |turn| turn.as_str()), end.outcome)
        }
        WorkerEvent::RunExited { run, requested, during_a_turn, exit } => {
            let why = if *requested { " as asked" } else { "" };
            let when = if *during_a_turn { " mid-turn" } else { "" };
            let work = if exit.stopped_work { ", its work stopped" } else { "" };
            format!("run {run} exited{why}{when}{work}")
        }
        WorkerEvent::EndRunCompleted { run, outcome } => format!("run {run} {outcome:?}"),
        WorkerEvent::Stopped => "stopped".into(),
        WorkerEvent::StopFailed { .. } => "stop failed".into(),
        WorkerEvent::ConversationOpened { run, .. } => format!("run {run} opened"),
        WorkerEvent::GoalChanged { run, goal: Some(goal) } => format!("run {run} has a goal: {:?}", goal.status),
        WorkerEvent::GoalChanged { run, goal: None } => format!("run {run} has no goal"),
        WorkerEvent::ControlCompleted { id, run, outcome, .. } => format!("{id} on run {run}: {outcome:?}"),
        WorkerEvent::Outstanding { prompt, stop, control } => {
            let stop = stop.then(|| "a stop".to_owned());
            let control = control.iter().map(ToString::to_string);
            let commands: Vec<_> = prompt.iter().map(ToString::to_string).chain(control).chain(stop).collect();
            format!("{} outstanding", if commands.is_empty() { "nothing".into() } else { commands.join(" and ") })
        }
        WorkerEvent::OutputLost => "gap".into(),
        WorkerEvent::Said { .. } | WorkerEvent::Reported { .. } => return None,
    })
}

fn shown(execution: &Execution) -> String {
    let named = |turn: &Option<TurnId>| turn.as_ref().map_or("?".into(), |turn| turn.as_str().to_owned());
    let mut words = vec![match &execution.foreground {
        Foreground::Idle => "idle".into(),
        Foreground::Starting => "starting".into(),
        Foreground::Running { turn } => format!("running {}", named(turn)),
        Foreground::WaitingApproval { turn } => format!("asking in {}", named(turn)),
        Foreground::Terminating => "terminating".into(),
    }];
    if execution.input == Input::Ready {
        words.push("ready".into());
    }
    if let Some(running) = &execution.run {
        let launching = if running.capabilities.is_none() { " launching" } else { "" };
        words.push(format!("run {}{launching}", running.id));
    }
    if !execution.tasks.is_empty() {
        words.push(format!("{} in the background", execution.tasks.len()));
    }
    words.join(", ")
}
