use std::cell::{Cell, RefCell};
use std::sync::Arc;

use parking_lot::Mutex;
use sound::{InputDevice, MicrophoneError, Quieting};

use super::buffer::Buffer;
use crate::{AudioIn, EngineError};

/// Dropping it before [`Recording::stop`] cancels it.
pub struct Recording {
    input: Buffer,
    audio: AudioIn,
    stopped: Cell<bool>,
    cancelled: Cancelled,
    /// Each put back as it was when this lets go of it.
    quieted: RefCell<Vec<Quieted>>,
}

enum Quieted {
    Playing(sound::Quieted),
    /// Nothing, since a test feeds the recording, and [`Recording::quiets`] tells it.
    #[cfg(any(test, feature = "testing"))]
    Fed(Quieting),
}

impl Quieted {
    fn how(&self) -> Quieting {
        match self {
            Self::Playing(quieted) => quieted.how(),
            #[cfg(any(test, feature = "testing"))]
            Self::Fed(how) => *how,
        }
    }
}

/// Its loop reads it before each thing it does, since what's already queued for it comes before the cancel.
#[derive(Clone, Debug, Default)]
pub(super) struct Cancelled(Arc<Mutex<bool>>);

impl Cancelled {
    pub(super) fn is_set(&self) -> bool {
        *self.0.lock()
    }

    /// Holds the flag while it sends, so nothing is sent once [`Recording::cancel`] has returned.
    pub(super) fn send_unless_set(&self, updates: &flume::Sender<Update>, update: Update) {
        let cancelled = self.0.lock();
        if !*cancelled {
            let _ = updates.send(update);
        }
    }

    fn set(&self) {
        *self.0.lock() = true;
    }
}

pub(super) enum Input {
    Audio(Vec<f32>),
    Stop,
    /// The microphone stopped by itself, as when a call takes it. What it gave before that is still heard.
    Lost(MicrophoneError),
    /// More audio came than there was room for.
    Backlog,
    Cancel,
}

impl Recording {
    pub(super) fn new(input: Buffer, audio: AudioIn, cancelled: Cancelled) -> Self {
        Self { input, audio, stopped: Cell::new(false), cancelled, quieted: RefCell::new(Vec::new()) }
    }

    /// Whether it's heard only once a microphone opens, which [`Update::Opened`] announces. A recording a test feeds
    /// without one is heard from the start.
    pub fn opens_a_microphone(&self) -> bool {
        match self.audio {
            AudioIn::Microphone(_) => true,
            #[cfg(any(test, feature = "testing"))]
            AudioIn::Fed => false,
            #[cfg(any(test, feature = "testing"))]
            AudioIn::FedFrom(_) => true,
        }
    }

    /// Quiets what's playing until the recording is stopped or dropped, then puts it back as it was. Does nothing once
    /// it's stopped, or from the microphone where [`Quieting::is_possible`] is false. A recording a test feeds quiets
    /// nothing, and [`Recording::quiets`] says whether it was asked to.
    pub fn quiet(&self, how: Quieting) {
        if self.stopped.get() || self.has_quieted(how) {
            return;
        }
        let quieted = match self.audio {
            AudioIn::Microphone(_) => how.quiet().map(Quieted::Playing),
            #[cfg(any(test, feature = "testing"))]
            AudioIn::Fed | AudioIn::FedFrom(_) => Some(Quieted::Fed(how)),
        };
        self.quieted.borrow_mut().extend(quieted);
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn quiets(&self, how: Quieting) -> bool {
        self.has_quieted(how)
    }

    fn has_quieted(&self, how: Quieting) -> bool {
        self.quieted.borrow().iter().any(|quieted| quieted.how() == how)
    }

    /// Watch a recording made with [`crate::Dictation::record_with_diagnostics`] through the last field update.
    /// Other recordings return an inactive handle.
    pub fn diagnostics(&self) -> super::Diagnostics {
        super::Diagnostics::watch(self.input.progress.as_ref())
    }

    /// A slow reader skips old levels, and silence sends nothing until its level changes.
    pub fn levels(&self) -> flume::Receiver<crate::Level> {
        self.input.levels()
    }

    /// Stops the recording as letting go of the key does: what was said since the last sentence turned final is heard
    /// whole for its final text, and [`Update::Ended`] follows.
    pub fn stop(&self) {
        self.stopped.set(true);
        self.input.end(Input::Stop);
        // The microphone has closed, so what's playing can be heard again while the last words go in.
        self.quieted.borrow_mut().clear();
    }

    /// Nothing more is heard of it, not even of what was already said, and no [`Update::Ended`] comes. After
    /// [`Recording::stop`], it changes nothing.
    pub fn cancel(self) {
        drop(self);
    }

    /// At [`crate::SAMPLE_RATE`].
    #[cfg(any(test, feature = "testing"))]
    pub fn feed(&self, audio: Vec<f32>) {
        self.input.audio(audio);
    }

    /// Ends it as a microphone that stops by itself does.
    #[cfg(any(test, feature = "testing"))]
    pub fn lose_the_microphone(&self, error: MicrophoneError) {
        self.input.end(Input::Lost(error));
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        if !self.stopped.get() {
            self.cancelled.set();
            // Wakes the loop, if it's waiting for audio.
            self.input.end(Input::Cancel);
        }
    }
}

/// Nothing follows [`Update::Ended`] or [`Update::Failed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    /// It's first, and a recording a test feeds has none.
    Opened(InputDevice),
    /// Insert `final_text` once, if present, and replace the entire preview with `live` in the same step.
    /// Only updates without a final sentence can be skipped.
    Transcript { final_text: Option<String>, live: String },
    /// Everything said in it is final.
    Ended(Ending),
    /// What was final before it stays so. After a microphone that stopped by itself, that's everything said into it.
    Failed(DictationError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    Heard,
    /// Nothing was heard, or nothing that could be made out.
    NothingHeard,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DictationError {
    #[error(transparent)]
    Microphone(#[from] MicrophoneError),
    #[error("speech recognition couldn't keep up with the microphone")]
    AudioBacklog,
    #[error(transparent)]
    Engine(#[from] EngineError),
}
