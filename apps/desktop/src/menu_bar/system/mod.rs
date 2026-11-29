//! The item itself, in the system's menu bar: `AppKit`'s status item on a Mac, an icon in the system tray on Windows,
//! and none on Linux yet. Each has the same names.

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub(super) use mac::{Hiding, Item};
#[cfg(target_os = "macos")]
pub(crate) use mac::{SETTING, SETTING_DOES, SHOWS, bring_back_running};

#[cfg(any(target_os = "windows", test))]
mod icon_used;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub(super) use windows::{Hiding, Item};
#[cfg(target_os = "windows")]
pub(crate) use windows::{SETTING, SETTING_DOES, SHOWS, bring_back_running};

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod elsewhere;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(super) use elsewhere::{Hiding, Item};
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) use elsewhere::{SETTING, SETTING_DOES, SHOWS, bring_back_running};
