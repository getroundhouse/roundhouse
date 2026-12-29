//! Activity and process control on the connected hub.

use std::time::Duration;

use rrpc::{Error, Result};

use super::system_permissions::LastSystemPermissions;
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
    /// Whether a workspace gets the ID its [`NewWorkspaceCreate`](super::new_workspace::NewWorkspaceCreate) names. Every
    /// connection opens with this reading, so a client knows before it shows a workspace the hub hasn't recorded.
    // Goes at client protocol 9. Apps on 7 choose an ID only if this says so.
    #[n(3)]
    #[cbor(default)]
    pub takes_workspace_ids: bool,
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

    /// What the system the hub runs on lets its agents do, as the hub last found it. macOS tells of no change, so a
    /// client showing it asks for each check with `refresh_system_permissions`.
    #[subscription]
    fn system_permissions() -> State<LastSystemPermissions, LastSystemPermissions>;

    /// Checks without asking the person. What it finds is in `system_permissions` by the time this replies.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn refresh_system_permissions() -> Command<()>;

    // Each new connection makes a fresh check.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn nearby(offer: NearbyOffer) -> Command<Nearby>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_from_a_hub_that_chooses_every_workspaces_id_says_it_takes_none() {
        #[rrpc::message]
        struct Before {
            #[n(1)]
            through: Rev,
            #[n(2)]
            reading: crate::client::HubStatus,
        }
        let reading = r#"{"pid":7,"hub_version":"a","protocol_version":6,"started_at_ms":1,"workers":0,"running_sessions":0,"clients":1}"#;
        let older = Before { through: Rev::new(3), reading: serde_json::from_str(reading).unwrap() };

        let mut status = rrpc::decode::<HubStatus>(&rrpc::encode(&older).unwrap()).unwrap();
        assert!(!status.takes_workspace_ids);

        status.takes_workspace_ids = true;
        let bytes = rrpc::encode(&status).unwrap();
        assert!(rrpc::decode::<HubStatus>(&bytes).unwrap().takes_workspace_ids);
        assert_eq!(rrpc::decode::<Before>(&bytes).unwrap().reading, older.reading, "an older client reads the rest");
    }
}
