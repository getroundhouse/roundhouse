use serde::{Deserialize, Serialize};

use crate::model::{ClientRequestId, OptionPlace, ProposalId, ProposalRevision, RevisionNumber};

/// Goes at client protocol 8 if clients on 7 use [`ProposalReply`] for complete choices. Clients on 6 send this.
///
/// The hub checks the choices with [`Proposed::check_answer`](crate::model::Proposed::check_answer).
/// The same revision and retry rules apply as for [`ProposalReply`].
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

/// The hub accepts one reply to the newest revision. A stale revision or a second reply is a conflict.
/// Retrying with the same `client_request_id` returns the proposal without telling the agent twice.
/// A separate method keeps a hub that only understands choices from silently dropping written answers.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProposalReply {
    pub id: ProposalId,
    pub revision: RevisionNumber,
    pub answers: Vec<crate::model::ProposalPart>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Goes at client protocol 8 if 7 carries this ID only on the envelope. Clients on 6 send it here.
    pub client_request_id: ClientRequestId,
}

/// Goes at client protocol 8 if 7 drops this request. Clients on 6 can still send `Another round`.
///
/// The required note says what to change. A note alone in [`ProposalReply`] carries no such request.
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
