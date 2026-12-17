use protocol::client::updates::{HubUpdates, UpdateStatus};
use rrpc::{Context, Error, Feed, Result};

use super::lists::List;
use super::rpc::Service;
use crate::hub::Hub;
use crate::incoming::ClientAccess;

impl HubUpdates for Service {
    async fn current(&self, cx: Context) -> Result<Feed<UpdateStatus, UpdateStatus>> {
        self.list(cx, self.hub.updates.changes()).await
    }
}

impl List for UpdateStatus {
    type Change = Self;

    fn read(hub: &Hub, access: &ClientAccess) -> impl Future<Output = Result<(Self, Option<i64>)>> {
        std::future::ready(access.authorize().map_err(|_| Error::Unauthorized).map(|()| (hub.updates.current(), None)))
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
async fn a_revoked_client_cannot_read_updates_even_before_the_connection_closes() {
    let dir = tempfile::tempdir().unwrap();
    let hub = crate::hub::tests::hub_in(dir.path());
    let (access, revoke) = ClientAccess::for_test("phone");
    revoke.send_replace(true);
    assert_eq!(UpdateStatus::read(&hub, &access).await, Err(Error::Unauthorized));
}

#[cfg(test)]
#[tokio::test]
async fn an_update_in_the_initial_read_does_not_restart_the_watch() {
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

    hub.seed_hub_update(update(2)).await.unwrap();
    let rrpc::Delivery::Value(bytes, through) = tokio::time::timeout(WAIT, delivery).await.unwrap().unwrap() else {
        panic!("expected the next update")
    };
    let latest = hub.updates.current();
    assert_eq!(through, latest.through.get());
    assert_eq!(rrpc::decode::<UpdateStatus>(&bytes).unwrap(), latest);
}
