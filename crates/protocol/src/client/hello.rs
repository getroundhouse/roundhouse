use serde::{Deserialize, Serialize};

use crate::versions::Versions;

/// Must come first on a connection. A client from before ranges leaves out the oldest version, since it speaks only the
/// one, and one from before devices, or with no device, leaves out its device.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Hello {
    pub protocol_version: u32,
    /// Offer in a hello, acceptance in the reply. Without both, everything stays on the first stream.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub streams: bool,
    /// Goes at client protocol 8 if 7 requires operation IDs. Version 6 peers can omit this field.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub durable_retries_v1: bool,
    /// Goes at client protocol 8 if 7 requires the Projects service. Only a mutual offer over
    /// authenticated streams enables its binary prefix and replay contract.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rrpc_projects_v1: bool,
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
    /// Goes at client protocol 8 if 7 requires the Projects service. Only a mutual offer over
    /// authenticated streams enables its binary prefix and replay contract.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rrpc_projects_v1: bool,
    pub hub_version: String,
}
