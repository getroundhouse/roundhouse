use protocol::client::HubFrame;
use protocol::model::{RunId, Seq};
use tokio::sync::mpsc;

use super::pump;
use crate::hub::tests::{carried_on, hub_in, stand_in_worker, writing};
use crate::server::Outgoing;
use crate::server::tests::WAIT;
use crate::session::Item;

async fn frame(sent: &mut mpsc::Receiver<Outgoing>) -> Option<HubFrame> {
    sent.recv().await.map(|queued| queued.frame)
}

/// No delta says what changed, so the client is sent the tail again, whole.
#[tokio::test]
async fn a_subscriber_is_sent_the_tail_again_once_the_hub_takes_what_a_worker_kept() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let session = carried_on(&hub, &stand_in_worker(&hub), RunId::new(1));
    let (frames, mut sent) = mpsc::channel(8);
    let live = session.subscribe();
    tokio::spawn(pump(hub.clone(), session.clone(), "s".into(), 1, Seq::FIRST, live, frames));
    let first = tokio::time::timeout(WAIT, frame(&mut sent)).await.unwrap();
    assert!(matches!(first, Some(HubFrame::Tail { ref tail, .. }) if tail.is_empty()), "{first:?}");

    session.send_item(Item::Tail { run: RunId::new(1), tail: writing(RunId::new(1), "Reading the") }).await;

    let next = tokio::time::timeout(WAIT, frame(&mut sent)).await.unwrap();
    let Some(HubFrame::Tail { tail, .. }) = next else { panic!("{next:?}") };
    assert_eq!(tail, writing(RunId::new(1), "Reading the"));
}
