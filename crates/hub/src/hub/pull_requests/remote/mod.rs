//! The pull requests agents ask for and waits watch, read by the hub itself as the project’s GitHub account.

use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{PullRequestSelection, PullRequestsSnapshot, WorkspaceId};
use tokio::time::Instant;

use super::{Asked, Hub, ReadsHeld};
mod groups;
pub(super) use groups::{Waited, waited};
#[cfg(test)]
mod tests;

mod for_agents;
mod reading_as;
pub(in crate::hub) use reading_as::ReadsAs;
