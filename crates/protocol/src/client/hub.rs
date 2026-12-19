//! Activity and process control on the connected hub.

use std::time::Duration;

use rrpc::{Error, Result};

use crate::model::Rev;

/// Process details and activity at the same sample. Each update replaces the whole reading.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HubStatus {
    /// Orders readings within this process only. Never compare it to a stored record's revision.
    #[n(1)]
    pub through: Rev,
    /// Includes the connected client. Reading or following this status adds no requests.
    #[n(2)]
    pub reading: crate::client::HubStatus,
}

impl rrpc::Apply<HubStatus> for HubStatus {
    fn validate(&self, through: u64) -> Result<()> {
        if self.through.get() != through {
            return Err(Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, change: HubStatus, through: u64) -> Result<()> {
        change.validate(through)?;
        *self = change;
        Ok(())
    }

    fn progress(&mut self, through: u64) -> Result<()> {
        self.through = Rev::new(through);
        Ok(())
    }
}

/// A check belongs to this connection. Only devices with credential storage can enroll.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NearbyOffer {
    #[n(1)]
    MethodsOnly,
    #[n(2)]
    Enroll,
    #[n(3)]
    Check(#[n(1)] [u8; 16]),
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nearby {
    #[n(1)]
    pub shared_network: bool,
    #[n(2)]
    pub peer_to_peer_wifi: bool,
    /// Save the key derived from this connection only if the hub already saved its copy.
    #[n(3)]
    pub enrolled: bool,
}

const RPC_TIMEOUT: Duration = Duration::from_secs(10);

#[rrpc::service]
pub trait Hub {
    /// Keep workers running while the hub drains requests and setup scripts.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn restart() -> Command<()>;

    /// Stop the hub and its workers.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn shutdown() -> Command<()>;

    #[subscription]
    fn status() -> State<HubStatus, HubStatus>;

    // A new connection makes a fresh check, even if the previous reply was lost.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn nearby(offer: NearbyOffer) -> Command<Nearby>;
}
