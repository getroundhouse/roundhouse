//! The device's sound. It knows nothing of speech, so dictation and anything else that hears or plays can share it.
//! No UI and no async runtime, as `docs/principles/layers.md` says.

#![warn(clippy::wildcard_enum_match_arm)]

mod changes;
#[cfg(target_os = "macos")]
mod core_audio;
mod media;
mod microphone;
mod muting;
mod permission;
mod playback;
mod quieting;
mod resample;
mod speakers;

pub use microphone::{
    InputDevice, Microphone, MicrophoneChoice, MicrophoneError, MicrophoneOptions, Microphones, ask_for_microphone,
    microphone_permission,
};
pub use permission::Permission;
pub use quieting::{Quieted, Quieting, restored};
pub use resample::Resampler;
pub use speakers::{Played, Speakers, SpeakersError};
