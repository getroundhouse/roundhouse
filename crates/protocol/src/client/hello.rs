use serde::{Deserialize, Serialize};

use crate::versions::Versions;

/// Opens a JSON application session. Older peers still need Hello and its refusal across version breaks.
/// A client that omits the oldest version speaks only the one it names.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Hello {
    pub protocol_version: u32,
    /// Offer in a hello, acceptance in the reply. Without both, everything stays on the first stream.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub streams: bool,
    /// Goes at client protocol 8 if 7 requires operation IDs. Version 6 peers can omit this field.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub durable_retries_v1: bool,
    #[serde(flatten)]
    pub rrpc: Rrpc,
    pub client: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oldest_protocol_version: Option<u32>,
    /// The device the client is on. The hub takes every client to be the device of the key it dialed as, whatever ID
    /// this says, and shows the name only for a client on its machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<crate::model::ClientDevice>,
}

/// The client offers these in its hello. Only the options the hub accepts apply to this connection.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rrpc {
    /// Goes at client protocol 8. This Client 6 connection belongs to a client counted on 7.
    #[serde(rename = "client_7_companion", default, skip_serializing_if = "std::ops::Not::not")]
    pub companion: bool,
    /// Goes at client protocol 8. Clients on 6 need agreement before opening binary Projects streams.
    #[serde(rename = "rrpc_projects_v1", default, skip_serializing_if = "std::ops::Not::not")]
    pub projects_v1: bool,
    /// Goes at client protocol 8. Clients on 6 need agreement to decode Zstandard on Projects streams.
    #[serde(rename = "rrpc_zstd_v1", default, skip_serializing_if = "std::ops::Not::not")]
    pub zstd_v1: bool,
}

/// What a hub that refuses a hello for its versions says of itself, so the client can say which of the two is older.
/// It never changes form, as the hellos don't, since it's read across a break.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HubRefusing {
    pub version: String,
    pub speaks: Versions,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HelloReply {
    /// The newest both sides speak.
    pub protocol_version: u32,
    /// Offer in a hello, acceptance in the reply. Without both, everything stays on the first stream.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub streams: bool,
    /// Goes at client protocol 8 if 7 requires operation IDs. Version 6 peers can omit this field.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub durable_retries_v1: bool,
    #[serde(flatten)]
    pub rrpc: Rrpc,
    pub hub_version: String,
}
