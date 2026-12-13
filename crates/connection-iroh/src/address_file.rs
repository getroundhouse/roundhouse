//! The address of the hub's loopback endpoint, which the hub writes each time it binds it, as
//! `hub_endpoint::address_file` says.

use std::path::Path;

use protocol::dialing::HubAddress;

use crate::TransportError;

pub fn read(path: &Path) -> Result<HubAddress, TransportError> {
    let failed = |why: String| TransportError::AddressFile { path: path.to_path_buf(), why };
    let json = std::fs::read(path).map_err(|e| failed(e.to_string()))?;
    serde_json::from_slice(&json).map_err(|e| failed(e.to_string()))
}
