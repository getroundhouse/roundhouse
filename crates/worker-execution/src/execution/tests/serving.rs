#![cfg(test)]
use std::sync::Arc;

use protocol::model::ChatId;
use protocol::worker::executions::{Intent, WorkerEvent};
use rrpc::{Cursor, Error, Event, ProcessedWatch};
use serde_json::json;
use test_worker::ExecutionsLink;
use tokio::sync::{Semaphore, mpsc};

use super::harness::{accepted, describe, ended, started, steered};
use super::shared_connection::{ALL_IT_REPORTS, Chat, delivery, never_quiet};

/// The hub's reader of one chat on one connection. It records an event only when a test asks for the next, so what it
/// has caught up with is exact.
pub(super) struct Hub {
    /// Dropping it ends the connection.
    _link: Arc<ExecutionsLink>,
    watch: ProcessedWatch,
    read: mpsc::UnboundedReceiver<Event<WorkerEvent, u64>>,
    recording: Arc<Semaphore>,
}

impl Hub {
    /// Reads on from `saved`.
    pub(super) async fn open(link: &Arc<ExecutionsLink>, chat: &ChatId, saved: Option<Cursor>) -> Self {
        let (reading, read) = mpsc::unbounded_channel();
        let recording = Arc::new(Semaphore::new(0));
        let asked = Arc::clone(&recording);
        let record = move |event| {
            let (sent, asked) = (reading.send(event), Arc::clone(&asked));
            async move {
                sent.map_err(|_| Error::Internal)?;
                asked.acquire().await.map_err(|_| Error::Internal)?.forget();
                Ok(())
            }
        };
        let events = link.client().events(chat.clone());
        let events = if let Some(saved) = saved { events.after(saved) } else { events };
        let watch = waiting::task::for_signal("the stream to open", events.process_with(record).watch());
        Self { _link: Arc::clone(link), watch: watch.await.unwrap(), read, recording }
    }

    pub(super) fn caught_up(&self) -> bool {
        self.watch.caught_up()
    }

    pub(super) fn cursor(&self) -> Cursor {
        self.watch.cursor()
    }

    /// The watch is waiting for this test to acknowledge its first event.
    pub(super) async fn wait_for_record(&self) {
        waiting::task::wait("the watch to offer its first event", || !self.read.is_empty()).await;
    }

    async fn record(&mut self, event: Event<WorkerEvent, u64>) -> WorkerEvent {
        self.recording.add_permits(1);
        while self.watch.cursor().through < event.position {
            waiting::task::for_signal("the event to be recorded", self.watch.next()).await.unwrap();
        }
        event.value
    }

    pub(super) async fn next(&mut self) -> WorkerEvent {
        let event = waiting::task::for_signal("the chat's next event", self.read.recv()).await.unwrap();
        self.record(event).await
    }

    /// Records just what it takes to catch up.
    pub(super) async fn catch_up(&mut self) -> Vec<WorkerEvent> {
        let mut recorded = Vec::new();
        while !self.caught_up() {
            recorded.push(self.next().await);
        }
        recorded
    }

    pub(super) async fn catch_up_in_words(&mut self) -> Vec<String> {
        self.catch_up().await.iter().filter_map(describe).collect()
    }

    /// Records everything up to and including `last`.
    pub(super) async fn until(&mut self, last: &str) -> Vec<String> {
        let mut recorded = Vec::new();
        while recorded.last().is_none_or(|event| event != last) {
            recorded.extend(describe(&self.next().await));
        }
        recorded
    }
}

#[tokio::test]
async fn only_an_immediate_delivery_can_steer_a_running_turn() {
    let chat = Chat::new(
        "s",
        &json!([
            {"on":"turn/start","actions":[accepted("one"), started("one")]},
            {"on":"turn/steer","actions":[steered("one")]},
        ]),
    );
    let link = Arc::new(ExecutionsLink::to(chat.connect().1));
    let mut hub = Hub::open(&link, &chat.id, None).await;
    chat.deliver(&link.client(), "a", 1).await;
    hub.until("a accepted").await;

    let mut queued = delivery("b", 2);
    queued.intent = Intent::SeparateTurn;
    link.client().deliver(chat.id.clone(), queued).await.unwrap();
    assert_eq!(hub.until("b blocked").await, ["b blocked"]);

    chat.deliver(&link.client(), "b", 3).await;
    assert_eq!(hub.until("b accepted").await, ["b accepted"]);
}

