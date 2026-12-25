use protocol::client::proposals::{PageLimit, ProposalRef, Proposals, RevisionsOutcome};
use protocol::model::RevisionNumber;
use rrpc::{Context, Error, HandlerResult, Method};
use rrpc_runtime::Limits;

use super::rpc::Service;

impl Proposals for Service {
    async fn revisions(
        &self,
        cx: Context,
        proposal: ProposalRef,
        from: RevisionNumber,
        limit: PageLimit,
    ) -> HandlerResult<RevisionsOutcome> {
        let mut limits = self.limits;
        limits.frame_bytes = limits.frame_bytes.min(usize::try_from(limit.bytes.get()).unwrap_or(usize::MAX));
        let method = cx.method();
        let read = self.hub.read_store(move |store| {
            let answer = store.read_revisions(&proposal, from, limit.item_limit())?;
            Ok(fit(answer, limits, method))
        });
        let answer = self.read_until(cx.deadline(), read).await??;
        cx.reply(answer?)
    }
}

// Measure the whole answer outside the shared database reader lock.
fn fit(mut answer: RevisionsOutcome, limits: Limits, method: Method) -> rrpc::Result<RevisionsOutcome> {
    if !matches!(answer, RevisionsOutcome::Found(_)) {
        return Ok(answer);
    }
    while let Err(error) = limits.check_reply(method, &answer) {
        let (Error::TooLarge, RevisionsOutcome::Found(page)) = (&error, &mut answer) else { return Err(error) };
        if page.items.len() <= 1 {
            return Ok(RevisionsOutcome::LimitTooSmall);
        }
        page.next = page.items.pop().map(|item| item.number);
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;
    use std::time::Instant;

    use protocol::client::proposals::{History, ProposalsClient};
    use protocol::client::v7::ClientToHub;
    use protocol::fixtures;
    use protocol::model::{Proposal, Withdrawal};

    use super::*;
    use crate::hub::tests::hub_in;
    use crate::server::tests::{WAIT, application_session, revocable_service};
    use crate::store::NewRevision;

    const ALL: PageLimit = PageLimit { items: NonZeroU32::MAX, bytes: NonZeroU32::MAX };

    fn context(deadline: Instant) -> Context {
        let method = ClientToHub::spec().method("Proposals.revisions").unwrap();
        Context::incoming(method, deadline, None, false).unwrap()
    }

    async fn read(client: &ProposalsClient, at: &ProposalRef, from: u32, limit: PageLimit) -> RevisionsOutcome {
        client.revisions(at.clone(), RevisionNumber(from), limit).await.unwrap()
    }

    fn revise(service: &Service, proposal: &Proposal, number: u32) {
        let revision = NewRevision {
            changed: format!("Changed for revision {number}"),
            proposed: proposal.current.proposed.clone(),
            call: None,
            images: Vec::new(),
            made_at_ms: number.into(),
        };
        service.hub.store().revise_proposal(&proposal.id, &revision, &number.to_string().into()).unwrap();
    }

    #[tokio::test]
    async fn pages_fit_the_count_and_the_encoded_frame_or_report_that_nothing_fits() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = hub.updates.clients.connection();
        let (mut service, _revoke) = revocable_service(hub.clone(), &client);
        let p = fixtures::proposal("p");
        hub.store().insert_proposal(&p, &"first".into()).unwrap();
        for n in 2..=9 {
            revise(&service, &p, n);
        }
        let at = ProposalRef::from(&hub.store().get_proposal(&p.id).unwrap());
        let before = hub.store().current_rev().unwrap();
        let mut feed = hub.subscribe_feed();
        let session = application_session(service.clone(), None);
        let reader = ProposalsClient::new(session.client());

        let RevisionsOutcome::Found(page) = read(&reader, &at, 1, ALL).await else { panic!() };
        assert_eq!(page.items.iter().map(|item| item.number.0).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(page.next, Some(RevisionNumber(9)));
        assert_eq!(
            read(&reader, &at, 10, ALL).await,
            RevisionsOutcome::Found(History {
                proposal: at.clone(),
                session_id: p.session_id.clone(),
                items: vec![],
                next: None
            })
        );

        let one = RevisionsOutcome::Found(History {
            proposal: at.clone(),
            session_id: p.session_id.clone(),
            items: vec![p.current],
            next: Some(RevisionNumber(2)),
        });
        let method = context(Instant::now() + WAIT).method();
        let bytes = (1..4096)
            .find(|n| {
                let limits = Limits { frame_bytes: *n, ..Limits::default() };
                limits.check_reply(method, &one).is_ok()
            })
            .unwrap();
        let limit = |n| PageLimit { bytes: NonZeroU32::try_from(u32::try_from(n).unwrap()).unwrap(), ..ALL };
        assert_eq!(read(&reader, &at, 1, limit(bytes)).await, one);
        assert_eq!(read(&reader, &at, 1, limit(bytes - 1)).await, RevisionsOutcome::LimitTooSmall);
        assert_eq!(read(&reader, &at, 10, limit(1)).await, RevisionsOutcome::LimitTooSmall);
        service.limits.frame_bytes = bytes;
        let limited = application_session(service, None);
        assert_eq!(read(&ProposalsClient::new(limited.client()), &at, 1, ALL).await, one);
        assert_eq!(hub.store().current_rev().unwrap(), before);
        assert!(matches!(feed.try_recv(), Err(tokio::sync::broadcast::error::TryRecvError::Empty)));
    }

    #[tokio::test]
    async fn only_the_admitted_reader_of_this_chat_and_version_gets_the_page() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = hub.updates.clients.connection();
        let (service, revoke) = revocable_service(hub.clone(), &client);
        let session = application_session(service.clone(), None);
        let reader = ProposalsClient::new(session.client());
        let p = fixtures::proposal("p");
        hub.store().insert_proposal(&p, &"first".into()).unwrap();
        let current = || ProposalRef::from(&hub.store().get_proposal(&p.id).unwrap());
        let first = current();
        let wrong = ProposalRef { number: RevisionNumber(2), ..first.clone() };
        assert_eq!(read(&reader, &wrong, 1, ALL).await, RevisionsOutcome::Changed(first.clone()));

        revise(&service, &p, 2);
        let second = current();
        assert_eq!(read(&reader, &first, 2, ALL).await, RevisionsOutcome::Changed(second.clone()));
        let withdrawal = Withdrawal { why: "Settled".into(), call: None, at_ms: 10 };
        hub.store().withdraw_proposal(&p.id, &withdrawal).unwrap();
        let withdrawn = current();
        assert_eq!(read(&reader, &second, 2, ALL).await, RevisionsOutcome::Changed(withdrawn.clone()));
        assert!(matches!(read(&reader, &withdrawn, 2, ALL).await, RevisionsOutcome::Found(_)));

        let ask = |deadline| service.revisions(context(deadline), withdrawn.clone(), RevisionNumber(2), ALL);
        assert_eq!(ask(Instant::now()).await.err(), Some(Error::Timeout));
        revoke.send_replace(true);
        assert_eq!(reader.revisions(withdrawn.clone(), RevisionNumber(2), ALL).await, Err(Error::Unauthorized));
        let (replacement, _revoke) = revocable_service(hub.clone(), &client);
        hub.store().delete_unused_session(&p.session_id).unwrap().unwrap();
        let replacement = application_session(replacement, None);
        assert_eq!(
            read(&ProposalsClient::new(replacement.client()), &withdrawn, 2, ALL).await,
            RevisionsOutcome::Missing
        );
    }
}
