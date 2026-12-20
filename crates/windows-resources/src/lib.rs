//! The `.res` each of Roundhouse's Windows programs carries its name and icon in, byte for byte as `rc.exe`
//! compiles it, which is how to check a change to it. A separate crate so its tests run, since a build script's never
//! do.

#![warn(clippy::wildcard_enum_match_arm)]

mod embed;
mod icon;
mod program;
mod res;
mod version_info;

pub use embed::{EmbedError, embed};
pub use icon::NotAnIcon;
pub use program::{COMMAND_LINE, DESKTOP, HUB, Program, WORKER};
pub use res::Unwritable;
