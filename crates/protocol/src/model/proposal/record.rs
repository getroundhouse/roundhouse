use std::fmt;

use serde::{Deserialize, Serialize};

use super::{Proposed, Response, RevisionSummary};
use crate::event::LinkedImage;
use crate::model::{ProposalId, Rev, SessionId, ToolUseId, WorkspaceId};

/// Only the newest revision can be answered. A list carries only that revision in full.
/// Read earlier bodies with `Proposals.revisions` on Client 7 or
/// [`ProposalRevisionsRead`](crate::client::proposals::ProposalRevisionsRead) on Client 6.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    #[n(1)]
    pub id: ProposalId,
    #[n(2)]
    pub workspace_id: WorkspaceId,
    #[n(3)]
    pub session_id: SessionId,
    /// Its number says how many revisions there are.
    #[n(4)]
    pub current: ProposalRevision,
    /// Each revision in short, oldest first, the newest too, so a chat draws each revision's line from the record
    /// rather than asking for them again whenever it changes. Empty draws no revision's line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(5)]
    pub revisions: Vec<RevisionSummary>,
    /// On the proposal and not a revision, since it's the agent's act on the whole proposal. *Unconfirmed.*
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(6)]
    pub withdrawn: Option<Withdrawal>,
    #[n(7)]
    pub created_at_ms: i64,
    #[n(8)]
    pub rev: Rev,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Withdrawal {
    #[n(1)]
    pub why: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub call: Option<ToolUseId>,
    #[n(3)]
    pub at_ms: i64,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProposalRevision {
    #[n(1)]
    pub number: RevisionNumber,
    /// What changed since the revision before, in Markdown. Empty for the first.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[n(2)]
    pub changed: String,
    /// The call the chat draws the line for. `None` from an agent's CLI that doesn't say which call a tool's use is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub call: Option<ToolUseId>,
    #[n(4)]
    pub proposed: Proposed,
    #[n(5)]
    pub made_at_ms: i64,
    /// `None` while it waits for them, and for an earlier revision that was revised before they responded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(6)]
    pub response: Option<Response>,
    /// The worktree's images it points to, as they were when written, which a client reads with `AttachmentRead`. One
    /// that wasn't there, or wasn't an image inside the worktree, isn't named.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(7)]
    pub images: Vec<LinkedImage>,
}

/// From 1. An answer names the revision the person read, so the hub refuses it once the agent has written another.
#[rrpc::message(transparent)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct RevisionNumber(#[cbor(decode_with = "number")] pub u32);

fn number<C>(decoder: &mut rrpc::minicbor::Decoder<'_>, _: &mut C) -> Result<u32, rrpc::minicbor::decode::Error> {
    decoder.decode::<std::num::NonZeroU32>().map(std::num::NonZeroU32::get)
}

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
