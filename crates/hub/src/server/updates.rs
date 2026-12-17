use protocol::client::updates::{HubUpdates, UpdateStatus};
use rrpc::{Context, Feed, Result};

use super::lists::List;
use super::rpc::Service;
use crate::hub::Hub;
use crate::store::Scan;

impl HubUpdates for Service {
    async fn current(&self, cx: Context) -> Result<Feed<UpdateStatus, UpdateStatus>> {
        self.list(cx, self.hub.updates.changes()).await
    }
}

impl List for UpdateStatus {
    type Change = Self;

    fn read(hub: &Hub, _scan: Scan) -> impl Future<Output = Result<(Self, Option<i64>)>> {
        std::future::ready(Ok((hub.updates.current(), None)))
    }

    fn through(&self) -> u64 {
        self.through.get()
    }

    fn changes(&self, next: &Self) -> Option<Self> {
        (self != next).then(|| next.clone())
    }
}

#[cfg(test)]
#[tokio::test]
async fn losing_registration_ends_an_update_watch_and_refuses_the_next_open() {
    use protocol::client::v7::ClientToHub;
    use protocol::model::{HubUpdate, Rev};
    use rrpc::Error;

    use super::tests::{WAIT, revocable_service};

    let dir = tempfile::tempdir().unwrap();
    let hub = crate::hub::tests::hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let method = ClientToHub::spec().method("HubUpdates.current").unwrap();
    for (at, error) in [(1, Error::Unauthorized), (2, Error::Unavailable)] {
        let (service, registration) = revocable_service(hub.clone(), &client);
        let cx = Context::incoming(method, std::time::Instant::now() + WAIT, None, &[], None, true).unwrap();
        let feed = service.current(cx.clone()).await.unwrap();
        let rrpc::Response::Feed { next: Some(mut next), .. } = feed.response().unwrap() else { panic!() };

        if error == Error::Unauthorized {
            registration.send_replace(true);
        } else {
            drop(registration);
        }
        hub.seed_hub_update(HubUpdate { looked_at_ms: at, problem: None, attempt: None, rev: Rev::default() })
            .await
            .unwrap();

        assert_eq!(tokio::time::timeout(WAIT, next()).await.unwrap().err(), Some(error));
        assert_eq!(service.current(cx).await.err(), Some(error));
    }
}

#[cfg(test)]
#[tokio::test]
async fn updates_enforce_the_open_deadline_and_survive_an_initial_wake_and_a_quiet_watch() {
    use std::task::{Poll, Waker};
    use std::time::Instant;

    use protocol::client::v7::ClientToHub;
    use protocol::model::{HubUpdate, Rev};

    use super::tests::{WAIT, revocable_service};

    let dir = tempfile::tempdir().unwrap();
    let hub = crate::hub::tests::hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let method = ClientToHub::spec().method("HubUpdates.current").unwrap();
    let cx = Context::incoming(method, Instant::now() + WAIT, None, &[], None, true).unwrap();
    let delayed = cx.clone().with_open_deadline(Instant::now());
    assert_eq!(service.current(delayed).await.err(), Some(rrpc::Error::Timeout));
    let update = |looked_at_ms| HubUpdate { looked_at_ms, problem: None, attempt: None, rev: Rev::default() };

    // Publish between registration and the initial read. The receiver still has that wake pending.
    let waiting = hub.updates.changes();
    hub.seed_hub_update(update(1)).await.unwrap();
    let feed = service.list::<UpdateStatus>(cx, waiting).await.unwrap();
    let rrpc::Response::Feed { initial, next: Some(mut next), .. } = feed.response().unwrap() else {
        panic!("expected an update watch")
    };
    assert_eq!(rrpc::decode::<UpdateStatus>(&initial).unwrap(), hub.updates.current());
    let mut delivery = next();
    if let Poll::Ready(result) = delivery.as_mut().poll(&mut std::task::Context::from_waker(Waker::noop())) {
        panic!("the initial update ended the wait with {:?}", result.err());
    }

    tokio::time::pause();
    tokio::time::advance(WAIT * 2).await;
    assert!(delivery.as_mut().poll(&mut std::task::Context::from_waker(Waker::noop())).is_pending());
    hub.seed_hub_update(update(2)).await.unwrap();
    let rrpc::Delivery::Value(bytes, through) = tokio::time::timeout(WAIT, delivery).await.unwrap().unwrap() else {
        panic!("expected the next update")
    };
    let latest = hub.updates.current();
    assert_eq!(through, latest.through.get());
    assert_eq!(rrpc::decode::<UpdateStatus>(&bytes).unwrap(), latest);
}
