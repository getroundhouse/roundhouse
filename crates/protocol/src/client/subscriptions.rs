//! The client picks each `subscription_id`, because what's followed can arrive before the reply does.

use serde::{Deserialize, Serialize};

use super::ApiError;
use crate::model::{Level, ProposalId, ReferenceAsk, TerminalId};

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
            Subject::Terminal { id } => Level::Terminal { id: id.clone() },
            Subject::Reference { reference } => Level::Reference { reference: reference.clone() },
            Subject::Proposal { id } => Level::Proposal { id: id.clone() },
            Subject::Unknown => Level::Unknown,
        }
    }
}

/// Every start not refused is going, and every stop is done.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Subscribed {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<Refused>,
}

/// Unknown levels are unsupported. A missing terminal returns `NotFound`. A reused ID for another subject
/// or a connection over its chip limit returns `InvalidRequest`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Refused {
    pub subscription_id: u64,
    pub error: ApiError,
}
