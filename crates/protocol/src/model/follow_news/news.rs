//! The prompt carries the event so clients can show what happened even after the follow changes.

use serde::{Deserialize, Serialize};

use crate::model::start_news::PromptDrop;
use crate::model::{
    ChatId, Follow, FollowEnd, FollowOf, FollowUntil, LeftQueue, PullRequestNumber, SetupStatus, WorkspaceId,
};

/// One event, told once. Each of a follow of pull requests names the pull request it's about, and an end that's about
/// them all names those it was asked to follow. Each of a start's names the workspace, and its chat once it has one.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "happened", rename_all = "snake_case")]
pub enum FollowNews {
    #[n(1)]
    Chat {
        #[n(1)]
        #[serde(rename = "session")]
        chat: ChatId,
        #[n(2)]
        event: Box<crate::model::ChatNews>,
    },
    /// Older hubs recorded only the check names.
    #[n(2)]
    ChecksFailed {
        #[n(1)]
        pull_request: PullRequestNumber,
        #[n(2)]
        checks: Vec<String>,
    },
    /// Outside the merge queue.
    #[n(3)]
    Conflicts {
        #[n(1)]
        pull_request: PullRequestNumber,
    },
    #[n(4)]
    ChangesRequested {
        #[n(1)]
        pull_request: PullRequestNumber,
    },
    /// It left the merge queue without merging, or the queue can't merge it.
    #[n(5)]
    LeftQueue {
        #[n(1)]
        pull_request: PullRequestNumber,
        /// Only news from a hub that predates reasons has none. A new removal with no known cause says so.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(2)]
        reason: Option<QueueRemovalReason>,
    },
    /// It's a draft, which can't merge until it's marked ready, told of a follow until it's merged.
    #[n(6)]
    Draft {
        #[n(1)]
        pull_request: PullRequestNumber,
    },
    #[n(7)]
    NeedsRebase {
        #[n(1)]
        pull_request: PullRequestNumber,
    },
    /// What it's stacked on, or where it merges, changed.
    #[n(8)]
    StackChanged {
        #[n(1)]
        pull_request: PullRequestNumber,
    },
    /// It couldn't be read. `None` when none of them could.
    #[n(9)]
    Unavailable {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(1)]
        pull_request: Option<PullRequestNumber>,
    },
    /// Every pull request reached the follow's `until`, which ended it.
    #[n(10)]
    Reached {
        #[n(1)]
        until: FollowUntil,
        #[serde(default)]
        #[n(2)]
        pull_requests: Vec<PullRequestNumber>,
        /// PRs that satisfied a checks goal by merging.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[n(3)]
        merged: Vec<PullRequestNumber>,
    },
    /// It was closed without merging, which ended the follow.
    #[n(11)]
    Closed {
        #[n(1)]
        pull_request: PullRequestNumber,
    },
    /// GitHub has it no more, which ended the follow.
    #[n(12)]
    Gone {
        #[n(1)]
        pull_request: PullRequestNumber,
    },
    #[n(13)]
    TimedOut {
        #[serde(default)]
        #[n(1)]
        pull_requests: Vec<PullRequestNumber>,
    },
    /// The person stopped one follow. For a workspace start, `workspace` names the workspace.
    #[n(14)]
    StoppedByPerson {
        #[serde(default)]
        #[n(1)]
        pull_requests: Vec<PullRequestNumber>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(2)]
        workspace: Option<WorkspaceId>,
    },
    /// The agent of the chat a start made took the prompt, which ended the follow. `setup` is how the workspace's setup
    /// had ended, since the prompt is sent after one that failed too.
    #[n(15)]
    PromptTaken {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(1)]
        chat_follow_id: Option<crate::model::FollowId>,
        #[n(2)]
        workspace: WorkspaceId,
        #[n(3)]
        #[serde(rename = "session")]
        chat: ChatId,
        #[n(4)]
        setup: SetupStatus,
    },
    /// The prompt never reached the agent of the chat a start made, which ended the follow. `chat` is `None` when
    /// the workspace was archived before its chat was recorded.
    #[n(16)]
    PromptDropped {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(1)]
        chat_follow_id: Option<crate::model::FollowId>,
        #[n(2)]
        workspace: WorkspaceId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(3)]
        #[serde(rename = "session")]
        chat: Option<ChatId>,
        #[n(4)]
        why: PromptDrop,
    },
    /// The chat a start made couldn't be given the model, effort or mode the agent asked for, so its prompt wasn't
    /// sent, which ended the follow. The workspace and the chat stay.
    #[n(17)]
    SettingsRefused {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(1)]
        chat_follow_id: Option<crate::model::FollowId>,
        #[n(2)]
        workspace: WorkspaceId,
        #[n(3)]
        #[serde(rename = "session")]
        chat: ChatId,
        #[n(4)]
        why: String,
    },
    /// The workspace a start made is ready, but its chat couldn't be recorded or given the prompt, which ended the
    /// follow.
    #[n(18)]
    ChatNotStarted {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(1)]
        chat_follow_id: Option<crate::model::FollowId>,
        #[n(2)]
        workspace: WorkspaceId,
        #[n(3)]
        why: String,
    },
    /// Making the workspace failed, so it's gone, which ended the follow. `name` is for a client to draw it by, since
    /// its record is gone.
    #[n(19)]
    NotMade {
        #[n(1)]
        workspace: WorkspaceId,
        #[n(2)]
        name: String,
        #[n(3)]
        why: String,
    },
    /// The hub stopped while making the workspace, and the next one removed it, which ended the follow.
    #[n(20)]
    CutOff {
        #[n(1)]
        workspace: WorkspaceId,
        #[n(2)]
        name: String,
    },
    /// A failure is early when only a job outside the goal failed while required checks were pending.
    #[n(22)]
    CheckFailure {
        #[n(1)]
        pull_request: PullRequestNumber,
        #[n(2)]
        checks: Vec<FailedCheck>,
        #[n(3)]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        check_revision: Option<crate::model::CommitId>,
        #[n(4)]
        until: FollowUntil,
        #[n(5)]
        early: bool,
    },
    /// A member closed while another was still waiting. Older `Closed` events always ended the follow.
    #[n(23)]
    PullRequestClosed {
        #[n(1)]
        pull_request: PullRequestNumber,
    },
    #[n(24)]
    Reopened {
        #[n(1)]
        pull_request: PullRequestNumber,
    },
    /// The final result for several requested PRs when at least one closed without merging.
    #[n(25)]
    FinishedWithClosures {
        #[n(1)]
        until: FollowUntil,
        #[n(2)]
        satisfied: Vec<PullRequestNumber>,
        #[n(3)]
        closed: Vec<PullRequestNumber>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[n(4)]
        merged: Vec<PullRequestNumber>,
    },
    /// News a newer hub told.
    #[serde(other)]
    #[n(21)]
    Unknown,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FailedCheck {
    #[n(1)]
    pub name: String,
    #[n(2)]
    pub source: String,
    /// A required check can depend on a job that isn't itself required.
    #[n(3)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
}

