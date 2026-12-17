//! A listed client keeps its admission until the connection closes, across all streams.

use std::sync::Arc;

use connection_iroh::{Connection, RecvStream, SendStream};
use protocol::client::admin_v1::{AdminV1, RecoveryV1};
use protocol::client::v7::{ClientToHub, ClientV7};
use rrpc::Profile;
use rrpc_iroh::Iroh;
use rrpc_runtime::{Compression, ConnectionBuilder, Limits};
use tracing::warn;

use crate::hub::Hub;
use crate::incoming::{AdmittedClient, ClientAccess, Endpoint};

pub(super) struct Service {
    pub(super) hub: Arc<Hub>,
    pub(super) access: ClientAccess,
    pub(super) limits: Limits,
    /// Only a paired Client 7 connection can derive discovery keys.
    pub(super) paired: Option<Connection>,
}

pub(super) async fn admin(
    hub: &Arc<Hub>,
    client: &AdmittedClient,
    connection: &Connection,
    first: (SendStream, RecvStream),
) {
    let service = super::admin::service(hub.clone(), client.revoked());
    let transport = Iroh::new(connection.clone()).with_accepted(first);
    let builder = rrpc_runtime::Connection::<RecoveryV1>::builder(transport).serve(AdminV1::server(service));
    serve(hub, client, connection, builder).await;
}

pub(super) async fn client(
    hub: &Arc<Hub>,
    client: &AdmittedClient,
    connection: &Connection,
    first: (SendStream, RecvStream),
) {
    let compression = match client.endpoint {
        Endpoint::Loopback => Compression::Plain,
        Endpoint::Relayed => Compression::Zstd,
    };
    let service = Service {
        hub: hub.clone(),
        access: client.access(),
        limits: Limits::default(),
        paired: (client.endpoint == Endpoint::Relayed).then(|| connection.clone()),
    };
    let transport = Iroh::new(connection.clone()).with_accepted(first);
    let builder = rrpc_runtime::Connection::<ClientV7>::builder(transport)
        .with_limits(service.limits)
        .with_compression(compression)
        .serve(ClientToHub::server(service));
    serve(hub, client, connection, builder).await;
}

async fn serve<P: Profile>(
    hub: &Arc<Hub>,
    client: &AdmittedClient,
    connection: &Connection,
    builder: ConnectionBuilder<P>,
) {
    let _in_use = hub.updates.clients.connection();
    let mut revoked = client.revoked();
    let rpc = match builder.start() {
        Ok(rpc) => rpc,
        Err(error) => {
            warn!(name: "rpc.failed", %error, protocol = P::WIRE.id(), "Could not serve a client connection");
            return;
        }
    };
    tokio::select! {
        biased;
        _ = revoked.wait_for(|value| *value) => {}
        _ = rpc.closed() => return,
    }
    // Send the refusal before the runtime tears down any pending replies.
    connection.close(protocol::dialing::REVOKED.into(), b"revoked");
    rpc.closed().await;
}
