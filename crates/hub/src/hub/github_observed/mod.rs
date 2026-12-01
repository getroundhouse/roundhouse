//! What's sent of GitHub as observations, worked out from what GitHub's cache keeps. One task works them out in turn,
//! so no value worked out from older state lands after one worked out from newer.
//!
//! Each is current only from a read made and answered since a client followed what it's of, since only what reads it
//! says how each read went.

mod chips;
mod observing;
mod reads;
#[cfg(test)]
mod tests;
mod workspaces;

pub(crate) use reads::{Heard, ReadWent, ReadsEnded};
