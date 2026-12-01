//! Where the hub's loopback endpoint is now, which the hub writes to a file in its data directory each time it binds that
//! endpoint, as `dialing::address_file` says. This reads it.

use std::path::Path;

use protocol::dialing::HubAddress;

use crate::DialError;

/// What the hub last wrote to `path`.
pub fn read(path: &Path) -> Result<HubAddress, DialError> {
    let failed = |why: String| DialError::AddressFile { path: path.to_path_buf(), why };
    let json = std::fs::read(path).map_err(|e| failed(e.to_string()))?;
    serde_json::from_slice(&json).map_err(|e| failed(e.to_string()))
}
