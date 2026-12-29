//! Exchanging a token the hub signed for a session of a project's role, at AWS's Security Token Service (STS). A worker
//! does it for its workspace's tools, and the hub to see whether the role works.

#![warn(clippy::wildcard_enum_match_arm)]

mod not_assumed;
mod sts;

pub use not_assumed::NotAssumed;
pub use sts::{ANSWERS_WITHIN, Session, Sts};
