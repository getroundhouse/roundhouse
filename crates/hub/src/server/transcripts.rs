use std::time::Instant;

use protocol::client::transcripts::{
    Cursor, Group, OutlineCursor, OutlineOutcome, PreviewOutcome, Search, SearchOutcome, Spelling, Transcripts,
};
use protocol::model::{DeviceId, SessionId};
use rrpc::{Context, Error, Feed, HandlerResult};

use super::lists::failure;
use super::rpc::Service;
use crate::hub::Counted;
use crate::store::{Store, StoreError};

impl Transcripts for Service {
    fn outline(
        &self,
        cx: Context,
        session: SessionId,
        cursor: Option<OutlineCursor>,
    ) -> impl Future<Output = rrpc::Result<Feed<OutlineOutcome, ()>>> {
        std::future::ready(self.finite(
            cx,
            move |store, scan, bytes| store.outline(session, cursor, scan, bytes),
            |outcome| match outcome {
                OutlineOutcome::Found(outline) => outline.through.get(),
                OutlineOutcome::TranscriptMissing | OutlineOutcome::CursorExpired => 0,
            },
        ))
    }

    async fn search(&self, cx: Context, search: Search, cursor: Option<Cursor>) -> HandlerResult<SearchOutcome> {
        let frame = self.limits.frame_bytes;
        self.transcript_read(cx, move |store, caller, deadline| {
            store.search_page(caller, &search, cursor, deadline, frame)
        })
        .await
    }

    async fn preview(
        &self,
        cx: Context,
        search: Search,
        mode: Spelling,
        group: Group,
        offset: u64,
    ) -> HandlerResult<PreviewOutcome> {
        self.transcript_read(cx, move |store, caller, deadline| {
            store.preview_match(caller, &search, mode, &group, offset, deadline)
        })
        .await
    }
}

impl Service {
    async fn transcript_read<T: Send + 'static>(
        &self,
        cx: Context,
        read: impl FnOnce(&Store, &DeviceId, Instant) -> Result<T, StoreError> + Send + 'static,
    ) -> HandlerResult<T> {
        let _count = Counted::request(&self.hub);
        let check = || {
            self.access.authorize().map_err(|_| Error::Unauthorized)?;
            if Instant::now() >= cx.deadline() {
                return Err(Error::Timeout);
            }
            Ok(())
        };
        check()?;
        let caller = self.access.key.clone();
        let deadline = cx.deadline();
        let result = self.hub.blocking(move |store| read(store, &caller, deadline)).await;
        check()?;
        cx.reply(result.map_err(|e| failure(e.code))?)
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::v7::ClientToHub;
    use protocol::find::NeedleError;
    use protocol::fixtures::events::user_prompt;

    use super::*;
    use crate::hub::tests::hub_in;
    use crate::server::tests::{WAIT, revocable_service};

    fn context(name: &str, deadline: Instant) -> Context {
        let method = ClientToHub::spec().method(name).unwrap();
        Context::incoming(method, deadline, None, &[], None, false).unwrap()
    }

    #[tokio::test]
    async fn a_continuation_still_needs_time_and_the_same_access() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let long = user_prompt(&"📦".repeat(200));
        hub.store().seed_events(&"s".into(), &[(2, long.clone()), (3, long)]).unwrap();
        let client = hub.updates.clients.connection();
        let (mut service, revoke) = revocable_service(hub, &client);
        service.limits.snapshot_bytes = 1024;
        let read = |deadline, cursor| service.outline(context("Transcripts.outline", deadline), "s".into(), cursor);
        let registered = |feed: Feed<OutlineOutcome, ()>| {
            let rrpc::Response::Deferred { initial, next: None } = feed.response().unwrap() else { panic!() };
            initial
        };
        let until = Instant::now() + WAIT;
        let (bytes, end) = registered(read(until, None).await.unwrap()).await.unwrap();
        let OutlineOutcome::Found(first) = rrpc::decode(&bytes).unwrap() else { panic!() };
        assert_eq!(first.through.get(), end);
        let cursor = Some(OutlineCursor { from: first.next.unwrap(), through: first.through });
        let (bytes, _) = registered(read(until, cursor).await.unwrap()).await.unwrap();
        let OutlineOutcome::Found(last) = rrpc::decode(&bytes).unwrap() else { panic!() };
        last.validate(&"s".into(), cursor).unwrap();
        assert_eq!(last.next, None);
        assert_eq!(registered(read(Instant::now(), cursor).await.unwrap()).await, Err(Error::Timeout));

        let pending = registered(read(until, cursor).await.unwrap());
        revoke.send_replace(true);
        assert_eq!(pending.await, Err(Error::Unauthorized));
        assert_eq!(read(until, cursor).await.err(), Some(Error::Unauthorized));
        revoke.send_replace(false);
        let pending = registered(read(until, cursor).await.unwrap());
        drop(revoke);
        assert_eq!(pending.await, Err(Error::Unavailable));
    }

    #[tokio::test]
    async fn a_read_that_finishes_after_revocation_cannot_return_even_a_valid_exchange() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        hub.store().seed_events(&"s".into(), &[(2, user_prompt("plan"))]).unwrap();
        let client = hub.updates.clients.connection();
        let (service, revoke) = revocable_service(hub, &client);
        let cx = || context("Transcripts.search", Instant::now() + WAIT);
        let search =
            |text: &str| Search { query: text.into(), scope: protocol::client::log::TranscriptScope::default() };
        let invalid = service.search(cx(), search(""), None).await.unwrap().into_reply().unwrap();
        assert_eq!(invalid.value, SearchOutcome::Invalid(NeedleError::Empty));
        let expired = context("Transcripts.search", Instant::now());
        assert_eq!(service.search(expired, search("plan"), None).await.err(), Some(Error::Timeout));

        let found = service.search(cx(), search("plan"), None).await.unwrap().into_reply().unwrap();
        let SearchOutcome::Found { mode, groups, .. } = found.value else { panic!() };
        let group = groups[0].clone();
        let preview = || context("Transcripts.preview", Instant::now() + WAIT);
        let result = service
            .transcript_read(preview(), move |store, key, deadline| {
                let hit = store.preview_match(key, &search("plan"), mode, &group, 0, deadline)?;
                assert!(matches!(hit, PreviewOutcome::Found(_)));
                revoke.send_replace(true);
                Ok(hit)
            })
            .await;
        assert_eq!(result.err(), Some(Error::Unauthorized));
        assert_eq!(
            service.preview(preview(), search("plan"), mode, groups[0].clone(), 0).await.err(),
            Some(Error::Unauthorized)
        );
        assert_eq!(service.search(cx(), search(""), None).await.err(), Some(Error::Unauthorized));
    }
}
