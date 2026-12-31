use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::{HubAddress, WorkerTicket};
use protocol::model::InstanceId;
use rrpc_runtime::ServerDrain;

use super::workers::Workers;
use super::{Endpoint, Endpoints, InMemoryDial};
use crate::store::Store;

/// A hub running in memory receives its workers directly from their provider.
pub(crate) enum Incoming {
    Network { endpoints: Arc<Endpoints>, workers: Arc<Workers> },
    InMemory { address: HubAddress, workers: Workers },
}

impl Incoming {
    /// From here the endpoints can admit workers, which need the store.
    pub(crate) fn network(endpoints: &Arc<Endpoints>, store: Arc<Store>) -> Self {
        let workers = Arc::new(Workers::new(store));
        endpoints.routes.admit_older_workers_to(workers.clone());
        Self::Network { endpoints: endpoints.clone(), workers }
    }

    pub(crate) fn in_memory(store: Arc<Store>, dial: &InMemoryDial) -> Self {
        Self::InMemory { address: dial.address().clone(), workers: Workers::new(store) }
    }

    pub(crate) async fn ensure_listening(&self, endpoint: Endpoint) -> Result<(), ApiError> {
        match self {
            Self::Network { endpoints, .. } => endpoints.listen(endpoint).await.map(|_| ()),
            Self::InMemory { .. } => Ok(()),
        }
    }

    pub(crate) fn workers(&self) -> &Workers {
        match self {
            Self::Network { workers, .. } => workers,
            Self::InMemory { workers, .. } => workers,
        }
    }

    /// What the commands every connection has started are waited for with, one that opened before the hub included.
    pub(crate) fn client_commands(&self) -> ServerDrain {
        match self {
            Self::Network { endpoints, .. } => endpoints.routes.client_commands.clone(),
            Self::InMemory { .. } => ServerDrain::default(),
        }
    }

    pub(crate) async fn worker_ticket(&self, id: &InstanceId, endpoint: Endpoint) -> Result<WorkerTicket, ApiError> {
        let address = self.worker_address(endpoint).await?;
        self.workers().ticket(id, address).await
    }

    async fn worker_address(&self, endpoint: Endpoint) -> Result<HubAddress, ApiError> {
        Ok(match self {
            Self::Network { endpoints, .. } => {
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
            Self::Network { endpoints, .. } => endpoints.routes.refuse_more(),
            // It has no endpoint, and refuses workers itself.
            Self::InMemory { .. } => {}
        }
    }
}
