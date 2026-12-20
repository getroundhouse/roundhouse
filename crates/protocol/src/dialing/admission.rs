use serde::{Deserialize, Serialize};

use super::{ClientProtocol, TicketSecret, WorkerProtocol};
use crate::model::InstanceId;

/// What a worker's connection to its hub says it speaks, as iroh's ALPN. The worker protocol's own hello says which
/// version of it, so this changes only if what comes before the hello does.
pub const WORKER_ALPN: &[u8] = b"roundhouse/worker";

/// Original client ALPN, retained for hubs and clients that only negotiate versions in hello.
pub const CLIENT_ALPN: &[u8] = b"roundhouse/client";

/// QUIC application error code for refusing an unlisted key at admission, including a new dial after revocation.
pub const NOT_LISTED: u32 = 2;

/// QUIC application error code for revoking a key on an admitted connection.
pub const REVOKED: u32 = 3;

/// What a device that is pairing says it speaks, as iroh's ALPN, which only the hub's endpoint with relays accepts. The
/// hub doesn't admit the device's key by it: the device says [`PairRequest`] on its one stream, with the single-use
/// code from the pairing link, and the hub lists its key so that it can dial the client protocols from then on.
pub const PAIR_ALPN: &[u8] = b"roundhouse/pair";

/// The negotiated protocol selects which admission rule the hub applies to the authenticated key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubProtocol {
    Worker(WorkerProtocol),
    Pair,
    Listed(ClientProtocol),
}

impl HubProtocol {
    pub fn selected(alpn: &[u8]) -> Option<Self> {
        match alpn {
            PAIR_ALPN => Some(Self::Pair),
            _ => WorkerProtocol::selected(alpn)
                .map(Self::Worker)
                .or_else(|| ClientProtocol::selected(alpn).map(Self::Listed)),
        }
    }
}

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

/// What a device says first on a connection with [`PAIR_ALPN`]. It carries no key, since the hub lists the one the
/// connection proves.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PairRequest {
    /// Only advertise for devices which can keep a private discovery key.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub discovery: bool,
    pub code: crate::pairing::PairingCode,
    /// What the device calls itself, for the person who revokes it, by the rules `device_name_from` has.
    pub device_name: String,
}

/// What the hub paired the device as. A refusal is an `ErrorCode::Unauthorized`, after which the hub closes the
/// connection.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DevicePaired {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub discovery: bool,
    pub device_id: crate::model::DeviceId,
}
