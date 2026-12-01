use serde::{Deserialize, Serialize};

use super::DeviceId;

/// A client on the hub's machine says it in its hello, and the hub takes a client on the network to be the device it
/// authenticated as.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClientDevice {
    pub id: DeviceId,
    pub name: String,
}
