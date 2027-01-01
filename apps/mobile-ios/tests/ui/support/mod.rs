//! The app opens on the real hub run in memory, or pairs and connects as it does on a phone, over TLS, to a daemon's
//! hub listening on loopback.

#![cfg(test)]

#[cfg(target_os = "macos")]
pub(crate) mod dictating;
mod hub;
mod phone;
mod test_daemon;
mod transcript;

pub(crate) use hub::{a_workspace, den, paired};
#[cfg(target_os = "macos")]
pub(crate) use mobile_scenes::microphones;
pub(crate) use phone::{Phone, TIMEOUT, asleep, id, paired_vault};
pub(crate) use test_daemon::TestDaemon;
