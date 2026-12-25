use protocol::client::proposals::{PageLimit, ProposalRef, ProposalsClient, RevisionsOutcome};
use protocol::model::{Proposal, RevisionNumber};
use rrpc::PendingQuery;
use rrpc_runtime::Limits;

use crate::Hub;

impl Hub {
    /// Read earlier revisions of the proposal listed in the chat. Dropping the query cancels it.
    /// Pass the same record for every page. Discard earlier pages on a change, reconnect or loss of access.
    pub fn proposal_revisions(
        &self,
        proposal: &Proposal,
        from: RevisionNumber,
        limit: PageLimit,
    ) -> rrpc::Result<PendingQuery<RevisionsOutcome>> {
        let client: ProposalsClient = self.client();
        let chat = proposal.session_id.clone();
        let proposal = ProposalRef::from(proposal);
        let call = client.revisions(proposal.clone(), from, limit);
        let method = *call.method()?;
        Ok(call.enqueue()?.map(move |answer| {
            let answer = answer?;
            answer.validate(&proposal, &chat, from, limit)?;
            if matches!(answer, RevisionsOutcome::Found(_)) {
                let limits = Limits {
                    frame_bytes: usize::try_from(limit.bytes.get()).unwrap_or(usize::MAX),
                    ..Limits::default()
                };
                limits.check_reply(method, &answer)?;
            }
            Ok(answer)
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use protocol::client::proposals::{HISTORY_TIMEOUT, History};
    use protocol::client::v7::ClientToHub;
    use protocol::model::Rev;
    use rrpc::Error;

    use super::*;
    use crate::client::queries::{Peer, Query, control_pipe};

    #[tokio::test]
    async fn a_mismatched_or_incomplete_page_cannot_be_used() {
        let (connection, _heard) = control_pipe("device");
        let (send, checks) = flume::unbounded();
        connection.use_client_seven(ClientToHub::client(Peer(send)), |_| panic!()).unwrap();
        let hub = Hub::caught_up_on(&connection);
        let mut proposal = protocol::fixtures::proposal("p");
        let first = proposal.current.clone();
        proposal.current.number = RevisionNumber(2);
        proposal.rev = Rev::new(42);
        let at = ProposalRef::from(&proposal);
        let limit = PageLimit { items: NonZeroU32::MIN, bytes: NonZeroU32::MAX };
        let page = History {
            proposal: at.clone(),
            session_id: proposal.session_id.clone(),
            items: vec![first],
            next: Some(at.number),
        };
        let read = async |outcome: rrpc::Result<RevisionsOutcome>, limit| {
            let from = RevisionNumber::FIRST;
            let pending = hub.proposal_revisions(&proposal, from, limit).unwrap();
            let Query { request, respond } = checks.try_recv().unwrap();
            assert_eq!(request.method.name, "Proposals.revisions");
            assert_eq!(request.method.kind, rrpc::Kind::Query);
            assert_eq!(request.method.timeout, Some(HISTORY_TIMEOUT));
            assert_eq!(request.input, rrpc::encode((&at, from, limit)).unwrap());
            respond.send(outcome.and_then(rrpc::encode)).unwrap();
            pending.await
        };

        for proposal in [
            ProposalRef { id: "other".into(), ..at.clone() },
            ProposalRef { number: RevisionNumber::FIRST, ..at.clone() },
            ProposalRef { rev: Rev::new(43), ..at.clone() },
        ] {
            let bad = History { proposal, ..page.clone() };
            assert_eq!(read(Ok(RevisionsOutcome::Found(bad)), limit).await, Err(Error::Malformed));
        }
        let wrong_chat = History { session_id: "another".into(), ..page.clone() };
        assert_eq!(read(Ok(RevisionsOutcome::Found(wrong_chat)), limit).await, Err(Error::Malformed));
        let bad = History { next: None, ..page.clone() };
        assert_eq!(read(Ok(RevisionsOutcome::Found(bad)), limit).await, Err(Error::Malformed));
        let found = RevisionsOutcome::Found(page);
        let tiny = PageLimit { bytes: NonZeroU32::MIN, ..limit };
        assert_eq!(read(Ok(found.clone()), tiny).await, Err(Error::TooLarge));
        for outcome in [Ok(found), Ok(RevisionsOutcome::Missing), Err(Error::Unsupported), Err(Error::Unauthorized)] {
            assert_eq!(read(outcome.clone(), limit).await, outcome);
        }
    }
}
