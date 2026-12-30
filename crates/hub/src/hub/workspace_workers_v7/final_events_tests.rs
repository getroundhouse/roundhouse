//! What a Worker 7's executions do once it's asked to stop, which reaches the hub's database for as long as the worker
//! keeps the connection.

use std::future::{poll_fn, ready};
use std::path::Path;
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

use protocol::event::{EventBody, ExitReason};
use protocol::model::{RunId, Seq};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::executions::{Execution, PromptFailure, RunExit, WorkerEvent};
use rrpc::Event;
use test_worker::ExecutionCommand;
use tokio::sync::oneshot;
use waiting::task::for_signal;

use super::stand_in::{Sevens, Stops};
use super::stopping_tests::stopping;
use super::tests::Started;
use crate::hub::WorkerLinkV7;
use crate::hub::tests::hub_provided_again_by;
use crate::incoming::Incoming;
use crate::scheduling::{Disposition, Ending, Lost, SchedulerHandle, Submission, Timing};
use crate::store::{FromWorker, Schedule, Store};

/// Past anything a test waits for, so only the connection's end can end the hub's wait.
pub(super) const NEVER: Duration = Duration::from_hours(1);

/// The chat `s`, which the hub's scheduler runs and records.
pub(super) struct Chat {
    pub(super) hub: SchedulerHandle,
    pub(super) lost: oneshot::Receiver<Lost>,
}

impl Chat {
    pub(super) async fn on(link: &WorkerLinkV7) -> Self {
        let (hub, lost) = link.connect_chat(&"s".into()).await.unwrap();
        Self { hub, lost }
    }

    /// Returns once the worker has it. The worker says nothing of how it went.
    async fn send(&self, sevens: &Sevens, id: &str) {
        let prompt = Prompt::new(id.to_owned());
        let submission = Submission::new(id.into(), prompt, PromptFrom::Person, Timing::Now);
        self.hub.submit(submission).await.unwrap();
        let commanded = for_signal("the prompt to reach the worker", sevens.services.executions().commanded()).await;
        assert!(matches!(commanded.command, ExecutionCommand::Deliver(prompt) if prompt.id.as_str() == id));
    }
}

/// A hub with a worker, which has said that `s` runs nothing.
pub(super) async fn started(dir: &Path, sevens: &Arc<Sevens>, grace: Duration) -> (Started, Arc<WorkerLinkV7>) {
    let started = Started::graced(dir, sevens, grace).await;
    let link = started.worker().await;
    says(sevens, WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent())));
    (started, link)
}

/// An agent has started a turn.
pub(super) fn working() -> WorkerEvent {
    WorkerEvent::ExecutionChanged(Box::new(hub_scheduling::testing::running()))
}

pub(super) fn says(sevens: &Sevens, event: WorkerEvent) {
    sevens.services.executions().publish(&"s".into(), event);
}

/// As the worker ends the agent mid-turn.
pub(super) fn agent_goes(sevens: &Sevens) {
    let exited =
        WorkerEvent::RunExited { run: RunId::new(1), requested: true, during_a_turn: true, exit: RunExit::default() };
    says(sevens, exited);
    says(sevens, WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent())));
}

pub(super) async fn recorded(sevens: &Sevens) {
    for_signal("the hub to record it all", sevens.services.executions().recorded()).await;
}

/// How often the chat's history says that the worker ended its agent.
pub(super) fn exits(store: &Store) -> usize {
    let events = store.read_events(&"s".into(), Seq::new(1), 100, u64::MAX, false).unwrap();
    let ended = |body: &EventBody| matches!(body, EventBody::AgentExited { reason: ExitReason::Requested, .. });
    events.iter().filter(|event| ended(&event.body)).count()
}

pub(super) fn runs_an_agent(store: &Store) -> bool {
    store.recorded_execution(&"s".into()).unwrap().is_some_and(|execution| execution.run.is_some())
}

#[tokio::test]
async fn the_hub_refreshes_an_idle_report_but_leaves_an_unused_chat_alone() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let (started, link) = started(dir.path(), &sevens, NEVER).await;
    let hub = &started.hub;
    let workspace = &started.workspace.id;
    let id = "s".into();
    let _opened = hub.scheduler(&id).await.unwrap();

    assert!(hub.chats_to_follow(workspace.clone()).await.is_empty());

    let _chat = Chat::on(&link).await;
    recorded(&sevens).await;
    assert_eq!(hub.chats_to_follow(workspace.clone()).await, [id]);
    started.close().await;
}

