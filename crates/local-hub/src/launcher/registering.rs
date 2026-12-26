use std::io;

use objc2::runtime::AnyClass;
use objc2_foundation::NSString;
use objc2_service_management::SMAppService;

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
