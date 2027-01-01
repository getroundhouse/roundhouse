//! Phone and tablet states shared by the app gallery and design boards.

#![cfg(target_os = "macos")]
#![warn(clippy::wildcard_enum_match_arm)]

mod phone;
mod scene;

pub use phone::microphones;
pub use scene::{Scene, screens};
