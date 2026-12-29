use std::io::ErrorKind;

use objc2_application_services::AXIsProcessTrusted;
use objc2_core_graphics::CGPreflightScreenCaptureAccess;
use protocol::client::system_permissions::MacOsPermission;

/// Every Mac has it, whoever is logged in, and macOS refuses it without a dialog. A folder in the home directory, such
/// as Safari's, can be missing for a user who has never opened the app.
const ONLY_FULL_DISK_ACCESS_OPENS: &str = "/Library/Application Support/com.apple.TCC";

pub(crate) fn full_disk_access() -> MacOsPermission {
    match std::fs::read_dir(ONLY_FULL_DISK_ACCESS_OPENS) {
        Ok(_) => MacOsPermission::Allowed,
        Err(e) if e.kind() == ErrorKind::PermissionDenied => MacOsPermission::Off,
        Err(_) => MacOsPermission::Unknown,
    }
}

pub(crate) fn screen_recording() -> MacOsPermission {
    allowed_or_off(CGPreflightScreenCaptureAccess())
}

pub(crate) fn control_other_apps() -> MacOsPermission {
    // SAFETY: It takes nothing, and only reads what the person allowed.
    allowed_or_off(unsafe { AXIsProcessTrusted() })
}

fn allowed_or_off(allowed: bool) -> MacOsPermission {
    if allowed { MacOsPermission::Allowed } else { MacOsPermission::Off }
}
