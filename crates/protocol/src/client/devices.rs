//! Pairing a device, listing the clients the hub admits by their keys, and revoking one.
use serde::{Deserialize, Serialize};

use crate::model::DeviceId;
use crate::pairing::{Device, PairingCode};
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Devices {
    pub devices: Vec<Device>,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PairingStart;
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PairingWait {
    pub code: PairingCode,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DeviceList;
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DeviceRevoke {
    pub id: DeviceId,
}
