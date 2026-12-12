use serde::{Deserialize, Serialize};

use super::{Answer, Ask, AskReply, WorkerAsk};
use crate::model::{Follow, FollowId, OwnPullRequest};

#[derive(Clone, Copy, Debug)]
pub struct ReadPullRequest;

impl Ask for ReadPullRequest {
    type Answer = PullRequestAnswer;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::PullRequest
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PullRequestAnswer {
    /// `None` when the branch has none.
    pub pull_request: Option<OwnPullRequest>,
}

impl Answer for PullRequestAnswer {
    fn read(reply: AskReply) -> Result<Self, AskReply> {
        let AskReply::PullRequest(answer) = reply else { return Err(reply) };
        Ok(answer)
    }
}

/// Goes at worker protocol 8: a worker of protocol 6 from before follows asks it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReadWait {
    pub wait: FollowId,
}

impl Ask for ReadWait {
    type Answer = WaitAnswer;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::Wait(self)
    }
}

/// Ends one of the session's waits, as cancelled, unless it has ended already.
///
/// Goes at worker protocol 8: a worker of protocol 6 from before follows asks it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CancelWait {
    pub wait: FollowId,
}

impl Ask for CancelWait {
    type Answer = WaitAnswer;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::CancelWait(self)
    }
}

/// Goes at worker protocol 8: a worker of protocol 6 from before follows asks for it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WaitAnswer {
    pub wait: Follow,
    /// A wait on pull requests it watches has none, since its watch carries what it read of them.
    pub pull_request: Option<OwnPullRequest>,
}

impl Answer for WaitAnswer {
    fn read(reply: AskReply) -> Result<Self, AskReply> {
        let AskReply::Wait(answer) = reply else { return Err(reply) };
        Ok(answer)
    }
}
