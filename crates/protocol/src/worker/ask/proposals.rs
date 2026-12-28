use crate::attachment::NewAttachment;
use crate::event::LinkedImage;
use crate::model::{AskKey, Proposal, ProposalId, ProposalRevision, Proposed, RevisionNumber, ToolUseId};

/// Makes a proposal in the agent's chat, which a hub refuses, saying why, when [`Proposed::check`] does. Asked again
/// with the same `key`, the hub returns the original proposal.
#[derive(Clone, Debug, PartialEq)]
pub struct Propose {
    pub proposed: Proposed,
    /// When its CLI says, which the chat draws the proposal's line for.
    pub call: Option<ToolUseId>,
    pub key: AskKey,
    /// The images what the agent wrote points to in the worktree, which the hub keeps with the revision.
    pub images: Vec<LinkedImage>,
    pub attachments: Vec<NewAttachment>,
}

/// Whether or not the person has answered the newest revision. Refused, saying why, when [`Proposed::check`] does, and
/// as not found for another chat's proposal. Asked again with the same `key`, it answers with the proposal as it is
/// now.
#[derive(Clone, Debug, PartialEq)]
pub struct Revise {
    pub id: ProposalId,
    pub proposed: Proposed,
    pub changed: String,
    pub call: Option<ToolUseId>,
    pub key: AskKey,
    pub images: Vec<LinkedImage>,
    pub attachments: Vec<NewAttachment>,
}

/// Refused without `why`, as a conflict once the person has chosen, and as not found for another chat's proposal.
/// Asked again, it answers with the proposal as it was withdrawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Withdraw {
    pub id: ProposalId,
    /// In a sentence, which the person reads in the proposal's tab.
    pub why: String,
    pub call: Option<ToolUseId>,
}

/// Reads a proposal, with `revision` in full when it isn't the newest. Another chat's proposal is refused as not found,
/// and so is a revision it doesn't have.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadProposal {
    pub id: ProposalId,
    pub revision: Option<RevisionNumber>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProposalRecord {
    pub proposal: Proposal,
    pub revision: Option<Box<ProposalRevision>>,
}
