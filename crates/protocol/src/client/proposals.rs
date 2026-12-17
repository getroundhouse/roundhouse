use std::num::NonZeroU32;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::model::{
    ClientRequestId, OptionPlace, Proposal, ProposalId, ProposalRevision, Rev, RevisionNumber, SessionId,
};

// Allow a bounded scan of stored revisions, including their Markdown and full answers.
pub const HISTORY_TIMEOUT: Duration = Duration::from_secs(5);

#[rrpc::service]
pub trait Proposals {
    /// Oldest first, starting at `from`. Discard earlier pages on a change or loss of access.
    #[rpc(timeout = HISTORY_TIMEOUT, retry = safe)]
    fn revisions(proposal: ProposalRef, from: RevisionNumber, limit: PageLimit) -> Query<RevisionsOutcome>;
}

/// Taking back a reply changes `rev` without changing `number`.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalRef {
    #[n(1)]
    pub id: ProposalId,
    #[n(2)]
    pub number: RevisionNumber,
    #[n(3)]
    pub rev: Rev,
}

impl From<&Proposal> for ProposalRef {
    fn from(proposal: &Proposal) -> Self {
        Self { id: proposal.id.clone(), number: proposal.current.number, rev: proposal.rev }
    }
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageLimit {
    #[n(1)]
    pub items: NonZeroU32,
    /// Maximum uncompressed reply frame for a page, including its reference and continuation.
    #[n(2)]
    pub bytes: NonZeroU32,
}

#[must_use]
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevisionsOutcome {
    #[n(1)]
    Found(#[n(1)] History),
    #[n(2)]
    Missing,
    #[n(3)]
    Changed(#[n(1)] ProposalRef),
    /// Even the first remaining revision or the empty page exceeds the byte limit.
    #[n(4)]
    LimitTooSmall,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    #[n(1)]
    pub proposal: ProposalRef,
    /// Captured attachment IDs are unique only within the proposal's original chat.
    #[n(2)]
    pub session_id: SessionId,
    #[n(3)]
    pub items: Vec<ProposalRevision>,
    /// First revision left unread. A page starting past the newest revision is empty.
    #[n(4)]
    pub next: Option<RevisionNumber>,
}

impl RevisionsOutcome {
    /// Reject a different target, a gap or a continuation that could skip or repeat a revision.
    pub fn validate(
        &self,
        requested: &ProposalRef,
        chat: &SessionId,
        from: RevisionNumber,
        limit: PageLimit,
    ) -> rrpc::Result<()> {
        let valid = match self {
            Self::Missing | Self::LimitTooSmall => true,
            Self::Changed(now) => now.id == requested.id && now != requested,
            Self::Found(page) => {
                let mut expected = (from <= requested.number).then_some(from);
                for item in &page.items {
                    if Some(item.number) != expected {
                        return Err(rrpc::Error::Malformed);
                    }
                    expected = (item.number < requested.number).then(|| item.number.next());
                }
                page.proposal == *requested
                    && page.session_id == *chat
                    && page.next == expected
                    && (!page.items.is_empty() || page.next.is_none())
                    && u32::try_from(page.items.len()).is_ok_and(|n| n <= limit.items.get())
            }
        };
        valid.then_some(()).ok_or(rrpc::Error::Malformed)
    }
}

impl History {
    /// Each revision can contain [a full proposal](crate::model::MAX_PROPOSAL_BYTES) and its replies.
    pub const MOST: u32 = 8;
}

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

/// Goes at client protocol 8. Clients on 6 ask for history without a record version.
///
/// Oldest first, at most `limit`, and at least one when there are any from `from`, but never more than
/// [`ProposalRevisionsRead::MOST`]. A proposal lists only its newest, whose number says how many there are.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProposalRevisionsRead {
    pub id: ProposalId,
    pub from: RevisionNumber,
    pub limit: u32,
}

impl ProposalRevisionsRead {
    pub const MOST: u32 = History::MOST;
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProposalRevisions {
    pub revisions: Vec<ProposalRevision>,
    pub newest: RevisionNumber,
}

#[cfg(test)]
mod tests {
    use rrpc::{Error, decode, encode};

    use super::*;
    use crate::attachment::MediaType;
    use crate::model::{OptionLetter, ProposalPart, Response};

    #[test]
    fn a_page_covers_the_next_contiguous_revisions_or_starts_past_the_end() {
        let proposal = crate::fixtures::proposal("p");
        let at = ProposalRef { number: RevisionNumber(3), ..ProposalRef::from(&proposal) };
        let limit = PageLimit { items: NonZeroU32::new(2).unwrap(), bytes: NonZeroU32::MAX };
        let check = |from, numbers: &[u32], next: Option<u32>| {
            let items = numbers
                .iter()
                .map(|&n| ProposalRevision { number: RevisionNumber(n), ..proposal.current.clone() })
                .collect();
            RevisionsOutcome::Found(History {
                proposal: at.clone(),
                session_id: proposal.session_id.clone(),
                items,
                next: next.map(RevisionNumber),
            })
            .validate(&at, &proposal.session_id, RevisionNumber(from), limit)
        };
        assert_eq!(check(1, &[1, 2], Some(3)), Ok(()));
        assert_eq!(check(4, &[], None), Ok(()));
        for result in [
            check(1, &[1, 3], None),
            check(1, &[1, 1], Some(2)),
            check(1, &[1, 2, 3], None),
            check(2, &[], Some(2)),
            RevisionsOutcome::Changed(at.clone()).validate(&at, &proposal.session_id, RevisionNumber::FIRST, limit),
        ] {
            assert_eq!(result, Err(Error::Malformed));
        }
    }

    #[test]
    fn an_unfamiliar_reply_still_counts_as_an_answer_and_a_new_part_keeps_its_place() {
        let future = [0x82, 23, 0xa1, 1, 0xf5];
        assert_eq!(decode::<Option<Response>>(&future), Ok(Some(Response::Unknown)));
        assert_eq!(decode::<MediaType>(&future), Ok(MediaType::Unknown));
        let parts = [0x82, 0x82, 23, 0xa1, 1, 0xf5, 0x82, 1, 0xa1, 1, 0];
        assert_eq!(
            decode::<Vec<ProposalPart>>(&parts).unwrap(),
            [ProposalPart::Unknown, ProposalPart::Chosen { place: OptionPlace(0) }]
        );
    }

    #[test]
    fn numbers_start_at_one_and_option_letters_stay_within_the_alphabet() {
        assert_eq!(decode::<RevisionNumber>(&[0]), Err(Error::Malformed));
        assert_eq!(decode::<OptionLetter>(&encode('?').unwrap()), Err(Error::Malformed));
        for invalid in [[0xa2, 1, 0, 2, 1], [0xa2, 1, 1, 2, 0]] {
            assert_eq!(decode::<PageLimit>(&invalid), Err(Error::Malformed));
        }
    }
}
