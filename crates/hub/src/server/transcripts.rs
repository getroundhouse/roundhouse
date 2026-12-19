use std::time::Instant;

use protocol::client::transcripts::{
    OutlineCursor, OutlineOutcome, PreviewOutcome, Search, SearchOutcome, Spelling, Transcripts,
};
use protocol::model::{SessionId, WorkspaceId};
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

    async fn search(&self, cx: Context, search: Search) -> HandlerResult<SearchOutcome> {
        let frame = self.limits.frame_bytes;
        self.transcript_read(cx, move |store, deadline| store.search_groups(&search, deadline, frame)).await
    }

    async fn preview(
        &self,
        cx: Context,
        search: Search,
        mode: Spelling,
        workspace: WorkspaceId,
        newest_ms: i64,
        offset: u64,
    ) -> HandlerResult<PreviewOutcome> {
        self.transcript_read(cx, move |store, deadline| {
            store.preview_match(&search, mode, (&workspace, newest_ms), offset, deadline)
        })
        .await
    }
}

impl Service {
    async fn transcript_read<T: Send + 'static>(
        &self,
        cx: Context,
        read: impl FnOnce(&Store, Instant) -> Result<T, StoreError> + Send + 'static,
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
        let deadline = cx.deadline();
        let result = self.hub.blocking(move |store| read(store, deadline)).await;
        check()?;
        cx.reply(result.map_err(|e| failure(e.code))?)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::task::{Poll, Waker};

    use protocol::client::transcripts::TranscriptsClient;
    use protocol::client::v7::ClientToHub;
    use protocol::client_to_hub::INITIAL_READ;
    use protocol::find::NeedleError;
    use protocol::fixtures::events::user_prompt;
    use protocol::model::PromptLine;
    use rrpc_runtime::Limits;

    use super::*;
    use crate::hub::tests::hub_in;
    use crate::server::tests::{Pause, WAIT, application_client, revocable_service};
    use crate::store::tests::{another_workspace, hold_reader, idle_session};

    fn context(name: &str, deadline: Instant) -> Context {
        let method = ClientToHub::spec().method(name).unwrap();
        Context::incoming(method, deadline, None, false).unwrap()
    }

    async fn read_outline(
        service: &Service,
        deadline: Instant,
        cursor: Option<OutlineCursor>,
    ) -> rrpc::Result<Feed<OutlineOutcome, ()>> {
        service.outline(context("Transcripts.outline", deadline), "s".into(), cursor).await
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
        let registered = |feed: Feed<OutlineOutcome, ()>| {
            let rrpc::Response::Deferred { initial, next: None } = feed.response().unwrap() else { panic!() };
            initial
        };
        let until = Instant::now() + WAIT;
        let (bytes, end) = registered(read_outline(&service, until, None).await.unwrap()).await.unwrap();
        let OutlineOutcome::Found(first) = rrpc::decode(&bytes).unwrap() else { panic!() };
        assert_eq!(first.through.get(), end);
        let cursor = Some(OutlineCursor { from: first.next.unwrap(), through: first.through });
        let (bytes, _) = registered(read_outline(&service, until, cursor).await.unwrap()).await.unwrap();
        let OutlineOutcome::Found(last) = rrpc::decode(&bytes).unwrap() else { panic!() };
        last.validate(&"s".into(), cursor).unwrap();
        assert_eq!(last.next, None);
        assert_eq!(
            registered(read_outline(&service, Instant::now(), cursor).await.unwrap()).await,
            Err(Error::Timeout)
        );

        let mut pending = registered(read_outline(&service, until, cursor).await.unwrap());
        let mut cx = std::task::Context::from_waker(Waker::noop());
        {
            let _held = hold_reader(service.hub.store());
            assert!(pending.as_mut().poll(&mut cx).is_pending());
            revoke.send_replace(true);
            assert_eq!(pending.as_mut().poll(&mut cx), Poll::Ready(Err(Error::Unauthorized)));
        }
        assert_eq!(read_outline(&service, until, cursor).await.err(), Some(Error::Unauthorized));

        let (old, connection) = revocable_service(service.hub.clone(), &client);
        let queued = registered(read_outline(&old, until, cursor).await.unwrap());
        let mut started = registered(read_outline(&old, until, cursor).await.unwrap());
        {
            let _held = hold_reader(service.hub.store());
            assert!(started.as_mut().poll(&mut cx).is_pending());
            drop(connection);
        }
        let (replacement, _revoke) = revocable_service(service.hub.clone(), &client);
        assert_eq!(queued.await, Err(Error::Unavailable));
        assert_eq!(started.await, Err(Error::Unavailable));
        assert_eq!(registered(read_outline(&replacement, until, cursor).await.unwrap()).await.unwrap().1, end);
    }

