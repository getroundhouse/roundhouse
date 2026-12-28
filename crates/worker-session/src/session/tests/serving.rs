#![cfg(test)]
use std::sync::Arc;

use protocol::model::SessionId;
use protocol::prompt::Prompt;
use protocol::worker::sessions::{Intent, WorkerEvent};
use rrpc::{Cursor, Error, Event, ProcessedWatch};
use serde_json::json;
use test_worker::SessionsLink;
use tokio::sync::{Semaphore, mpsc};

use super::harness::{accepted, describe, ended, started};
use super::shared_connection::{ALL_IT_REPORTS, Chat, never_quiet};
use crate::session::serving::handed_over;

/// The hub's reader of one chat on one connection. It records an event only when a test asks for the next, so what it
/// has caught up with is exact.
pub(super) struct Hub {
    /// Dropping it ends the connection.
    _link: Arc<SessionsLink>,
    watch: ProcessedWatch,
    read: mpsc::UnboundedReceiver<Event<WorkerEvent, u64>>,
    recording: Arc<Semaphore>,
}

impl Hub {
    /// Reads on from `saved`.
    pub(super) async fn open(link: &Arc<SessionsLink>, chat: &SessionId, saved: Option<Cursor>) -> Self {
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

#[test]
fn only_a_deliverys_intent_says_whether_its_prompt_waits_for_its_own_turn() {
    for (intent, separate) in [(Intent::Immediate, false), (Intent::SeparateTurn, true)] {
        for saved_with in [false, true] {
            let saved = Prompt { separate_turn: saved_with, ..Prompt::new("a") };
            assert_eq!(handed_over(saved, Vec::new(), intent).separate_turn, separate);
        }
    }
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
    let link = Arc::new(SessionsLink::to(chat.connect().1));
    let mut hub = Hub::open(&link, &chat.id, None).await;

    chat.deliver(&link.client(), "a", 1).await;

    let expected = [
        "idle, ready",
        "nothing outstanding",
        "starting, run 1 launching",
        "starting, run 1",
        "run 1 opened",
        "running one, ready, run 1",
        "a accepted in one",
        "run 1 has a goal: Active",
        "run 1 has a goal: Paused",
        "run 1 has no goal",
        "one ended: Success",
        "idle, ready, run 1",
    ];
    assert_eq!(hub.until("idle, ready, run 1").await, expected);
}

/// The hub has read through the first turn starting. The rest is still on the worker.
pub(super) async fn unread() -> (Chat, Arc<SessionsLink>, Hub) {
    let chat = Chat::new("s", &never_quiet());
    let link = Arc::new(SessionsLink::to(chat.connect().1));
    let mut hub = Hub::open(&link, &chat.id, None).await;
    chat.deliver(&link.client(), "a", 1).await;
    let read = hub.until("running long-1, ready, run 1").await;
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
async fn a_session_keeps_what_the_hub_hasnt_recorded_for_its_next_connection() {
    let (chat, link, hub) = unread().await;
    let saved = hub.cursor();
    drop((hub, link));
    chat.session.close();
    waiting::task::for_signal("the agent to exit", chat.session.exited()).await.unwrap();
    assert!(!chat.has("pid"));
    let link = Arc::new(SessionsLink::to(chat.connect().1));
    let mut hub = Hub::open(&link, &chat.id, Some(saved)).await;
    assert_eq!(hub.catch_up_in_words().await, [remaining(), &["nothing outstanding"]].concat());
    assert_eq!(hub.cursor().source, saved.source);
    waiting::task::for_signal("the new hub to finish recording", chat.session.recorded()).await.unwrap();
}

#[tokio::test]
async fn a_session_that_closes_goes_on_reporting_to_the_connection_it_has() {
    let (chat, link, hub) = unread().await;
    let saved = hub.cursor();
    let id = chat.id.clone();
    drop((chat, hub));
    let mut hub = Hub::open(&link, &id, Some(saved)).await;
    assert_eq!(hub.catch_up_in_words().await, remaining());
}
