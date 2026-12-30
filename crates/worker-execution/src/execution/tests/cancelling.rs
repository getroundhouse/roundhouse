#![cfg(test)]
//! A Stop whose Cancel waits for the agent's process to exit, as an adapter's can once cancelling has failed.

use std::pin::{Pin, pin};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agents::{Activity, AgentError, AgentOutput, AgentProcess, ExecutionReport, Handoff, NotHandedOff};
use protocol::capability::{Capabilities, Control};
use protocol::fixtures::events::text;
use protocol::model::RunId;
use serde_json::json;
use tokio::sync::{Notify, mpsc, oneshot};
use waiting::Gate;

use super::harness::{Chat, launching, selection};
use crate::execution::commands::{EXIT_WAIT, STOP_WAIT};
use crate::execution::{Delivery, Launch};

/// So little of a limit is left only if the clock was already paused when it began.
pub(super) const LAST: Duration = Duration::from_millis(1);

/// Written out, since the worker has no other use for `async_trait`.
type Answer<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

struct Slow {
    /// What it makes of the first prompt, and then of the rest. It says no more of one it's sent by itself.
    makes_of: [Result<(), NotHandedOff>; 2],
    offers: AtomicUsize,
    next_answer: Gate,
    offered: Arc<Notify>,
    asked_to_cancel: Arc<Notify>,
    cancels: Gate,
    told_to_exit: Arc<Notify>,
    /// Opens after its output has said that it exited, as an adapter's does.
    exits: Gate,
    _held: mpsc::Sender<()>,
}

impl AgentProcess for Slow {
    fn abandon(&self) {}

    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn control<'a, 'b, 'c>(&'a self, _: &'b Control) -> Answer<'c, Result<(), AgentError>>
    where
        'a: 'c,
        'b: 'c,
        Self: 'c,
    {
        self.asked_to_cancel.notify_one();
        Box::pin(async {
            self.cancels.opened().await;
            Ok(())
        })
    }

    fn hand_off<'a, 'b, 'c>(&'a self, _: &'b Handoff) -> Answer<'c, Result<(), NotHandedOff>>
    where
        'a: 'c,
        'b: 'c,
        Self: 'c,
    {
        self.offered.notify_one();
        let [first, rest] = self.makes_of;
        if self.offers.fetch_add(1, Ordering::SeqCst) == 0 {
            return Box::pin(async move { first });
        }
        Box::pin(async move {
            self.next_answer.opened().await;
            rest
        })
    }

    fn cli(&self) -> Option<agents::CliProcess> {
        None
    }

    fn is_gone(&self) -> bool {
        false
    }

    fn stop<'a, 'b>(&'a self) -> Answer<'b, bool>
    where
        'a: 'b,
        Self: 'b,
    {
        self.told_to_exit.notify_one();
        Box::pin(async {
            self.exits.opened().await;
            true
        })
    }
}

/// A chat whose agent exits only when a test says so.
pub(super) struct SlowChat {
    pub(super) chat: Chat,
    pub(super) starts: Gate,
    pub(super) output: mpsc::Sender<AgentOutput>,
    pub(super) offered: Arc<Notify>,
    pub(super) asked_to_cancel: Arc<Notify>,
    pub(super) cancels: Gate,
    pub(super) told_to_exit: Arc<Notify>,
    pub(super) exits: Gate,
    /// Ends once the chat has let go of the agent.
    held: mpsc::Receiver<()>,
}

impl SlowChat {
    /// Its first Stop is waiting for Cancel.
    async fn stopping() -> Self {
        let mut slow = Self::idle(Err(NotHandedOff::Unreadable)).await;
        slow.chat.hub.stop().unwrap();
        waiting::task::for_signal("the agent to be asked to cancel", slow.asked_to_cancel.notified()).await;
        assert_eq!(slow.chat.until("terminating, run 1").await, ["terminating, run 1"]);
        slow
    }

    /// Its agent has nothing running, and does `then` with the next prompts.
    pub(super) async fn idle(then: Result<(), NotHandedOff>) -> Self {
        let gate = Gate::closed();
        gate.open();
        Self::idle_with_answer(then, gate).await
    }

    pub(super) async fn begin(&self) {
        self.output.send(begin()).await.unwrap();
    }

    pub(super) async fn during(&self, activity: Activity) {
        self.output.send(during(activity)).await.unwrap();
    }

    async fn ready(&self) {
        self.output
            .send(AgentOutput::Execution(ExecutionReport::Between { takes_input: true, selection: selection() }))
            .await
            .unwrap();
    }

    pub(super) async fn finish(&self) {
        let body = protocol::fixtures::turn_ended(protocol::event::TurnOutcome::Success);
        self.output.send(AgentOutput::event(body, None)).await.unwrap();
        self.ready().await;
    }

    pub(super) async fn idle_with_answer(then: Result<(), NotHandedOff>, next_answer: Gate) -> Self {
        let mut slow = Self::launch(NotHandedOff::Unreadable, then, next_answer).await;
        slow.starts.open();
        slow.chat.until(&turned_away("a")).await;
        assert!(notified(&slow.offered));
        slow.ready().await;
        slow.chat.until("idle, ready, run 1").await;
        slow
    }

