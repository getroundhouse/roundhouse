use std::sync::Arc;
use std::task::Waker;
use std::time::Instant;

use protocol::client::transcripts::{Search, SearchOutcome, Transcripts};
use protocol::client::v7::ClientToHub;
use rrpc::{Context, Error};
use tokio::sync::oneshot;

use super::{WAIT, revocable_service};
use crate::hub::tests::hub_in;

pub(in crate::server) fn context(name: &str, deadline: Instant) -> Context {
    let method = ClientToHub::spec().method(name).unwrap();
    Context::incoming(method, deadline, None, false).unwrap()
}

pub(in crate::server) fn search(text: &str) -> Search {
    Search { query: text.into(), scope: protocol::client::log::TranscriptScope::default() }
}

#[tokio::test]
async fn abandoned_scans_release_the_queue_at_once_but_the_finder_only_when_they_exit() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let cx = || context("Transcripts.search", Instant::now() + WAIT);
    let (started, running) = oneshot::channel();
    let (finish, gate) = std::sync::mpsc::channel();
    let (left, stopped) = oneshot::channel();
    let mut first = Box::pin(service.transcript_read(cx(), move |_, scan| {
        started.send(scan.active()).unwrap();
        gate.recv_timeout(WAIT).unwrap();
        left.send(scan.owner_dropped()).unwrap();
        Ok(())
    }));
    let mut task = std::task::Context::from_waker(Waker::noop());
    assert!(first.as_mut().poll(&mut task).is_pending());
    assert!(waiting::task::for_signal("the blocking scan", running).await.unwrap());
    drop(first);
    assert!(hub.palette_scan.try_lock().is_err());

    let capacity = hub.palette_queue.available_permits();
    let waiting = Arc::new(());
    let mut queued = Vec::new();
    for _ in 0..capacity {
        let token = waiting.clone();
        let mut read = Box::pin(service.transcript_read(cx(), move |_, _| Ok(token)));
        assert!(read.as_mut().poll(&mut task).is_pending());
        queued.push(read);
    }
    let next = || service.search(cx(), search("plan"));
    assert_eq!(next().await.err(), Some(Error::Overloaded));
    assert_eq!(Arc::strong_count(&waiting), capacity + 1);
    drop(queued);
    assert_eq!(Arc::strong_count(&waiting), 1, "no queued closure went to the blocking pool");
    assert_eq!(hub.palette_queue.available_permits(), capacity);

    finish.send(()).unwrap();
    assert!(waiting::task::for_signal("the scan to stop", stopped).await.unwrap());
    assert!(matches!(next().await.unwrap().into_reply().unwrap(), SearchOutcome::Found { .. }));
}
