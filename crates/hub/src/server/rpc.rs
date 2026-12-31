//! A listed client keeps its admission until the connection closes, across all streams.

use std::sync::Arc;

use connection_iroh::Connection;
use protocol::client::v7::{ClientToHub, ClientV7, HubToClient};
use protocol::model::ClientDevice;
use rrpc::{Error, Router};
use rrpc_iroh::Iroh;
use rrpc_runtime::{Compression, ConnectionBuilder, Limits, ServerDrain};
use tokio::time::{Instant, timeout_at};
use tracing::warn;

use crate::hub::{ActivityReports, ClientLink, Counted, Hub};
use crate::incoming::{AdmittedClient, ClientAccess, Endpoint};

#[derive(Clone)]
pub(super) struct Service {
    pub(super) hub: Arc<Hub>,
    pub(super) readers: Arc<super::readers::Readers>,
    pub(super) access: ClientAccess,
    pub(super) limits: Limits,
    /// Only a paired Client 7 connection can derive discovery keys.
    pub(super) paired: Option<Connection>,
    pub(super) activity: Arc<ActivityReports>,
    /// `None` where nothing can call the client back, as in a test.
    pub(super) link: Option<Arc<ClientLink>>,
    #[cfg(feature = "testing")]
    pub(super) pause: Option<super::seven::SevenPause>,
}

impl Service {
    #[cfg(feature = "testing")]
    pub(super) async fn wait_reply(&self, method: &'static str) {
        let wait = self.pause.as_ref().and_then(|pause| pause(method));
        if let Some(wait) = wait {
            wait.await;
        }
    }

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
    pub(crate) async fn read_until<T>(
        &self,
        until: std::time::Instant,
        read: impl Future<Output = T>,
    ) -> rrpc::Result<T> {
        self.authorize()?;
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
        self.authorize()?;
        // A ready result can win the last poll of a timeout.
        if Instant::now() >= deadline {
            return Err(Error::Timeout);
        }
        Ok(answer)
    }
}

pub(super) fn builder(transport: Iroh, endpoint: Endpoint, drain: ServerDrain) -> ConnectionBuilder<ClientV7> {
    let compression = match endpoint {
        Endpoint::Loopback => Compression::Plain,
        Endpoint::Relayed => Compression::Zstd,
    };
    rrpc_runtime::Connection::builder(transport)
        .with_limits(Limits::default())
        .with_compression(compression)
        .with_server_drain(drain)
}

/// `start` answers the client's calls with the router it's given.
pub(super) async fn client(
    hub: &Arc<Hub>,
    client: &AdmittedClient,
    connection: &Connection,
    start: impl FnOnce(Router) -> rrpc::Result<rrpc_runtime::Connection<ClientV7>>,
) {
    let in_use = hub.updates.clients.connection();
    let name = match client.endpoint {
        Endpoint::Loopback => hub.this_machine().await,
        Endpoint::Relayed => client.link.device_name.clone(),
    };
    let device = ClientDevice { id: client.link.device_id.clone(), name };
    let mut back = rrpc_runtime::Session::new(HubToClient::spec());
    let joined = hub.client_joined(device, client.access(), back.client());
    let service = Service {
        readers: Arc::default(),
        hub: hub.clone(),
        access: client.access(),
        limits: Limits::default(),
        paired: (client.endpoint == Endpoint::Relayed).then(|| connection.clone()),
        activity: in_use.reports.clone(),
        link: Some(joined.0.clone()),
        #[cfg(feature = "testing")]
        pause: None,
    };
    let mut revoked = client.revoked();
    let rpc = match start(ClientToHub::server(service)) {
        Ok(rpc) => rpc,
        Err(error) => {
            warn!(name: "rpc.failed", %error, protocol = rrpc::protocol_id::<ClientV7>(), "Could not serve a client connection");
            return;
        }
    };
    if let Err(error) = back.authenticated(rpc.channel()) {
        warn!(name: "rpc.uncallable", %error, "Could not call a client back");
    }
    let ended = tokio::select! {
        biased;
        Ok(_) = revoked.wait_for(|value| *value) => {
            // Send the refusal before the runtime tears down any pending replies.
            connection.close(protocol::dialing::REVOKED.into(), b"revoked");
            false
        }
        _ = connection.closed() => false,
        _ = rpc.closed() => true,
    };
    // A handler still draining must neither keep this connection in use, or its computer offered, nor put it back.
    drop((in_use, joined));
    back.end(Error::Disconnected);
    if !ended {
        rpc.closed().await;
    }
}
