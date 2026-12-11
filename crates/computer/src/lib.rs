//! A chat's use of the computer, through our copy of Cua Driver, which runs in this process: the apps it opens, what it
//! does in them, and on a Mac a separate display for their windows, apart from the person's. Each chat's driver runs in
//! a separate process, as `docs/decisions/computer-use-through-cua-driver.md` says. On Linux this crate has nothing,
//! since the copy keeps no driver for it.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod driver;

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use driver::{Driver, Error, Frame, Window};
