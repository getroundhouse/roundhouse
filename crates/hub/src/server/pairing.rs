use protocol::client::pairing::{Pairing, PairingId, StartOutcome, Status, StatusRefusal};
use protocol::model::DeviceId;
use protocol::pairing::Device;
use rrpc::{Admission, Change, Context, Error, Feed, HandlerResult, Result};

use super::lists::failure;
use super::rpc::Service;
use crate::hub::Counted;

impl Pairing for Service {
    async fn start(&self, cx: Context) -> HandlerResult<StartOutcome> {
        let _count = Counted::request(&self.hub);
        cx.reply(self.hub.pairing_start(&self.access).await.map_err(|e| failure(e.code))?)
    }

    async fn paired(&self, cx: Context) -> HandlerResult<Vec<Device>> {
        let devices = self.read_until(cx.deadline(), self.hub.device_list()).await?;
        cx.reply(devices.map_err(|e| failure(e.code))?)
    }

    async fn revoke(&self, cx: Context, id: DeviceId) -> HandlerResult<()> {
        self.hub.revoke_device(&self.access, id).await.map_err(|e| failure(e.code))?;
        cx.reply(())
    }

    fn status(&self, cx: Context, id: PairingId) -> impl Future<Output = Result<StatusFeed>> {
        std::future::ready(self.pairing_status(&cx, &id))
    }
}

type StatusFeed = Admission<Feed<Status, Status>, StatusRefusal>;

