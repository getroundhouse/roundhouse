//! Both client protocols use the same registration and revocation lifetime.

use std::sync::Arc;
use std::time::Duration;

use connection_iroh::Connection;
use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::ClientProtocol;
use protocol::model::DeviceId;
use rrpc::Error;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::watch;

use super::Endpoint;
use super::routing::CLOSED_WITHIN;
use crate::hub::{Counted, Hub};
use crate::remote::DeviceLink;
use crate::server::{self, Early};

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
    pub(crate) fn authorize(&self) -> rrpc::Result<()> {
        if *self.revoked.borrow() { Err(Error::Unauthorized) } else { Ok(()) }
    }

    /// A queued edit needs its original connection until the writer admits it. The registry owns the
    /// only sender, so a closed channel means that registration ended, even if the device reconnects.
    pub(crate) fn registered(&self) -> rrpc::Result<()> {
        self.authorize()?;
        if self.revoked.is_closed() { Err(Error::Unavailable) } else { Ok(()) }
    }

    pub(crate) fn authorize_json(&self) -> Result<(), ApiError> {
        self.authorize().map_err(json_access_error)
    }

    pub(crate) fn registered_json(&self) -> Result<(), ApiError> {
        self.registered().map_err(json_access_error)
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

fn json_access_error(error: Error) -> ApiError {
    if error == Error::Unavailable {
        ApiError::new(ErrorCode::Unavailable, "connection closed")
    } else {
        ApiError::new(ErrorCode::Unauthorized, "This device no longer has access.")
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

impl Hub {
    // The command that requested shutdown can still be preparing its reply.
    pub(crate) async fn drain_client_commands(&self) {
        let _ = tokio::time::timeout(CLOSED_WITHIN, self.client_commands.begin_shutdown()).await;
    }

    #[cfg(any(test, feature = "testing"))]
    /// A test can offer just the protocols a command needs on its loopback endpoint.
    pub async fn serve_loopback(self: Arc<Self>, connection: Connection) {
        if let Some(protocol) = ClientProtocol::selected(connection.alpn()) {
            serve(self, connection, Endpoint::Loopback, protocol).await;
        }
    }
}

/// Serves a client whose connection has answered since before the hub was ready.
pub(super) async fn serve_early(hub: Arc<Hub>, connection: Connection, endpoint: Endpoint, early: Early) {
    // It gave up waiting, so it isn't recorded as a device that was here.
    if connection.close_reason().is_some() {
        return;
    }
    let Some(client) = admitted(&hub, &connection, endpoint).await else { return };
    server::serve_early(&hub, &client, &connection, early).await;
    finish(&hub, client, &connection).await;
}

pub(super) async fn serve(hub: Arc<Hub>, connection: Connection, endpoint: Endpoint, protocol: ClientProtocol) {
    let Ok(Ok((send, recv))) = tokio::time::timeout(STREAM_WITHIN, connection.accept_bi()).await else {
        connection.close(0u32.into(), b"no stream opened");
        return;
    };
    let Some(mut client) = admitted(&hub, &connection, endpoint).await else { return };
    server::serve_dialed(&hub, &mut client, protocol, &connection, (send, recv)).await;
    finish(&hub, client, &connection).await;
}

async fn admitted(hub: &Arc<Hub>, connection: &Connection, endpoint: Endpoint) -> Option<AdmittedClient> {
    let client = AdmittedClient::listed(hub, &connection_iroh::remote_key(connection), endpoint).await;
    if client.is_none() {
        connection.close(protocol::dialing::NOT_LISTED.into(), b"not listed");
    }
    client
}

async fn finish(hub: &Hub, client: AdmittedClient, connection: &Connection) {
    client.disconnected(hub).await;
    if connection.close_reason().is_some() {
        return;
    }
    let _ = tokio::time::timeout(CLOSED_WITHIN, connection.closed()).await;
    connection.close(0u32.into(), b"served");
}

#[tokio::test(start_paused = true)]
async fn stalled_clients_share_one_shutdown_deadline_and_can_finish_after_it() {
    use std::task::{Context, Waker};

    use protocol::client::connection::{Activity, ActivityOutcome, ConnectionClient};
    use tokio::sync::Barrier;
    use waiting::task::for_signal;

    use crate::SevenAction;
    use crate::hub::tests::hub_in;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let held = Arc::new(Barrier::new(3));
    let release = Arc::new(Barrier::new(3));
    let reports = ["first", "second"].map(|key| {
        let (held, release) = (held.clone(), release.clone());
        let link = hub.seven_session_with(
            key,
            tokio::runtime::Handle::current(),
            |_| std::future::ready(true),
            |_| SevenAction::Forward,
            Some(Arc::new(move |_| {
                let (held, release) = (held.clone(), release.clone());
                Some(Box::pin(async move {
                    held.wait().await;
                    release.wait().await;
                }))
            })),
            None,
        );
        ConnectionClient::new(link.client).set_activity(Activity::Idle).enqueue().unwrap()
    });
    for_signal("both activity handlers to start", held.wait()).await;

    let mut wait = std::pin::pin!(hub.drain_client_commands());
    let mut cx = Context::from_waker(Waker::noop());
    assert!(wait.as_mut().poll(&mut cx).is_pending());
    tokio::time::advance(CLOSED_WITHIN / 2).await;
    assert!(wait.as_mut().poll(&mut cx).is_pending());
    tokio::time::advance(CLOSED_WITHIN / 2).await;
    assert!(wait.as_mut().poll(&mut cx).is_ready());

    for_signal("both handlers to resume", release.wait()).await;
    for report in reports {
        assert_eq!(report.await, Ok(ActivityOutcome::Applied));
    }
    for_signal("both exchanges to finish", hub.client_commands.begin_shutdown()).await;
}
