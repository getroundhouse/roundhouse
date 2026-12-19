use std::sync::Arc;

use protocol::client::hub::{Hub, HubStatus, Nearby, NearbyOffer};
use rrpc::{Change, Context, Error, Feed, HandlerResult, Result};
use tokio::sync::Mutex;

use super::rpc::Service;
use crate::hub::Counted;

impl Hub for Service {
    fn inspect(&self, cx: Context) -> impl Future<Output = HandlerResult<protocol::client::HubStatus>> {
        std::future::ready(self.process_request(&cx, |hub| hub.status()))
    }

    fn restart(&self, cx: Context) -> impl Future<Output = HandlerResult<()>> {
        std::future::ready(self.process_request(&cx, |hub| hub.request_restart(0)))
    }

    fn shutdown(&self, cx: Context) -> impl Future<Output = HandlerResult<()>> {
        std::future::ready(self.process_request(&cx, |hub| hub.request_stop()))
    }

    fn status(&self, cx: Context) -> impl Future<Output = Result<Feed<HubStatus, HubStatus>>> {
        std::future::ready(self.status_feed(&cx))
    }

    async fn nearby(&self, cx: Context, offer: NearbyOffer) -> HandlerResult<Nearby> {
        self.access.authorize().map_err(|_| Error::Unauthorized)?;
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
        self.access.authorize().map_err(|_| Error::Unauthorized)?;
        let _request = Counted::request(&self.hub);
        cx.reply(action(&self.hub))
    }

    fn status_feed(&self, cx: &Context) -> Result<Feed<HubStatus, HubStatus>> {
        self.access.authorize().map_err(|_| Error::Unauthorized)?;
        if !cx.watching() {
            let current = self.hub.activity();
            let through = current.through.get();
            return Ok(Feed::new(current, through));
        }
        let mut readings = self.hub.watch_activity();
        let initial = readings.borrow_and_update().clone();
        let through = initial.through.get();
        let readings = Arc::new(Mutex::new(readings));
        let access = self.access.clone();
        Ok(Feed::new(initial, through).follow(move || {
            let (readings, access) = (readings.clone(), access.clone());
            async move {
                let mut readings = readings.lock().await;
                readings.changed().await.map_err(|_| Error::Disconnected)?;
                access.authorize().map_err(|_| Error::Unauthorized)?;
                let value = readings.borrow_and_update().clone();
                Ok(Change::Value { through: value.through.get(), value })
            }
        }))
    }
}
