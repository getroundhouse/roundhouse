//! Both client protocols and admin use the same registration and revocation lifetime.

use std::sync::Arc;
use std::time::Duration;

use connection_iroh::Connection;
use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::ClientProtocol;
use protocol::model::DeviceId;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::watch;

use super::Endpoint;
use super::routing::CLOSED_WITHIN;
use crate::hub::{Counted, Hub};
use crate::remote::DeviceLink;
use crate::retries::digest;
use crate::server;
use crate::store::operations::Operation;

/// How long a client that has dialed over iroh has to open its stream, which a client does as it connects.
const STREAM_WITHIN: Duration = Duration::from_secs(10);

pub(crate) struct AdmittedClient {
    pub(crate) endpoint: Endpoint,
    pub(crate) link: DeviceLink,
    revoked: watch::Receiver<bool>,
    pub(crate) counted: Option<Counted>,
}

#[derive(Clone)]
pub(crate) struct ClientAccess {
    pub key: DeviceId,
    revoked: watch::Receiver<bool>,
}

impl ClientAccess {
    pub(crate) fn operation(&self, request: &rrpc::Operation) -> Result<Operation, ApiError> {
        self.authorize_registered()?;
        let id = request.id();
        Ok(Operation::new(
            digest(&(&self.key, request.method(), id.key()))?,
            digest(&(id.issued_ms(), request.input()))?,
        )
        .issued(id.issued_ms()))
    }

    pub(crate) fn authorize(&self) -> Result<(), ApiError> {
        if *self.revoked.borrow() {
            return Err(ApiError::new(ErrorCode::Unauthorized, "This device no longer has access."));
        }
        Ok(())
    }

    /// A queued edit needs its original connection until the writer admits it. The registry owns the
    /// only sender, so a closed channel means that registration ended, even if the device reconnects.
    pub(crate) fn authorize_registered(&self) -> Result<(), ApiError> {
        self.authorize()?;
        if self.revoked.is_closed() {
            return Err(ApiError::new(ErrorCode::Unavailable, "connection closed"));
        }
        Ok(())
    }

    pub(crate) fn revoked(&self) -> &watch::Receiver<bool> {
        &self.revoked
    }

    /// Keep the sender until disconnect. Set it to true to revoke access.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn for_test(key: &str) -> (Self, watch::Sender<bool>) {
        let (revoke, revoked) = watch::channel(false);
        (Self { key: key.into(), revoked }, revoke)
    }
}

impl AdmittedClient {
    pub(crate) fn access(&self) -> ClientAccess {
        ClientAccess { key: self.link.device_id.clone(), revoked: self.revoked() }
    }

    /// Check the list again while registering for revocation. The key can have been removed since the handshake.
    async fn listed(hub: &Arc<Hub>, key: &str, endpoint: Endpoint) -> Option<Self> {
        let (link, revoked) = hub.admit_listed(key).await.ok()?;
        Some(Self { endpoint, link, revoked, counted: Some(Counted::client(hub)) })
    }

    pub(crate) fn revoked(&self) -> watch::Receiver<bool> {
        self.revoked.clone()
    }

    async fn disconnected(self, hub: &Hub) {
        hub.device_disconnected(&self.link).await;
    }

    pub(crate) async fn serve_local(
        mut self,
        hub: Arc<Hub>,
        read: impl AsyncRead + Unpin,
        write: impl AsyncWrite + Unpin + Send + 'static,
    ) {
        server::serve_local(hub.clone(), read, write, &mut self).await;
        self.disconnected(&hub).await;
    }

    #[cfg(test)]
    pub(crate) fn for_test(hub: &Arc<Hub>) -> Self {
        let (link, revoked) = hub.remote.connected("a-test-key".into(), "test".into());
        Self { endpoint: Endpoint::Loopback, link, revoked, counted: Some(Counted::client(hub)) }
    }
}

/// Serves the client protocol over a stream from a client on the hub's machine, which is the device `key` is, as the
/// loopback endpoint serves one it admits by `key`. One whose key isn't listed is closed at once, and revoking the
/// key closes it.
pub async fn serve_stream(
    hub: Arc<Hub>,
    key: &str,
    read: impl AsyncRead + Unpin,
    write: impl AsyncWrite + Unpin + Send + 'static,
) {
    let Some(client) = AdmittedClient::listed(&hub, key, Endpoint::Loopback).await else { return };
    client.serve_local(hub, read, write).await;
}

#[cfg(any(test, feature = "testing"))]
impl Hub {
    /// A test can offer just the protocols a command needs on its loopback endpoint.
    pub async fn serve_loopback(self: Arc<Self>, connection: Connection) {
        if let Some(protocol) = ClientProtocol::selected(connection.alpn()) {
            serve(self, connection, Endpoint::Loopback, protocol).await;
        }
    }
}

pub(super) async fn serve(hub: Arc<Hub>, connection: Connection, endpoint: Endpoint, protocol: ClientProtocol) {
    let Ok(Ok((send, recv))) = tokio::time::timeout(STREAM_WITHIN, connection.accept_bi()).await else {
        connection.close(0u32.into(), b"no stream opened");
        return;
    };
    let Some(mut client) = AdmittedClient::listed(&hub, &connection_iroh::remote_key(&connection), endpoint).await
    else {
        connection.close(protocol::dialing::NOT_LISTED.into(), b"not listed");
        return;
    };
    server::serve_dialed(&hub, &mut client, protocol, &connection, (send, recv)).await;
    client.disconnected(&hub).await;
    if connection.close_reason().is_some() {
        return;
    }
    let _ = tokio::time::timeout(CLOSED_WITHIN, connection.closed()).await;
    connection.close(0u32.into(), b"served");
}
