//! What the crates that start processes share, and the `unsafe` that takes. It's a crate of its own since none of them
//! is one all the others may depend on, and `protocol` has no IO.

#![warn(clippy::wildcard_enum_match_arm)]

mod busy;
mod copying;
mod environment;
mod group;
mod os_user;
mod printed_environment;
mod record;
mod running_from;
mod running_in;
mod stdio;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(unix)]
mod unix;
mod unused_builds;
mod window;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix as sys;
#[cfg(windows)]
use windows as sys;

pub use busy::{check_version, run_once_not_busy};
pub use copying::{copy_folder, copy_program};
pub use environment::{Environment, TakesEnvironment};
#[cfg(unix)]
pub use group::group_running;
pub use group::{Signal, detach, own_group, signal_group};
#[cfg(unix)]
pub use os_user::OsUser;
pub use os_user::{HomeAndShell, home_and_shell};
pub use printed_environment::{ENVIRONMENT_PRINTER, PRINTS_ENVIRONMENT, print_environment, printed_environment};
pub use record::{ProcessRecord, start_time};
pub use running_from::{Claimed, RunningFrom, claim_unused};
pub use running_in::{RunningProgram, running_in};
pub use stdio::keep_stdio_from_children;
pub use unused_builds::{ABANDONED_AFTER, Builds};
pub use window::without_window;
