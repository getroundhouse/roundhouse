#[cfg(target_os = "macos")]
use super::mac::{Muted, mute_default, unmute};
#[cfg(windows)]
use super::windows::{Muted, mute_default, unmute};
use crate::changes::{Changes, Held};

pub(crate) const MUTES_OUTPUT: bool = true;

pub(crate) type MutedOutput = Held;

static MUTING: Changes<Muted> = Changes::new("sound-output", mute_default, unmute);

pub(crate) fn mute_output() -> Option<MutedOutput> {
    MUTING.hold()
}

pub(crate) fn output_restored() -> flume::Receiver<()> {
    MUTING.restored()
}
