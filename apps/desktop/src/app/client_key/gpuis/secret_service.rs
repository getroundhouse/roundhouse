//! GPUI kept the key in an item with the attributes `url` and `username`, which it told apart by its label.

use std::collections::HashMap;

use device_key::StoreError;
use keyring_core::Entry;
use keyring_core::api::CredentialStoreApi as _;
use zbus_secret_service_keyring_store::Store as SecretService;
use zbus_secret_service_keyring_store::cred::Wrapper;

use super::super::started::ACCOUNT;
use super::gpuis_label::gpuis;

/// Connects to the session's bus for each, as the store this build keeps the key in does.
fn item(name: &str) -> Result<Option<Entry>, StoreError> {
    let found = SecretService::new()?.search(&HashMap::from([("url", name), ("username", ACCOUNT)]))?;
    gpuis(found, |entry| {
        let item = entry
            .as_any()
            .downcast_ref::<Wrapper>()
            .ok_or_else(|| StoreError::Failed { why: "a search gave something other than an item".to_string() })?;
        Ok(item.get_label()?)
    })
}

pub(in super::super) fn read(name: &str) -> Result<Option<Vec<u8>>, StoreError> {
    item(name)?.map(|item| item.get_secret()).transpose().map_err(StoreError::from)
}

pub(in super::super) fn delete(name: &str) -> Result<(), StoreError> {
    match item(name)? {
        Some(item) => Ok(item.delete_credential()?),
        None => Ok(()),
    }
}
