use serde::{Deserialize, Serialize};

use crate::find::Needle;
use crate::model::{Seq, SessionId, WorkspaceId};

pub const MOST_HITS: usize = 20;

/// A literal search. The hub derives the project from the caller even for a narrower search.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SearchTranscript {
    pub query: String,
    pub workspace: Option<WorkspaceId>,
    pub chat: Option<SessionId>,
    pub kind: Option<MessageKind>,
    pub from: Option<Speaker>,
    pub since_ms: Option<i64>,
    pub until_ms: Option<i64>,
    pub before: Option<SearchPosition>,
}

#[derive(Debug, thiserror::Error)]
pub enum InvalidSearch {
    #[error("Give nonblank text up to {limit} characters.", limit = Needle::MOST_CHARS)]
    Query,
    #[error("Choose either a workspace or a chat.")]
    Scope,
    #[error("Choose prompt, proposal_response or reply.")]
    Kind,
    #[error("Choose person or agent.")]
    From,
    #[error("Give an end later than the start.")]
    Until,
    #[error("Use the before value from the previous page.")]
    Before,
}

impl SearchTranscript {
    pub fn needle(&self) -> Result<Needle, InvalidSearch> {
        if self.workspace.is_some() && self.chat.is_some() {
            return Err(InvalidSearch::Scope);
        }
        if self.kind == Some(MessageKind::Unknown) {
            return Err(InvalidSearch::Kind);
        }
        if self.from == Some(Speaker::Unknown) {
            return Err(InvalidSearch::From);
        }
        if self.since_ms.zip(self.until_ms).is_some_and(|(start, end)| start >= end) {
            return Err(InvalidSearch::Until);
        }
        if self.before.as_ref().is_some_and(|p| p.seq == Seq::default() || i64::try_from(p.seq.get()).is_err()) {
            return Err(InvalidSearch::Before);
        }
        if self.query.trim().is_empty() {
            return Err(InvalidSearch::Query);
        }
        Needle::new(&self.query).map_err(|_| InvalidSearch::Query)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    Prompt,
    ProposalResponse,
    Reply,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Speaker {
    Person,
    Agent,
    #[serde(other)]
    Unknown,
}

/// Many events can have the same timestamp. The chat and sequence break ties across pages.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SearchPosition {
    pub at_ms: i64,
    pub chat: SessionId,
    pub seq: Seq,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TranscriptHit {
    pub position: SearchPosition,
    pub workspace: WorkspaceId,
    pub kind: MessageKind,
    pub from: Speaker,
    pub snippet: String,
    /// The same exclusive upper bound as a prompt in the transcript reader.
    pub context_before: Seq,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TranscriptMatches {
    pub hits: Vec<TranscriptHit>,
    pub earlier: bool,
}
