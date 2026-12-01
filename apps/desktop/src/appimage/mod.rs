//! An `AppImage`'s runtime holds its mount up through descriptors left open across `exec`, and sets variables and
//! `PATH`. The app keeps these out of what it starts but Velopack's updater, since its hub outlives it. Which
//! descriptors a process passes on is the process's own, so what this module finds is kept for the process, not handed
//! around. *Unconfirmed.*

mod mount;
#[cfg(target_os = "linux")]
pub use mount::leave_behind;
#[cfg(not(target_os = "linux"))]
pub use mount::leave_behind;
#[cfg(not(target_os = "linux"))]
pub(crate) use mount::sharing_mount;
#[cfg(target_os = "linux")]
pub(crate) use mount::{path, sharing_mount};
#[cfg(target_os = "linux")]
mod linux;
