//! How tests wait. It's the one place a test sleeps, as `clippy.toml` says.

#![warn(clippy::wildcard_enum_match_arm)]

mod gate;
pub use gate::Gate;
mod pace;
pub mod task;
pub mod thread;
