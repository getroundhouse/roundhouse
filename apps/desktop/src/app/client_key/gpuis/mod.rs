//! Where builds before this one kept the app's key through GPUI, which each platform's module reads and deletes, with
//! `read` and `delete`, for the key to move to where this build keeps it.

#[cfg(target_os = "macos")]
mod keychain;
#[cfg(target_os = "macos")]
pub(super) use keychain::{delete, read};

#[cfg(target_os = "windows")]
mod credential_manager;
#[cfg(target_os = "windows")]
pub(super) use credential_manager::{delete, read};

#[cfg(any(not(any(target_os = "macos", target_os = "windows")), test))]
mod gpuis_label;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod secret_service;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(super) use secret_service::{delete, read};
