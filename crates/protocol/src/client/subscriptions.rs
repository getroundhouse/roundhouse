//! The client picks each `subscription_id`, because what's followed can arrive before the reply does.

use serde::{Deserialize, Serialize};

use super::ApiError;
use crate::model::{Level, Place, ProposalId, ReferenceAsk, Seq, SessionId, SubagentId, TerminalId, WorkspaceId};

/// A connection can show more chips than fit in a window, including those on a proposal page.
pub const MOST_PROPOSALS_SHOWN: usize = 200;

/// Stops go first, then starts, in order. A hub takes one connection's `Subscribe` requests in the order they were
/// sent, so a client needn't wait for one's reply before it sends the next. Starting an ID that already follows the
/// same thing sends nothing again, and stopping one that isn't there does nothing.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Subscribe {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stop: Vec<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub start: Vec<Subscription>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Subscription {
    pub subscription_id: u64,
    #[serde(flatten)]
    pub subject: Subject,
}

impl Subscription {
    pub fn new(subscription_id: u64, subject: Subject) -> Self {
        Self { subscription_id, subject }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "level", rename_all = "snake_case")]
pub enum Subject {
    /// Sends a [`Listed::Hub`](super::listed::Listed::Hub), then every notice at the hub's level.
    Hub,
    /// Sends a [`Listed::Workspace`](super::listed::Listed::Workspace), queued before the reply, then every notice at
    /// the workspace's level.
    Workspace { id: WorkspaceId },
    /// Sends a [`Listed::Session`](super::listed::Listed::Session), the events from `from`, the tail, and then every
    /// event, delta and notice at the session's level.
    Session {
        id: SessionId,
        /// The event to start from: after a reconnect, one past the last the client received. `None` starts from the
        /// first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<LogFrom>,
    },
    /// Sends `HubFrame::TerminalPicture` frames, the first fresh and whole, with at most one on its way at a time. Its
    /// shell's end comes as a `HubFrame::Terminal`.
    Terminal { id: TerminalId },
    /// Sends a [`Listed::Reference`](super::listed::Listed::Reference), then each change to it.
    Reference { reference: ReferenceAsk },
    /// The current title, chat and standing for one proposal, replaced in full on each change.
    Proposal { id: ProposalId },
    /// One a newer client sent, which the hub refuses as unsupported.
    #[serde(other)]
    Unknown,
}

impl Subject {
    pub fn level(&self) -> Level {
        match self {
            Subject::Hub => Level::Hub,
            Subject::Workspace { id } => Level::Workspace { id: id.clone() },
            Subject::Session { id, .. } => Level::Session { id: id.clone() },
            Subject::Terminal { id } => Level::Terminal { id: id.clone() },
            Subject::Reference { reference } => Level::Reference { reference: reference.clone() },
            Subject::Proposal { id } => Level::Proposal { id: id.clone() },
            Subject::Unknown => Level::Unknown,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum LogFrom {
    /// Every event.
    Seq { seq: Seq },
    /// Only the agent's own events, or only `subagent`'s, and only what that one is writing.
    Place {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subagent: Option<SubagentId>,
        place: Place,
    },
    /// One a newer client sent, which the hub refuses as unsupported.
    #[serde(other)]
    Unknown,
}

/// Every start not refused is going, and every stop is done.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Subscribed {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<Refused>,
}

/// `Unsupported` for a level or a `from` the hub doesn't know, `NotFound` for a workspace or a session it doesn't have
/// or a terminal that isn't open, and `InvalidRequest` for an ID that follows something else, or for more issues and
/// pull requests on one connection than [`MOST_REFERENCES_SHOWN`](super::github::MOST_REFERENCES_SHOWN).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Refused {
    pub subscription_id: u64,
    pub error: ApiError,
}
