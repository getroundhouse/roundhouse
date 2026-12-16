//! The login keychain on a Mac, where the key is a generic password.

use apple_native_keyring_store::keychain::Store as Keychain;
use keyring_core::Entry;
use keyring_core::api::CredentialStoreApi as _;

pub(crate) const STORE: &str = "the Keychain";

pub(super) fn entry(service: &str, account: &str) -> keyring_core::Result<Entry> {
    Keychain::new()?.build(service, account, None)
}
