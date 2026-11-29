//! The item itself, in the system's menu bar: `AppKit`'s status item on a Mac, and none elsewhere yet, where the system
//! tray would hold it. Each has the same names.

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub(crate) use mac::SHOWS;
#[cfg(target_os = "macos")]
pub(super) use mac::{Item, join_the_dock, leave_the_dock};

#[cfg(not(target_os = "macos"))]
mod elsewhere;
#[cfg(not(target_os = "macos"))]
pub(crate) use elsewhere::SHOWS;
#[cfg(not(target_os = "macos"))]
pub(super) use elsewhere::{Item, join_the_dock, leave_the_dock};
