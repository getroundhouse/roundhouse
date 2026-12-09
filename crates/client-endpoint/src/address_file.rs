//! The address of the hub's loopback endpoint, which the hub writes each time it binds it, as `dialing::address_file`
//! says.

use std::path::Path;

use protocol::dialing::HubAddress;

use crate::DialError;

pub fn read(path: &Path) -> Result<HubAddress, DialError> {
    let failed = |why: String| DialError::AddressFile { path: path.to_path_buf(), why };
    let json = std::fs::read(path).map_err(|e| failed(e.to_string()))?;
    serde_json::from_slice(&json).map_err(|e| failed(e.to_string()))
}
