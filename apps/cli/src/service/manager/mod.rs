//! Registering a hub installed as a service with this machine's service manager, and removing it: launchd on a Mac and
//! systemd on Linux, each in a module of its own that alone knows its commands. Windows has none yet. What each writes
//! is `local_hub::service`'s, which a client reads to tell whether a service runs its hub.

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
pub(crate) use launchd::{register, unregister};
#[cfg(target_os = "linux")]
pub(crate) use systemd::{register, unregister};
#[cfg(windows)]
pub(crate) use windows::{register, unregister};
