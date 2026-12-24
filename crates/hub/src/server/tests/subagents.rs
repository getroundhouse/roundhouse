use protocol::client::reader::Document;
use protocol::client::transcripts::TranscriptsClient;
use protocol::client::window::{Change, Delta, Snapshot, Window};
use protocol::event::{ContentBlock, EventBody, TurnOutcome};
use protocol::fixtures::events::{text, within};
use protocol::fixtures::turn_ended;
use protocol::model::{Place, RunId, Seq, SubagentId};
use protocol::tail::{DeltaChange, StreamDelta};
use rrpc::{Update, Watch};
use tokio::time::timeout;

use super::WAIT;
use crate::hub::tests::{carried_on, flushed, hub_in, stand_in_worker};
use crate::session::{Item, LiveSession};

async fn follow(api: &TranscriptsClient, child: Option<&str>) -> Watch<Snapshot, Delta> {
    let document = Document { chat: "s".into(), child: child.map(Into::into) };
    timeout(WAIT, api.follow(document, Window::LATEST).watch()).await.unwrap().unwrap()
}

fn started(in_background: bool) -> EventBody {
    EventBody::SubagentStarted {
        call: "toolu_1".into(),
        subagent: Some("task_1".into()),
        kind: None,
        description: None,
        prompt: None,
        in_background,
    }
}

async fn record(session: &LiveSession, run: RunId, body: EventBody) {
    session
        .send_item(Item::Event {
            run,
            body: Box::new(body),
            raw: None,
            attachments: Vec::new(),
            seq: None,
            timing: None,
        })
        .await;
    flushed(session).await;
}

#[tokio::test]
async fn opening_a_child_by_its_call_follows_the_same_work_before_and_after_the_agent_names_it() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let run = RunId::new(1);
    let session = carried_on(&hub, &stand_in_worker(&hub), run);
    let phone = TranscriptsClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let mut early = follow(&phone, Some("toolu_1")).await;

    record(&session, run, started(true)).await;
    record(&session, run, within("task_1", text("child", "Found it."))).await;
    let mut late = follow(&phone, Some("toolu_1")).await;

    for child in [&mut early, &mut late] {
        let items = timeout(WAIT, async {
            loop {
                let Update::Value(delta) = child.next().await.unwrap() else { continue };
                match delta.change {
                    Change::Replace { newest, .. } if !newest.is_empty() => break newest,
                    Change::Patch { changed, .. } if !changed.is_empty() => break changed,
                    Change::Missing => panic!("the child must stay open while waiting for its launch"),
                    Change::Writing(_) | Change::Replace { .. } | Change::Covered | Change::Patch { .. } => {}
                }
            }
        })
        .await
        .unwrap();
        let [item] = &items[..] else { panic!("{items:?}") };
        assert_eq!((item.order.id.seq, item.order.position), (Seq::new(2), Place::FIRST));
        assert!(matches!(item.block(), Some(ContentBlock::Text { text, .. }) if text == "Found it."));
    }
}

async fn writes(session: &LiveSession, run: RunId, from: Option<&str>, text: &str) {
    let change = DeltaChange::Thinking { index: 0, text: text.into() };
    let delta = StreamDelta { run: Some(run), message_id: text.into(), subagent: from.map(Into::into), change };
    session.send_item(Item::Delta { run, delta }).await;
}

#[tokio::test]
async fn the_child_shows_only_its_own_writing_and_clears_it_when_the_parent_turn_ends() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let run = RunId::new(1);
    let session = carried_on(&hub, &stand_in_worker(&hub), run);
    record(&session, run, started(false)).await;
    writes(&session, run, Some("task_1"), "There's").await;
    writes(&session, run, None, "Waiting").await;
    flushed(&session).await;

    let phone = TranscriptsClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let parent = follow(&phone, None).await;
    let mut child = follow(&phone, Some("task_1")).await;
    for (watch, who) in [(&parent, None), (&child, Some("task_1"))] {
        let messages = &watch.initial.writing.as_ref().unwrap().tail.messages;
        let [message] = &messages[..] else { panic!("{messages:?}") };
        assert_eq!(message.subagent.as_ref().map(SubagentId::as_str), who);
    }

    record(&session, run, turn_ended(TurnOutcome::Cancelled)).await;

    timeout(WAIT, async {
        loop {
            if let Update::Value(delta) = child.next().await.unwrap() {
                match delta.change {
                    Change::Replace { writing: None, .. }
                    | Change::Patch { writing: None, .. }
                    | Change::Writing(None) => break,
                    Change::Missing => panic!("ending a turn shouldn't remove a child"),
                    Change::Writing(_) | Change::Replace { .. } | Change::Covered | Change::Patch { .. } => {}
                }
            }
        }
    })
    .await
    .unwrap();
}
