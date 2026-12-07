//! Starting a terminal's shell on its PTY, which each system does its own way.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub(super) use unix::{Started, start};
#[cfg(windows)]
pub(super) use windows::{Started, start};
