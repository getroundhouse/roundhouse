//! The hub keeps agents' follows, so they last across its restarts, and the agent's MCP task is only a copy of one.

use super::{Hub, new_id};

mod following_up;
mod remote;
mod remote_rules;
#[cfg(test)]
mod tests;
mod wait_calls;

pub(in crate::hub) use following_up::FollowUps;
use wait_calls::START_WITHIN;
