use protocol::model::{
    CheckState, Follow, FollowEnd, FollowUntil, PullRequest, PullRequestSelection, PullRequestWatch,
    PullRequestsSnapshot, SessionId,
};
use protocol::worker::{ReadPullRequests, StartPullRequestWait};
use serde_json::{Map, Value, json};

use super::mcp::Called;
use crate::asks::Asks;
#[cfg(test)]
mod tests;

mod calls;
#[cfg(test)]
use calls::arguments;
#[cfg(test)]
use calls::read_arguments;
pub(super) use calls::{READ, WAIT, definitions, ending, progress, read, result, start};
