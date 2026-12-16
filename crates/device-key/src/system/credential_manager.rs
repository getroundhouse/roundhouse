//! Windows' Credential Manager, where the key is a generic credential named for its service, holding the key's bytes
//! as they were written.

use std::collections::HashMap;

use keyring_core::Entry;
use keyring_core::api::CredentialStoreApi as _;
use windows_native_keyring_store::Store as CredentialManager;

pub(crate) const STORE: &str = "Credential Manager";

pub(super) fn entry(service: &str, account: &str) -> keyring_core::Result<Entry> {
    // Local, rather than the store's default of Enterprise, which roams to the person's other computers. The key is
    // this computer's alone.
    let local = HashMap::from([("target", service), ("persistence", "Local")]);
    CredentialManager::new()?.build(service, account, Some(&local))
}
