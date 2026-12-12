use protocol::model::{CheckState, PullRequest, PullRequestSelection, PullRequestsSnapshot, SessionId};
use protocol::worker::ReadPullRequests;
use serde_json::{Map, Value, json};

use super::mcp::Called;
use crate::asks::Asks;
#[cfg(test)]
mod tests;

mod calls;
#[cfg(test)]
use calls::read_arguments;
pub(super) use calls::{READ, counts, definition, describe, numbers_schema, read, selection};
