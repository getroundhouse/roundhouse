//! Pairing a device, listing the clients the hub admits by their keys, and revoking one.
use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::model::DeviceId;
use crate::pairing::{Device, Pairing, PairingCode};
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Devices {
    pub devices: Vec<Device>,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PairingStart;
impl Request for PairingStart {
    type Reply = Pairing;

    fn into_request(self) -> ClientRequest {
        ClientRequest::PairingStart
    }
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PairingWait {
    pub code: PairingCode,
}
impl Request for PairingWait {
    type Reply = Device;

    fn into_request(self) -> ClientRequest {
        ClientRequest::PairingWait(self)
    }
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DeviceList;
impl Request for DeviceList {
    type Reply = Devices;

    fn into_request(self) -> ClientRequest {
        ClientRequest::DeviceList
    }
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DeviceRevoke {
    pub id: DeviceId,
}
impl Request for DeviceRevoke {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::DeviceRevoke(self)
    }
}
impl Reply for Devices {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Devices(reply) = response else { return Err(response) };
        Ok(reply)
    }
}
impl Reply for Pairing {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Pairing(reply) = response else { return Err(response) };
        Ok(reply)
    }
}
impl Reply for Device {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Device(reply) = response else { return Err(response) };
        Ok(reply)
    }
}
