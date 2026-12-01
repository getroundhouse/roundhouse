#[cfg(not(target_os = "macos"))]
mod elsewhere;
#[cfg(target_os = "macos")]
mod mac;

#[cfg(not(target_os = "macos"))]
pub(crate) use elsewhere::{MUTES_OUTPUT, MutedOutput, mute_output, output_restored};
#[cfg(target_os = "macos")]
pub(crate) use mac::{MUTES_OUTPUT, MutedOutput, mute_output, output_restored};
