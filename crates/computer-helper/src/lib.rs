//! A chat's helper itself, which a worker starts as the daemon in [`computer::HELPER_MODE`] and talks to in the lines
//! `computer` defines. It uses apps through our copy of Cua Driver and, on a Mac, puts their windows on a display of
//! the chat's, apart from the person's. Only a Mac and Windows have a driver, since the copy keeps none for Linux.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod actions;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod chat;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod driver;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod screen;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod unsupported;

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use chat::serve;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub use unsupported::serve;
