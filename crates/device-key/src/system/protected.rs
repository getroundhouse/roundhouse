//! A phone's Keychain, where the key is a generic password in the app's own access group, readable only while the
//! phone is unlocked, and never synced or restored onto another device.

use apple_native_keyring_store::protected::{AccessPolicy, Cred};
use keyring_core::Entry;

pub(crate) const STORE: &str = "the Keychain";

pub(super) fn entry(service: &str, account: &str) -> keyring_core::Result<Entry> {
    Cred::build(service, account, AccessPolicy::WhenUnlockedThisDeviceOnly, None, false)
}
