#![cfg(test)]
//! Two chats on the hub's one connection to a worker, each with its own session and agent.

use std::collections::HashMap;
use std::sync::Arc;

use protocol::capability::conversation::Start;
use protocol::fixtures;
use protocol::model::{InteractionMode, RunId, SessionId};
use protocol::prompt::Prompt;
use protocol::worker::sessions::{Intent, LaunchRequest, Opening, PromptDelivery, SessionsClient, StopRequest};
use serde_json::{Value, json};
pub(super) use test_worker::Chats as Worker;
use test_worker::SessionsLink;

use super::harness::{accepted, codex, describe, ended, interruptible, item, started};
use super::serving::Hub;
use crate::session::testing::Launches;
use crate::session::{HubSession, ServedSession};

/// Each is in the stream three times: as the agent wrote it, as history and as its turn's result. A session has room
/// for two for the hub, and not a third.
const LONG_REPLY: usize = 5 << 18;

pub(super) struct Chat {
    pub(super) id: SessionId,
    /// Each connection holds it too.
    pub(super) room: Arc<tempfile::TempDir>,
    pub(super) session: ServedSession,
}

impl Chat {
    pub(super) fn new(id: &str, rules: &Value) -> Self {
        let room = tempfile::tempdir().unwrap();
        std::fs::write(room.path().join("native-script.json"), rules.to_string()).unwrap();
        Self { id: id.into(), room: Arc::new(room), session: ServedSession::open(id.into()) }
    }

    pub(super) fn connect(&self) -> (SessionId, HubSession) {
        let room = Arc::clone(&self.room);
        let launch = move |request: LaunchRequest| codex(room.path(), request.opening.run, request.opening.start);
        (self.id.clone(), self.session.connect(Launches(launch)))
    }

    pub(super) async fn deliver(&self, hub: &SessionsClient, id: &str, run: u64) {
        self.offer(hub, id, run).await.unwrap();
    }

    pub(super) async fn offer(&self, hub: &SessionsClient, id: &str, run: u64) -> rrpc::Result<()> {
        hub.deliver(self.id.clone(), delivery(id, run)).await
    }

    pub(super) async fn stop(&self, hub: &SessionsClient) {
        hub.stop(self.id.clone(), StopRequest::Work).await.unwrap();
    }

    pub(super) fn has(&self, file: &str) -> bool {
        self.room.path().join(file).exists()
    }

    pub(super) async fn overflowed(&self, hub: &SessionsClient) {
        waiting::task::wait_ok_async(|| async {
            let kept = self.kept(hub).await;
            if kept.ends_with(&["gap".into(), "run 1 exited as asked mid-turn".into(), "idle, ready".into()]) {
                Ok(())
            } else {
                Err(kept.join(", "))
            }
        })
        .await;
    }

    /// What the worker keeps until the hub has recorded it. Looking records nothing.
    pub(super) async fn kept(&self, hub: &SessionsClient) -> Vec<String> {
        let kept = hub.events(self.id.clone()).snapshot().await.unwrap();
        kept.events.iter().filter_map(|event| describe(&event.value)).collect()
    }
}

pub(super) fn delivery(id: &str, run: u64) -> PromptDelivery {
    let (prompt, run) = (Prompt::new(id).with_selection(super::harness::selection()), RunId::new(run));
    let start = Start::New { conversation: None };
    let opening = Opening { run, mode: fixtures::session("s").mode, interaction: InteractionMode::Typing, start };
    PromptDelivery { id: id.into(), prompt, intent: Intent::Immediate, opening, compaction: None, context: None }
}

