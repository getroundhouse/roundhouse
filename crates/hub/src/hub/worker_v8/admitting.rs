use std::sync::Arc;
use std::time::Instant;

use connection_iroh::{Connection, remote_key};
use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::TicketSecret;
use protocol::model::InstanceId;
use protocol::worker::v8::{RPC_TIMEOUT, WorkerV8};
use rrpc::Error;
use rrpc_iroh::Iroh;
use rrpc_runtime::ConnectionBuilder;

use super::super::Hub;
#[cfg(any(test, feature = "testing"))]
use super::super::pause::Pause;
use super::link::{Peer, WorkerLinkV8};
use crate::store::{Store, StoreError, WorkerAdmission};
use crate::worker_link::{LinkState, WorkerLinkId};

impl Hub {
    /// Accept only on the explicit Worker 8 listener. No application handler sees an unadmitted stream.
    pub async fn admit_worker_v8(self: &Arc<Self>, wire: Connection) -> Result<Option<WorkerLinkV8>, ApiError> {
        if wire.side().is_client() || wire.alpn() != WorkerV8::ALPN {
            return Err(ApiError::new(ErrorCode::VersionMismatch, "expected Worker 8"));
        }
        let (id, hub) = (WorkerLinkId::next(), self.clone());
        let admitted = self
            .incoming
            .workers()
            .authorize(&wire, &self.shutting_down, move |store, secret, key, deadline| {
                hub.redeem(store, id, secret, key, deadline)
            })
            .await?;
        let Some((instance, _, _)) = admitted else { return Ok(None) };
        let link = match wire.close_reason() {
            Some(_) => None,
            None => self.start_link(
                id,
                instance,
                remote_key(&wire),
                rrpc_runtime::Connection::builder(Iroh::new(wire.clone())),
            )?,
        };
        if link.is_none() {
            wire.close(0u32.into(), b"worker link no longer current");
        }
        Ok(link)
    }

    /// For a transport that has no stream to present a ticket on. `key` is what it knows its peer by.
    pub(crate) async fn admit_worker_on(
        self: &Arc<Self>,
        key: String,
        secret: TicketSecret,
        transport: ConnectionBuilder<WorkerV8>,
    ) -> Result<Option<WorkerLinkV8>, ApiError> {
        let (id, deadline) = (WorkerLinkId::next(), Instant::now() + RPC_TIMEOUT);
        let (hub, owned) = (self.clone(), key.clone());
        let admitted = self.blocking(move |store| hub.redeem(store, id, &secret, &owned, deadline)).await?;
        match admitted {
            WorkerAdmission::Admitted(instance) => self.start_link(id, instance, key, transport),
            WorkerAdmission::Cancelled => Ok(None),
            WorkerAdmission::Invalid => {
                Err(ApiError::new(ErrorCode::Unauthorized, "the ticket has been used, or was never the hub's"))
            }
        }
    }

    fn redeem(
        &self,
        store: &Store,
        id: WorkerLinkId,
        secret: &TicketSecret,
        key: &str,
        deadline: Instant,
    ) -> Result<WorkerAdmission, StoreError> {
        let links = &self.worker_v8;
        let (admits, admitted) =
            (|instance: &InstanceId| links.admits(instance, id), |instance: &InstanceId| links.admitted(instance, id));
        store.admit_worker_if(secret, key, deadline, admits, admitted)
    }

    fn start_link(
        self: &Arc<Self>,
        id: WorkerLinkId,
        instance: InstanceId,
        key: String,
        transport: ConnectionBuilder<WorkerV8>,
    ) -> Result<Option<WorkerLinkV8>, ApiError> {
        let peer = Arc::new(Peer {
            hub: self.clone(),
            instance,
            key,
            id,
            state: LinkState::default(),
            #[cfg(any(test, feature = "testing"))]
            pause: Pause::default(),
            #[cfg(any(test, feature = "testing"))]
            listen: Pause::default(),
        });
        let instance = peer.instance.clone();
        let start = || {
            let link = WorkerLinkV8::start(peer, transport)?;
            let connection = Arc::downgrade(&link.rpc);
            Ok((link, connection))
        };
        let connected = self.worker_v8.connect(&instance, id, start);
        connected.map_err(|e: Error| ApiError::new(ErrorCode::Worker, e.to_string()))
    }
}
