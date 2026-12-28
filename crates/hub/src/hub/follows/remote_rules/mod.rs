//! What a read of a follow's pull requests tells its chat, and whether it ends the follow. Success requires every
//! watched pull request on its observed revision.

mod outcomes;
mod told;
mod told_problems;

pub(super) use told::{already, expired, follow_on, start as start_told, unread};

#[cfg(test)]
mod tests;
