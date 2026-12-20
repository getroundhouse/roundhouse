use serde::{Deserialize, Serialize};

use crate::model::{
    Observation, OpenQuestion, Proposal, ProposalId, Records, ReferenceAsk, ReplyHeard, Rev, RevisionStanding,
    SessionId, Subagent, WorkspaceId,
};

/// Read at one moment. Sent as a subscription starts, and again whenever it has fallen behind, or, where the hub can't
/// list it again, its connection closes. Each copy in it replaces the client's, unless the client's is newer. One of
/// the level the client holds that's missing from it, and isn't newer than its revision, is gone.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "level", rename_all = "snake_case")]
pub enum Listed {
    /// Every record but those of one session. Boxed, since it's the largest by far.
    Hub(Box<Records>),
    Session(SessionRecords),
    /// Queued before the reply to the `Subscribe`, so a client that has the reply with no `Listed::Workspace` before it
    /// knows the hub refused that workspace.
    Workspace(WorkspaceObservations),
    Reference(ReferenceObservations),
    /// A single chip receives its whole summary again whenever it changes.
    Proposal(ProposalListing),
    /// A kind a newer hub lists, which this client skips.
    #[serde(other)]
    Unknown,
}

/// Read in one transaction, with the observations at the session's level read at the same moment.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionRecords {
    pub session_id: SessionId,
    /// Oldest first.
    pub subagents: Vec<Subagent>,
    /// Oldest first.
    pub proposals: Vec<Proposal>,
    /// Only groups still awaiting delivery, in the order asked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_questions: Vec<OpenQuestion>,
    /// In no order, since each is read by its reply.
    pub replies_heard: Vec<ReplyHeard>,
    /// In no order. A kind it lacks is not known. Empty to a client of a version that reads none at it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observations: Vec<Observation>,
    /// The hub's newest revision when they were read.
    pub rev: Rev,
}

/// A kind it lacks is not known.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceObservations {
    pub workspace_id: WorkspaceId,
    /// In no order.
    pub observations: Vec<Observation>,
    pub rev: Rev,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReferenceObservations {
    pub reference: ReferenceAsk,
    /// Empty until the hub has read it, which a client reads as not known.
    pub observations: Vec<Observation>,
    pub rev: Rev,
}

/// The entire state of a proposal subscription. Only a successful read can say that the ID is missing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProposalListing {
    pub id: ProposalId,
    pub summary: Option<ProposalSummary>,
    pub rev: Rev,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProposalSummary {
    pub session_id: SessionId,
    pub title: String,
    pub standing: ProposalStanding,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProposalStanding {
    Waiting,
    Responded,
    Withdrawn,
    #[serde(other)]
    Unknown,
}

impl From<&Proposal> for ProposalListing {
    fn from(proposal: &Proposal) -> Self {
        let standing = match proposal.standing() {
            RevisionStanding::Waiting => ProposalStanding::Waiting,
            RevisionStanding::Withdrawn(_) => ProposalStanding::Withdrawn,
            RevisionStanding::Chose(_)
            | RevisionStanding::Replied(_)
            | RevisionStanding::Responded
            | RevisionStanding::AnotherRound(_) => ProposalStanding::Responded,
        };
        Self {
            id: proposal.id.clone(),
            summary: Some(ProposalSummary {
                session_id: proposal.session_id.clone(),
                title: proposal.current.proposed.title.clone(),
                standing,
            }),
            rev: proposal.rev,
        }
    }
}
