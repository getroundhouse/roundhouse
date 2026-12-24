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
    /// Goes at client protocol 8. Version 6 peers negotiate durable retries in the JSON Hello.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub durable_retries_v1: bool,
    /// Goes at client protocol 8. This Client 6 connection belongs to a client counted on 7.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub client_7_companion: bool,
    pub client: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oldest_protocol_version: Option<u32>,
    /// The device the client is on. The hub takes every client to be the device of the key it dialed as, whatever ID
    /// this says, and shows the name only for a client on its machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<crate::model::ClientDevice>,
}

/// What a hub that refuses a hello for its versions says of itself, so the client can say which of the two is older.
/// It never changes form, as the hellos don't, since it's read across a break.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HubRefusing {
    #[n(1)]
    pub version: String,
    #[n(2)]
    pub speaks: Versions,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "each offer in the client greeting is independent")]
pub struct HelloReply {
    /// The newest both sides speak.
    pub protocol_version: u32,
    /// Offer in a hello, acceptance in the reply. Without both, everything stays on the first stream.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub streams: bool,
    /// Goes at client protocol 8. Version 6 peers negotiate durable retries in the JSON Hello.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub durable_retries_v1: bool,
    /// Goes at client protocol 8. This Client 6 connection belongs to a client counted on 7.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub client_7_companion: bool,
    /// Goes at client protocol 8. Older JSON hubs silently ignore a comment's range.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub comment_ranges: bool,
    pub hub_version: String,
}
