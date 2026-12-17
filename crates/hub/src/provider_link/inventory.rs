//! Testing a connection needs a fresh observation. Image recovery treats a missing row as evidence
//! of loss, so it must never see this observation through `Provider::list`.

use std::io;

use protocol::client::{ApiError, ErrorCode};
use protocol::provider::inventory::{INVENTORY_READ_TIMEOUT, InstancesClient, Inventory};
use protocol::provider::v2::HubToProvider;
use providers::ProviderError;
use rrpc::{Error, Read};
use tokio::time::{Instant, timeout_at};

use super::connection::Connection;
use super::{ProgramProvider, Protocol};

#[derive(Debug, thiserror::Error)]
pub(crate) enum ProbeError {
    #[error("the provider does not support inventory checks")]
    Unsupported,
    #[error("checking the provider's environment")]
    Environment(#[source] ProviderError),
    #[error("reading the provider's inventory")]
    Inventory(#[source] ProviderError),
    #[error("the provider check timed out")]
    Timeout,
}

impl ProgramProvider {
    /// Opening this connection establishes its environment. Never let a second child complete the check.
    pub(crate) async fn probe(&self, deadline: std::time::Instant) -> Result<(), ProbeError> {
        // A JSON program cannot answer this read, even if it has already said hello.
        if self.open.protocol != Protocol::Two {
            return Err(ProbeError::Unsupported);
        }
        let deadline = Instant::from(deadline).min(Instant::now() + INVENTORY_READ_TIMEOUT);
        if deadline <= Instant::now() {
            return Err(ProbeError::Timeout);
        }
        let probe = async {
            let connection = self.connection_by(Some(deadline.into_std())).await.map_err(ProbeError::Environment)?;
            let read = connection.inventory().map_err(inventory_error)?;
            let inventory = read.until(deadline.into_std()).snapshot().await.map_err(inventory_error)?;
            inventory.validate().map_err(inventory_error)?;
            if !connection.is_open() {
                return Err(inventory_error(Error::Disconnected));
            }
            match inventory {
                Inventory::Snapshot(_) => Ok(()),
                Inventory::Unavailable => Err(ProbeError::Inventory(ProviderError::Answered(ApiError::new(
                    ErrorCode::Unavailable,
                    "The provider couldn't list its instances.",
                )))),
            }
        };
        let result = timeout_at(deadline, probe).await.map_err(|_| ProbeError::Timeout)?;
        if Instant::now() >= deadline { Err(ProbeError::Timeout) } else { result }
    }
}

impl Connection {
    pub(super) fn inventory(&self) -> rrpc::Result<Read<Inventory, Inventory>> {
        let rpc = self.rpc().ok_or(Error::Unsupported)?;
        Ok(InstancesClient::new(rpc.client::<HubToProvider>()?).inventory())
    }
}

fn inventory_error(error: Error) -> ProbeError {
    if error == Error::Timeout {
        ProbeError::Timeout
    } else if error == Error::Unsupported {
        ProbeError::Unsupported
    } else {
        ProbeError::Inventory(ProviderError::io("reading a provider's inventory", io::Error::other(error)))
    }
}
