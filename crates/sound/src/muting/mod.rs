#[cfg(not(any(target_os = "macos", windows)))]
mod elsewhere;
#[cfg(any(target_os = "macos", windows))]
mod holding;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod windows;

#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) use elsewhere::{MUTES_OUTPUT, MutedOutput, mute_output, output_restored};
#[cfg(any(target_os = "macos", windows))]
pub(crate) use holding::{MUTES_OUTPUT, MutedOutput, mute_output, output_restored};
