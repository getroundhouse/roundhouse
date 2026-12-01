use objc2_core_audio::AudioObjectID;

use super::device;
use crate::changes::{Changes, Held};

pub(crate) const MUTES_OUTPUT: bool = true;

pub(crate) type MutedOutput = Held;

static MUTING: Changes<AudioObjectID> = Changes::new("sound-output", device::mute_default, device::unmute);

pub(crate) fn mute_output() -> Option<MutedOutput> {
    MUTING.hold()
}

pub(crate) fn output_restored() -> flume::Receiver<()> {
    MUTING.restored()
}
