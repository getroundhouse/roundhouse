//! A worker that isn't connected is waited for, whether an earlier hub left it or its connection dropped, as
//! `docs/decisions/silence-never-ends-a-worker.md` says.

#[cfg(test)]
mod disconnected_tests;

mod disconnected;
mod disconnected_workspaces;
mod recovery;
pub(super) use disconnected::not_connected;
pub(crate) use disconnected_workspaces::{Asked, Disconnected, NextAsk};
pub(crate) use recovery::LeftAtWork;
