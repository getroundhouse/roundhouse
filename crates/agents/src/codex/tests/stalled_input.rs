#![cfg(test)]
//! A Codex that stops taking what it's sent as it starts.
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use process::ProcessRecord;
use protocol::capability::conversation::{HistoryItem, Start};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, BufReader, DuplexStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::harness::{Harness, spec};
use crate::codex::launch::{self, Purpose};
use crate::codex::notifications;
use crate::codex::running::Shared;
use crate::jsonrpc::REPLY_WAIT;
use crate::{AgentError, AgentOptions, AgentOutput, AgentProcess};

pub(super) const JUST_BEFORE: Duration = REPLY_WAIT.checked_sub(Duration::from_millis(1)).unwrap();

/// Codex as its adapter sees it, with a pipe that holds less than any message.
pub(super) struct Codex {
    pub(super) input: BufReader<DuplexStream>,
    pub(super) shared: Arc<Shared>,
    says: mpsc::Sender<(Value, String)>,
    /// Whether it still has the thread it's asked to resume.
    has_thread: bool,
}

impl Codex {
    /// The method of the next message, which it takes whole and answers if it's a request.
    pub(super) async fn take(&mut self) -> String {
        let message = self.read().await;
        self.answer(&message).await;
        message["method"].as_str().unwrap().to_owned()
    }

    /// The next message, which it takes whole.
    pub(super) async fn read(&mut self) -> Value {
        let mut line = String::new();
        waiting::task::for_signal("the next message", self.input.read_line(&mut line)).await.unwrap();
        serde_json::from_str(&line).unwrap()
    }

    pub(super) async fn answer(&self, message: &Value) {
        if message.get("id").is_some() {
            let mut answer = self.answer_to(message["method"].as_str().unwrap(), &message["params"]["threadId"]);
            answer["id"] = message["id"].clone();
            self.say(answer).await;
        }
    }

    pub(super) async fn say(&self, message: Value) {
        let raw = message.to_string();
        self.says.send((message, raw)).await.unwrap();
    }

    fn answer_to(&self, method: &str, thread: &Value) -> Value {
        let goal = |status| {
            json!({"result":{"goal":{"threadId":thread,"createdAt":1,"objective":"finish","status":status,
                "tokenBudget":null,"tokensUsed":0,"timeUsedSeconds":0}}})
        };
        match method {
            "thread/goal/get" => goal("active"),
            "thread/goal/set" => goal("paused"),
            "thread/resume" if !self.has_thread => json!({"error":{"code":-32600,"message":"no rollout found"}}),
            "thread/resume" | "thread/start" => json!({"result":{"thread":{"id":"thread"}}}),
            "turn/start" => json!({"result":{"turn":{"id":"one"}}}),
            "turn/steer" => json!({"result":{"turnId":"one"}}),
            "thread/backgroundTerminals/list" => json!({"result":{"data":[]}}),
            _ => json!({"result":{}}),
        }
    }
}

pub(super) type Starting = JoinHandle<Result<(), AgentError>>;

/// A start with room for all it says and no process behind it.
pub(super) fn starting(start: Start, has_thread: bool) -> (Codex, Starting, mpsc::Receiver<AgentOutput>) {
    let spec = protocol::worker::AgentSpec { start, ..spec(Path::new("/work")) };
    let (input, taken) = tokio::io::duplex(4);
    let (output, said) = mpsc::channel(64);
    let (settings, options) = (crate::registry::launch(&spec).unwrap(), AgentOptions::default());
    let shared = Shared::new(input, ProcessRecord::capture(std::process::id()), settings, output, &options, None);
    // So nothing here can signal the test's own process.
    shared.run.reaped();
    let (says, heard) = mpsc::channel(1);
    tokio::spawn(notifications::read(Arc::clone(&shared), heard));
    let starting = tokio::spawn({
        let shared = Arc::clone(&shared);
        async move {
            launch::initialize(&shared, spec.server_forms).await?;
            launch::conversation(&shared, &spec, &options, Purpose::Agent).await
        }
    });
    (Codex { input: BufReader::new(taken), shared, says, has_thread }, starting, said)
}

