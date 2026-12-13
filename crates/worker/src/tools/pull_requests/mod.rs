use protocol::model::{CheckState, PullRequest, PullRequestSelection, PullRequestsSnapshot, SessionId};
use protocol::worker::ReadPullRequests;
use serde_json::{Map, Value, json};

use super::mcp::Called;
use crate::asks::Asks;
#[cfg(test)]
mod tests;

mod calls;
mod records;
pub(super) mod schemas;
#[cfg(test)]
use calls::read_arguments;
pub(super) use calls::{READ, counts, definition, numbers_schema, read, selection};
pub(super) use records::{record, snapshot, summary, watch};
