//! Associations supported by the recorded prefix of one chat.
#![warn(clippy::wildcard_enum_match_arm)]

mod evidence;
mod links;
pub mod placement;
pub mod reader;
mod tasks;
#[cfg(test)]
mod tests;

pub use evidence::{Evidence, Task, visit};
pub use links::{CallSite, Occurrence, Role, Turn};
pub use tasks::Association;
