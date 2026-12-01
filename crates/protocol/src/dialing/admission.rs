use serde::{Deserialize, Serialize};

use super::TicketSecret;
use crate::model::InstanceId;

/// What a worker's connection to its hub says it speaks, as iroh's ALPN. The worker protocol's own hello says which
/// version of it, so this changes only if what comes before the hello does.
pub const WORKER_ALPN: &[u8] = b"roundhouse/worker";

/// What a client on the hub's machine's connection says it speaks, as iroh's ALPN, which the hub's loopback endpoint
/// accepts beside [`WORKER_ALPN`]. The hub admits it by the key it proves, so it says nothing before the client
/// protocol's own hello, which the one stream it opens carries, as the socket does.
pub const CLIENT_ALPN: &[u8] = b"roundhouse/client";

/// What a device that is pairing says it speaks, as iroh's ALPN, which only the hub's endpoint with relays accepts. The hub
/// doesn't admit the device's key by it: the device says [`PairRequest`] on the one stream it opens, with the single-use
/// code from the pairing link, and the hub lists its key as a paired device, so that it dials [`CLIENT_ALPN`] from then
/// on. So a key that's on no list gets as far as this and no further.
pub const PAIR_ALPN: &[u8] = b"roundhouse/pair";

/// The first frame a worker sends on its connection, with the secret from its ticket.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Admission {
    pub secret: TicketSecret,
}

/// What the hub admitted the worker as. A refusal is an `ErrorCode::Unauthorized`, after which the hub closes the
/// connection.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Admitted {
    pub instance_id: InstanceId,
}

/// What a device says first on a connection with [`PAIR_ALPN`], with the code from the pairing link. The hub knows the
/// device by the key the connection proves, which is what it lists, so the request carries none.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PairRequest {
    pub code: crate::pairing::PairingCode,
    /// What the device calls itself, for the person who revokes it, by the rules `device_name_from` has.
    pub device_name: String,
}

/// What the hub paired the device as. A refusal is an `ErrorCode::Unauthorized`, after which the hub closes the
/// connection.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DevicePaired {
    pub device_id: crate::model::DeviceId,
}
