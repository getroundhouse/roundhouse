//! Registering a hub installed as a service with this machine's service manager, and removing it: launchd on a Mac and
//! systemd on Linux, each in a module of its own that alone knows the commands that register and remove it. Windows has
//! none yet. What each writes is `local_hub::service`'s, which a client reads to tell whether a service runs its hub,
//! and so is starting one someone stopped, which the app does too.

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
