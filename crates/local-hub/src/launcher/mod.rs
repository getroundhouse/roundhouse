//! Starting the app's hub through its launcher, as `docs/decisions/launcher-on-a-mac.md` says. The app ships the
//! property list for launchd's job, `tools/package/HubLauncher.LaunchAgent.plist`.

#[cfg(any(target_os = "macos", test))]
mod asking;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(not(target_os = "macos"))]
mod none;
#[cfg(target_os = "macos")]
mod registering;
#[cfg(test)]
mod tests;

#[cfg(target_os = "macos")]
pub(crate) use mac::start;
#[cfg(not(target_os = "macos"))]
pub(crate) use none::start;
#[cfg(target_os = "macos")]
pub use registering::{background_allowed, open_login_items};