    #[tokio::test]
    async fn an_outline_snapshot_holds_its_log_boundary_and_times_out_without_all_its_pages() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let session = SessionId::from("s");
        let text = "Outline ".repeat(24);
        let events = hub.store().seed_events(&session, &[(2, user_prompt(&text))]).unwrap();
        let client = hub.updates.clients.connection();
        let (mut service, _revoke) = revocable_service(hub.clone(), &client);
        service.limits = Limits { frame_bytes: 256, page_bytes: 32, ..Limits::default() };
        let pause = Arc::new(Pause::default());
        let reader = TranscriptsClient::new(application_client(service.clone(), Some(pause.clone())));
        let unpaused = TranscriptsClient::new(application_client(service, None));

        let opening = tokio::spawn(reader.outline(session.clone(), None).snapshot());
        tokio::time::timeout(WAIT, pause.started.notified()).await.unwrap();
        let latest = hub.store().seed_events(&session, &[(3, user_prompt("Later"))]).unwrap();
        pause.resume.notify_one();
        let OutlineOutcome::Found(held) = opening.await.unwrap().unwrap() else { panic!() };
        assert_eq!(held.through, events[0].seq);
        assert_eq!(held.prompts.len(), 1);
        assert_eq!(held.prompts[0].text(), text.trim_end());
        let OutlineOutcome::Found(fresh) = unpaused.outline(session.clone(), None).snapshot().await.unwrap() else {
            panic!()
        };
        assert_eq!(fresh.through, latest[0].seq);
        let prompts: Vec<_> = fresh.prompts.iter().map(PromptLine::text).collect();
        assert_eq!(prompts, [text.trim_end(), "Later"]);

        let pending = tokio::spawn(reader.outline(session, None).snapshot());
        tokio::time::timeout(WAIT, pause.started.notified()).await.unwrap();
        tokio::time::pause();
        tokio::time::advance(INITIAL_READ).await;
        assert_eq!(pending.await.unwrap(), Err(Error::Timeout));
        pause.resume.notify_one();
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
        let invalid = service.search(cx(), search("")).await.unwrap().into_reply().unwrap();
        assert_eq!(invalid, SearchOutcome::Invalid(NeedleError::Empty));
        let expired = context("Transcripts.search", Instant::now());
        assert_eq!(service.search(expired, search("plan")).await.err(), Some(Error::Timeout));

        let found = service.search(cx(), search("plan")).await.unwrap().into_reply().unwrap();
        let SearchOutcome::Found { mode, groups } = found else { panic!() };
        let (workspace, newest_ms) = (groups[0].workspace.clone(), groups[0].newest_ms);
        let preview = || context("Transcripts.preview", Instant::now() + WAIT);
        let target = workspace.clone();
        let result = service
            .transcript_read(preview(), move |store, deadline| {
                let hit = store.preview_match(&search("plan"), mode, (&target, newest_ms), 0, deadline)?;
                assert!(matches!(hit, PreviewOutcome::Found { count: 1, .. }));
                revoke.send_replace(true);
                Ok(hit)
            })
            .await;
        assert_eq!(result.err(), Some(Error::Unauthorized));
        assert_eq!(
            service.preview(preview(), search("plan"), mode, workspace, newest_ms, 0).await.err(),
            Some(Error::Unauthorized)
        );
        assert_eq!(service.search(cx(), search("")).await.err(), Some(Error::Unauthorized));
    }

    #[tokio::test]
    async fn workspaces_that_overflow_one_reply_fail_the_search_instead_of_arriving_short() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let names: Vec<_> = (0..24).map(|i| format!("workspace-{i:02}")).collect();
        for name in &names {
            another_workspace(hub.store(), name);
            let mut chat = idle_session(1);
            chat.session.id = name.as_str().into();
            chat.session.workspace_id = name.as_str().into();
            hub.store().insert_session(&chat, None).unwrap();
            hub.store().seed_events(&chat.session.id, &[(2, user_prompt("plan"))]).unwrap();
        }
        let client = hub.updates.clients.connection();
        let (mut service, _revoke) = revocable_service(hub, &client);
        let search = Search { query: "plan".into(), scope: protocol::client::log::TranscriptScope::default() };
        let whole = TranscriptsClient::new(application_client(service.clone(), None));
        let SearchOutcome::Found { groups, .. } = whole.search(search.clone()).await.unwrap() else { panic!() };
        assert_eq!(groups.len(), names.len());

        service.limits = Limits { frame_bytes: 256, ..Limits::default() };
        let narrow = TranscriptsClient::new(application_client(service, None));
        assert_eq!(narrow.search(search).await, Err(Error::Unavailable));
    }
}
