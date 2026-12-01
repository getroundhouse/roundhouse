#[cfg(target_os = "macos")]
mod mac;

mod installing;
#[cfg(target_os = "macos")]
pub(crate) use installing::install;
#[cfg(not(target_os = "macos"))]
pub(crate) use installing::install;