#[tokio::test]
async fn an_exit_after_the_worker_answers_or_fails_to_is_recorded_before_its_provider_ends_it() {
    for how in [Stops::Properly, Stops::WithoutAnswering] {
        let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
        let (started, link) = started(dir.path(), &sevens, NEVER).await;
        let _chat = Chat::on(&link).await;
        says(&sevens, working());
        recorded(&sevens).await;
        sevens.stop(how);
        let (ending, close) = sevens.before_closing.next();

        let stop = stopping(&started.hub);
        ending.await.unwrap();
        if how == Stops::WithoutAnswering {
            for_signal("the hub to give up on an answer", sevens.unanswered()).await;
        }
        agent_goes(&sevens);
        recorded(&sevens).await;

        assert_eq!((exits(&started.hub.store), runs_an_agent(&started.hub.store)), (1, false));
        assert_eq!((sevens.running(), sevens.counts()), (1, (1, 1)), "it was ended while it was still at work");
        assert!(!stop.is_finished());
        close.send(()).unwrap();
        for_signal("the hub to stop", stop).await.unwrap();
        assert_eq!((sevens.running(), sevens.counts()), (0, (1, 2)));
    }
}

#[tokio::test]
async fn a_worker_that_never_closes_leaves_its_last_prompt_pending_until_the_next_worker_reports() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let (started, link) = started(dir.path(), &sevens, Duration::from_secs(2)).await;
    let chat = Chat::on(&link).await;
    chat.send(&sevens, "a").await;
    says(&sevens, working());
    recorded(&sevens).await;
    let (ending, never_closes) = sevens.before_closing.next();

    let stop = stopping(&started.hub);
    ending.await.unwrap();
    agent_goes(&sevens);
    let store = &started.hub.store;
    recorded(&sevens).await;
    assert!(!runs_an_agent(store));
    assert_eq!((exits(store), sevens.counts()), (1, (1, 1)));
    for_signal("the hub to stop", stop).await.unwrap();

    for_signal("the hub to close the connection", link.closed()).await;
    assert_eq!((sevens.running(), sevens.counts()), (0, (1, 2)), "its provider didn't end it");
    let prompt = store.scheduled_prompt(&"s".into(), &"a".into()).unwrap();
    assert_eq!(prompt.disposition, Disposition::Pending, "nothing said how the prompt went");
    assert_eq!(store.saved_schedule(&"s".into()).unwrap().handoff, Some("a".into()));
    drop((chat, link, never_closes));
    started.close().await;

    // Only the replacement worker establishes the loss. The original prompt may have been taken.
    let replacement = Arc::<Sevens>::default();
    let mut hub = hub_provided_again_by(dir.path(), replacement.clone());
    hub.timers.before_serving = Duration::ZERO;
    let next = Started::on(hub).await;
    let link = next.worker().await;
    says(&replacement, WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent())));
    let chat = Chat::on(&link).await;
    recorded(&replacement).await;
    chat.send(&replacement, "b").await;
    let saved = next.hub.store.saved_schedule(&"s".into()).unwrap();
    assert_eq!(saved.handoff, Some("b".into()));
    let prompt = next.hub.store.scheduled_prompt(&"s".into(), &"a".into()).unwrap();
    assert!(matches!(prompt.disposition, Disposition::Ended { how: Ending::Failed(PromptFailure::Unconfirmed(_)) }));
    assert_eq!(exits(&next.hub.store), 1);
    next.close().await;
}

#[tokio::test]
async fn a_connection_lost_before_the_acknowledgement_keeps_what_was_committed_and_holds_up_nothing() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let (started, link) = started(dir.path(), &sevens, NEVER).await;
    says(&sevens, working());
    let (store, worker, reader) = (started.hub.store.clone(), sevens.worker(), link.executions());
    // The last idle follows the exit. The first event is also idle.
    let last = Arc::new(std::sync::OnceLock::new());
    let committed_through = last.clone();
    let record = move |event: Event<WorkerEvent, u64>| {
        let committed = store
            .record_worker_event(&mut Schedule::new("s".into()), &event, FromWorker::default())
            .map(drop)
            .map_err(|_| rrpc::Error::Internal);
        if event.position > 1 && matches!(&event.value, WorkerEvent::ExecutionChanged(now) if now.run.is_none()) {
            committed_through.set(event.position).unwrap();
            worker.hang_up();
        }
        ready(committed)
    };
    let _watch = reader.events("s".into()).process_with(record).watch().await.unwrap();
    let (ending, _still_ending) = sevens.before_closing.next();

    let stop = stopping(&started.hub);
    ending.await.unwrap();
    agent_goes(&sevens);
    for_signal("the hub to stop", stop).await.unwrap();

    let store = &started.hub.store;
    let last = *last.get().expect("the last idle was recorded");
    let cursor = store.saved_schedule(&"s".into()).unwrap().cursor.unwrap();
    assert_eq!((cursor.through, exits(store), runs_an_agent(store)), (last, 1, false));
    let executions = sevens.services.executions();
    assert!(is_pending(pin!(executions.recorded())).await, "the worker heard of the last commit");
    assert_eq!((sevens.running(), sevens.counts()), (0, (1, 2)));
}

