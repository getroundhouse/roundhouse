#[cfg(target_os = "linux")]
use std::path::Path;

#[cfg(target_os = "linux")]
use super::linux;

/// Changes the environment, so it comes first in `main`, while the app has one thread.
#[cfg(target_os = "linux")]
pub fn leave_behind() {
    linux::leave_behind();
}

#[cfg(not(target_os = "linux"))]
pub fn leave_behind() {}

/// Velopack would read it from `APPIMAGE`, which `leave_behind` takes out of the environment.
#[cfg(target_os = "linux")]
pub(crate) fn path() -> Option<&'static Path> {
    linux::RUNNING_FROM.get().map(|appimage| appimage.path.as_path())
}

/// Velopack's updater runs from inside the mount and waits for the app to quit, so the mount would otherwise go with
/// the app and take the updater with it. Whatever another thread starts meanwhile holds the mount up too.
#[cfg(target_os = "linux")]
pub(crate) fn sharing_mount<T>(start: impl FnOnce() -> T) -> T {
    match linux::RUNNING_FROM.get() {
        Some(appimage) => linux::sharing(&appimage.holding_mount, start),
        None => start(),
    }
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn sharing_mount<T>(start: impl FnOnce() -> T) -> T {
    start()
}
