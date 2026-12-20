//! The hub records each worktree before asking the worker to make it, so a hub that stops meanwhile leaves a record of
//! what may be there.

mod naming;
mod removing;
mod settling;
#[cfg(test)]
mod tests;

pub(super) use removing::{archive_would_lose, would_lose};

mod creation;
use creation::{Making, add, git_status, watch_child};