/// Why a pull request left the merge queue, as known when the hub told the agent.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum QueueRemovalReason {
    #[n(1)]
    FailedChecks,
    #[n(2)]
    MergeConflict,
    #[n(3)]
    Manual,
    #[n(4)]
    StackInvalidated,
    #[serde(other)]
    #[n(5)]
    Unknown,
}

impl QueueRemovalReason {
    pub fn of(left: &LeftQueue) -> Self {
        match left.reason.as_str() {
            "failed_checks" => Self::FailedChecks,
            "merge_conflict" => Self::MergeConflict,
            "manual" => Self::Manual,
            "stack_invalidated" => Self::StackInvalidated,
            _ => Self::Unknown,
        }
    }
}

impl FollowNews {
    /// Whether the follow ended with it, which is the last it tells. `None` for news this build doesn't know.
    pub fn ends_it(&self) -> Option<bool> {
        match self {
            FollowNews::Chat { event, .. } => event.ends_it(),
            FollowNews::PullRequestClosed { .. }
            | FollowNews::Reopened { .. }
            | FollowNews::CheckFailure { .. }
            | FollowNews::ChecksFailed { .. }
            | FollowNews::Conflicts { .. }
            | FollowNews::ChangesRequested { .. }
            | FollowNews::LeftQueue { .. }
            | FollowNews::Draft { .. }
            | FollowNews::NeedsRebase { .. }
            | FollowNews::StackChanged { .. }
            | FollowNews::Unavailable { .. } => Some(false),
            FollowNews::Reached { .. }
            | FollowNews::FinishedWithClosures { .. }
            | FollowNews::Closed { .. }
            | FollowNews::Gone { .. }
            | FollowNews::TimedOut { .. }
            | FollowNews::StoppedByPerson { .. }
            | FollowNews::PromptTaken { .. }
            | FollowNews::PromptDropped { .. }
            | FollowNews::SettingsRefused { .. }
            | FollowNews::ChatNotStarted { .. }
            | FollowNews::NotMade { .. }
            | FollowNews::CutOff { .. } => Some(true),
            FollowNews::Unknown => None,
        }
    }

