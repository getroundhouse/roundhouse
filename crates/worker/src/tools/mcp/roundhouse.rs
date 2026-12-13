//! The two MCP versions list different PR reads and share the same calls.
use serde_json::{Map, Value};

use super::super::{diff_comments, follows, project, proposals, pull_request, pull_requests, workspaces};
use super::Called;
use crate::asks::Asks;
use crate::tools::Caller;

/// Every tool after `reading`, the tool that reads pull requests, which differs between the versions of MCP.
pub(super) fn listed(reading: Value) -> Vec<Value> {
    let mut tools = vec![reading];
    tools.extend(follows::definitions());
    tools.push(diff_comments::definition());
    tools.extend(proposals::definitions());
    tools.push(project::definition());
    tools.extend(crate::tools::reads::definitions());
    tools.push(workspaces::definition());
    tools
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    PullRequest,
    PullRequests,
    Follow,
    StopFollowing,
    DiffComments,
    Propose,
    Revise,
    Withdraw,
    GetProposal,
    GetProject,
    StartWorkspace,
    Read(&'static crate::tools::reads::Read),
}

impl Tool {
    pub(super) fn named(name: &str) -> Option<Self> {
        match name {
            pull_requests::READ => Some(Tool::PullRequests),
            follows::FOLLOW => Some(Tool::Follow),
            follows::STOP => Some(Tool::StopFollowing),
            pull_request::NAME => Some(Tool::PullRequest),
            diff_comments::NAME => Some(Tool::DiffComments),
            proposals::PROPOSE => Some(Tool::Propose),
            proposals::REVISE => Some(Tool::Revise),
            proposals::WITHDRAW => Some(Tool::Withdraw),
            proposals::GET => Some(Tool::GetProposal),
            project::NAME => Some(Tool::GetProject),
            workspaces::START => Some(Tool::StartWorkspace),
            _ => crate::tools::reads::Read::named(name).map(Tool::Read),
        }
    }

    pub(super) async fn call(self, asks: &Asks, caller: &Caller, params: &Map<String, Value>) -> Called {
        let session_id = &caller.session_id;
        match self {
            Tool::PullRequests => pull_requests::read(asks, session_id, params).await,
            Tool::Follow => follows::follow(asks, session_id, params).await,
            Tool::StopFollowing => follows::stop(asks, session_id, params).await,
            Tool::PullRequest => pull_request::call(asks, session_id).await,
            Tool::DiffComments => diff_comments::call(asks, session_id).await,
            Tool::Propose => proposals::propose(asks, caller, params).await,
            Tool::Revise => proposals::revise(asks, caller, params).await,
            Tool::Withdraw => proposals::withdraw(asks, caller, params).await,
            Tool::GetProposal => proposals::get(asks, session_id, params).await,
            Tool::Read(read) => read.call(asks, session_id, params).await,
            Tool::GetProject => project::call(asks, session_id).await,
            Tool::StartWorkspace => workspaces::start(asks, caller, params).await,
        }
    }
}