#[tokio::test(start_paused = true)]
async fn a_start_gives_up_at_one_limit_on_any_message_codex_stops_taking() {
    let history = vec![HistoryItem::Assistant { text: "before".into() }];
    let handoff = Start::Handoff { conversation: None, history: history.clone() };
    let resume = || Start::Resume { conversation: "saved".into(), history: history.clone() };
    let starts = [
        (handoff, true, &["thread/start", "thread/inject_items"][..]),
        (resume(), true, &["thread/goal/get", "thread/goal/set", "thread/resume"]),
        (
            resume(),
            false,
            &["thread/goal/get", "thread/goal/set", "thread/resume", "thread/start", "thread/inject_items"],
        ),
    ];
    for (start, has_thread, asks) in starts {
        let sends = [&["initialize", "initialized"], asks].concat();
        for (taken, stuck) in sends.iter().enumerate() {
            let (mut codex, starting, _said) = starting(start.clone(), has_thread);
            for sent in &sends[..taken] {
                assert_eq!(codex.take().await, *sent);
            }
            codex.input.fill_buf().await.unwrap();
            let by = Instant::now() + REPLY_WAIT;
            tokio::time::advance(JUST_BEFORE).await;
            assert!(!starting.is_finished(), "{stuck}");

            let failed = waiting::task::for_signal(stuck, starting).await.unwrap();

            assert!(matches!(failed, Err(AgentError::NoAnswer)), "{stuck}: {failed:?}");
            assert_eq!(Instant::now(), by, "{stuck}");
            let mut rest = String::new();
            waiting::task::for_signal("the input to be closed", codex.input.read_to_string(&mut rest)).await.unwrap();
            assert!(!rest.contains('\n'), "only part of {stuck} was sent, with nothing after it: {rest}");
        }
        let (mut codex, starting, _said) = starting(start, has_thread);
        for sent in &sends {
            assert_eq!(codex.take().await, *sent);
        }
        waiting::task::for_signal("a start whose messages were all taken", starting).await.unwrap().unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn initializing_has_one_limit_for_the_request_and_the_notice_after_its_answer() {
    let (mut codex, starting, _said) = starting(Start::New { conversation: None }, true);
    codex.input.fill_buf().await.unwrap();
    let by = Instant::now() + REPLY_WAIT;
    tokio::time::advance(JUST_BEFORE).await;
    assert_eq!(codex.take().await, "initialize");
    codex.input.fill_buf().await.unwrap();
    assert!(!starting.is_finished());

    let failed = waiting::task::for_signal("the start to give up", starting).await.unwrap();

    assert!(matches!(failed, Err(AgentError::NoAnswer)), "{failed:?}");
    assert_eq!(Instant::now(), by);
}

/// A real process that opens its thread and takes only part of the history.
async fn reading_history(room: usize) -> Harness {
    // More than any pipe holds.
    let history = vec![HistoryItem::User { text: "x".repeat(4 << 20) }];
    let opened = json!([{"result":{"thread":{"id":"thread"}}}, "begin-next", "hold-while reading"]);
    let rules = json!([
        {"on":"thread/start","actions":opened},
        {"on":"thread/inject_items","actions":[{"result":{}}]},
    ]);
    let h = Harness::with_room_for(room, &rules, AgentOptions::default(), |spec| {
        spec.start = Start::Handoff { conversation: None, history };
    });
    std::fs::write(h.room.path().join("reading"), "").unwrap();
    waiting::task::wait("part of the history to be taken", || h.room.path().join("next-begun").exists()).await;
    assert!(!h.launch.is_finished());
    h
}

#[tokio::test]
async fn a_start_that_resumes_reading_gets_the_whole_history() {
    let mut h = reading_history(1024).await;
    std::fs::remove_file(h.room.path().join("reading")).unwrap();
    let agent = h.started().await;
    let request = h.request("thread/inject_items").await;
    assert_eq!(request["params"]["items"][0]["content"][0]["text"].as_str().unwrap().len(), 4 << 20);
    agent.stop().await;
}

async fn given_up(room: usize) -> Harness {
    let h = reading_history(room).await;
    tokio::time::pause();
    tokio::time::advance(REPLY_WAIT).await;
    tokio::time::resume();
    waiting::task::wait("the process to have gone", || !h.room.path().join("pid").exists()).await;
    h
}

#[tokio::test]
async fn a_start_that_gives_up_ends_its_process_and_is_over_only_once_the_exit_has_been_told() {
    let mut h = given_up(1024).await;
    let mut before = 0;
    while !matches!(h.next().await, AgentOutput::Exited { .. }) {
        before += 1;
    }
    let mut h = given_up(before).await;
    assert_eq!(h.rx.len(), before, "it's full, and nothing has been read");
    assert!(!h.launch.is_finished());

    while !matches!(h.next().await, AgentOutput::Exited { requested: true, .. }) {}

    let failed = waiting::task::for_signal("the start to be over", h.launch).await.unwrap();
    assert!(matches!(failed, Err(AgentError::NoAnswer)), "{:?}", failed.err());
}
