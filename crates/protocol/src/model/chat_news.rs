//! A snapshot at the time of a chat event. The next turn may have replaced the reply,
//! changed the running tasks or cleared a failure by the time the follower wakes up.
use serde::{Deserialize, Serialize};

use super::{ApprovalId, ChatId, FollowEnd, ProposalId, RevisionNumber, Seq};
use crate::event::TaskKind;
use crate::link::Link;

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "happened", rename_all = "snake_case")]
pub enum ChatNews {
    #[n(1)]
    TurnEnded {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(1)]
        get_transcript_before: Option<Seq>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[n(2)]
        background: Vec<TaskKind>,
    },
    #[n(2)]
    TurnStopped {
        #[n(1)]
        get_transcript_before: Seq,
        #[n(2)]
        stopped_by: StoppedBy,
    },
    #[n(3)]
    Failed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(1)]
        get_transcript_before: Option<Seq>,
        #[n(2)]
        failure: ChatFailure,
    },
    #[n(4)]
    Asked {
        #[n(1)]
        question_id: ApprovalId,
        #[n(2)]
        question_count: usize,
        #[n(3)]
        first_question: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(4)]
        omitted_chars: Option<usize>,
    },
    #[n(5)]
    Proposed {
        #[n(1)]
        proposal: ProposalId,
        #[n(2)]
        revision: RevisionNumber,
        #[n(3)]
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(4)]
        omitted_chars: Option<usize>,
    },
    #[n(6)]
    PlanWaiting {
        /// The heading is for the transcript. A plan stays in the chat that needs approval.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(1)]
        title: Option<String>,
    },
    #[n(7)]
    PermissionRequested {
        #[n(1)]
        what: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(2)]
        omitted_chars: Option<usize>,
    },
    #[n(8)]
    StoppedByPerson,
    #[n(9)]
    ChatClosed,
    #[n(10)]
    WorkspaceArchived,
    #[serde(other)]
    #[n(11)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum StoppedBy {
    #[n(1)]
    Person,
    #[n(2)]
    Chat {
        #[n(1)]
        #[serde(rename = "session")]
        chat: ChatId,
    },
    #[serde(other)]
    #[n(3)]
    Unknown,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ChatFailure {
    #[n(1)]
    pub kind: FailureKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub omitted_chars: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub signal: Option<i32>,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    #[n(1)]
    TurnError,
    #[n(2)]
    RequestFailed,
    #[n(3)]
    AgentExited,
    #[n(4)]
    StartFailed,
    #[n(5)]
    AgentStopped,
    #[n(6)]
    WorkerLost,
    #[n(7)]
    HubRestart,
    #[n(8)]
    NoAccount,
    #[serde(other)]
    #[n(9)]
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

    pub(super) fn said(&self, chat: &ChatId) -> String {
        let chat = Link::Chat(chat.clone());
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
