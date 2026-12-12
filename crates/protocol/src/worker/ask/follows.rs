//! A worker follows pull requests for its agent with these, told through the chat's queue. An older worker waits on
//! them with [`StartPullRequestWait`](super::StartPullRequestWait), told by its task.

use serde::{Deserialize, Serialize};

use super::{Answer, Ask, AskReply, PullRequestWaitUntil, WorkerAsk};
use crate::model::{AskKey, Follow, FollowId, FollowNews, FollowUntil, PullRequestSelection, ToolUseId};

/// Starts a follow of the pull requests, with the lower ones of each one's stack, and answers with it, saying the
/// problems they have as it starts, which it doesn't tell again. Where the chat has an open follow of the same pull
/// requests, told through its queue, that follow takes this ask's `until` and timeout instead. Asked again with the
/// same `key`, as a new hub is asked whatever the last didn't answer, it answers with the follow it started or changed,
/// whether or not it has ended.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StartFollow {
    pub pull_requests: PullRequestSelection,
    pub until: PullRequestWaitUntil,
    /// `None` for no timeout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_seconds: Option<u64>,
    /// `None` when the agent's CLI doesn't name its call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<ToolUseId>,
    pub key: AskKey,
}

impl Ask for StartFollow {
    type Answer = FollowAnswer;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::StartFollow(self)
    }
}

/// Ends one of the chat's follows, telling the agent nothing, since it asked. Asked again, or of one that has ended, it
/// answers with the follow as it ended.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StopFollow {
    pub follow: FollowId,
}

impl Ask for StopFollow {
    type Answer = FollowAnswer;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::StopFollow(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FollowAnswer {
    pub follow: Follow,
    /// The problems its pull requests have as it starts, which it doesn't tell, or as it last read them for a start
    /// asked again. None for a stop.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub already: Vec<FollowNews>,
    /// Set when the chat was already following these pull requests, to the `until` that follow had before this
    /// ask, which now has this ask's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earlier: Option<FollowUntil>,
}

impl Answer for FollowAnswer {
    fn read(reply: AskReply) -> Result<Self, AskReply> {
        let AskReply::Follow(answer) = reply else { return Err(reply) };
        Ok(answer)
    }
}
