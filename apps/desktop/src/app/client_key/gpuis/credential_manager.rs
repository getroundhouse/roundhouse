//! GPUI kept the key in a generic credential whose name it started with `zed:url=`, holding the key's bytes as they
//! were written.

use std::collections::HashMap;

use device_key::StoreError;
use keyring_core::Entry;
use keyring_core::api::CredentialStoreApi as _;
use windows_native_keyring_store::Store as CredentialManager;

use super::super::started::ACCOUNT;

fn entry(name: &str) -> Result<Entry, StoreError> {
    let target = format!("zed:url={name}");
    Ok(CredentialManager::new()?.build(name, ACCOUNT, Some(&HashMap::from([("target", target.as_str())])))?)
}

pub(in super::super) fn read(name: &str) -> Result<Option<Vec<u8>>, StoreError> {
    entry(name)?.get_secret().map(Some).or_else(StoreError::or_absent)
}

pub(in super::super) fn delete(name: &str) -> Result<(), StoreError> {
    Ok(entry(name)?.delete_credential()?)
}
