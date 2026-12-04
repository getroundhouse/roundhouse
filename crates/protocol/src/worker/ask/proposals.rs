use serde::{Deserialize, Serialize};

use super::{Answer, Ask, AskReply, WorkerAsk};
use crate::attachment::NewAttachment;
use crate::event::LinkedImage;
use crate::model::{AskKey, Proposal, ProposalId, ProposalRevision, Proposed, RevisionNumber, ToolUseId};

/// Makes a proposal in the agent's chat, which a hub refuses, saying why, when [`Proposed::check`] does. Asked again
/// with the same `key`, as a new hub is asked whatever the last didn't answer, it answers with the one it made.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Propose {
    pub proposed: Proposed,
    /// When its CLI says, which the chat draws the proposal's line for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<ToolUseId>,
    pub key: AskKey,
    /// The images what the agent wrote points to in the worktree, which the hub keeps with the revision.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<LinkedImage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<NewAttachment>,
}

impl Ask for Propose {
    type Answer = ProposalRecord;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::Propose(self)
    }
}

/// Whether or not the person has answered the newest revision. Refused, saying why, when [`Proposed::check`] does, and
/// as not found for another chat's proposal. Asked again with the same `key`, it answers with the proposal as it is
/// now.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Revise {
    pub id: ProposalId,
    pub proposed: Proposed,
    pub changed: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<ToolUseId>,
    pub key: AskKey,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<LinkedImage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<NewAttachment>,
}

impl Ask for Revise {
    type Answer = ProposalRecord;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::Revise(self)
    }
}

/// Refused without `why`, as a conflict once the person has chosen, and as not found for another chat's proposal.
/// Asked again, it answers with the proposal as it was withdrawn.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Withdraw {
    pub id: ProposalId,
    /// In a sentence, which the person reads in the proposal's tab.
    pub why: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<ToolUseId>,
}

impl Ask for Withdraw {
    type Answer = ProposalRecord;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::Withdraw(self)
    }
}

/// Reads a proposal, with `revision` in full when it isn't the newest. Another chat's proposal is refused as not found,
/// and so is a revision it doesn't have.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReadProposal {
    pub id: ProposalId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<RevisionNumber>,
}

impl Ask for ReadProposal {
    type Answer = ProposalRecord;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::ReadProposal(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProposalRecord {
    pub proposal: Proposal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<Box<ProposalRevision>>,
}

impl Answer for ProposalRecord {
    fn read(reply: AskReply) -> Result<Self, AskReply> {
        let AskReply::Proposal(answer) = reply else { return Err(reply) };
        Ok(answer)
    }
}
