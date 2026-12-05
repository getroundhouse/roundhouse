//! Reaching a hub on this machine, and starting one when there's none. A phone never starts one, so this is apart from
//! `client-core`, which every client shares.

#[cfg(any(windows, test))]
mod fixed;
mod new_copy;
mod old_copies;

#[cfg(test)]
use protocol::paths::{DAEMON_NAME, Paths};
#[cfg(test)]
use protocol::{Build, StampedBuild};
#[cfg(test)]
use std::fs::OpenOptions;
#[cfg(test)]
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::process::Command;
#[cfg(test)]
use std::time::Duration;

#[cfg(test)]
mod tests;

mod client_keys;
mod connecting;
mod daemon;
mod dialed;
#[cfg(all(unix, any(test, feature = "testing")))]
mod door;
pub mod service;
#[cfg(any(test, feature = "testing"))]
mod started;

pub use client_keys::{ClientKeys, KeyGiven, paired_key, use_client_keys};
pub use connecting::{ConnectError, Starting, connect, connect_or_start};
pub use daemon::Daemon;
#[cfg(test)]
use daemon::start_hub;
pub use dialed::{admin, connect_dialed, connect_local, dial, open_local, stop_hub, stop_hub_if_still};
#[cfg(all(unix, any(test, feature = "testing")))]
pub use door::Door;
use new_copy::temporary_prefix;
#[cfg(any(test, feature = "testing"))]
pub use started::StartedHubs;
