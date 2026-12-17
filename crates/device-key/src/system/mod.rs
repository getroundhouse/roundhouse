//! The system's credential store, which each platform's module names to a person, as `STORE`, and finds the key's
//! entry in, with `entry`. It's opened anew for each try, so a store that failed is asked again on the next.

#[cfg(target_os = "macos")]
mod keychain;
#[cfg(target_os = "macos")]
use keychain as platform;

#[cfg(target_os = "ios")]
mod protected;
#[cfg(target_os = "ios")]
use protected as platform;

#[cfg(target_os = "windows")]
mod credential_manager;
#[cfg(target_os = "windows")]
use credential_manager as platform;

#[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "windows")))]
mod secret_service;
#[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "windows")))]
use secret_service as platform;

mod opened;

pub(crate) use opened::{DiscoveryStore, System};
pub(crate) use platform::STORE;