    /// The test can send output or close it before letting the launch finish.
    pub(super) async fn starting() -> Self {
        Self::launch(NotHandedOff::Gone, Ok(()), Gate::closed()).await
    }

    async fn launch(first: NotHandedOff, then: Result<(), NotHandedOff>, next_answer: Gate) -> Self {
        let chat = Chat::new(&json!([])).await;
        let [offered, asked_to_cancel, told_to_exit] = std::array::from_fn(|_| Arc::new(Notify::new()));
        let (cancels, exits) = (Gate::closed(), Gate::closed());
        let (holding, held) = mpsc::channel(1);
        let agent = Slow {
            makes_of: [Err(first), then],
            offers: AtomicUsize::new(0),
            next_answer,
            offered: Arc::clone(&offered),
            asked_to_cancel: Arc::clone(&asked_to_cancel),
            cancels: cancels.clone(),
            told_to_exit: Arc::clone(&told_to_exit),
            exits: exits.clone(),
            _held: holding,
        };
        let (keeping, kept) = oneshot::channel();
        let starts = Gate::closed();
        let starting = starts.clone();
        let launch = Launch::new(RunId::new(1), selection(), move |output, _, _| {
            keeping.send(output).unwrap();
            Box::pin(async move {
                starting.opened().await;
                Ok(Arc::new(agent) as Arc<dyn AgentProcess>)
            })
        });
        chat.hub.deliver(Delivery { launch: launching(launch), ..chat.delivery("a", 1) }).unwrap();
        let output = waiting::task::for_signal("the launch to begin", kept).await.unwrap();
        Self { chat, starts, output, offered, asked_to_cancel, cancels, told_to_exit, exits, held }
    }

    pub(super) async fn is_told_to_exit(&self) {
        waiting::task::for_signal("the agent to be told to exit", self.told_to_exit.notified()).await;
    }

    /// Checks that nothing has been published before this, once the chat has caught up with the clock.
    pub(super) async fn has_said_nothing(&mut self) {
        self.output.send(AgentOutput::event(text("check", "still here"), None)).await.unwrap();
        assert_eq!(self.chat.until("said still here").await, ["said still here"]);
    }

    /// Leaves [`LAST`] of the limit to go, and nothing published.
    pub(super) async fn nearly_runs_out(&mut self, limit: Duration) {
        tokio::time::advance(limit.checked_sub(LAST).unwrap()).await;
        self.has_said_nothing().await;
    }

    /// Checks that what the agent was asked has all of its limit after a Stop.
    pub(super) async fn call_runs_out(&mut self) {
        self.nearly_runs_out(STOP_WAIT).await;
        assert!(!notified(&self.told_to_exit), "the call had time left");
        tokio::time::advance(LAST).await;
        self.is_told_to_exit().await;
    }

    async fn stop_fails(&mut self) {
        self.call_runs_out().await;
        tokio::time::advance(STOP_WAIT).await;
        let read = self.chat.until("stop failed").await;
        assert_eq!(read, ["idle, run 1", "stop failed"], "it isn't shown as ready");
    }

