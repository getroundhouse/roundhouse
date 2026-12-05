//! Finds the boards in `design/boards`, and writes the Rust that makes each a module of the `boards` program, so a
//! board that's added is compiled and can be drawn without being listed anywhere by hand.

#![warn(clippy::wildcard_enum_match_arm)]

mod error;
mod found;
mod modules;

#[cfg(test)]
mod tests;

pub use error::Error;
pub use found::{BoardFile, found};
pub use modules::modules;
