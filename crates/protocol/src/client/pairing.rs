//! The invitation stays in memory. Only its creator's start reply carries the link.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::DeviceId;
use crate::pairing::{Device, PairingLink};

crate::model::ids!(
    /// Identifies an invitation without granting the ability to redeem it.
    #[rrpc::message(transparent)]
    PairingId,
);

#[rrpc::message]
#[derive(Debug)]
pub struct Invitation {
    #[n(1)]
    pub id: PairingId,
    #[n(2)]
    pub link: PairingLink,
    #[n(3)]
    pub expires_at_ms: i64,
}

#[rrpc::message]
#[derive(Debug)]
#[must_use]
pub enum StartOutcome {
    #[n(1)]
    Created(#[n(1)] Invitation),
    #[n(2)]
    Unavailable {
        #[n(1)]
        reason: String,
    },
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairedDevice {
    #[n(1)]
    pub id: DeviceId,
    #[n(2)]
    pub name: String,
    #[n(3)]
    pub paired_at_ms: i64,
}

#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    #[n(1)]
    Waiting {
        #[n(1)]
        expires_at_ms: i64,
    },
    #[n(2)]
    Paired(#[n(1)] PairedDevice),
    #[n(3)]
    Expired,
}

#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub enum StatusRefusal {
    #[n(1)]
    UnknownOrExpired,
}

// Binding can retry a busy port for two seconds and reaching the relay can take another five.
const START_TIMEOUT: Duration = Duration::from_secs(10);

#[rrpc::service]
pub trait Pairing {
    #[rpc(timeout = START_TIMEOUT)]
    fn start() -> Command<StartOutcome>;

    /// A single invitation moves from waiting to one terminal value. Drop the watch on either outcome.
    #[subscription]
    fn status(id: PairingId) -> Admission<State<Status, Status>, StatusRefusal>;

    #[rpc(timeout = RPC_TIMEOUT)]
    fn paired() -> Query<Vec<Device>>;

    /// Revokes the selected key even if it paired again since the caller listed it.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn revoke(id: DeviceId) -> Command<()>;
}
