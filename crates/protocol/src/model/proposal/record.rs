use std::fmt;

use serde::{Deserialize, Serialize};

use super::{Proposed, Response, RevisionSummary};
use crate::event::LinkedImage;
use crate::model::{ProposalId, Rev, SessionId, ToolUseId, WorkspaceId};

/// Only the newest revision can be answered. A list of proposals carries only the newest of each, and
/// [`ProposalRevisionsRead`](crate::client::proposals::ProposalRevisionsRead) reads the rest.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub id: ProposalId,
    pub workspace_id: WorkspaceId,
    pub session_id: SessionId,
    /// Its number says how many revisions there are.
    pub current: ProposalRevision,
    /// Each revision in short, oldest first, the newest too, so a chat draws each revision's line from the record
    /// rather than asking for them again whenever it changes. Empty draws no revision's line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub revisions: Vec<RevisionSummary>,
    /// On the proposal and not a revision, since it's the agent's act on the whole proposal. *Unconfirmed.*
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub withdrawn: Option<Withdrawal>,
    pub created_at_ms: i64,
    pub rev: Rev,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Withdrawal {
    pub why: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<ToolUseId>,
    pub at_ms: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProposalRevision {
    pub number: RevisionNumber,
    /// What changed since the revision before, in Markdown. Empty for the first.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub changed: String,
    /// The call the chat draws the line for. `None` from an agent's CLI that doesn't say which call a tool's use is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<ToolUseId>,
    pub proposed: Proposed,
    pub made_at_ms: i64,
    /// `None` while it waits for them, and for an earlier revision that was revised before they responded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<Response>,
    /// The worktree's images it points to, as they were when written, which a client reads with `AttachmentRead`. One
    /// that wasn't there, or wasn't an image inside the worktree, isn't named.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<LinkedImage>,
}

/// From 1. An answer names the revision the person read, so the hub refuses it once the agent has written another.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct RevisionNumber(pub u32);

impl RevisionNumber {
    pub const FIRST: Self = Self(1);

    #[must_use]
    pub fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

impl Proposal {
    pub fn revision(&self, number: RevisionNumber) -> Option<&RevisionSummary> {
        self.revisions.iter().find(|revision| revision.number == number)
    }

    pub fn revised(&self) -> bool {
        self.current.number > RevisionNumber::FIRST
    }
}

impl fmt::Display for RevisionNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
