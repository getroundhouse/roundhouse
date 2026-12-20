//! Proposals stay inside the worktree. Agent replies can also embed an image at an explicit path on the worker.

#[cfg(test)]
mod tests;

mod dimensions;
mod reading;

#[cfg(test)]
use reading::read;
pub(crate) use reading::{attachment, in_reply};
