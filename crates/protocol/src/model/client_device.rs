use serde::{Deserialize, Serialize};

use super::DeviceId;

/// The device a client is on, which is the key it dials as, and what it's called. A client on the hub's machine says
/// what it's called in its hello, and the hub shows what a client on the network paired as.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClientDevice {
    pub id: DeviceId,
    pub name: String,
}
