#[cfg(target_os = "macos")]
use super::mac;

#[cfg(target_os = "macos")]
pub(crate) fn install() {
    mac::install();
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn install() {}
