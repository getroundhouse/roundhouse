//! What the hub keeps of an agent following pull requests. Each is told by the task of the wait tool that started it,
//! so it ends once, as against a monitor, which wakes the agent each time. A chat can have several open.

use serde::{Deserialize, Serialize};

use super::{FollowId, SessionId, ToolUseId, WorkspaceId};

/// Its serialized form is the one a wait had, since a worker's wait asks carry it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Follow {
    pub id: FollowId,
    pub session_id: SessionId,
    pub workspace_id: WorkspaceId,
    /// The legacy branch PR, or the first explicitly requested number. `watch` carries an explicit follow's scope.
    pub number: u64,
    /// The call that started it, so the same call asking again, as a CLI does when it reconnects, gets the follow it
    /// started. `None` when the CLI didn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<ToolUseId>,
    pub until: FollowUntil,
    pub started_at_ms: i64,
    /// `None` while it's open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<FollowEnded>,
    /// `None` for an ended follow the singular `wait_for_pull_request` tool started on the workspace's own pull
    /// request.
    #[serde(default, rename = "watching", skip_serializing_if = "Option::is_none")]
    pub watch: Option<Box<super::PullRequestWatch>>,
}

/// What ends a follow, beyond the pull request being done or needing the agent, which always do.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FollowUntil {
    /// Merged or closed, or something only the agent can deal with. *Unconfirmed*
    #[default]
    Done,
    /// Ends as `Done` does, and also once its checks have run and none failed, so the agent can then queue it.
    /// *Unconfirmed*
    Checks,
    RequiredChecks,
    AllChecks,
    Merged,
    /// One a newer worker sent, which waits as `Done` does.
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FollowEnded {
    pub at_ms: i64,
    pub how: FollowEnd,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FollowEnd {
    Merged,
    Closed,
    /// Outside the merge queue.
    Conflicts,
    ChecksFailed,
    ChangesRequested,
    /// It left the merge queue without merging, or the queue can't merge it.
    LeftQueue,
    /// It's a draft, which ends a follow until it's done, since a draft can't merge until it's marked ready.
    Draft,
    /// Its checks passed, which ends a follow until they do.
    ChecksPassed,
    /// The branch has no pull request any more, or has another one.
    NoPullRequest,
    StackChanged,
    NeedsRebase,
    TimedOut,
    Unavailable,
    /// Called off by its agent, or by closing its chat or archiving its workspace.
    Cancelled,
    /// Called off by the person, with Stop on its line.
    CalledOffByPerson,
    /// Called off by a subsequent wait on a hub that allows one active wait per chat.
    Replaced,
    #[serde(other)]
    Unknown,
}

impl FollowEnd {
    pub fn called_off(self) -> bool {
        match self {
            FollowEnd::Cancelled | FollowEnd::CalledOffByPerson | FollowEnd::Replaced => true,
            FollowEnd::Merged
            | FollowEnd::Closed
            | FollowEnd::Conflicts
            | FollowEnd::ChecksFailed
            | FollowEnd::ChangesRequested
            | FollowEnd::LeftQueue
            | FollowEnd::Draft
            | FollowEnd::ChecksPassed
            | FollowEnd::NoPullRequest
            | FollowEnd::StackChanged
            | FollowEnd::NeedsRebase
            | FollowEnd::TimedOut
            | FollowEnd::Unavailable
            | FollowEnd::Unknown => false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum Watching {
    /// The branch's pull request, for a wait asked for with no numbers.
    Branch { number: u64, until: FollowUntil },
    /// The pull requests asked for, with the lower ones of a stack, as it last read them.
    PullRequests { numbers: Vec<u64>, until: FollowUntil },
    #[serde(other)]
    Unknown,
}

/// What a turn the agent started by itself keeps of a wait it heard had ended. Not the whole [`Follow`], whose snapshot
/// of every pull request would make what's in it the log's stored form.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct EndedWait {
    pub id: FollowId,
    pub watching: Watching,
    /// `None` when the hub hadn't recorded its end, as when its tool answered with an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<FollowEnded>,
}

impl From<&Follow> for EndedWait {
    fn from(follow: &Follow) -> Self {
        EndedWait { id: follow.id.clone(), watching: follow.watching(), ended: follow.ended }
    }
}

impl Follow {
    pub fn watching(&self) -> Watching {
        match &self.watch {
            Some(watch) => Watching::PullRequests {
                numbers: watch.numbers().iter().map(|number| number.get()).collect(),
                until: self.until,
            },
            None => Watching::Branch { number: self.number, until: self.until },
        }
    }

    pub fn result(&self) -> Option<super::PullRequestWaitResult> {
        let ended = self.ended?;
        let watch = *self.watch.clone()?;
        let outcome = match ended.how {
            FollowEnd::Merged | FollowEnd::ChecksPassed => super::WaitOutcome::Reached,
            FollowEnd::TimedOut => super::WaitOutcome::TimedOut,
            FollowEnd::Unavailable => super::WaitOutcome::Unavailable,
            FollowEnd::Cancelled | FollowEnd::CalledOffByPerson | FollowEnd::Replaced => super::WaitOutcome::Cancelled,
            FollowEnd::Unknown => super::WaitOutcome::Unknown,
            FollowEnd::Closed
            | FollowEnd::Conflicts
            | FollowEnd::ChecksFailed
            | FollowEnd::ChangesRequested
            | FollowEnd::LeftQueue
            | FollowEnd::Draft
            | FollowEnd::NoPullRequest
            | FollowEnd::StackChanged
            | FollowEnd::NeedsRebase => super::WaitOutcome::NeedsAttention,
        };
        Some(super::PullRequestWaitResult { outcome, reason: ended.how, ended_at_ms: ended.at_ms, watch })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_follow_reads_back_as_itself_and_one_from_a_newer_hub_reads_as_unknown() {
        let follow = Follow {
            id: "w".into(),
            session_id: "s".into(),
            workspace_id: "v".into(),
            number: 12,
            call: Some("toolu_1".into()),
            until: FollowUntil::Checks,
            started_at_ms: 5,
            watch: None,
            ended: Some(FollowEnded { at_ms: 9, how: FollowEnd::LeftQueue }),
        };
        let json = serde_json::to_string(&follow).unwrap();

        assert_eq!(serde_json::from_str::<Follow>(&json).unwrap(), follow);
        let newer: FollowEnd = serde_json::from_str(r#""reverted""#).unwrap();
        let until: FollowUntil = serde_json::from_str(r#""review""#).unwrap();
        assert_eq!((newer, until), (FollowEnd::Unknown, FollowUntil::Unknown));
    }
}
