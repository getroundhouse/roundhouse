use std::sync::Arc;

use client_endpoint::{Closer, not_listed};
use protocol::client::v7::ClientV7;
use rrpc::Error;
use rrpc_iroh::Iroh;
use rrpc_runtime::{Compression, Connection};

use crate::wire::runtime;

/// Start one negotiated connection without opening a stream. The host opens a fresh
/// session on redial, so watches on this one should never wait for a replacement.
pub fn start_v7(
    wire: connection_iroh::Connection,
    endpoint: Closer,
    send: Compression,
) -> client_core::Result<Arc<Connection<ClientV7>>> {
    let executor = runtime()?;
    let rpc =
        Connection::builder(Iroh::new(wire.clone())).with_compression(send).start_on(executor.handle().clone())?;
    let rpc = Arc::new(rpc);
    let owner = Arc::downgrade(&rpc);
    executor.spawn(async move {
        let reason = wire.closed().await;
        if let Some(rpc) = owner.upgrade() {
            rpc.close(if not_listed(&reason) { Error::Unauthorized } else { Error::Disconnected });
        }
        endpoint.close().await;
    });
    Ok(rpc)
}
