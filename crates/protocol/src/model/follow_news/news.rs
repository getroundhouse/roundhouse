//! What a follow told through its chat's queue tells, as the prompt it's told in carries it, so a client draws it from
//! what happened then rather than from the follow's record, which changes after. The words for each are here, as the
//! hub tells the agent and the worker's tools answer it.

use serde::{Deserialize, Serialize};

use crate::link::Link;
use crate::model::start_news::{self, PromptDrop};
use crate::model::{
    Follow, FollowEnd, FollowOf, FollowUntil, LeftQueue, PullRequestNumber, SessionId, SetupStatus, WorkspaceId,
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
        session: SessionId,
        #[n(2)]
        event: Box<crate::model::ChatNews>,
    },
    /// Its required checks failed, or any of them for a follow until all checks, by their names.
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
    /// The person ended it, with Stop on its line. `workspace` is the one a follow of a start followed.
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
        session: SessionId,
        #[n(4)]
        setup: SetupStatus,
    },
    /// The prompt never reached the agent of the chat a start made, which ended the follow. `session` is `None` when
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
        session: Option<SessionId>,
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
        session: SessionId,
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
    /// News a newer hub told.
    #[serde(other)]
    #[n(21)]
    Unknown,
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
            FollowNews::ChecksFailed { .. }
            | FollowNews::Conflicts { .. }
            | FollowNews::ChangesRequested { .. }
            | FollowNews::LeftQueue { .. }
            | FollowNews::Draft { .. }
            | FollowNews::NeedsRebase { .. }
            | FollowNews::StackChanged { .. }
            | FollowNews::Unavailable { .. } => Some(false),
            FollowNews::Reached { .. }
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

    /// What `follow`'s end tells, so an end is told as it's kept. None while it's open, and for an end its agent asked
    /// for, which it knows, or one only a follow told by its task comes to. None for a kind this build doesn't know. A
    /// start's end tells only the person's Stop this way, since its other ends say more than the follow keeps, so
    /// each is told where it happens.
    pub fn of_end(follow: &Follow) -> Option<FollowNews> {
        let followed = match &follow.of {
            FollowOf::PullRequests(followed) => followed,
            FollowOf::Start { workspace } => {
                let workspace = Some(workspace.clone());
                return (follow.ended?.how == FollowEnd::CalledOffByPerson)
                    .then(|| FollowNews::StoppedByPerson { pull_requests: Vec::new(), workspace });
            }
            FollowOf::Chat { session } => {
                let event = crate::model::ChatNews::of_end(follow.ended?.how)?;
                return Some(Self::Chat { session: session.clone(), event: Box::new(event) });
            }
            FollowOf::Unknown => return None,
        };
        let pull_requests = followed.followed();
        let affected =
            (followed.watch.as_ref()).and_then(|watch| watch.affected.first()).or(pull_requests.first()).copied();
        match follow.ended?.how {
            FollowEnd::Merged | FollowEnd::ChecksPassed => {
                Some(FollowNews::Reached { until: followed.until, pull_requests })
            }
            FollowEnd::Closed => affected.map(|pull_request| FollowNews::Closed { pull_request }),
            FollowEnd::NoPullRequest => affected.map(|pull_request| FollowNews::Gone { pull_request }),
            FollowEnd::TimedOut => Some(FollowNews::TimedOut { pull_requests }),
            FollowEnd::CalledOffByPerson => Some(FollowNews::StoppedByPerson { pull_requests, workspace: None }),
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

    /// What happened, as a sentence without its full stop.
    pub fn said(&self) -> String {
        let n = |number: &PullRequestNumber| format!("#{}", number.get());
        match self {
            FollowNews::Chat { session, event } => event.said(session),
            FollowNews::ChecksFailed { pull_request, checks } => {
                format!("{}'s checks failed: {}", n(pull_request), checks.join(", "))
            }
            FollowNews::Conflicts { pull_request } => format!("{} conflicts with its base", n(pull_request)),
            FollowNews::ChangesRequested { pull_request } => format!("Changes were requested on {}", n(pull_request)),
            FollowNews::LeftQueue { pull_request, reason } => {
                let number = n(pull_request);
                match reason {
                    Some(QueueRemovalReason::FailedChecks) => {
                        format!("{number} left the merge queue because checks failed")
                    }
                    Some(QueueRemovalReason::MergeConflict) => {
                        format!("{number} left the merge queue because of a merge conflict")
                    }
                    Some(QueueRemovalReason::Manual) => format!("{number} was manually removed from the merge queue"),
                    Some(QueueRemovalReason::StackInvalidated) => {
                        format!("{number} left the merge queue because its stack was invalidated")
                    }
                    Some(QueueRemovalReason::Unknown) => format!("{number} left the merge queue for an unknown reason"),
                    None => format!("{number} left the merge queue without merging"),
                }
            }
            FollowNews::Draft { pull_request } => format!("{} is a draft, which can't merge", n(pull_request)),
            FollowNews::NeedsRebase { pull_request } => format!("{} needs rebasing onto its base", n(pull_request)),
            FollowNews::StackChanged { pull_request } => format!("{}'s place in its stack changed", n(pull_request)),
            FollowNews::Unavailable { pull_request: Some(pull_request) } => {
                format!("{} couldn't be read from GitHub", n(pull_request))
            }
            FollowNews::Unavailable { pull_request: None } => "The pull requests couldn't be read from GitHub".into(),
            FollowNews::Reached { until, pull_requests } => reached(*until, &all(pull_requests)),
            FollowNews::Closed { pull_request } => format!("{} was closed", n(pull_request)),
            FollowNews::Gone { pull_request } => format!("{} is gone from GitHub", n(pull_request)),
            FollowNews::TimedOut { pull_requests } => format!("Time ran out following {}", all(pull_requests)),
            FollowNews::StoppedByPerson { workspace: Some(workspace), .. } => {
                format!("The person stopped following the start of {}", Link::Workspace(workspace.clone()))
            }
            FollowNews::StoppedByPerson { pull_requests, workspace: None } => {
                format!("The person stopped following {}", all(pull_requests))
            }
            FollowNews::PromptTaken { workspace, session, setup, .. } => start_news::taken(workspace, session, *setup),
            FollowNews::PromptDropped { workspace, session, why, .. } => {
                start_news::dropped(workspace, session.as_ref(), *why)
            }
            FollowNews::SettingsRefused { workspace, session, why, .. } => start_news::refused(workspace, session, why),
            FollowNews::ChatNotStarted { workspace, why, .. } => {
                format!("Roundhouse made {} but couldn't start its chat ({why})", Link::Workspace(workspace.clone()))
            }
            FollowNews::NotMade { workspace, why, .. } => {
                format!("Roundhouse couldn't make {}: {why}", Link::Workspace(workspace.clone()))
            }
            FollowNews::CutOff { workspace, .. } => {
                format!("Roundhouse restarted while making {}, so it's gone", Link::Workspace(workspace.clone()))
            }
            FollowNews::Unknown => "Something happened".into(),
        }
    }
}

fn reached(until: FollowUntil, numbers: &str) -> String {
    match until {
        FollowUntil::Merged => format!("{numbers} merged"),
        FollowUntil::RequiredChecks => format!("The required checks passed on {numbers}"),
        FollowUntil::AllChecks => format!("Every check passed on {numbers}"),
        FollowUntil::Done | FollowUntil::Checks | FollowUntil::Unknown => format!("Finished following {numbers}"),
    }
}

/// Those an end that's about them all names, which a hub that kept none of them names as theirs.
fn all(numbers: &[PullRequestNumber]) -> String {
    if numbers.is_empty() {
        return "its pull requests".to_string();
    }
    PullRequestNumber::named(numbers)
}
