use protocol::client::chat_controls::Suspension;
use protocol::client::prompts::PromptRefusal;
use protocol::model::StoppedBy;
use serde::{Deserialize, Serialize};

/// Whether the chat may start work, whatever its agent is doing.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ScheduleControl {
    #[default]
    Active,
    /// Prompts already sent still go. Nothing is taken from the queue until someone sends another.
    Failed {
        why: Failure,
    },
    /// `failed` is the cause once the worker reports that the attempt failed. Only a person starts another.
    Stopping {
        failed: Option<String>,
        by: StoppedBy,
    },
    Stopped,
}

/// The stored failure includes the original diagnostic.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "failed", rename_all = "snake_case")]
pub enum Failure {
    Turn {
        errors: Vec<String>,
    },
    Launch {
        cause: String,
    },
    /// During a turn.
    Exit {
        code: Option<i32>,
        signal: Option<i32>,
    },
    /// The worker was replaced during a turn, so nobody can say how the turn ended.
    Interrupted,
    #[serde(other)]
    Unknown,
}

impl Failure {
    pub fn suspension(&self) -> Suspension {
        match self {
            Self::Turn { .. } => Suspension::Turn,
            Self::Launch { .. } => Suspension::Launch,
            Self::Exit { .. } => Suspension::Exit,
            Self::Interrupted => Suspension::Interrupted,
            Self::Unknown => Suspension::Unknown,
        }
    }

    pub fn interrupted(&self) -> bool {
        self.suspension().interrupted()
    }
}

/// Nothing was saved. The message is for the person or the agent that asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("This chat is stopping. Try again once it stops.")]
    Stopping,
    #[error("This chat's goal isn't finished. Finish or clear it before switching agents.")]
    UnfinishedGoal,
    #[error("Queue the prompt for later or wait until the chat is idle to switch agents.")]
    AgentBusy,
    #[error("that prompt has already been sent")]
    AlreadySent,
    #[error("the queued prompt changed since you read it")]
    EditConflict,
    #[error("that prompt isn't queued")]
    Missing,
    #[error("a prompt has to say something or carry a file")]
    Empty,
    #[error("The message ID is too long.")]
    IdTooLong,
    #[error("the chat doesn't have one of the prompt's files")]
    MissingFile,
    #[error("there's nothing to compact until the agent has had a turn")]
    NothingToCompact,
    #[error("this chat is closed")]
    ChatClosed,
    #[error("this workspace isn't open")]
    WorkspaceNotOpen,
    /// Of something said out loud, or about a reply read out.
    #[error("conversation mode is off")]
    ConversationOff,
    #[error("another device has the conversation")]
    ConversationElsewhere,
}

impl ScheduleControl {
    /// After a fresh prompt or goal. `None` while stopping, which refuses it.
    #[must_use]
    pub fn resumed(&self) -> Option<Self> {
        match self {
            Self::Active | Self::Failed { .. } | Self::Stopped => Some(Self::Active),
            Self::Stopping { .. } => None,
        }
    }

    #[must_use]
    pub fn after_a_failure(self, why: Failure) -> Self {
        match self {
            Self::Active | Self::Failed { .. } => Self::Failed { why },
            Self::Stopping { .. } | Self::Stopped => self,
        }
    }

    /// After Stop. `None` if there's nothing more to do: it has stopped, or an attempt has yet to say how it went.
    #[must_use]
    pub fn stopped(&self, by: StoppedBy, may_be_running: bool) -> Option<Self> {
        match self {
            Self::Active | Self::Failed { .. } if !may_be_running => Some(Self::Stopped),
            Self::Active | Self::Failed { .. } | Self::Stopping { failed: Some(_), .. } => {
                Some(Self::Stopping { failed: None, by })
            }
            Self::Stopping { failed: None, .. } | Self::Stopped => None,
        }
    }

    /// After the worker says all the chat's work has ended.
    #[must_use]
    pub fn all_work_ended(self) -> Self {
        match self {
            Self::Stopping { .. } => Self::Stopped,
            Self::Active | Self::Failed { .. } | Self::Stopped => self,
        }
    }

    #[must_use]
    pub fn stop_failed(self, cause: String) -> Self {
        match self {
            Self::Stopping { by, .. } => Self::Stopping { failed: Some(cause), by },
            Self::Active | Self::Failed { .. } | Self::Stopped => self,
        }
    }
}

impl From<Refusal> for PromptRefusal {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Stopping => Self::Stopping,
            Refusal::UnfinishedGoal => Self::UnfinishedGoal,
            Refusal::AgentBusy => Self::AgentBusy,
            Refusal::AlreadySent => Self::AlreadySent,
            Refusal::EditConflict => Self::EditConflict,
            Refusal::Missing => Self::Missing,
            Refusal::MissingFile => Self::MissingFile,
            Refusal::Empty
            | Refusal::IdTooLong
            | Refusal::NothingToCompact
            | Refusal::ChatClosed
            | Refusal::WorkspaceNotOpen
            | Refusal::ConversationOff
            | Refusal::ConversationElsewhere => Self::Other(refusal.to_string()),
        }
    }
}
