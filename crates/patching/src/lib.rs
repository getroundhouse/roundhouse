//! An edit of a worktree's file is saved as a patch against the text the app last read, which the worker applies to the
//! file as it is, and here, so the two agree on what fits. What a save does to the file, refusals and all, is here too,
//! so `test-hub`'s stand-in worker saves as the worker does. The app keeps an edit that isn't saved over an agent's
//! change by merging the two over the text it last read, which the worker doesn't have, so it can tell lines next to
//! each other apart.
//!
//! A line is matched with its line ending, so a text keeps its own wherever the patch doesn't change a line.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(test)]
mod tests;

mod applying;
mod hunk;
mod making;
mod merging;
mod placing;
mod reading;
mod saving;
mod writing;

pub use applying::{Applied, NotApplied};
pub use hunk::Patch;
pub use merging::{kept_over, merged};
pub use reading::{Malformed, Problem};
pub use saving::{Found, Saved, save};