impl Service {
    fn pairing_status(&self, cx: &Context, id: &PairingId) -> Result<StatusFeed> {
        let count = Counted::request(&self.hub);
        self.access.authorize().map_err(|_| Error::Unauthorized)?;
        let Some((current, waiting)) = self.hub.pairing_status(id) else {
            return Ok(Admission::Refused(StatusRefusal::UnknownOrExpired));
        };
        // The only positions within one invitation are waiting and finished.
        match current {
            Status::Expired => return Ok(Admission::Refused(StatusRefusal::UnknownOrExpired)),
            Status::Paired(_) => return Ok(Admission::Accepted(Feed::new(current, 1))),
            Status::Waiting { .. } => {}
        }
        let feed = Feed::new(current, 0);
        if !cx.watching() {
            return Ok(Admission::Accepted(feed));
        }
        // A pending wait keeps an idle restart from erasing the invitation.
        let mut next = Some((waiting, self.access.clone(), count));
        Ok(Admission::Accepted(feed.follow(move || {
            let next = next.take();
            async move {
                let Some((waiting, access, _count)) = next else { return std::future::pending().await };
                let value = waiting.finish().await;
                access.authorize().map_err(|_| Error::Unauthorized)?;
                Ok(Change::Value { value, through: 1 })
            }
        })))
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::pairing::Invitation;
    use protocol::client::v7::ClientToHub;
    use rrpc::{Delivery, Response};
    use tokio::sync::watch;

    use super::*;
    use crate::clock::Clock;
    use crate::hub::Hub;
    use crate::hub::doubles::in_memory_hub;
    use crate::server::tests::{WAIT, revocable_service};

    async fn service() -> (Service, watch::Sender<bool>) {
        let hub = Hub::in_memory(in_memory_hub(Clock::fixed(10_000))).await.unwrap();
        let client = hub.updates.clients.connection();
        revocable_service(hub, &client)
    }

    fn context(name: &str, watching: bool) -> Context {
        let method = ClientToHub::spec().method(name).unwrap();
        Context::incoming(method, std::time::Instant::now() + WAIT, None, watching).unwrap()
    }

    async fn start(service: &Service) -> Invitation {
        let reply = service.start(context("Pairing.start", false)).await.unwrap().into_reply().unwrap();
        let StartOutcome::Created(invitation) = reply else { panic!("no invitation") };
        invitation
    }

    async fn follow(service: &Service, invitation: &Invitation) -> rrpc::Source {
        let feed = service.status(context("Pairing.status", true), invitation.id.clone()).await.unwrap();
        let Admission::Accepted(feed) = feed else { panic!("watch refused") };
        let Response::Feed { ack: None, initial, through: 0, next: Some(next) } = feed.response().unwrap() else {
            panic!("missing watch")
        };
        assert_eq!(
            rrpc::decode::<Status>(&initial).unwrap(),
            Status::Waiting { expires_at_ms: invitation.expires_at_ms }
        );
        next
    }

    #[tokio::test]
    async fn pairing_between_the_baseline_and_the_first_read_reaches_the_watcher() {
        let (service, _access) = service().await;
        let invitation = start(&service).await;
        let mut next = follow(&service, &invitation).await;
        let (winner, _) = service.hub.pair_by_key(&invitation.link.code, "Phone", "phone", None).await.unwrap();

        let Delivery::Value(bytes, 1) = tokio::time::timeout(WAIT, next()).await.unwrap().unwrap() else {
            panic!("missing terminal status")
        };
        assert_eq!(rrpc::decode::<Status>(&bytes).unwrap(), Status::Paired(winner));
        assert_eq!(service.hub.pairing_watchers(), 0);
        assert_eq!(service.hub.status().requests, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn an_unused_invitation_expires_without_traffic_and_then_refuses_new_readers() {
        let (service, _access) = service().await;
        let invitation = start(&service).await;
        let mut next = follow(&service, &invitation).await;
        let life_ms = u64::try_from(invitation.expires_at_ms - service.hub.now_ms()).unwrap();
        let until = std::time::Duration::from_millis(life_ms);
        assert_eq!(service.hub.status().requests, 1);

        let Delivery::Value(bytes, 1) = tokio::time::timeout(until + WAIT, next()).await.unwrap().unwrap() else {
            panic!("missing terminal status")
        };
        assert_eq!(rrpc::decode::<Status>(&bytes).unwrap(), Status::Expired);
        assert_eq!(service.hub.pairing_watchers(), 0);
        assert_eq!(service.hub.status().requests, 0);
        let late = service.status(context("Pairing.status", true), invitation.id).await.unwrap();
        assert!(matches!(late, Admission::Refused(StatusRefusal::UnknownOrExpired)));
    }

    #[tokio::test]
    async fn dropping_the_watch_releases_the_idle_check_and_leaves_the_invitation_valid() {
        let (service, _access) = service().await;
        let invitation = start(&service).await;
        let mut next = follow(&service, &invitation).await;
        assert!(!service.hub.status().is_idle());
        {
            let _stopping = Counted::request(&service.hub);
            assert_eq!(service.hub.shutdown_if_idle().unwrap_err().code, protocol::client::ErrorCode::Conflict);
        }
        drop(next());
        assert!(service.hub.status().is_idle());
        assert_eq!(service.hub.status().requests, 0);
        service.hub.pair_by_key(&invitation.link.code, "Phone", "phone", None).await.unwrap();
        let _stopping = Counted::request(&service.hub);
        service.hub.shutdown_if_idle().unwrap();
    }

    #[tokio::test]
    async fn losing_the_reply_after_admission_does_not_interrupt_removal() {
        let (service, _access) = service().await;
        let invitation = start(&service).await;
        let (device, _) = service.hub.pair_by_key(&invitation.link.code, "Other", "other", None).await.unwrap();
        let (_link, mut revoked) = service.hub.admit_listed("other").await.unwrap();
        {
            let mut removal = std::pin::pin!(service.revoke(context("Pairing.revoke", false), device.id));
            assert!(removal.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
            assert_eq!(service.hub.status().requests, 1);
        }

        tokio::time::timeout(WAIT, revoked.wait_for(|value| *value)).await.unwrap().unwrap();
        let _finished = tokio::time::timeout(WAIT, service.hub.remote.changing.lock()).await.unwrap();
        assert!(service.hub.device_list().await.unwrap().is_empty());
        assert_eq!(service.hub.status().requests, 0);
    }

    #[tokio::test]
    async fn a_caller_revoked_while_waiting_to_remove_a_device_cannot_manage_it() {
        let (service, revoke) = service().await;
        let invitation = start(&service).await;
        let (device, _) = service.hub.pair_by_key(&invitation.link.code, "Other", "other", None).await.unwrap();
        let changing = service.hub.remote.changing.lock().await;
        let mut removal = std::pin::pin!(service.revoke(context("Pairing.revoke", false), device.id.clone()));
        assert!(removal.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());

        revoke.send_replace(true);
        drop(changing);

        assert_eq!(removal.await.err(), Some(Error::Unauthorized));
        assert_eq!(service.paired(context("Pairing.paired", false)).await.err(), Some(Error::Unauthorized));
        assert_eq!(service.hub.device_list().await.unwrap()[0].id, device.id);
        assert_eq!(service.hub.status().requests, 0);
    }

    #[tokio::test]
    async fn revocation_prevents_reading_the_result_even_if_the_connection_is_still_open() {
        let (service, revoke) = service().await;
        let invitation = start(&service).await;
        let mut next = follow(&service, &invitation).await;
        revoke.send_replace(true);
        service.hub.pair_by_key(&invitation.link.code, "Phone", "phone", None).await.unwrap();

        assert_eq!(tokio::time::timeout(WAIT, next()).await.unwrap().err(), Some(Error::Unauthorized));
        assert_eq!(service.hub.pairing_watchers(), 0);
        assert_eq!(service.hub.status().requests, 0);
        let read = service.status(context("Pairing.status", true), invitation.id).await;
        assert_eq!(read.err(), Some(Error::Unauthorized));
        assert_eq!(service.start(context("Pairing.start", false)).await.err(), Some(Error::Unauthorized));
    }
}
