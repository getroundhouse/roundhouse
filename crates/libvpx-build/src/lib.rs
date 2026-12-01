//! What the `video` crate's build script compiles of libvpx, apart from the build script so its tests run, which a
//! build script's don't.

#![warn(clippy::wildcard_enum_match_arm)]

mod config;
mod flags;
mod sources;

pub use config::{Config, UnsupportedTarget};
pub use flags::{Compiler, flags};
pub use sources::{Sources, sources};