/// Codex says more than a session keeps, then goes on talking until it's killed.
pub(super) fn never_quiet() -> Value {
    let mut actions = vec![accepted("long-1")];
    for turn in ["long-1", "long-2", "long-3"] {
        let reply = json!({"type":"agentMessage","id":turn,"text":"x".repeat(LONG_REPLY)});
        actions.extend([started(turn), item(turn, &reply, true), ended(turn, "completed")]);
    }
    // The adapter refuses this once it has read all that came before it. Codex reads nothing more after that.
    let unknown = json!({"id":"unknown","method":"test/unknown","params":{"threadId":"thread"}});
    actions.extend([started("one"), unknown, json!("begin-next"), json!("flood")]);
    json!([{"on":"turn/start","actions":actions}])
}

/// What comes of [`never_quiet`] when it's stopped.
pub(super) const ALL_IT_REPORTS: [&str; 16] = [
    "idle, ready",
    "nothing outstanding",
    "starting, run 1 launching",
    "starting, run 1",
    "run 1 opened",
    "running long-1, ready, run 1",
    "a accepted in long-1",
    "long-1 ended: Success",
    "idle, ready, run 1",
    "running long-2, ready, run 1",
    "long-2 ended: Success",
    "idle, ready, run 1",
    "running long-3, ready, run 1",
    "gap",
    "run 1 exited as asked mid-turn",
    "idle, ready",
];

#[tokio::test]
async fn a_chat_the_hub_isnt_recording_holds_up_no_other_on_the_connection_and_can_be_stopped() {
    let stalled = Chat::new("stalled", &never_quiet());
    let other = Chat::new(
        "other",
        &json!([
            {"on":"turn/start","at":1,"actions":[accepted("one"), started("one"), ended("one", "completed")]},
            {"on":"turn/start","at":2,"actions":[accepted("two"), started("two")]},
            interruptible("two"),
        ]),
    );
    let link = Arc::new(SessionsLink::to(Worker(HashMap::from([stalled.connect(), other.connect()]))));
    let hub = link.client();
    let mut from_stalled = Hub::open(&link, &stalled.id, None).await;
    let mut from_other = Hub::open(&link, &other.id, None).await;
    from_stalled.wait_for_record().await;

    stalled.deliver(&hub, "a", 1).await;
    stalled.overflowed(&hub).await;

    other.deliver(&hub, "b", 2).await;
    assert_eq!(
        from_other.until("idle, ready, run 2").await,
        [
            "idle, ready",
            "nothing outstanding",
            "starting, run 2 launching",
            "starting, run 2",
            "run 2 opened",
            "running one, ready, run 2",
            "b accepted in one",
            "one ended: Success",
            "idle, ready, run 2"
        ]
    );
    other.deliver(&hub, "c", 3).await;
    assert_eq!(from_other.until("c accepted in two").await, ["running two, ready, run 2", "c accepted in two"]);
    other.stop(&hub).await;
    assert_eq!(
        from_other.until("stopped").await,
        ["terminating, run 2", "two ended: Cancelled", "idle, ready, run 2", "stopped"]
    );

    assert!(!stalled.has("pid"));
    assert_eq!(stalled.kept(&hub).await, ALL_IT_REPORTS);
    // Even an older command still in transit cannot launch a replacement.
    stalled.deliver(&hub, "late", 4).await;
    stalled.stop(&hub).await;
    other.session.close();
    waiting::task::for_signal("the other agent to exit", other.session.exited()).await.unwrap();
    assert_eq!(from_other.until("idle, ready").await, ["terminating, run 2", "run 2 exited as asked", "idle, ready"]);
    waiting::task::for_signal("the other chat to be recorded", other.session.recorded()).await.unwrap();
    stalled.session.close();
    waiting::task::for_signal("the stalled agent to exit", stalled.session.exited()).await.unwrap();
    assert!(agents::testing::waits(stalled.session.recorded()).await);
    let read = from_stalled.until("stopped").await;
    assert_eq!(read, [&ALL_IT_REPORTS[..], &["late blocked", "stopped"]].concat());
    waiting::task::for_signal("the released chat to be recorded", stalled.session.recorded()).await.unwrap();
    assert!(!stalled.has("pid"));
}
