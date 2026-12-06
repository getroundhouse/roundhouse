//! Where the hub's loopback endpoint is now, which the hub writes each time it binds it, and removes as it takes its
//! lock, so it never names the last hub's. A local worker reads it after a failed dial, to find a hub that came back on
//! another port, since other hubs on the machine draw from the same ports.
//! It says where the hub is, not who, so a worker dials it only if it's the key its ticket names, as
//! [`WorkerEndpoint::moved_to`] says.
//!
//! [`WorkerEndpoint::moved_to`]: crate::WorkerEndpoint::moved_to

use std::path::Path;

use protocol::dialing::HubAddress;

use crate::DialError;

/// Writes `address` to `path`, whole, readable only by this user, as every local worker runs as the hub's own user.
pub fn write(path: &Path, address: &HubAddress) -> Result<(), DialError> {
    let failed = |why: String| client_endpoint::DialError::AddressFile { path: path.to_path_buf(), why };
    let json = serde_json::to_vec(address).map_err(|e| failed(e.to_string()))?;
    Ok(crate::private_file::write(path, &json).map_err(|e| failed(e.to_string()))?)
}
