//! Hearing speech and turning it into text, on this device. It builds none of the workspace's other crates but
//! `models`, `now-playing` and what they build, so any client on any device can hear with it.
//!
//! A recording's audio and its loudness are held in memory, and only while it's heard. Nothing here writes either to
//! disk or sends it off the device, since `docs/spec/chats.md` says what's said never leaves the device.

#![warn(clippy::wildcard_enum_match_arm)]

mod audio_in;
mod dictates;
mod dictation;
#[cfg(any(test, feature = "testing"))]
pub mod empty_model;
mod engine;
#[cfg(any(test, feature = "testing"))]
pub mod fake;
mod hints;
mod language;
mod level;
mod model;
pub mod nemotron;
mod pauses;
mod samples;

pub use audio_in::AudioIn;
pub use dictates::DICTATES;
pub use dictation::{Copied, Dictation, DictationError, Ending, Recording, Update};
pub use engine::{Engine, EngineError, Heard, Listening};
pub use hints::{Hint, Hints};
pub use language::Language;
pub use level::Level;
pub use model::{Failure, KEEP_FOR, Load, Model, NotDeleted, Readiness, Setup};
pub use samples::{SAMPLE_RATE, Samples};
