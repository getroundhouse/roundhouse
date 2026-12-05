//! An edit of a worktree's file is saved as a patch against the text the app last read, which the worker applies to the
//! file as it is. The app applies the same patch itself to a newer text of the file, to keep an edit that isn't saved
//! over an agent's change. Both apply it here, so they agree on what fits.
//!
//! A line is matched with its line ending, so a text keeps its own wherever the patch doesn't change a line.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(test)]
mod tests;

mod applying;
mod hunk;
mod placing;
mod reading;

pub use applying::{Applied, NotApplied};
pub use hunk::Patch;
pub use reading::{Malformed, Problem};
