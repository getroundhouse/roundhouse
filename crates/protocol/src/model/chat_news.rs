//! A snapshot at the time of a chat event. The next turn may have replaced the reply,
//! changed the running tasks or cleared a failure by the time the follower wakes up.
use serde::{Deserialize, Serialize};

use super::{ApprovalId, FollowEnd, ProposalId, RevisionNumber, Seq, SessionId};
use crate::event::TaskKind;
use crate::link::Link;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "happened", rename_all = "snake_case")]
pub enum ChatNews {
    TurnEnded {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        get_transcript_before: Option<Seq>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        background: Vec<TaskKind>,
    },
    TurnStopped {
        get_transcript_before: Seq,
        stopped_by: StoppedBy,
    },
    Failed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        get_transcript_before: Option<Seq>,
        failure: ChatFailure,
    },
    Asked {
        question_id: ApprovalId,
        question_count: usize,
        first_question: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        omitted_chars: Option<usize>,
    },
    Proposed {
        proposal: ProposalId,
        revision: RevisionNumber,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        omitted_chars: Option<usize>,
    },
    PlanWaiting {
        /// The heading is for the transcript. A plan stays in the chat that needs approval.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    PermissionRequested {
        what: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        omitted_chars: Option<usize>,
    },
    StoppedByPerson,
    ChatClosed,
    WorkspaceArchived,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum StoppedBy {
    Person,
    Chat {
        session: SessionId,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ChatFailure {
    pub kind: FailureKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omitted_chars: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<i32>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    TurnError,
    RequestFailed,
    AgentExited,
    StartFailed,
    AgentStopped,
    WorkerLost,
    HubRestart,
    NoAccount,
    #[serde(other)]
    Unknown,
}

impl ChatNews {
    pub(super) fn of_end(how: FollowEnd) -> Option<Self> {
        if how == FollowEnd::CalledOffByPerson {
            Some(Self::StoppedByPerson)
        } else if how == FollowEnd::ChatClosed {
            Some(Self::ChatClosed)
        } else if how == FollowEnd::WorkspaceArchived {
            Some(Self::WorkspaceArchived)
        } else {
            None
        }
    }

    pub fn ends_it(&self) -> Option<bool> {
        match self {
            Self::ChatClosed | Self::WorkspaceArchived | Self::StoppedByPerson => Some(true),
            Self::Unknown => None,
            Self::TurnEnded { .. }
            | Self::Failed { .. }
            | Self::TurnStopped { .. }
            | Self::PlanWaiting { .. }
            | Self::PermissionRequested { .. }
            | Self::Asked { .. }
            | Self::Proposed { .. } => Some(false),
        }
    }

    pub(super) fn said(&self, session: &SessionId) -> String {
        let chat = Link::Session(session.clone());
        match self {
            Self::TurnEnded { .. } => format!("A turn ended in {chat}"),
            Self::TurnStopped { .. } => format!("The turn stopped in {chat}"),
            Self::Failed { .. } => format!("The agent in {chat} failed"),
            Self::Asked { first_question, .. } => format!("The agent in {chat} asked {first_question}"),
            Self::Proposed { title, .. } => format!("The agent in {chat} proposed {title}"),
            Self::PlanWaiting { .. } => format!("A plan in {chat} needs the person's approval"),
            Self::PermissionRequested { .. } => format!("The agent in {chat} needs permission"),
            Self::StoppedByPerson => format!("The person stopped following {chat}"),
            Self::ChatClosed => format!("{chat} closed"),
            Self::WorkspaceArchived => format!("The workspace of {chat} was archived"),
            Self::Unknown => format!("Something happened in {chat}"),
        }
    }
}

impl From<crate::event::ExitReason> for FailureKind {
    fn from(reason: crate::event::ExitReason) -> Self {
        use crate::event::ExitReason;
        match reason {
            ExitReason::Unexpected => FailureKind::AgentExited,
            ExitReason::Requested => FailureKind::AgentStopped,
            ExitReason::WorkerLost => FailureKind::WorkerLost,
            ExitReason::HubRestart => FailureKind::HubRestart,
            ExitReason::StartFailed => FailureKind::StartFailed,
            ExitReason::Unknown => FailureKind::Unknown,
        }
    }
}
