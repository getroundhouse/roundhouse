use std::io;

use objc2::runtime::AnyClass;
use objc2_foundation::{NSBundle, NSString};
use objc2_service_management::{SMAppService, SMAppServiceStatus};

/// In the app's `Contents/Library/LaunchAgents`.
const PROPERTY_LIST: &str = "dev.getroundhouse.hub-launcher.plist";

/// Has launchd load the launcher's job, now and at each login. Fails outside an app that ships the launcher, and where
/// someone has turned it off in Login Items & Extensions.
pub(super) fn register() -> io::Result<()> {
    if AnyClass::get(c"SMAppService").is_none() {
        return Err(io::Error::new(io::ErrorKind::Unsupported, "macOS takes a launcher from an app only since 13"));
    }
    let name = NSString::from_str(PROPERTY_LIST);
    // SAFETY: the class is there, as checked above, and both methods take what their types say, on any thread.
    unsafe { SMAppService::agentServiceWithPlistName(&name).registerAndReturnError() }
        .map_err(|error| io::Error::other(format!("macOS didn't take the launcher: {}", error.localizedDescription())))
}

/// Read the app's existing launcher without loading it or asking for approval.
/// An unregistered or missing helper tells us nothing about the user's choice.
pub fn background_allowed() -> Option<bool> {
    // A binary run from a checkout has no bundle to supply the LaunchAgent.
    NSBundle::mainBundle().bundleIdentifier()?;
    AnyClass::get(c"SMAppService")?;
    let name = NSString::from_str(PROPERTY_LIST);
    // SAFETY: both methods are available on that class and take these arguments on any thread.
    allowed(unsafe { SMAppService::agentServiceWithPlistName(&name).status() })
}

fn allowed(status: SMAppServiceStatus) -> Option<bool> {
    match status {
        SMAppServiceStatus::Enabled => Some(true),
        SMAppServiceStatus::RequiresApproval => Some(false),
        _ => None,
    }
}

/// Takes the person to the switch for the launcher without changing its registration.
pub fn open_login_items() {
    if AnyClass::get(c"SMAppService").is_some() {
        // SAFETY: the class is available and the method takes no arguments.
        unsafe { SMAppService::openSystemSettingsLoginItems() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_explicit_request_for_approval_counts_as_off() {
        assert_eq!(allowed(SMAppServiceStatus::Enabled), Some(true));
        assert_eq!(allowed(SMAppServiceStatus::RequiresApproval), Some(false));
        assert_eq!(allowed(SMAppServiceStatus::NotRegistered), None);
        assert_eq!(allowed(SMAppServiceStatus::NotFound), None);
    }
}
