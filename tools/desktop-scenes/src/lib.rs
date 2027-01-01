//! Desktop states shared by the app gallery and design boards.
//!
//! Mac CI skips this library's gallery-only test binary. Put other Mac tests in integration tests so CI runs them.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(target_os = "macos")]
mod gallery;
#[cfg(target_os = "macos")]
mod scene;
#[cfg(target_os = "macos")]
pub mod settings;
pub mod support;

#[cfg(target_os = "macos")]
pub use gallery::{clips, fixtures, to_pixels};
#[cfg(target_os = "macos")]
pub use scene::{Capture, Scene, SceneWindow, all, find, screens};
