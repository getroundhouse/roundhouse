//! Watching a worktree's branches, so the hub hears of a commit, a switch or a push as it happens, not only when a turn
//! ends.

#[cfg(test)]
use std::path::PathBuf;
#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
use notify::event::{AccessKind, AccessMode};
#[cfg(test)]
use notify::{Event, EventKind, Watcher};
#[cfg(test)]
use protocol::worker::WorkerFrame;
#[cfg(test)]
use tokio::sync::{oneshot, watch};

#[cfg(test)]
use crate::git::branches;
#[cfg(test)]
use crate::serve::Outbox;

#[cfg(test)]
pub(crate) mod tests;

mod watching;

#[cfg(test)]
use watching::{Wakes, mattered, start};
pub(crate) use watching::{Whose, watch};
