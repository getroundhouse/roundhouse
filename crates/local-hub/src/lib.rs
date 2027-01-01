//! Reaching a hub on this machine, and starting one when there's none. A phone never starts one, so this is apart from
//! `client-core`, which every client shares.

#[cfg(any(windows, test))]
mod fixed;
mod new_copy;
mod old_copies;

#[cfg(test)]
use std::fs::OpenOptions;
#[cfg(test)]
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::process::Command;

#[cfg(test)]
use protocol::paths::{DAEMON_NAME, Paths};
#[cfg(test)]
use protocol::{Build, StampedBuild};

#[cfg(test)]
mod tests;

mod client_keys;
mod connecting;
mod daemon;
mod dialed;
#[cfg(all(unix, any(test, feature = "testing")))]
mod door;
mod launchctl;
mod launcher;
pub mod service;
#[cfg(any(test, feature = "testing"))]
mod shipped;
#[cfg(any(test, feature = "testing"))]
mod started;
#[cfg(any(test, feature = "testing"))]
mod test_keys;

pub use client_keys::{ClientKeys, paired_key, use_client_keys};
pub use connecting::{ConnectError, Starting, connect, connect_or_start, connect_with_start};
pub use daemon::Daemon;
#[cfg(test)]
use daemon::start_hub;
pub use dialed::{connect_local, connect_running, dial, is_running, open_local, stop_hub, stop_hub_if_still};
#[cfg(all(unix, any(test, feature = "testing")))]
pub use door::Door;
#[cfg(target_os = "macos")]
pub use launcher::{background_allowed, open_login_items};
use new_copy::temporary_prefix;
#[cfg(any(test, feature = "testing"))]
pub use shipped::Shipped;
#[cfg(any(test, feature = "testing"))]
pub use started::StartedHubs;
#[cfg(any(test, feature = "testing"))]
pub use test_keys::use_test_keys;
