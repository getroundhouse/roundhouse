use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::model::{ClientRequestId, OptionPlace, Proposal, ProposalId, ProposalRevision, RevisionNumber};

/// The hub tells the agent what was chosen in a prompt of its own. Refused as an invalid request when
/// [`Proposed::check_answer`](crate::model::Proposed::check_answer) refuses it, and as a conflict once the proposal's
/// been answered otherwise, or when `revision` isn't its newest, so an answer is always to what the person read.
/// Sending the same `client_request_id` again answers with the proposal as it was answered, and tells the agent once.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProposalAnswer {
    pub id: ProposalId,
    pub revision: RevisionNumber,
    pub chosen: Vec<OptionPlace>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub client_request_id: ClientRequestId,
}

impl Request for ProposalAnswer {
    type Reply = Proposal;

    fn into_request(self) -> ClientRequest {
        ClientRequest::ProposalAnswer(self)
    }
}

/// The note says what to change. Refused as [`ProposalAnswer`] is, and as an invalid request without a note.
///
/// It's a request of its own, rather than a field of [`ProposalAnswer`] that a hub without the field would read as an
/// answer that chose nothing. *Unconfirmed.*
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProposalAnotherRound {
    pub id: ProposalId,
    pub revision: RevisionNumber,
    pub note: String,
    pub client_request_id: ClientRequestId,
}

impl Request for ProposalAnotherRound {
    type Reply = Proposal;

    fn into_request(self) -> ClientRequest {
        ClientRequest::ProposalAnotherRound(self)
    }
}

impl Reply for Proposal {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Proposal(proposal) = response else { return Err(response) };
        Ok(proposal)
    }
}

/// Oldest first, at most `limit`, and at least one when there are any from `from`, but never more than
/// [`ProposalRevisionsRead::MOST`]. A proposal lists only its newest, whose number says how many there are.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProposalRevisionsRead {
    pub id: ProposalId,
    pub from: RevisionNumber,
    pub limit: u32,
}

impl ProposalRevisionsRead {
    /// Whatever a read asks for, since each can be as large as
    /// [`MAX_PROPOSAL_BYTES`](crate::model::MAX_PROPOSAL_BYTES).
    pub const MOST: u32 = 8;
}

impl Request for ProposalRevisionsRead {
    type Reply = ProposalRevisions;

    fn into_request(self) -> ClientRequest {
        ClientRequest::ProposalRevisionsRead(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProposalRevisions {
    pub revisions: Vec<ProposalRevision>,
    pub newest: RevisionNumber,
}

impl Reply for ProposalRevisions {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::ProposalRevisions(revisions) = response else { return Err(response) };
        Ok(revisions)
    }
}
