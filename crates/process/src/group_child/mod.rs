//! Commands the worker waits for, each in its own process group.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use unix::{GroupChild, spawn_group};
#[cfg(windows)]
pub use windows::{GroupChild, Job, spawn_group};
