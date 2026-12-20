//! Each workspace's pull request, kept on its record so every client shows it on connecting and after a restart. It
//! changes on GitHub while nobody's looking, so the hub reads it again when asked, as a turn ends, and on its own.

#[cfg(test)]
use std::time::Duration;

#[cfg(test)]
use protocol::client::ErrorCode;
#[cfg(test)]
use protocol::model::{BranchName, WorkspaceId};

#[cfg(test)]
use crate::worker_link::WorkerLink;

mod schedule;
#[cfg(test)]
pub(super) mod tests;
mod token_limits;

mod reading;
mod recording;
mod unseen;

use reading::Asked;
pub(super) use reading::{Reading, When};

mod own;
mod polling;
mod remote;
use reading::ReadsHeld;
pub(super) use remote::ReadsAs;
pub(super) use schedule::read_in_turn;

use super::Hub;
