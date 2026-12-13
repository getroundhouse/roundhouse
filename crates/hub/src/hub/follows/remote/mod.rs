use std::sync::Arc;
use std::time::Duration;

use github::Unread;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    Follow, FollowEnd, FollowEnded, FollowOf, FollowUntil, GitHubRepository, PullRequestFollow, PullRequestSelection,
    PullRequestWatch, PullRequestsSnapshot, SessionId, ToldBy, ToolUseId, WorkspaceId,
};
use protocol::worker::{PullRequestWaitUntil, ReadPullRequests, StartPullRequestWait, WaitAnswer};

use super::{Hub, START_WITHIN, new_id, remote_rules};
use crate::store::Told;
#[cfg(test)]
mod tests;

mod follow_calls;
mod reads;
mod telling;
mod wait_calls;
use wait_calls::Asked;
