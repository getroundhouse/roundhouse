use std::sync::Arc;

use async_trait::async_trait;
use protocol::client::{ApiError, ErrorCode};
use protocol::pairing::{PairingCode, PairingLink};

use super::machine::MachineName;
use super::state::random_text;
use crate::incoming::{Endpoint, Endpoints};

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
        let hub_name = MachineName::FromOs.read().await;
        let code = PairingCode::from(random_text::<16>()?);
        let endpoint = self.endpoints.listen(Endpoint::Relayed).await.inspect_err(|error| {
            tracing::warn!(name: "device.not_listening", %error, "Couldn't listen for a new device");
        })?;
        let hub = endpoint
            .address()
            .await
            .map_err(|e| ApiError::new(ErrorCode::Unavailable, format!("the hub's endpoint for pairing: {e}")))?;
        Ok(PairingLink {
            hub_name,
            hub_key: hub.key,
            direct: if hub.relay.is_none() { hub.direct } else { Vec::new() },
            relay: hub.relay,
            code,
        })
    }
}
