use serde::{Deserialize, Serialize};

use crate::model::PullRequestSelection;

#[derive(Clone, Debug, PartialEq)]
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
