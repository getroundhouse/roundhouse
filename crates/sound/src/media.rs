//! Paused on a thread of its own, as `changes` makes each change, so the next pause waits until what the one before
//! paused is playing again, and doesn't take it for something to leave paused.

use crate::changes::{Changes, Held};

pub(crate) const PAUSES_MEDIA: bool = now_playing::PAUSES;

pub(crate) type PausedMedia = Held;

static PAUSING: Changes<now_playing::Paused> = Changes::new("sound-media", now_playing::pause, now_playing::play_again);

pub(crate) fn pause_media() -> Option<PausedMedia> {
    PAUSING.hold()
}

pub(crate) fn media_restored() -> flume::Receiver<()> {
    PAUSING.restored()
}
