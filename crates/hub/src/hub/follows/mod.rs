//! The hub keeps agents' follows, so they last across its restarts, and the agent's MCP task is only a copy of one.

#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
use protocol::client::{ApiError, ErrorCode, HubNotice};
#[cfg(test)]
use protocol::model::{Follow, FollowEnd, FollowEnded, FollowId};

use super::{Hub, new_id};
#[cfg(test)]
use crate::worker_link::WorkerLink;

#[cfg(test)]
mod tests;

mod wait_calls;

mod remote;
mod remote_rules;
use wait_calls::START_WITHIN;