/// Polls it once.
async fn is_pending(mut wait: Pin<&mut impl Future>) -> bool {
    poll_fn(|cx| Poll::Ready(wait.as_mut().poll(cx).is_pending())).await
}

#[tokio::test]
async fn a_restart_leaves_a_worker_7s_chat_going_for_the_next_hub_to_read_on() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let (first, old) = started(dir.path(), &sevens, NEVER).await;
    let chat = Chat::on(&old).await;
    says(&sevens, working());
    recorded(&sevens).await;

    first.leave().await;
    assert!(sevens.asked_to_stop().is_empty());
    drop(chat);
    agent_goes(&sevens);
    let mut hub = hub_provided_again_by(dir.path(), sevens.clone());
    hub.timers.before_serving = waiting::LIMIT;
    let next = Started::on(hub).await;
    assert!(runs_an_agent(&next.hub.store), "nothing has told the next hub yet");
    let carrying_on = tokio::spawn({
        let hub = next.hub.clone();
        async move { hub.carry_on(crate::hub::LeftAtWork::read(&hub.store).unwrap()).await }
    });
    waiting::task::until(waiting::LIMIT, "the hub to listen for the worker it left", || {
        dir.path().join(protocol::paths::LOOPBACK_WORKER_ADDRESS_FILE).exists() && {
            let Incoming::Network(endpoints) = &next.hub.incoming else { panic!("expected network endpoints") };
            endpoints.is_bound(crate::incoming::Endpoint::Loopback)
        }
    })
    .await;
    sevens.worker().dial_the_hub_in(dir.path()).await;
    carrying_on.await.unwrap();

    assert!(!next.hub.is_disconnected(&next.workspace.id), "the hub would have served without its worker");
    let current = next.worker().await;
    assert!(next.answers(&current).await);
    assert!(!next.answers(&old).await, "the last hub's link still answers");
    recorded(&sevens).await;

    assert_eq!((exits(&next.hub.store), runs_an_agent(&next.hub.store)), (1, false));
    assert_eq!((sevens.asked_to_stop(), sevens.running(), sevens.counts()), (Vec::new(), 1, (1, 1)));
}

#[tokio::test]
async fn an_earlier_worker_dialing_as_six_is_ended_by_its_provider_before_its_replacement_starts() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let first = Started::first(dir.path(), &sevens).await;
    first.worker().await;
    first.leave().await;

    let mut hub = hub_provided_again_by(dir.path(), sevens.clone());
    hub.timers.before_serving = Duration::ZERO;
    let next = Started::on(hub).await;
    let hub = &next.hub;
    hub.carry_on(crate::hub::LeftAtWork::read(&hub.store).unwrap()).await;
    let id = &next.workspace.id;
    assert!(hub.is_disconnected(id));
    let _old = sevens.worker().dial_as_six(dir.path()).await;
    for_signal("the provider to end the old worker", hub.until_worker_reachable(id)).await;
    assert_eq!((sevens.running(), sevens.counts()), (0, (1, 2)));
    assert!(sevens.asked_to_stop().is_empty());

    let replacement = next.worker().await;
    assert!(next.answers(&replacement).await);
    assert_eq!(sevens.counts(), (2, 2));
}

#[tokio::test]
async fn an_agent_goes_with_its_worker_once_the_provider_says_that_has_gone() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let (started, link) = started(dir.path(), &sevens, NEVER).await;
    let _chat = Chat::on(&link).await;
    says(&sevens, working());
    recorded(&sevens).await;
    let store = &started.hub.store;

    sevens.worker().hang_up();
    link.closed().await;
    assert!(runs_an_agent(store), "a lost connection doesn't say the agent has gone");
    sevens.worker_dies();
    assert!(started.hub.worker_v7_left_running(&started.workspace.id).await.unwrap().is_none());

    assert!(!runs_an_agent(store));
    started.close().await;
}

#[tokio::test]
async fn preflight_cleanup_waits_for_the_connection_to_close_after_the_reply() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let started = Started::first(dir.path(), &sevens).await;
    let link = started.worker().await;
    let (answered, close) = sevens.before_closing.next();
    let mut cleanup = pin!(link.end_preflight());

    tokio::select! {
        () = &mut cleanup => panic!("cleanup finished before the worker closed its connection"),
        answer = answered => answer.unwrap(),
    }
    assert!(is_pending(cleanup.as_mut()).await);
    close.send(()).unwrap();
    for_signal("the worker to finish preflight", cleanup).await;
    started.close().await;
}
