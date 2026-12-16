//! GPUI kept the key in an internet password in the login keychain, which only GPUI's own reader finds as GPUI wrote
//! it.

use device_key::StoreError;
use gpui_platform_apple::keychain::{KeychainError, delete_credentials, read_credentials};

pub(in super::super) fn read(name: &str) -> Result<Option<Vec<u8>>, StoreError> {
    let found = read_credentials(name).map_err(|e| from_gpuis(&e))?;
    Ok(found.map(|(_, key)| key))
}

pub(in super::super) fn delete(name: &str) -> Result<(), StoreError> {
    delete_credentials(name).map_err(|e| from_gpuis(&e))
}

fn from_gpuis(error: &KeychainError) -> StoreError {
    match error {
        KeychainError::UserCanceled { .. } => StoreError::Refused { why: error.to_string() },
        KeychainError::Security { .. } | KeychainError::InvalidResponse(_) => {
            StoreError::Failed { why: error.to_string() }
        }
    }
}
