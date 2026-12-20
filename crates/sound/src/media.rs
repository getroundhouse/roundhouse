//! A single thread owns the pause. Dictating again while the headphones switch back to music keeps it
//! held, so playback doesn't start between recordings.

use crate::changes::{Changes, Held};

pub(crate) const PAUSES_MEDIA: bool = now_playing::PAUSES;

pub(crate) type PausedMedia = Held;

static PAUSING: Changes<now_playing::Paused> =
    Changes::new("sound-media", now_playing::pause, now_playing::play_again).before_undo(crate::playback::wait);

pub(crate) fn pause_media() -> Option<PausedMedia> {
    PAUSING.hold()
}

pub(crate) fn media_restored() -> flume::Receiver<()> {
    PAUSING.restored()
}
