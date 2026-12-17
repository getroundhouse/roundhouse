use std::sync::Arc;

use protocol::client::hub::{Hub, HubStatus};
use rrpc::{Change, Context, Error, Feed, Result};
use tokio::sync::Mutex;

use super::rpc::Service;

impl Hub for Service {
    fn status(&self, cx: Context) -> impl Future<Output = Result<Feed<HubStatus, HubStatus>>> {
        std::future::ready(self.status_feed(&cx))
    }
}

impl Service {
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
