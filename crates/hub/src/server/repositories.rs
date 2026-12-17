use protocol::client::repositories::{Repositories, Selections};
use rrpc::{Context, Feed, Result};

use super::lists::failure;
use super::rpc::Service;

impl Repositories for Service {
    fn selections(&self, cx: Context) -> impl Future<Output = Result<Feed<Selections, ()>>> {
        let registered = |service: &Service| service.access.authorize_registered().map_err(|e| failure(e.code));
        let service = self.clone();
        let deadline = cx.deadline();
        let bytes = self.limits.snapshot_bytes;
        let initial = async move {
            registered(&service)?;
            let read = service.hub.blocking(move |store| store.repository_selections(deadline, bytes));
            let list = service.read_until(deadline, read).await?.map_err(|e| failure(e.code))?;
            registered(&service)?;
            let through = list.through.get();
            Ok((list, through))
        };
        std::future::ready(registered(self).map(|()| Feed::deferred(initial)))
    }
}

#[cfg(test)]
mod tests {
    use std::task::{Poll, Waker};
    use std::time::Instant;

    use protocol::client::v7::ClientToHub;
    use rrpc::{Error, Response, Task};

    use super::*;
    use crate::hub::tests::hub_in;
    use crate::server::tests::{WAIT, revocable_service};

    fn scan(feed: Feed<Selections, ()>) -> Task<'static, (Vec<u8>, u64)> {
        let Response::Deferred { initial, next: None } = feed.response().unwrap() else { panic!() };
        initial
    }

    #[tokio::test]
    async fn only_a_current_device_can_take_a_finite_repository_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = hub.updates.clients.connection();
        let (service, revoke) = revocable_service(hub.clone(), &client);
        let name = "Repositories.selections";
        assert!(matches!(protocol::client_to_hub::ClientToHub::spec().method(name), Err(Error::Unsupported)));
        let method = ClientToHub::spec().method(name).unwrap();
        let context = |deadline| Context::incoming(method, deadline, None, &[], None, false).unwrap();
        let until = Instant::now() + WAIT;
        let expired = service.selections(context(Instant::now())).await.unwrap();
        assert_eq!(scan(expired).await, Err(Error::Timeout));

        let mut pending = scan(service.selections(context(until)).await.unwrap());
        {
            let _held = crate::store::tests::hold_reader(hub.store());
            let mut cx = std::task::Context::from_waker(Waker::noop());
            assert!(pending.as_mut().poll(&mut cx).is_pending());
            revoke.send_replace(true);
            assert_eq!(pending.as_mut().poll(&mut cx), Poll::Ready(Err(Error::Unauthorized)));
        }
        assert_eq!(service.selections(context(until)).await.err(), Some(Error::Unauthorized));

        let (old, connection) = revocable_service(hub.clone(), &client);
        let queued = scan(old.selections(context(until)).await.unwrap());
        let mut started = scan(old.selections(context(until)).await.unwrap());
        {
            let _held = crate::store::tests::hold_reader(hub.store());
            assert!(started.as_mut().poll(&mut std::task::Context::from_waker(Waker::noop())).is_pending());
            drop(connection);
        }
        let (replacement, _revoke) = revocable_service(hub, &client);
        assert_eq!(queued.await, Err(Error::Unavailable));
        assert_eq!(started.await, Err(Error::Unavailable));
        scan(replacement.selections(context(until)).await.unwrap()).await.unwrap();
    }
}
