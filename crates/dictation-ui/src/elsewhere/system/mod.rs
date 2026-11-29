//! What the system does for dictating into other apps, each platform's way: a Mac's, and elsewhere none.

#[cfg(target_os = "macos")]
mod mac;
#[cfg(not(target_os = "macos"))]
mod none;

#[cfg(target_os = "macos")]
pub use mac::{accessibility, ask_for_accessibility};
#[cfg(target_os = "macos")]
pub(crate) use mac::{displays, float_apart, insert, put_back, target, watch};
#[cfg(not(target_os = "macos"))]
pub(crate) use none::{displays, float_apart, insert, put_back, target, watch};
