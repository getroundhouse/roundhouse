#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "macos")]
mod mac;

#[cfg(target_os = "ios")]
pub(super) use ios::Session;
#[cfg(target_os = "macos")]
pub(super) use mac::Session;
