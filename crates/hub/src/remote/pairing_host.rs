//! Where `pairing_start` gets this machine's name and relay address: the OS and iroh in production, or a fixed stand-in
//! in tests so in-memory hubs never spawn `scutil` or bind a network endpoint.

use std::net::SocketAddr;

use protocol::client::ApiError;
use protocol::pairing::PairingCode;

use super::machine::this_machine_name;
use super::state::random_text;
use crate::error::internal;
use crate::worker_dial::{Endpoint, WorkerDial};

pub(crate) struct PairingAddress {
    pub(crate) hub_name: String,
    pub(crate) hub_key: String,
    pub(crate) direct: Vec<SocketAddr>,
    pub(crate) relay: Option<String>,
    pub(crate) code: PairingCode,
}

#[derive(Clone, Debug)]
#[cfg_attr(
    not(any(test, feature = "testing")),
    expect(unreachable_pub, reason = "re-exported under the testing feature")
)]
pub struct PairingStandIn {
    pub hub_name: String,
    pub hub_key: String,
    pub direct: Vec<SocketAddr>,
    pub relay: Option<String>,
    /// When set, `pairing_start` returns this fixed code instead of random bytes.
    pub code: Option<PairingCode>,
    /// When set, `pairing_start` refuses with this error.
    pub refuse: Option<ApiError>,
}

impl Default for PairingStandIn {
    fn default() -> Self {
        Self {
            hub_name: "Test Mac".to_string(),
            hub_key: "test-hub-key".to_string(),
            direct: Vec::new(),
            relay: Some("https://relay.example".to_string()),
            code: None,
            refuse: None,
        }
    }
}

pub(crate) enum PairingHost {
    System,
    #[cfg_attr(not(any(test, feature = "testing")), expect(dead_code, reason = "constructed only in tests"))]
    StandIn(PairingStandIn),
}

impl PairingHost {
    pub(crate) fn is_system(&self) -> bool {
        matches!(self, PairingHost::System)
    }

    pub(crate) async fn prepare(&self, dial: &WorkerDial) -> Result<PairingAddress, ApiError> {
        match self {
            PairingHost::System => {
                let hub_name =
                    tokio::task::spawn_blocking(this_machine_name).await.map_err(|e| internal(e.to_string()))?;
                let code = PairingCode::from(random_text::<16>()?);
                let hub = dial.listen(Endpoint::Relayed).await?.address().await;
                Ok(PairingAddress {
                    hub_name,
                    hub_key: hub.key,
                    direct: if hub.relay.is_none() { hub.direct } else { Vec::new() },
                    relay: hub.relay,
                    code,
                })
            }
            PairingHost::StandIn(stand_in) => {
                if let Some(error) = &stand_in.refuse {
                    return Err(error.clone());
                }
                let code = match &stand_in.code {
                    Some(code) => code.clone(),
                    None => PairingCode::from(random_text::<16>()?),
                };
                Ok(PairingAddress {
                    hub_name: stand_in.hub_name.clone(),
                    hub_key: stand_in.hub_key.clone(),
                    direct: stand_in.direct.clone(),
                    relay: stand_in.relay.clone(),
                    code,
                })
            }
        }
    }
}
