use std::sync::Arc;

use connection_iroh::{Connection, RecvStream, SendStream};
use protocol::client::HubStatus;
use protocol::client::admin_v1::{Admin, AdminV1, FRAME_BYTES};
use rrpc::{Context, Error, HandlerResult};
use rrpc_runtime::{Compression, Limits, Server};
use tokio::sync::watch;
use tokio::task::JoinSet;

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
    let limits = Limits { frame_bytes: FRAME_BYTES, ..Limits::default() };
    let service = Service { hub: hub.clone(), revoked: revoked.clone() };
    let server = Server::new(AdminV1::server(service), limits);
    let mut calls = JoinSet::new();
    calls.spawn(call(server.clone(), first, limits));
    loop {
        tokio::select! {
            biased;
            _ = revoked.wait_for(|value| *value) => {
                connection.close(protocol::dialing::REVOKED.into(), b"revoked");
                break;
            }
            _ = connection.closed() => break,
            Some(_) = calls.join_next(), if !calls.is_empty() => {}
            pair = connection.accept_bi(), if calls.len() < limits.calls => {
                let Ok(pair) = pair else { break };
                calls.spawn(call(server.clone(), pair, limits));
            }
        }
    }
    calls.shutdown().await;
}

async fn call(server: Server, (send, mut recv): (SendStream, RecvStream), limits: Limits) {
    let mut prefix = [0; rrpc_iroh::PREFIX.len()];
    let read = tokio::time::timeout(limits.io_timeout, recv.read_exact(&mut prefix)).await;
    if matches!(read, Ok(Ok(()))) && prefix == rrpc_iroh::PREFIX {
        let _ = rrpc_iroh::serve_stream(server, send, recv, Compression::Plain).await;
    }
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
