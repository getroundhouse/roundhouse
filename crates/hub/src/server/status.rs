use std::sync::Arc;

use protocol::client::hub::{Hub, HubStatus, Nearby, NearbyOffer};
use rrpc::{Change, Context, Error, Feed, HandlerResult, Result};
use tokio::sync::watch;

use super::rpc::Service;
use crate::hub::Counted;

impl Hub for Service {
    fn restart(&self, cx: Context) -> impl Future<Output = HandlerResult<()>> {
        std::future::ready(self.process_request(&cx, crate::hub::Hub::request_restart))
    }

    fn shutdown(&self, cx: Context) -> impl Future<Output = HandlerResult<()>> {
        std::future::ready(self.process_request(&cx, |hub| hub.request_stop()))
    }

    fn status(&self, cx: Context) -> impl Future<Output = Result<Feed<HubStatus, HubStatus>>> {
        std::future::ready(self.status_feed(&cx))
    }

    async fn nearby(&self, cx: Context, offer: NearbyOffer) -> HandlerResult<Nearby> {
        self.access.authorize()?;
        let wire = self.paired.as_ref().ok_or(Error::Unsupported)?;
        let mut reply = Nearby { shared_network: true, peer_to_peer_wifi: false, enrolled: false };
        let check = match offer {
            NearbyOffer::MethodsOnly => return cx.reply(reply),
            NearbyOffer::Enroll => None,
            NearbyOffer::Check(check) => Some(check),
        };
        reply.enrolled = self.hub.enroll_discovery(wire, check, self.access.revoked()).await;
        cx.reply(reply)
    }
}

impl Service {
    /// A stream can already have been accepted when the key is revoked.
    fn process_request<T>(&self, cx: &Context, action: impl FnOnce(&Arc<crate::hub::Hub>) -> T) -> HandlerResult<T> {
        self.access.authorize()?;
        let _request = Counted::request(&self.hub);
        cx.reply(action(&self.hub))
    }

    fn status_feed(&self, cx: &Context) -> Result<Feed<HubStatus, HubStatus>> {
        self.access.authorize()?;
        if !cx.watching() {
            let current = self.hub.activity();
            let through = current.through.get();
            return Ok(Feed::new(current, through));
        }
        let mut readings = self.hub.watch_activity();
        let initial = readings.borrow_and_update().clone();
        let through = initial.through.get();
        Ok(Feed::new(initial, through).follow(Readings { readings, access: self.access.clone() }))
    }
}

struct Readings {
    readings: watch::Receiver<HubStatus>,
    access: crate::incoming::ClientAccess,
}

impl rrpc::FeedSource<HubStatus> for Readings {
    async fn next(&mut self) -> Result<Change<HubStatus>> {
        self.readings.changed().await.map_err(|_| Error::Disconnected)?;
        self.access.authorize()?;
        let value = self.readings.borrow_and_update().clone();
        Ok(Change::Value { through: value.through.get(), value })
    }
}
