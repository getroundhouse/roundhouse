#![warn(clippy::wildcard_enum_match_arm)]
//! `docs/reference/macos-permissions.md` says why each check needs a new process: Accessibility and Screen
//! Recording reach only one started since they were allowed, and macOS lists an app to add for Accessibility only as
//! one checks.

#[cfg(target_os = "macos")]
mod mac;
#[cfg(not(target_os = "macos"))]
mod none;
mod standings;

pub use standings::{CHECKS_PERMISSIONS, Standings};
