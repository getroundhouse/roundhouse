//! Reaching a hub on this machine, over iroh as `dialed` says, and starting one when there's none, which the desktop app
//! and the CLI do so their user never has to:
//! which daemon it runs, and running it apart from the client, and what a hub installed as a service here is, in
//! `service`. A phone never starts one, so this is apart from `client-core`, which every client shares. A stamped
//! build's hubs run from its own copy of the daemon, for the reasons `docs/decisions/hub-runs-from-its-own-copy.md`
//! gives, and any other build starts the daemon where it is. On Windows a stamped build's hub runs from a second name
//! for its copy that's the same for every build, as `fixed` says. Starting one is also when the copies that nothing
//! runs from anymore are removed.

#[cfg(any(windows, test))]
mod fixed;
mod old_copies;

#[cfg(test)]
use protocol::paths::{DAEMON_NAME, Paths};
#[cfg(test)]
use protocol::{Build, StampedBuild};
#[cfg(test)]
use std::fs::{File, OpenOptions};
#[cfg(test)]
use std::io;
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
pub mod service;
#[cfg(any(test, feature = "testing"))]
mod started;

pub use client_keys::{ClientKeys, KeyGiven, paired_key, use_client_keys};
pub use connecting::{ConnectError, Starting, connect, connect_or_start};
pub use daemon::Daemon;
#[cfg(test)]
use daemon::start_hub;
use daemon::temporary_prefix;
pub use dialed::{admin, connect_dialed, connect_local, open_local, stop_hub, stop_hub_if_still};
pub use dialing::ClientKey;
#[cfg(any(test, feature = "testing"))]
pub use started::StartedHubs;
