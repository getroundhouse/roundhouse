use protocol::client::updates::{Channel, HubUpdates, UpdateOutcome, UpdateRefusal, UpdateResult, UpdateStatus};
use rrpc::{Context, Feed, Result};

use super::lists::List;
use super::rpc::Service;
use crate::hub::Hub;
use crate::store::Scan;

impl HubUpdates for Service {
    async fn current(&self, cx: Context) -> Result<Feed<UpdateStatus, UpdateStatus>> {
        #[cfg(any(test, feature = "testing"))]
        if self.hub.updates.held_reads.send(()).is_ok() {
            self.hub.updates.held_reads.closed().await;
        }
        self.list(cx, self.hub.updates.changes()).await
    }

    fn update(&self, cx: Context) -> impl Future<Output = rrpc::HandlerResult<UpdateOutcome>> {
        let _request = crate::hub::Counted::request(&self.hub);
        let authorize = || self.access.authorize_registered();
        let failure = |e: protocol::client::ApiError| super::lists::failure(e.code);
        let outcome = self.hub.update_now(authorize).map_err(failure);
        std::future::ready(outcome.and_then(|outcome| {
            authorize().map_err(failure)?;
            cx.reply(outcome)
        }))
    }

    async fn set_channel(&self, cx: Context, channel: Channel) -> rrpc::HandlerResult<UpdateResult> {
        let outcome = self
            .hub
            .set_update_channel(self.access.clone(), cx.deadline(), channel)
            .await
            .map_err(|e| super::lists::failure(e.code))?
            .ok_or(rrpc::Error::Timeout)?;
        cx.reply(outcome)
    }

    async fn check(&self, cx: Context) -> rrpc::HandlerResult<UpdateResult> {
        self.access.registered()?;
        let checked = self.read_until(cx.deadline(), self.hub.check_for_updates()).await?;
        cx.reply(checked.ok_or(UpdateRefusal::NotManaged))
    }

    async fn check_and_update(&self, cx: Context) -> rrpc::HandlerResult<UpdateOutcome> {
        self.access.authorize_registered().map_err(|e| super::lists::failure(e.code))?;
        if let Some(outcome) = self.read_until(cx.deadline(), self.hub.refresh_for_update()).await? {
            return cx.reply(outcome);
        }
        self.update(cx).await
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
    use protocol::client::updates::{Check, Reading};
    use protocol::client::v7::ClientToHub;
    use rrpc::Error;

    use super::tests::{WAIT, revocable_service};

    let dir = tempfile::tempdir().unwrap();
    let hub = crate::hub::tests::hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let method = ClientToHub::spec().method("HubUpdates.current").unwrap();
    for (at, error) in [(1, Error::Unauthorized), (2, Error::Unavailable)] {
        let (service, registration) = revocable_service(hub.clone(), &client);
        let cx = Context::incoming(method, std::time::Instant::now() + WAIT, None, true).unwrap();
        let feed = service.current(cx.clone()).await.unwrap();
        let rrpc::Response::Feed { next: Some(mut next), .. } = feed.response().unwrap() else { panic!() };

        if error == Error::Unauthorized {
            registration.send_replace(true);
        } else {
            drop(registration);
        }
        hub.seed_hub_update(Check::Checked(Reading { at_ms: at, version: None }), None);

        assert_eq!(tokio::time::timeout(WAIT, next()).await.unwrap().err(), Some(error));
        assert_eq!(service.current(cx).await.err(), Some(error));
    }
}

#[cfg(test)]
#[tokio::test]
async fn updates_enforce_the_open_deadline_and_survive_an_initial_wake_and_a_quiet_watch() {
    use std::task::{Poll, Waker};
    use std::time::Instant;

    use protocol::client::updates::{Check, Reading};
    use protocol::client::v7::ClientToHub;

    use super::tests::{WAIT, revocable_service};

    let dir = tempfile::tempdir().unwrap();
    let hub = crate::hub::tests::hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let method = ClientToHub::spec().method("HubUpdates.current").unwrap();
    let cx = Context::incoming(method, Instant::now() + WAIT, None, true).unwrap();
    let delayed = cx.clone().with_open_deadline(Instant::now());
    assert_eq!(service.current(delayed).await.err(), Some(rrpc::Error::Timeout));
    let update = |at_ms| Check::Checked(Reading { at_ms, version: None });

    // Publish between registration and the initial read. The receiver still has that wake pending.
    let waiting = hub.updates.changes();
    hub.seed_hub_update(update(1), None);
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
    hub.seed_hub_update(update(2), None);
    let rrpc::Delivery::Value(bytes, through) = tokio::time::timeout(WAIT, delivery).await.unwrap().unwrap() else {
        panic!("expected the next update")
    };
    let latest = hub.updates.current();
    assert_eq!(through, latest.through.get());
    assert_eq!(rrpc::decode::<UpdateStatus>(&bytes).unwrap(), latest);
}

#[cfg(test)]
#[tokio::test]
async fn a_service_update_needs_the_original_registration() {
    use protocol::client::updates::{Check, Reading};
    use protocol::client::v7::ClientToHub;

    use super::tests::{WAIT, revocable_service};

    let dir = tempfile::tempdir().unwrap();
    let hub = crate::hub::tests::hub_in(dir.path());
    hub.updates.read_from(crate::UpdateFeed::unserved(), "1.0.0", dir.path().to_owned());
    hub.seed_hub_update(Check::Checked(Reading { at_ms: 1, version: Some("1.0.1".into()) }), None);
    let before = hub.updates.current();
    let method = ClientToHub::spec().method("HubUpdates.update").unwrap();
    for error in [rrpc::Error::Unauthorized, rrpc::Error::Unavailable] {
        let (caller, registration) = revocable_service(hub.clone(), &hub.updates.clients.connection());
        let cx = Context::incoming(method, std::time::Instant::now() + WAIT, None, false).unwrap();
        if error == rrpc::Error::Unauthorized {
            registration.send_replace(true);
        }
        drop(registration);
        assert_eq!(caller.update(cx).await.err(), Some(error));
        let check = ClientToHub::spec().method("HubUpdates.check_and_update").unwrap();
        let cx = Context::incoming(check, std::time::Instant::now() + WAIT, None, false).unwrap();
        assert_eq!(caller.check_and_update(cx).await.err(), Some(error));
        let check = ClientToHub::spec().method("HubUpdates.check").unwrap();
        let cx = Context::incoming(check, std::time::Instant::now() + WAIT, None, false).unwrap();
        assert_eq!(caller.check(cx).await.err(), Some(error));
        let set = ClientToHub::spec().method("HubUpdates.set_channel").unwrap();
        let cx = Context::incoming(set, std::time::Instant::now() + WAIT, None, false).unwrap();
        assert_eq!(caller.set_channel(cx, Channel::Edge).await.err(), Some(error));
        assert_eq!(hub.updates.current(), before);
    }
}
