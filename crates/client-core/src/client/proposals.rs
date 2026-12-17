use std::time::Instant;

use protocol::client::proposals::{HISTORY_TIMEOUT, PageLimit, ProposalRef, ProposalsClient, RevisionsOutcome};
use protocol::model::{Proposal, RevisionNumber};
use rrpc::Error;

use crate::{Hub, Reply};

impl Hub {
    /// Read earlier revisions of the proposal listed in the chat (see `docs/reference/layout.md`).
    /// Pass the same record for every page. Start over after a change or reconnect.
    pub fn proposal_revisions(
        &self,
        proposal: &Proposal,
        from: RevisionNumber,
        limit: PageLimit,
    ) -> Reply<RevisionsOutcome> {
        let deadline = Instant::now() + HISTORY_TIMEOUT;
        let chat = proposal.session_id.clone();
        let proposal = ProposalRef::from(proposal);
        self.start_read(move |connection| {
            let client = connection.application_client().ok_or(Error::Unsupported)?;
            let call = ProposalsClient::new(client.clone()).revisions(proposal.clone(), from, limit);
            let answer = call.until(deadline).enqueue()?.wait()?;
            answer.validate(&proposal, &chat, from, limit)?;
            Ok(answer)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use protocol::attachment::{Attachment, MediaType};
    use protocol::client::proposals::History;
    use protocol::client::v7::ClientToHub;
    use protocol::event::LinkedImage;
    use protocol::model::Rev;

    use super::*;
    use crate::ClientError;
    use crate::client::queries::{Peer, Query, control_pipe};

    #[test]
    fn a_mismatched_or_incomplete_page_cannot_be_used_or_retried_on_the_companion() {
        let (connection, heard) = control_pipe("device");
        let (send, checks) = flume::unbounded();
        connection.use_client_seven(ClientToHub::client(Peer(send)), |_| panic!()).unwrap();
        let hub = Hub::caught_up_on(&connection);
        let mut proposal = protocol::fixtures::proposal("p");
        let mut first = proposal.current.clone();
        first.images.push(LinkedImage {
            address: "map.svg".into(),
            attachment: Attachment {
                id: "map".into(),
                name: "map.svg".into(),
                media_type: MediaType::Svg,
                size_bytes: 6,
            },
        });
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
        let read = |outcome: rrpc::Result<RevisionsOutcome>| {
            let from = RevisionNumber::FIRST;
            let before = Instant::now();
            let pending = hub.proposal_revisions(&proposal, from, limit);
            let after = Instant::now();
            let Query { request, respond } = checks.recv_timeout(HISTORY_TIMEOUT).unwrap();
            assert_eq!(request.method.name, "Proposals.revisions");
            assert_eq!(request.method.kind, rrpc::Kind::Query(rrpc::Retry::Safe));
            assert_eq!(request.method.timeout, Some(HISTORY_TIMEOUT));
            assert!((before + HISTORY_TIMEOUT..=after + HISTORY_TIMEOUT).contains(&request.deadline.unwrap()));
            assert_eq!(request.input, rrpc::encode((&at, from, limit)).unwrap());
            respond.send(outcome.and_then(|value| rrpc::encode(rrpc::Reply::new(value)))).unwrap();
            pending.wait()
        };

        for proposal in [
            ProposalRef { id: "other".into(), ..at.clone() },
            ProposalRef { number: RevisionNumber::FIRST, ..at.clone() },
            ProposalRef { rev: Rev::new(43), ..at.clone() },
        ] {
            let bad = History { proposal, ..page.clone() };
            assert!(matches!(read(Ok(RevisionsOutcome::Found(bad))), Err(ClientError::Api(_))));
        }
        let wrong_chat = History { session_id: "another".into(), ..page.clone() };
        assert!(matches!(read(Ok(RevisionsOutcome::Found(wrong_chat))), Err(ClientError::Api(_))));
        let bad = History { next: None, ..page.clone() };
        assert!(read(Ok(RevisionsOutcome::Found(bad))).is_err());
        assert!(read(Err(Error::Unsupported)).unwrap_err().is_unsupported());
        assert_eq!(read(Ok(RevisionsOutcome::Found(page.clone()))).unwrap(), RevisionsOutcome::Found(page));
        assert!(!heard.try_iter().any(|r| matches!(r, protocol::client::ClientRequest::ProposalRevisionsRead(_))));
    }
}
