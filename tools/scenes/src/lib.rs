//! Scenes drive a headless app from a test hub. The gallery and the design tools draw the same scenes.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(target_os = "macos")]
mod gallery;
#[cfg(target_os = "macos")]
mod phone;
#[cfg(target_os = "macos")]
mod scene;
#[cfg(target_os = "macos")]
pub mod settings;
pub mod support;

#[cfg(target_os = "macos")]
pub use gallery::{clips, fixtures, to_pixels};
#[cfg(target_os = "macos")]
pub use phone::microphones;
#[cfg(target_os = "macos")]
pub use scene::{Capture, Scene, SceneWindow, desktop, find, mobile, names};
