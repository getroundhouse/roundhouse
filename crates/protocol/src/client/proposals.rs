use serde::{Deserialize, Serialize};

use crate::model::{ClientRequestId, OptionPlace, ProposalId, ProposalRevision, RevisionNumber};

/// The hub tells the agent what was chosen in a new prompt. Refused as an invalid request when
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
    /// Goes at client protocol 8 if 7 carries this ID only on the envelope. Clients on 6 send it here.
    pub client_request_id: ClientRequestId,
}

/// The note says what to change. Refused as [`ProposalAnswer`] is, and as an invalid request without a note.
///
/// It's a separate request, rather than a field of [`ProposalAnswer`] that a hub without the field would read as an
/// answer that chose nothing. *Unconfirmed.*
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProposalAnotherRound {
    pub id: ProposalId,
    pub revision: RevisionNumber,
    pub note: String,
    /// Goes at client protocol 8 if 7 carries this ID only on the envelope. Clients on 6 send it here.
    pub client_request_id: ClientRequestId,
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

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProposalRevisions {
    pub revisions: Vec<ProposalRevision>,
    pub newest: RevisionNumber,
}