#[tokio::test]
async fn a_goal_reaches_the_hub_before_the_end_of_the_turn_that_changed_it() {
    let goal = |status: &str| {
        json!({"method":"thread/goal/updated","params":{"threadId":"thread","turnId":"one","goal":{
            "threadId":"thread","createdAt":1,"objective":"Fix the build","status":status,"tokenBudget":null,
            "tokensUsed":0,"timeUsedSeconds":0}}})
    };
    let cleared = json!({"method":"thread/goal/cleared","params":{"threadId":"thread"}});
    let actions = [accepted("one"), started("one"), goal("active"), goal("paused"), cleared, ended("one", "completed")];
    let chat = Chat::new("s", &json!([{"on":"turn/start","actions":actions}]));
    let link = Arc::new(ExecutionsLink::to(chat.connect().1));
    let mut hub = Hub::open(&link, &chat.id, None).await;

    chat.deliver(&link.client(), "a", 1).await;

    let expected = [
        "idle, ready",
        "nothing outstanding",
        "starting, run 1 launching",
        "starting, run 1",
        "run 1 opened",
        "running 1, ready, run 1",
        "a accepted",
        "run 1 has a goal: Active",
        "run 1 has a goal: Paused",
        "run 1 has no goal",
        "1 ended: Success",
        "idle, ready, run 1",
    ];
    assert_eq!(hub.until("idle, ready, run 1").await, expected);
}

/// The hub has read through the first turn starting. The rest is still on the worker.
pub(super) async fn unread() -> (Chat, Arc<ExecutionsLink>, Hub) {
    let chat = Chat::new("s", &never_quiet());
    let link = Arc::new(ExecutionsLink::to(chat.connect().1));
    let mut hub = Hub::open(&link, &chat.id, None).await;
    chat.deliver(&link.client(), "a", 1).await;
    let read = hub.until("running 1, ready, run 1").await;
    assert_eq!(read, ALL_IT_REPORTS[..read.len()]);
    assert_eq!(read.len(), READ);
    chat.overflowed(&link.client()).await;
    (chat, link, hub)
}

/// How many of [`ALL_IT_REPORTS`] the hub has recorded in [`unread`].
const READ: usize = 6;

pub(super) fn remaining() -> &'static [&'static str] {
    &ALL_IT_REPORTS[READ..]
}

#[tokio::test]
async fn an_execution_keeps_what_the_hub_hasnt_recorded_for_its_next_connection() {
    let (chat, link, hub) = unread().await;
    let saved = hub.cursor();
    drop((hub, link));
    chat.execution.close();
    waiting::task::for_signal("the agent to exit", chat.execution.exited()).await.unwrap();
    assert!(!chat.has("pid"));
    let link = Arc::new(ExecutionsLink::to(chat.connect().1));
    let mut hub = Hub::open(&link, &chat.id, Some(saved)).await;
    assert_eq!(hub.catch_up_in_words().await, [remaining(), &["nothing outstanding"]].concat());
    assert_eq!(hub.cursor().source, saved.source);
    waiting::task::for_signal("the new hub to finish recording", chat.execution.recorded()).await.unwrap();
}

#[tokio::test]
async fn an_execution_that_closes_goes_on_reporting_to_the_connection_it_has() {
    let (chat, link, hub) = unread().await;
    let saved = hub.cursor();
    let id = chat.id.clone();
    drop((chat, hub));
    let mut hub = Hub::open(&link, &id, Some(saved)).await;
    assert_eq!(hub.catch_up_in_words().await, remaining());
}
