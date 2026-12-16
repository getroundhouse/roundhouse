#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple;
mod capture;
mod choice;
mod failure;
mod input;
#[cfg(target_os = "linux")]
mod linux;
mod session;
#[cfg(windows)]
mod windows;

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use apple::{ask_for_microphone, microphone_permission};
pub use capture::Microphone;
pub use choice::{MicrophoneChoice, MicrophoneOptions, Microphones};
pub use failure::MicrophoneError;
pub use input::InputDevice;
#[cfg(target_os = "linux")]
pub use linux::{ask_for_microphone, microphone_permission};
#[cfg(windows)]
pub use windows::{ask_for_microphone, microphone_permission};