    pub(super) async fn exit(&self, requested: bool) {
        let exited = AgentOutput::Exited { code: Some(1), signal: None, stderr_tail: Vec::new(), requested };
        self.output.send(exited).await.unwrap();
        self.exits.open();
    }
}

fn turned_away(prompt: &str) -> String {
    format!("{prompt} rejected: the prompt's files couldn't be read")
}

/// Whether it's been notified since this last looked.
pub(super) fn notified(signal: &Notify) -> bool {
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    pin!(signal.notified()).poll(&mut context).is_ready()
}

/// Passes the limit on an exit, which began before the agent was told to.
pub(super) async fn runs_out() {
    tokio::time::advance(EXIT_WAIT).await;
}

#[tokio::test(start_paused = true)]
async fn losing_output_during_a_successful_cancel_still_requires_an_exit() {
    let SlowChat { mut chat, output, cancels, told_to_exit, exits, .. } = SlowChat::stopping().await;
    drop(output);
    cancels.open();
    waiting::task::for_signal("the agent to be told to exit", told_to_exit.notified()).await;
    exits.open();
    assert_eq!(chat.until("stopped").await, ["run 1 exited as asked", "idle, ready", "stopped"]);
}

#[tokio::test(start_paused = true)]
async fn a_stop_gives_up_on_cancel_at_its_limit_and_isnt_over_until_the_agent_has_exited() {
    let mut stopping = SlowChat::stopping().await;

    stopping.call_runs_out().await;

    stopping.has_said_nothing().await;
    stopping.exit(true).await;
    assert_eq!(stopping.chat.until("stopped").await, ["run 1 exited as asked", "idle, ready", "stopped"]);
    stopping.chat.deliver("b", 2);
    stopping.chat.until("starting, run 2 launching").await;
}

#[tokio::test(start_paused = true)]
async fn a_cancel_that_ends_within_its_limit_keeps_the_agent_for_the_next_prompt() {
    let mut stopping = SlowChat::stopping().await;
    stopping.nearly_runs_out(STOP_WAIT).await;

    stopping.cancels.open();

    assert_eq!(stopping.chat.until("stopped").await, ["idle, ready, run 1", "stopped"]);
    assert!(!notified(&stopping.told_to_exit));
    stopping.chat.deliver("b", 2);
    assert_eq!(stopping.chat.until(&turned_away("b")).await, [turned_away("b")]);
}

#[tokio::test(start_paused = true)]
async fn an_agent_overdue_to_exit_is_never_kept_even_if_a_later_cancel_would_succeed() {
    let mut stopping = SlowChat::stopping().await;
    stopping.stop_fails().await;
    stopping.cancels.open();

    stopping.chat.deliver("b", 2);
    assert_eq!(stopping.chat.until("b blocked").await, ["b blocked"]);
    stopping.chat.hub.stop().unwrap();

    stopping.is_told_to_exit().await;
    assert!(!notified(&stopping.asked_to_cancel));
    stopping.exit(true).await;
    assert_eq!(
        stopping.chat.until("stopped").await,
        ["terminating, run 1", "run 1 exited as asked", "idle, ready", "stopped"]
    );
    stopping.chat.deliver("c", 3);
    stopping.chat.until("starting, run 3 launching").await;
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_exits_after_its_stop_failed_is_replaced_and_leaves_nothing_to_stop() {
    let mut stopping = SlowChat::stopping().await;
    stopping.stop_fails().await;

    stopping.exit(true).await;

    assert_eq!(stopping.chat.until("idle, ready").await, ["run 1 exited as asked", "idle, ready"]);
    stopping.chat.hub.stop().unwrap();
    assert_eq!(stopping.chat.until("stopped").await, ["stopped"]);
    stopping.chat.deliver("b", 2);
    stopping.chat.until("starting, run 2 launching").await;
}

#[tokio::test(start_paused = true)]
async fn an_exit_seen_while_cancel_waits_is_published_once_and_nothing_is_told_to_exit() {
    for cancel_returns in [true, false] {
        let mut stopping = SlowChat::stopping().await;
        let exited = AgentOutput::Exited { code: Some(1), signal: None, stderr_tail: Vec::new(), requested: true };
        stopping.output.send(exited).await.unwrap();
        assert_eq!(stopping.chat.until("idle, ready").await, ["run 1 exited as asked", "idle, ready"]);

        if cancel_returns {
            stopping.cancels.open();
        } else {
            tokio::time::advance(STOP_WAIT).await;
        }

        assert_eq!(stopping.chat.until("stopped").await, ["stopped"]);
        assert!(!notified(&stopping.told_to_exit));
        let Chat { execution: chat, mut facts, .. } = stopping.chat;
        assert_eq!(waiting::task::for_signal("the execution to close", chat.close()).await, Ok(()));
        let rest = waiting::task::for_signal("the end of the stream", facts.recv()).await;
        assert!(rest.is_none(), "{rest:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn closing_during_cancel_waits_for_the_exit_and_says_if_it_never_came() {
    for exits in [true, false] {
        let mut stopping = SlowChat::stopping().await;
        stopping.chat.execution.stop_admitting();

        stopping.call_runs_out().await;
        let ended = if exits {
            stopping.exit(true).await;
            Ok(())
        } else {
            tokio::time::advance(STOP_WAIT).await;
            // Closing tells it again.
            stopping.is_told_to_exit().await;
            runs_out().await;
            Err("couldn't confirm that the agent exited within 30 s".to_owned())
        };

        let closed = waiting::task::for_signal("the execution to end", stopping.chat.execution.ended()).await;
        assert_eq!(closed, ended);
        // Until then, a Stop can try again.
        drop(stopping.chat);
        assert_eq!(waiting::task::for_signal("the agent to be let go", stopping.held.recv()).await, None);
    }
}

#[tokio::test(start_paused = true)]
async fn an_execution_dropped_during_cancel_lets_go_of_an_agent_that_never_exits() {
    let SlowChat { chat, output: _output, told_to_exit, mut held, .. } = SlowChat::stopping().await;
    drop(chat);

    for _ in 0..2 {
        tokio::time::advance(STOP_WAIT).await;
        waiting::task::for_signal("the agent to be told to exit", told_to_exit.notified()).await;
    }
    assert_eq!(held.try_recv(), Err(mpsc::error::TryRecvError::Empty), "it's still being waited for");
    runs_out().await;

    assert_eq!(waiting::task::for_signal("the agent to be let go", held.recv()).await, None);
}

pub(super) fn begin() -> AgentOutput {
    AgentOutput::Execution(ExecutionReport::Begin {
        activity: Activity::Working,
        takes_input: true,
        selection: selection(),
    })
}

pub(super) fn during(activity: Activity) -> AgentOutput {
    AgentOutput::Execution(ExecutionReport::During { activity, takes_input: true, selection: selection() })
}
