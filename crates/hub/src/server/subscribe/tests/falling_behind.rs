use protocol::client::listed::Listed;
use protocol::client::{HubFrame, HubNotice};
use protocol::model::{Level, Rev};
use tokio::sync::{broadcast, mpsc};

use super::super::notices::forward;
use crate::server::Closer;

/// It's listed again rather than sent `Resync`.
#[tokio::test]
async fn a_subscription_that_falls_behind_is_sent_where_its_level_stands_again() {
    let (feed, behind) = broadcast::channel(2);
    let (frames, mut sent) = mpsc::channel(16);
    let notice =
        |rev| HubNotice::Project(protocol::model::Project { rev: Rev::new(rev), ..protocol::fixtures::project("r") });
    let records = protocol::model::Records { rev: Rev::new(5), ..Default::default() };
    // The feed holds 2, so it's left with 5 and 6 when it first reads.
    for rev in 1..=6 {
        feed.send(std::sync::Arc::new(notice(rev))).unwrap();
    }
    let listed = Listed::Hub(Box::new(records));
    let list = || std::future::ready(Ok(listed.clone()));

    let level = Level::Hub;
    drop(feed);
    forward(behind.into(), &level, 7, &frames, &Closer::default(), list).await;
    drop(frames);

    let mut frames = Vec::new();
    while let Some(queued) = sent.recv().await {
        frames.push(queued.frame);
    }
    let notice = |rev| HubFrame::Notice { subscription_id: 7, notice: notice(rev) };
    let expected = [HubFrame::Listed { subscription_id: 7, listed }, notice(5), notice(6)];
    assert_eq!(frames, expected);
}
