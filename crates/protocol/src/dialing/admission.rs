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
