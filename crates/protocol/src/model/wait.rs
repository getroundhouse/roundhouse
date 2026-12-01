//! A wait ends once, as against a monitor, which wakes the agent each time. A chat can have several open.

use serde::{Deserialize, Serialize};

use super::{SessionId, ToolUseId, WaitId, WorkspaceId};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Wait {
    pub id: WaitId,
    pub session_id: SessionId,
    pub workspace_id: WorkspaceId,
    /// The legacy branch PR, or the first explicitly requested number. `watch` carries an explicit wait's scope.
    pub number: u64,
    /// The call that started it, so the same call asking again, as a CLI does when it reconnects, gets the wait it
    /// started. `None` when the CLI didn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<ToolUseId>,
    pub until: WaitUntil,
    pub started_at_ms: i64,
    /// `None` while it waits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<WaitEnded>,
    /// `None` for an ended wait the singular `wait_for_pull_request` tool started on the workspace's own pull request.
    #[serde(default, rename = "watching", skip_serializing_if = "Option::is_none")]
    pub watch: Option<Box<super::PullRequestWatch>>,
}

/// What ends a wait, beyond the pull request being done or needing the agent, which always do.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum WaitUntil {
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
pub struct WaitEnded {
    pub at_ms: i64,
    pub how: WaitEnd,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WaitEnd {
    Merged,
    Closed,
    /// Outside the merge queue.
    Conflicts,
    ChecksFailed,
    ChangesRequested,
    /// It left the merge queue without merging, or the queue can't merge it.
    LeftQueue,
    /// It's a draft, which ends a wait until it's done, since a draft can't merge until it's marked ready.
    Draft,
    /// Its checks passed, which ends a wait until they do.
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

impl WaitEnd {
    pub fn called_off(self) -> bool {
        match self {
            WaitEnd::Cancelled | WaitEnd::CalledOffByPerson | WaitEnd::Replaced => true,
            WaitEnd::Merged
            | WaitEnd::Closed
            | WaitEnd::Conflicts
            | WaitEnd::ChecksFailed
            | WaitEnd::ChangesRequested
            | WaitEnd::LeftQueue
            | WaitEnd::Draft
            | WaitEnd::ChecksPassed
            | WaitEnd::NoPullRequest
            | WaitEnd::StackChanged
            | WaitEnd::NeedsRebase
            | WaitEnd::TimedOut
            | WaitEnd::Unavailable
            | WaitEnd::Unknown => false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum Watching {
    /// The branch's pull request, for a wait asked for with no numbers.
    Branch { number: u64, until: WaitUntil },
    /// The pull requests asked for, with the lower ones of a stack, as it last read them.
    PullRequests { numbers: Vec<u64>, until: WaitUntil },
    #[serde(other)]
    Unknown,
}

/// What a turn the agent started by itself keeps of a wait it heard had ended. Not the whole [`Wait`], whose snapshot
/// of every pull request would make what's in it the log's stored form.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct EndedWait {
    pub id: WaitId,
    pub watching: Watching,
    /// `None` when the hub hadn't recorded its end, as when its tool answered with an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<WaitEnded>,
}

impl From<&Wait> for EndedWait {
    fn from(wait: &Wait) -> Self {
        EndedWait { id: wait.id.clone(), watching: wait.watching(), ended: wait.ended }
    }
}

impl Wait {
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
            WaitEnd::Merged | WaitEnd::ChecksPassed => super::WaitOutcome::Reached,
            WaitEnd::TimedOut => super::WaitOutcome::TimedOut,
            WaitEnd::Unavailable => super::WaitOutcome::Unavailable,
            WaitEnd::Cancelled | WaitEnd::CalledOffByPerson | WaitEnd::Replaced => super::WaitOutcome::Cancelled,
            WaitEnd::Unknown => super::WaitOutcome::Unknown,
            WaitEnd::Closed
            | WaitEnd::Conflicts
            | WaitEnd::ChecksFailed
            | WaitEnd::ChangesRequested
            | WaitEnd::LeftQueue
            | WaitEnd::Draft
            | WaitEnd::NoPullRequest
            | WaitEnd::StackChanged
            | WaitEnd::NeedsRebase => super::WaitOutcome::NeedsAttention,
        };
        Some(super::PullRequestWaitResult { outcome, reason: ended.how, ended_at_ms: ended.at_ms, watch })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_reads_back_as_itself_and_one_from_a_newer_hub_reads_as_unknown() {
        let wait = Wait {
            id: "w".into(),
            session_id: "s".into(),
            workspace_id: "v".into(),
            number: 12,
            call: Some("toolu_1".into()),
            until: WaitUntil::Checks,
            started_at_ms: 5,
            watch: None,
            ended: Some(WaitEnded { at_ms: 9, how: WaitEnd::LeftQueue }),
        };
        let json = serde_json::to_string(&wait).unwrap();

        assert_eq!(serde_json::from_str::<Wait>(&json).unwrap(), wait);
        let newer: WaitEnd = serde_json::from_str(r#""reverted""#).unwrap();
        let until: WaitUntil = serde_json::from_str(r#""review""#).unwrap();
        assert_eq!((newer, until), (WaitEnd::Unknown, WaitUntil::Unknown));
    }
}
