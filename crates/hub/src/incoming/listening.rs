use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::{HubAddress, WorkerProtocol, WorkerTicket};
use protocol::model::InstanceId;

use super::workers::Workers;
use super::{Endpoint, Endpoints, InMemoryDial};
use crate::store::Store;

/// A hub running in memory receives its workers directly from their provider.
pub(crate) enum Incoming {
    Network(Arc<Endpoints>),
    InMemory { address: HubAddress, workers: Workers },
}

impl Incoming {
    pub(crate) fn in_memory(store: Arc<Store>, dial: InMemoryDial) -> Self {
        let (address, workers) = Workers::in_memory(store, dial);
        Self::InMemory { address, workers }
    }

    pub(crate) async fn ensure_listening(&self, endpoint: Endpoint) -> Result<(), ApiError> {
        match self {
            Self::Network(endpoints) => endpoints.listen(endpoint).await.map(|_| ()),
            Self::InMemory { .. } => Ok(()),
        }
    }

    pub(crate) fn workers(&self) -> &Workers {
        match self {
            Self::Network(endpoints) => &endpoints.routes.workers,
            Self::InMemory { workers, .. } => workers,
        }
    }

    pub(crate) async fn worker_ticket(&self, id: &InstanceId, endpoint: Endpoint) -> Result<WorkerTicket, ApiError> {
        let address = self.worker_address(endpoint).await?;
        self.workers().ticket(id, address).await
    }

    /// Goes at worker protocol 8. Issues a Worker 7 ticket on the same hub endpoint as Worker 6.
    pub(crate) async fn worker_ticket_v7(&self, id: &InstanceId, endpoint: Endpoint) -> Result<WorkerTicket, ApiError> {
        let address = self.worker_address(endpoint).await?;
        self.workers().ticket_with(id, address, WorkerProtocol::V7).await
    }

    async fn worker_address(&self, endpoint: Endpoint) -> Result<HubAddress, ApiError> {
        Ok(match self {
            Self::Network(endpoints) => {
                endpoints.listen(endpoint).await?.address().await.map_err(|e| {
                    ApiError::new(ErrorCode::Unavailable, format!("the hub's endpoint for workers: {e}"))
                })?
            }
            Self::InMemory { address, .. } => address.clone(),
        })
    }

    /// Stop accepting connections before any worker is left to dial the next hub.
    pub(crate) fn refuse_more(&self) {
        match self {
            Self::Network(endpoints) => endpoints.routes.refuse_more(),
            Self::InMemory { workers, .. } => workers.stop_in_memory(),
        }
    }
}
