//! The Secret Service, which a Linux desktop's keyring, such as GNOME Keyring, provides. The key is in an item with the
//! attributes `service` and `username`.

use std::collections::HashMap;

use keyring_core::Entry;
use keyring_core::api::CredentialStoreApi as _;
use zbus_secret_service_keyring_store::Store as SecretService;

pub(crate) const STORE: &str = "the Secret Service";

/// What a person sees the item as in their keyring's app, such as Passwords and Keys.
const LABEL: &str = "Roundhouse client key";

/// Connects to the session's bus, which fails where no Secret Service runs or can be started. That says only what the
/// bus could start then: one started later answers a store opened after it.
pub(super) fn entry(service: &str, account: &str) -> keyring_core::Result<Entry> {
    SecretService::new()?.build(service, account, Some(&HashMap::from([("label", LABEL)])))
}
