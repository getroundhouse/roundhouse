//! The hub's endpoint's key and last port, kept so a worker finds the hub where its ticket says after it restarts.

use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use connection_iroh::SecretKey;
use serde::{Deserialize, Serialize};

use crate::EndpointError;

#[derive(Serialize, Deserialize)]
struct Kept {
    key: String,
    #[serde(default)]
    port: Option<u16>,
}

pub(crate) fn read_or_make(path: &Path) -> Result<(SecretKey, Option<u16>), EndpointError> {
    let io = |source| EndpointError::KeyFile { path: path.to_path_buf(), source };
    match std::fs::read(path) {
        Ok(bytes) => {
            let not_a_key = || EndpointError::NotAKey { path: path.to_path_buf() };
            let kept: Kept = serde_json::from_slice(&bytes).map_err(|_| not_a_key())?;
            let key: [u8; 32] =
                URL_SAFE_NO_PAD.decode(&kept.key).ok().and_then(|key| key.try_into().ok()).ok_or_else(not_a_key)?;
            Ok((SecretKey::from_bytes(&key), kept.port))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let key = SecretKey::generate();
            write(path, &key, None)?;
            Ok((key, None))
        }
        Err(e) => Err(io(e)),
    }
}

pub(crate) fn write(path: &Path, key: &SecretKey, port: Option<u16>) -> Result<(), EndpointError> {
    let io = |source| EndpointError::KeyFile { path: path.to_path_buf(), source };
    let kept = Kept { key: URL_SAFE_NO_PAD.encode(key.to_bytes()), port };
    let json = serde_json::to_vec(&kept).map_err(|e| io(std::io::Error::other(e)))?;
    crate::private_file::write(path, &json).map_err(io)
}
