use protocol::client::HubFrame;
use protocol::model::{RunId, Seq};
use tokio::sync::mpsc;

use super::pump;
use crate::hub::tests::{hub_in, writing};
use crate::server::Outgoing;
use crate::server::tests::{the_chat, writes};

async fn frame(sent: &mut mpsc::Receiver<Outgoing>) -> Option<HubFrame> {
    sent.recv().await.map(|queued| queued.frame)
}

/// No delta says what changed, so the client is sent the tail again, whole.
#[tokio::test]
async fn a_subscriber_is_sent_the_tail_again_once_the_hub_reads_it_whole_from_a_worker() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let chat = the_chat(&hub).await;
    let (frames, mut sent) = mpsc::channel(8);
    tokio::spawn(pump(hub.clone(), chat.clone(), "s".into(), 1, Seq::FIRST, frames));
    let first = waiting::task::for_signal("initial tail frame", frame(&mut sent)).await;
    assert!(matches!(first, Some(HubFrame::Tail { ref tail, .. }) if tail.is_empty()), "{first:?}");

    writes(&chat, writing(RunId::new(1), "Reading the"));

    let next = waiting::task::for_signal("updated tail frame", frame(&mut sent)).await;
    let Some(HubFrame::Tail { tail, .. }) = next else { panic!("{next:?}") };
    assert_eq!(tail, writing(RunId::new(1), "Reading the"));
}
