use serde::{Deserialize, Serialize};

use crate::model::{ChatId, Observation, Proposal, ProposalId, Records, ReferenceAsk, Rev, RevisionStanding};

/// Read at one moment. Sent as a subscription starts, and again whenever it has fallen behind, or, where the hub can't
/// list it again, its connection closes. Each copy in it replaces the client's, unless the client's is newer. One of
/// the level the client holds that's missing from it, and isn't newer than its revision, is gone.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "level", rename_all = "snake_case")]
pub enum Listed {
    Hub(Box<Records>),
    Reference(ReferenceObservations),
    /// A single chip receives its whole summary again whenever it changes.
    Proposal(ProposalListing),
    /// A kind a newer hub lists, which this client skips.
    #[serde(other)]
    Unknown,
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
    #[serde(rename = "session_id")]
    pub chat_id: ChatId,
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
                chat_id: proposal.chat_id.clone(),
                title: proposal.current.proposed.title.clone(),
                standing,
            }),
            rev: proposal.rev,
        }
    }
}
