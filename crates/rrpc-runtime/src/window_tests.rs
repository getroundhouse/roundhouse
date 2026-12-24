use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use rrpc::{Error, ProcessingError};

use crate::replay_tests::{RunsService, Worker, client, connect, pending, publish};
use crate::{Limits, Publishers};

#[tokio::test(start_paused = true)]
async fn retained_events_can_arrive_before_the_first_acknowledgement() {
    use rrpc::Event;

    use crate::Transport as _;
    use crate::frame::{Frame, Start};
    use crate::tests::LIMIT;

    let rpc = Publishers::new(4096, Limits::default());
    let first = publish(&rpc, 1);
    let second = publish(&rpc, 1);
    let third = publish(&rpc, 1);
    let link = connect(&rpc);
    let mut pipe = link.open().await.unwrap();
    let request = Start {
        direction: Worker::spec().direction.into(),
        name: "Runs.events".into(),
        input: rrpc::encode((1_u64,)).unwrap(),
        minimum: None,
        watching: true,
        remaining: Duration::from_secs(5),
        incremental: true,
    };
    pipe.write(request, LIMIT).await.unwrap();
    assert!(matches!(pipe.read::<Frame>(LIMIT).await.unwrap(), Frame::Accepted { through: 3, .. }));
    assert!(matches!(pipe.read::<Frame>(LIMIT).await.unwrap(), Frame::Page(_)));
    for expected in [first, second, third] {
        let frame = tokio::time::timeout(Duration::from_secs(1), pipe.read::<Frame>(LIMIT)).await.unwrap().unwrap();
        let Frame::Value(bytes, through) = frame else { panic!() };
        assert_eq!(through, expected.through);
        assert_eq!(rrpc::decode::<Event<String, u64>>(&bytes).unwrap().cursor(), expected);
    }
    pending(&rpc).await;
    pipe.write(first, LIMIT).await.unwrap();
    pending(&rpc).await;
    // Skipping an expected acknowledgement cannot release a later event.
    pipe.write(third, LIMIT).await.unwrap();
    assert!(matches!(pipe.read::<Frame>(LIMIT).await.unwrap(), Frame::Failed(Error::Malformed)));
    let (_session, api) = client(&rpc);
    let history = api.events(1).snapshot().await.unwrap();
    assert_eq!(history.after, first);
    assert_eq!(history.events.len(), 2);
    let mut watch = api.events(1).after(first).process_with(|_| async { Ok(()) }).watch().await.unwrap();
    assert_eq!(watch.cursor(), first);
    while watch.cursor().through < third.through {
        watch.next().await.unwrap();
    }
    assert_eq!(watch.cursor(), third);
    tokio::time::timeout(Duration::from_secs(1), rpc.flush()).await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_failed_handler_preserves_the_rest_of_a_pipelined_backlog_until_reopen() {
    let rpc = Publishers::new(1 << 20, Limits::default());
    let events: Vec<_> = (0..128).map(|_| publish(&rpc, 1)).collect();
    let committed = Arc::new(Mutex::new(Vec::new()));
    {
        let (_session, api) = client(&rpc);
        let rows = committed.clone();
        let mut watch = api
            .events(1)
            .process_with(move |event| {
                if event.position == 41 {
                    return std::future::ready(Err(Error::Unavailable));
                }
                rows.lock().push(event.cursor());
                std::future::ready(Ok(()))
            })
            .watch()
            .await
            .unwrap();
        let failure = loop {
            match watch.next().await {
                Ok(cursor) => assert!(cursor.through < 41),
                Err(error) => break error,
            }
        };
        assert_eq!(failure, ProcessingError::Handler { cursor: events[40], cause: Error::Unavailable });
    }
    assert_eq!(*committed.lock(), events[..40]);
    assert_eq!(rpc.retire(RunsService::events(1)), Err(Error::Conflict));
    pending(&rpc).await;

    let (_session, api) = client(&rpc);
    let saved = *committed.lock().last().unwrap();
    let rows = committed.clone();
    let mut watch = api
        .events(1)
        .after(saved)
        .process_with(move |event| {
            rows.lock().push(event.cursor());
            std::future::ready(Ok(()))
        })
        .watch()
        .await
        .unwrap();
    assert_eq!(watch.cursor(), saved);
    while watch.cursor().through < 128 {
        watch.next().await.unwrap();
    }
    assert_eq!(watch.cursor(), events[127]);
    assert_eq!(*committed.lock(), events);
    tokio::time::timeout(Duration::from_secs(1), rpc.flush()).await.unwrap().unwrap();
    rpc.retire(RunsService::events(1)).unwrap();
    let fresh = publish(&rpc, 1);
    assert_ne!(fresh.source.generation, saved.source.generation);
    assert_eq!(fresh.through, 1);
    pending(&rpc).await;
    let mut watch = api.events(1).process_with(|_| async { Ok(()) }).watch().await.unwrap();
    assert_eq!(watch.next().await.unwrap(), fresh);
    rpc.flush().await.unwrap();
}
