mod device;
mod muting;

pub(crate) use muting::{MUTES_OUTPUT, MutedOutput, mute_output, output_restored};
