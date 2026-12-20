//! A chat's helper itself, which a worker starts as the daemon in [`computer::HELPER_MODE`] and talks to in the lines
//! `computer` defines. It uses apps through our copy of Cua Driver and, on a Mac, puts their windows on a display of
//! the chat's, apart from the person's. Only a Mac and Windows have a driver, since the copy keeps none for Linux. A
//! test runs the same helper on any system, with the pretend apps of `scripted` in place of the driver.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(any(target_os = "macos", target_os = "windows", test, feature = "testing"))]
mod actions;
#[cfg(any(target_os = "macos", target_os = "windows", test, feature = "testing"))]
mod chat;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod cua;
#[cfg(any(target_os = "macos", target_os = "windows", test, feature = "testing"))]
mod driver;
#[cfg(any(target_os = "macos", target_os = "windows", test, feature = "testing"))]
mod screen;
#[cfg(any(test, feature = "testing"))]
pub mod scripted;
#[cfg(test)]
mod tests;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod unsupported;

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use cua::serve;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub use unsupported::serve;
