//! Codex and AWS's tools run a command when they need a credential. The command is the worker's own binary, and asks
//! the worker over a local port, showing a key that only what the worker gave it to has.

#![warn(clippy::wildcard_enum_match_arm)]

mod asking;
mod listening;

pub use asking::ask;
pub use listening::{Asked, Listener};
