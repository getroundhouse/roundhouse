use std::sync::Arc;

use connection_iroh::{Connection, RecvStream, SendStream};
use protocol::client::HubStatus;
use protocol::client::admin_v1::{Admin, AdminV1, RecoveryV1};
use rrpc::{Context, Error, HandlerResult};
use rrpc_iroh::Iroh;
use tokio::sync::watch;
use tracing::warn;

use crate::hub::{Counted, Hub};
use crate::incoming::AdmittedClient;

/// Every stream is one ordinary call. Closing even the first leaves admission and revocation with the connection.
pub(super) async fn serve(
    hub: &Arc<Hub>,
    client: &AdmittedClient,
    connection: &Connection,
    first: (SendStream, RecvStream),
) {
    let _in_use = hub.updates.clients.connection();
    let mut revoked = client.revoked();
    let service = Service { hub: hub.clone(), revoked: revoked.clone() };
    let transport = Iroh::new(connection.clone()).with_accepted(first);
    let builder = rrpc_runtime::Connection::<RecoveryV1>::builder(transport);
    let admin = match builder.serve(AdminV1::server(service)).start() {
        Ok(admin) => admin,
        Err(error) => {
            warn!(name: "admin.failed", %error, "Could not serve an admin connection");
            return;
        }
    };
    tokio::select! {
        biased;
        _ = revoked.wait_for(|value| *value) => {}
        _ = admin.closed() => return,
    }
    // Send the refusal before the runtime tears down any pending replies.
    connection.close(protocol::dialing::REVOKED.into(), b"revoked");
    admin.closed().await;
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