    /// The news the follow's record can supply. A workspace start supplies its own details unless the person
    /// stopped following it. Cancelling the chat or an agent ending its own follow sends no news.
    pub fn of_end(follow: &Follow) -> Option<FollowNews> {
        let how = follow.ended?.how;
        let followed = match &follow.of {
            FollowOf::PullRequests(followed) => followed,
            FollowOf::Chat { chat } => {
                let event = crate::model::ChatNews::of_end(how)?;
                return Some(Self::Chat { chat: chat.clone(), event: Box::new(event) });
            }
            FollowOf::Start { workspace } => {
                return (how == FollowEnd::CalledOffByPerson)
                    .then(|| Self::StoppedByPerson { pull_requests: Vec::new(), workspace: Some(workspace.clone()) });
            }
            FollowOf::Unknown => return None,
        };
        let pull_requests = followed.followed();
        let affected =
            (followed.watch.as_ref()).and_then(|watch| watch.affected.first()).or(pull_requests.first()).copied();
        match how {
            FollowEnd::Merged | FollowEnd::ChecksPassed => Some(FollowNews::Reached {
                until: followed.until,
                pull_requests,
                merged: followed.merged_during_checks(),
            }),
            FollowEnd::PartiallyCompleted | FollowEnd::Closed => {
                let closed = followed.watch.as_ref().map_or(&[][..], |watch| watch.affected.as_slice());
                if how == FollowEnd::Closed && closed.len() <= 1 {
                    return affected.map(|pull_request| FollowNews::Closed { pull_request });
                }
                let satisfied = pull_requests.into_iter().filter(|n| !closed.contains(n)).collect();
                Some(Self::FinishedWithClosures {
                    until: followed.until,
                    satisfied,
                    closed: closed.to_vec(),
                    merged: followed.merged_during_checks(),
                })
            }
            FollowEnd::NoPullRequest => affected.map(|pull_request| FollowNews::Gone { pull_request }),
            FollowEnd::TimedOut => Some(FollowNews::TimedOut { pull_requests }),
            FollowEnd::CalledOffByPerson => Some(Self::StoppedByPerson { pull_requests, workspace: None }),
            FollowEnd::Conflicts
            | FollowEnd::ChecksFailed
            | FollowEnd::ChangesRequested
            | FollowEnd::LeftQueue
            | FollowEnd::Draft
            | FollowEnd::StackChanged
            | FollowEnd::NeedsRebase
            | FollowEnd::Unavailable
            | FollowEnd::Cancelled
            | FollowEnd::Replaced
            | FollowEnd::PromptTaken
            | FollowEnd::PromptNotTaken
            | FollowEnd::ChatClosed
            | FollowEnd::WorkspaceArchived
            | FollowEnd::NotMade
            | FollowEnd::Unknown => None,
        }
    }
}
