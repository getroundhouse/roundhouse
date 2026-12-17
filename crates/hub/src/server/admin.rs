use std::sync::Arc;

use protocol::client::HubStatus;
use protocol::client::admin_v1::Admin;
use rrpc::{Context, Error, HandlerResult};
use tokio::sync::watch;

use crate::hub::{Counted, Hub};

pub(super) fn service(hub: Arc<Hub>, revoked: watch::Receiver<bool>) -> impl Admin {
    Service { hub, revoked }
}

struct Service {
    hub: Arc<Hub>,
    revoked: watch::Receiver<bool>,
}

impl Service {
    /// A stream can already have been accepted when the key is revoked.
    fn answer<T>(&self, cx: &Context, action: impl FnOnce(&Arc<Hub>) -> T) -> HandlerResult<T> {
        if *self.revoked.borrow() {
            return Err(Error::Unauthorized);
        }
        let _request = Counted::request(&self.hub);
        cx.reply(action(&self.hub))
    }
}

impl Admin for Service {
    fn inspect(&self, cx: Context) -> impl Future<Output = HandlerResult<HubStatus>> {
        std::future::ready(self.answer(&cx, |hub| hub.status()))
    }

    fn restart(&self, cx: Context) -> impl Future<Output = HandlerResult<()>> {
        // This request leaves the count as soon as the handler returns.
        std::future::ready(self.answer(&cx, |hub| hub.request_restart(0)))
    }

    fn shutdown(&self, cx: Context) -> impl Future<Output = HandlerResult<()>> {
        std::future::ready(self.answer(&cx, |hub| hub.request_stop()))
    }
}
