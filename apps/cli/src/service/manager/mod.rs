#[cfg(unix)]
mod command;
#[cfg(target_os = "macos")]
mod launchd;
#[cfg(unix)]
mod system_file;
#[cfg(target_os = "linux")]
mod systemd;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
pub(crate) use launchd::{define, start, unregister};
#[cfg(target_os = "linux")]
pub(crate) use systemd::{define, start, unregister};
#[cfg(windows)]
pub(crate) use windows::{define, start, unregister};
