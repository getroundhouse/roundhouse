use serde::{Deserialize, Serialize};

use crate::model::{PullRequestSelection, ToolUseId};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReadPullRequests {
    pub pull_requests: PullRequestSelection,
}

/// An instruction, not recorded data: unknown values are refused by the protocol envelope.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PullRequestWaitUntil {
    RequiredChecks,
    AllChecks,
    Merged,
}

/// Starts a follow told by the task of the wait tool that asks it, which ends at the first problem.
///
/// Goes at worker protocol 8: a worker of protocol 6 from before follows asks it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StartPullRequestWait {
    pub pull_requests: PullRequestSelection,
    pub until: PullRequestWaitUntil,
    pub timeout_seconds: Option<u64>,
    pub call: Option<ToolUseId>,
}
