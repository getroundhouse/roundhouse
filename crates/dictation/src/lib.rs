//! Hearing speech and turning it into text, on this device: recordings, cutting them at their pauses, and the model's
//! files, downloaded and loaded as it's turned on. An engine in `model-asr-nemotron` turns what's said into text, and
//! this knows only its [`Engine`] trait. It builds none of the workspace's other crates but `model-asr-nemotron`,
//! `sound` and what they build, so any client on any device can hear with it.
//!
//! A recording's audio and its loudness are held in memory, and only while it's heard. Nothing here writes either to
//! disk or sends it off the device, since `docs/spec/chats.md` says what's said never leaves the device.

#![warn(clippy::wildcard_enum_match_arm)]

mod audio_in;
mod dictation;
#[cfg(any(test, feature = "testing"))]
pub mod empty_model;
#[cfg(any(test, feature = "testing"))]
pub mod fake;
mod level;
mod model;
mod pauses;

pub use audio_in::AudioIn;
pub use dictation::{Copied, Dictation, DictationError, Ending, Recording, Update};
pub use level::Level;
pub use model::{Failure, KEEP_FOR, Load, Model, NotDeleted, Readiness, RunsHere, Setup};
pub use model_asr_nemotron::{
    DoesntRunHere, Engine, EngineError, Finalizer, Heard, Hint, Hints, Language, Listening, SAMPLE_RATE, Samples,
    Session,
};
