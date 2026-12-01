//! The images and videos an agent's text points to in the worktree, sent to the hub beside the text, so every client
//! draws what it showed when it was written.

mod addresses;

#[cfg(test)]
mod tests;

mod keeping;

#[cfg(test)]
use keeping::keep;
pub(crate) use keeping::{keep_for, keep_in};
