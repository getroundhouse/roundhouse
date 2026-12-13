use serde::{Deserialize, Serialize};

use crate::model::{Follow, FollowId, OwnPullRequest};

#[derive(Clone, Copy, Debug)]
pub struct ReadPullRequest;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PullRequestAnswer {
    /// `None` when the branch has none.
    pub pull_request: Option<OwnPullRequest>,
}

/// Goes at worker protocol 8: a worker of protocol 6 from before follows asks it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReadWait {
    pub wait: FollowId,
}

/// Ends one of the session's waits, as cancelled, unless it has ended already.
///
/// Goes at worker protocol 8: a worker of protocol 6 from before follows asks it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CancelWait {
    pub wait: FollowId,
}

/// Goes at worker protocol 8: a worker of protocol 6 from before follows asks for it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WaitAnswer {
    pub wait: Follow,
    /// A wait on pull requests it watches has none, since its watch carries what it read of them.
    pub pull_request: Option<OwnPullRequest>,
}
