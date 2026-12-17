//! A listed client keeps its admission until the connection closes, across all streams.

use std::sync::Arc;

use connection_iroh::{Connection, RecvStream, SendStream};
use protocol::client::admin_v1::{AdminV1, RecoveryV1};
use protocol::client::v7::{ClientToHub, ClientV7};
use rrpc::{Error, Profile};
use rrpc_iroh::Iroh;
use rrpc_runtime::{Compression, ConnectionBuilder, Limits};
use tokio::time::{Instant, timeout_at};
use tracing::warn;

use crate::hub::{ActivityReports, Counted, Hub, InUse};
use crate::incoming::{AdmittedClient, ClientAccess, Endpoint};

#[derive(Clone)]
pub(super) struct Service {
    pub(super) hub: Arc<Hub>,
    pub(super) access: ClientAccess,
    pub(super) limits: Limits,
    /// Only a paired Client 7 connection can derive discovery keys.
    pub(super) paired: Option<Connection>,
    pub(super) activity: Arc<ActivityReports>,
}

impl Service {
    pub(super) async fn read_until<T>(
        &self,
        until: std::time::Instant,
        read: impl Future<Output = T>,
    ) -> rrpc::Result<T> {
        let _count = Counted::request(&self.hub);
        self.access.read_until(until, read).await
    }
}

impl ClientAccess {
    pub(super) async fn read_until<T>(
        &self,
        until: std::time::Instant,
        read: impl Future<Output = T>,
    ) -> rrpc::Result<T> {
        self.authorize().map_err(|_| Error::Unauthorized)?;
        let deadline = Instant::from_std(until);
        if Instant::now() >= deadline {
            return Err(Error::Timeout);
        }
        let mut revoked = self.revoked().clone();
        let answer = tokio::select! {
            biased;
            Ok(_) = revoked.wait_for(|value| *value) => return Err(Error::Unauthorized),
            answer = timeout_at(deadline, read) => answer.map_err(|_| Error::Timeout)?,
        };
        self.authorize().map_err(|_| Error::Unauthorized)?;
        // A ready result can win the last poll of a timeout.
        if Instant::now() >= deadline {
            return Err(Error::Timeout);
        }
        Ok(answer)
    }
}

pub(super) async fn admin(
    hub: &Arc<Hub>,
    client: &AdmittedClient,
    connection: &Connection,
    first: (SendStream, RecvStream),
) {
    let in_use = hub.updates.clients.connection();
    let service = super::admin::service(hub.clone(), client.revoked());
    let transport = Iroh::new(connection.clone()).with_accepted(first);
    let builder = rrpc_runtime::Connection::<RecoveryV1>::builder(transport).serve(AdminV1::server(service));
    serve(client, connection, builder, in_use).await;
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
    let in_use = hub.updates.clients.connection();
    let service = Service {
        hub: hub.clone(),
        access: client.access(),
        limits: Limits::default(),
        paired: (client.endpoint == Endpoint::Relayed).then(|| connection.clone()),
        activity: in_use.reports.clone(),
    };
    let transport = Iroh::new(connection.clone()).with_accepted(first);
    let builder = rrpc_runtime::Connection::<ClientV7>::builder(transport)
        .with_limits(service.limits)
        .with_compression(compression)
        .serve(ClientToHub::server(service));
    serve(client, connection, builder, in_use).await;
}

async fn serve<P: Profile>(
    client: &AdmittedClient,
    connection: &Connection,
    builder: ConnectionBuilder<P>,
    in_use: InUse,
) {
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
        Ok(_) = revoked.wait_for(|value| *value) => {
            // Send the refusal before the runtime tears down any pending replies.
            connection.close(protocol::dialing::REVOKED.into(), b"revoked");
        }
        _ = connection.closed() => {}
        _ = rpc.closed() => return,
    }
    // A handler still draining must neither keep this connection in use nor put it back.
    drop(in_use);
    rpc.closed().await;
}
