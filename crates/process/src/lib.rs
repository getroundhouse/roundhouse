//! What the crates that start processes share, and the `unsafe` that takes. It's a separate crate since none of them
//! is one all the others may depend on, and `protocol` has no IO.

#![warn(clippy::wildcard_enum_match_arm)]
#![cfg_attr(
    all(windows, any(test, feature = "async-child")),
    expect(unstable_features, reason = "Assign the job at creation without suspending and finding the child's thread"),
    feature(windows_process_extensions_raw_attribute)
)]

mod busy;
mod copying;
mod environment;
mod group;
#[cfg(any(test, feature = "async-child"))]
mod group_child;
mod guard;
mod links;
mod os_user;
mod piped;
mod printed_environment;
mod program;
mod record;
mod running_from;
mod running_in;
#[cfg(any(test, feature = "runtime"))]
mod runtime;
#[cfg(unix)]
mod session;
mod signal_mask;
mod stdio;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(unix)]
mod unix;
mod unused_builds;
mod usage;
mod window;
#[cfg(windows)]
mod windows;

pub use busy::{check_version, run_once_not_busy};
pub use copying::{copy_folder, copy_program};
pub use environment::{Environment, TakesEnvironment, runs as is_executable};
#[cfg(unix)]
pub use group::group_running;
pub use group::{Detached, STARTS_IN_A_SESSION, Signal, exec_in_session, own_group, signal_group};
#[cfg(all(windows, any(test, feature = "async-child")))]
pub use group_child::Job;
#[cfg(any(test, feature = "async-child"))]
pub use group_child::{GroupChild, let_go, spawn_group};
pub use guard::GroupGuard;
pub use links::point_link;
pub use os_user::{HomeAndShell, home_and_shell};
#[cfg(unix)]
pub use os_user::{OsUser, login_shell};
pub use piped::{PipeNumbers, Piped, Pipes, start_piped};
pub use printed_environment::{ENVIRONMENT_PRINTER, PRINTS_ENVIRONMENT, print_environment, printed_environment};
pub use program::Program;
pub use record::{ProcessRecord, start_time};
pub use running_from::{Claimed, RunningFrom, claim_unused};
pub use running_in::{RunningProgram, running_in};
#[cfg(any(test, feature = "runtime"))]
pub use runtime::run_to_end;
#[cfg(unix)]
pub use session::OnPty;
pub use signal_mask::unblock_signals;
pub use stdio::keep_stdio_from_children;
#[cfg(unix)]
use unix as sys;
pub use unused_builds::{ABANDONED_AFTER, Builds};
pub use usage::{CpuTime, Usage};
pub use window::without_window;
#[cfg(windows)]
use windows as sys;
