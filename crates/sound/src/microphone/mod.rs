//! The microphone and its permission, each platform's own way.

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple;
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
mod elsewhere;
mod failure;
mod hears;
mod input;
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod session;

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use apple::{Microphone, ask_for_microphone, microphone_permission};
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub use elsewhere::{Microphone, ask_for_microphone, microphone_permission};
pub use failure::MicrophoneError;
pub use hears::HEARS;
pub use input::InputDevice;
