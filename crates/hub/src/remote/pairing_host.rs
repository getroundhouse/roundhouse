use std::sync::Arc;

use async_trait::async_trait;
use protocol::client::ApiError;
use protocol::pairing::{PairingCode, PairingLink};

use super::machine::this_machine_name;
use super::state::random_text;
use crate::error::internal;
use crate::worker_dial::{Endpoint, Endpoints};

/// Where `pairing_start` gets the link a device pairs by: the hub's name, key and address, and a new code.
#[async_trait]
pub trait PairingHost: Send + Sync {
    async fn prepare(&self) -> Result<PairingLink, ApiError>;
}

/// Named as the OS names this machine, at the hub's address on the endpoint with relays.
pub(crate) struct ThisMachine {
    endpoints: Arc<Endpoints>,
}

impl ThisMachine {
    pub(crate) fn new(endpoints: Arc<Endpoints>) -> Self {
        Self { endpoints }
    }
}

#[async_trait]
impl PairingHost for ThisMachine {
    async fn prepare(&self) -> Result<PairingLink, ApiError> {
        let hub_name = tokio::task::spawn_blocking(this_machine_name).await.map_err(|e| internal(e.to_string()))?;
        let code = PairingCode::from(random_text::<16>()?);
        let hub = self.endpoints.listen(Endpoint::Relayed).await?.address().await;
        Ok(PairingLink {
            hub_name,
            hub_key: hub.key,
            direct: if hub.relay.is_none() { hub.direct } else { Vec::new() },
            relay: hub.relay,
            code,
        })
    }
}
