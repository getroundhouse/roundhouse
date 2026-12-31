#![cfg(test)]
//! A Cancel sent to a Codex that has stopped taking what it's sent, through a pipe that holds less than any message.
use std::sync::Arc;

use protocol::capability::Control;
use serde_json::{Value, json};
use tokio::io::AsyncBufReadExt as _;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::handoff::partly_taken::open;
use super::handoff::script::heard;
use super::script::{terminal, turn};
use super::stalled_input::{Codex, JUST_BEFORE};
use crate::codex::running::CodexProcess;
use crate::codex::state::Terminal;
use crate::jsonrpc::REPLY_WAIT;
use crate::{AgentError, AgentOutput, AgentProcess as _, unattended};

const PAUSE: &str = "thread/goal/set";
const LIST: &str = "thread/backgroundTerminals/list";
const TERMINATE: &str = "thread/backgroundTerminals/terminate";

/// Returns once it has gone as far as it can without Codex.
pub(super) async fn cancel(codex: &Codex) -> JoinHandle<Result<(), AgentError>> {
    let process = CodexProcess { shared: Arc::clone(&codex.shared), credential: None };
    let cancelling = unattended::begin(async move { process.control(&Control::Cancel).await });
    cancelling.await.expect_err("Codex hasn't answered")
}

/// Codex in a turn it was given a prompt for, which started a command.
async fn working() -> (Codex, mpsc::Receiver<AgentOutput>) {
    let (codex, mut said) = open(true).await;
    for says in [turn("thread", "one", "inProgress"), terminal("thread", "one", "serve", "7"), checkpoint()] {
        codex.say(says).await;
    }
    heard(&mut said, "test/said").await;
    (codex, said)
}

async fn set_goal(codex: &Codex, said: &mut mpsc::Receiver<AgentOutput>) {
    codex.say(goal_is("active")).await;
    codex.say(checkpoint()).await;
    heard(said, "test/said").await;
}

pub(super) fn goal_is(status: &str) -> Value {
    let goal = json!({"threadId":"thread","createdAt":1,"objective":"finish","status":status,"tokenBudget":null,
        "tokensUsed":0,"timeUsedSeconds":0});
    json!({"method":"thread/goal/updated","params":{"threadId":"thread","turnId":"one","goal":goal}})
}

/// Comes back once all that was said before it has been read.
pub(super) fn checkpoint() -> Value {
    json!({"method":"test/said","params":{}})
}

/// Codex answers the interrupt, and the turn ends.
async fn interrupted(codex: &mut Codex) {
    assert_eq!(codex.take().await, "turn/interrupt");
    codex.say(turn("thread", "one", "interrupted")).await;
}

/// The request being sent or waiting its turn is given up at its limit, whole, and the process is then ended.
async fn given_up(
    mut codex: Codex,
    cancelling: JoinHandle<Result<(), AgentError>>,
    ahead: Option<&Value>,
    stuck: &str,
) {
    let shared = Arc::clone(&codex.shared);
    codex.input.fill_buf().await.unwrap();
    let by = Instant::now() + REPLY_WAIT;
    tokio::time::advance(JUST_BEFORE).await;
    assert!(!shared.run.requested(), "{stuck}");

    waiting::task::for_signal(format!("the process to be ended, past {stuck}"), shared.run.stop_asked()).await;

    assert_eq!(Instant::now(), by, "{stuck}");
    assert!(!cancelling.is_finished(), "{stuck}: its exit hasn't been told");
    if let Some(ahead) = ahead {
        assert_eq!(codex.read().await["id"], *ahead);
    }
    assert_eq!(codex.read().await["method"], stuck);
    shared.run.exit(None, Some(15), Vec::new(), true).await;
    let cancelled = waiting::task::for_signal("the cancel to be over", cancelling).await.unwrap();
    assert!(matches!(cancelled, Err(AgentError::NoAnswer)), "{stuck}: {cancelled:?}");
}

#[tokio::test(start_paused = true)]
async fn a_cancel_that_cant_pause_the_goal_ends_the_process() {
    let (codex, mut said) = working().await;
    set_goal(&codex, &mut said).await;
    let cancelling = cancel(&codex).await;
    given_up(codex, cancelling, None, PAUSE).await;

    let (mut codex, mut said) = working().await;
    set_goal(&codex, &mut said).await;
    codex.say(json!({"id":7,"method":"thread/unheard-of","params":{"threadId":"thread"}})).await;
    codex.input.fill_buf().await.unwrap();
    let cancelling = cancel(&codex).await;
    given_up(codex, cancelling, Some(&json!(7)), PAUSE).await;
}

#[tokio::test(start_paused = true)]
async fn a_cancel_that_cant_stop_the_turns_commands_ends_the_process() {
    for (stuck, command) in [(TERMINATE, None), (LIST, Some(Terminal::started(None)))] {
        let (mut codex, _said) = working().await;
        if let Some(command) = command {
            codex.shared.state.lock().work(None).terminals.insert("serve".into(), command);
        }
        let cancelling = cancel(&codex).await;
        interrupted(&mut codex).await;
        given_up(codex, cancelling, None, stuck).await;
    }
}

#[tokio::test(start_paused = true)]
async fn each_request_of_a_cancel_has_a_limit_to_itself_and_a_slow_codex_is_left_to_finish() {
    let (mut codex, mut said) = working().await;
    set_goal(&codex, &mut said).await;
    let cancelling = cancel(&codex).await;
    let slowly = async || tokio::time::advance(JUST_BEFORE).await;

    slowly().await;
    assert_eq!(codex.take().await, PAUSE);
    codex.input.fill_buf().await.unwrap();
    slowly().await;
    interrupted(&mut codex).await;
    codex.input.fill_buf().await.unwrap();
    slowly().await;
    assert_eq!(codex.take().await, TERMINATE);
    assert!(!codex.shared.run.requested());
    assert_eq!(codex.take().await, LIST);

    heard(&mut said, "turn ended: Cancelled").await;
    // Its goal was active, so it's ended once all of that is done.
    waiting::task::for_signal("the process to be ended", codex.shared.run.stop_asked()).await;
    codex.shared.run.exit(None, Some(15), Vec::new(), true).await;
    let cancelled = waiting::task::for_signal("the cancel to be over", cancelling).await.unwrap();
    assert!(matches!(cancelled, Err(AgentError::Exited)), "{cancelled:?}");
}
