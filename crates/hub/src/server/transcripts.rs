use std::num::NonZeroU32;
use std::time::Instant;

use protocol::client::reader::{Document, Item, Matches, Part, PartRead, Span};
use protocol::client::transcripts::{
    OutlineChange, OutlineCursor, OutlineOutcome, PreviewOutcome, Search, SearchOutcome, Spelling, Transcripts,
};
use protocol::client::window::{Delta, ReaderId, Snapshot, Window};
use protocol::model::{ChatId, Seq, WorkspaceId};
use rrpc::{Context, Error, Feed, HandlerResult};

use super::rpc::Service;
use crate::hub::Counted;
use crate::store::{ReaderError, Scan, Store, StoreError};

impl Transcripts for Service {
    async fn related(
        &self,
        cx: Context,
        id: ChatId,
    ) -> rrpc::Result<Feed<protocol::client::related_records::Snapshot, protocol::client::related_records::Update>>
    {
        self.related_records(cx, id).await
    }

    async fn follow(&self, cx: Context, document: Document, initial: Window) -> rrpc::Result<Feed<Snapshot, Delta>> {
        self.open_reader(cx, document, initial).await
    }

    fn move_window(
        &self,
        cx: Context,
        reader: ReaderId,
        window: Window,
        generation: u64,
    ) -> impl Future<Output = HandlerResult<()>> {
        let _count = Counted::request(&self.hub);
        std::future::ready(self.access.registered().and_then(|()| {
            if Instant::now() >= cx.deadline() {
                return Err(Error::Timeout);
            }
            self.readers.request(reader, window, generation)?;
            cx.reply(())
        }))
    }

    async fn read_part(&self, cx: Context, mut part: Part, range: Span, bytes: NonZeroU32) -> HandlerResult<PartRead> {
        self.reader_query(cx, part.document.clone(), move |store, document| {
            let asked = std::mem::replace(&mut part.document, document);
            let mut value = store.read_part(&part, range, bytes)?;
            if let PartRead::Slice { part, .. } = &mut value
                && part.document != asked
            {
                part.document = asked;
                if rrpc::encode(&value).map_err(|_| ReaderError::Incomplete)?.len() > bytes.get() as usize {
                    return Ok(PartRead::LimitTooSmall);
                }
            }
            Ok(value)
        })
        .await
    }

    async fn approval(&self, cx: Context, chat: ChatId, seq: Seq) -> HandlerResult<Option<Item>> {
        let item = self
            .scan_until(cx.deadline(), |scan| self.hub.read_store(move |store| store.approval_item(&chat, seq, &scan)))
            .await?;
        cx.reply(item)
    }

    fn find(
        &self,
        cx: Context,
        document: Document,
        query: String,
    ) -> impl Future<Output = rrpc::Result<Feed<Matches, ()>>> {
        std::future::ready(self.finite(
            cx,
            move |store, scan, bytes| match store.find_transcript(&document, &query, &scan, bytes) {
                Ok(matches) => Ok(matches),
                Err(ReaderError::Missing) => Ok(Matches::Missing),
                Err(ReaderError::Limit) => Ok(Matches::LimitTooSmall),
                Err(ReaderError::Database(error)) => Err(error.into()),
                Err(ReaderError::Encoding(error)) => Err(error.into()),
                Err(ReaderError::Incomplete | ReaderError::Changed | ReaderError::Invalid) => {
                    Err(StoreError::SearchLimit)
                }
            },
            |result| match result {
                Matches::Found { through, .. } => through.get(),
                Matches::Missing | Matches::Invalid(_) | Matches::LimitTooSmall => 0,
            },
        ))
    }

    async fn outline(
        &self,
        cx: Context,
        chat: ChatId,
        cursor: Option<OutlineCursor>,
    ) -> rrpc::Result<Feed<OutlineOutcome, Vec<OutlineChange>>> {
        self.open_outline(cx, chat, cursor).await
    }

    async fn search(&self, cx: Context, search: Search) -> HandlerResult<SearchOutcome> {
        let frame = self.limits.frame_bytes;
        self.transcript_read(cx, move |store, scan| store.search_groups(&search, scan, frame)).await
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
        self.transcript_read(cx, move |store, scan| {
            store.preview_match(&search, mode, (&workspace, newest_ms), offset, scan)
        })
        .await
    }
}

impl Service {
    /// Losing the caller ends the scan at its next check.
    pub(super) async fn transcript_read<T: Send + 'static>(
        &self,
        cx: Context,
        read: impl FnOnce(&Store, &Scan) -> Result<T, StoreError> + Send + 'static,
    ) -> HandlerResult<T> {
        #[cfg(feature = "testing")]
        self.wait_reply(cx.method().name).await;
        let value = self
            .scan_until(cx.deadline(), |scan| async move {
                let queued = self.hub.palette_queue.try_acquire().map_err(|_| Error::Overloaded)?;
                let turn = self.hub.palette_scan.clone().lock_owned().await;
                drop(queued);
                self.hub
                    .read_store(move |store| {
                        // A running closure outlives its waiter.
                        let _turn = turn;
                        read(store, &scan)
                    })
                    .await
            })
            .await?;
        cx.reply(value)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::task::{Poll, Waker};

    use protocol::client::transcripts::TranscriptsClient;
    use protocol::client_to_hub::INITIAL_READ;
    use protocol::find::NeedleError;
    use protocol::fixtures::events::user_prompt;
    use protocol::model::PromptLine;
    use rrpc_runtime::Limits;

    use super::*;
    use crate::hub::tests::hub_in;
    use crate::server::tests::transcript_scans::{context, search};
    use crate::server::tests::{Pause, WAIT, application_session, revocable_service};
    use crate::store::tests::{another_workspace, hold_reader, new_chat};

    #[tokio::test]
    async fn a_subagents_approval_is_read_in_the_main_chat_while_access_lasts() {
        use protocol::event::About;
        use protocol::fixtures::events::{text, within};
        use protocol::fixtures::{ApprovalRequest, approval_request, to_run};
        use protocol::model::{ClientDevice, RunId};

        use crate::store::Schedule;

        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let doc = Document { chat: "s".into(), child: None };
        hub.store().seed_events(&doc.chat, &[(1, within("child", text("m", "checking")))]).unwrap();
        let request = ApprovalRequest {
            asked_by: Some("child".into()),
            about: About::Call("call".into()),
            ..approval_request("a", to_run("git status")).because("Check the changes")
        };
        let device = ClientDevice { id: "d".into(), name: "Phone".into() };
        hub.store().start_conversation(&mut Schedule::new(doc.chat.clone()), &device).unwrap();
        let run = Some(RunId::new(9));
        let asked = hub.store().append(&doc.chat, run, &request.into()).unwrap().event;
        let connection = hub.updates.clients.connection();
        let (service, revoke) = revocable_service(hub, &connection);
        let reader_session = application_session(service.clone(), None);
        let reader = TranscriptsClient::new(reader_session.client());

        let item = reader.approval(doc.chat.clone(), asked.seq).await.unwrap().unwrap();
        assert_eq!(item.event(&doc), asked);
        assert_eq!(item.order.position, asked.place);
        assert_eq!(reader.approval("missing".into(), asked.seq).await.unwrap(), None);
        let lookup = |until| service.approval(context("Transcripts.approval", until), doc.chat.clone(), asked.seq);
        assert_eq!(lookup(Instant::now()).await.err(), Some(Error::Timeout));
        let mut pending = std::pin::pin!(lookup(Instant::now() + WAIT));
        let mut cx = std::task::Context::from_waker(Waker::noop());
        {
            let _held = hold_reader(service.hub.store());
            assert!(pending.as_mut().poll(&mut cx).is_pending());
            revoke.send_replace(true);
            assert!(matches!(pending.poll(&mut cx), Poll::Ready(Err(Error::Unauthorized))));
        }
        assert_eq!(lookup(Instant::now() + WAIT).await.err(), Some(Error::Unauthorized));
    }

    async fn read_outline(
        service: &Service,
        deadline: Instant,
        cursor: Option<OutlineCursor>,
    ) -> rrpc::Result<Feed<OutlineOutcome, Vec<OutlineChange>>> {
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
        let registered = |feed: Feed<OutlineOutcome, Vec<OutlineChange>>| {
            let rrpc::Response::Deferred { initial } = feed.response().unwrap() else { panic!() };
            Box::pin(async move {
                let (bytes, through, next) = initial.await?;
                assert!(next.is_none());
                Ok::<_, Error>((bytes, through))
            })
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
        let chat = ChatId::from("s");
        let text = "Outline ".repeat(24);
        let events = hub.store().seed_events(&chat, &[(2, user_prompt(&text))]).unwrap();
        let client = hub.updates.clients.connection();
        let (mut service, _revoke) = revocable_service(hub.clone(), &client);
        service.limits = Limits { frame_bytes: 256, page_bytes: 32, ..Limits::default() };
        let pause = Arc::new(Pause::default());
        let reader_session = application_session(service.clone(), Some(pause.clone()));
        let reader = TranscriptsClient::new(reader_session.client());
        let unpaused_session = application_session(service, None);
        let unpaused = TranscriptsClient::new(unpaused_session.client());

        let opening = tokio::spawn(reader.outline(chat.clone(), None).snapshot());
        tokio::time::timeout(WAIT, pause.started.notified()).await.unwrap();
        let latest = hub.store().seed_events(&chat, &[(3, user_prompt("Later"))]).unwrap();
        pause.resume.notify_one();
        let OutlineOutcome::Found(held) = opening.await.unwrap().unwrap() else { panic!() };
        assert_eq!(held.through, events[0].seq);
        assert_eq!(held.prompts.len(), 1);
        assert_eq!(held.prompts[0].text(), text.trim_end());
        let OutlineOutcome::Found(fresh) = unpaused.outline(chat.clone(), None).snapshot().await.unwrap() else {
            panic!()
        };
        assert_eq!(fresh.through, latest[0].seq);
        let prompts: Vec<_> = fresh.prompts.iter().map(PromptLine::text).collect();
        assert_eq!(prompts, [text.trim_end(), "Later"]);

        let pending = tokio::spawn(reader.outline(chat, None).snapshot());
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
        let invalid = service.search(cx(), search("")).await.unwrap().into_reply().unwrap();
        assert_eq!(invalid, SearchOutcome::Invalid(NeedleError::Empty));
        let expired = context("Transcripts.search", Instant::now());
        assert_eq!(service.search(expired, search("plan")).await.err(), Some(Error::Timeout));

        let found = service.search(cx(), search("plan")).await.unwrap().into_reply().unwrap();
        let SearchOutcome::Found { mode, groups } = found else { panic!() };
        let (workspace, newest_ms) = (groups[0].workspace.clone(), groups[0].newest_ms);
        let preview = || context("Transcripts.preview", Instant::now() + WAIT);
        let invalid = service
            .preview(preview(), search(""), mode, workspace.clone(), newest_ms, 0)
            .await
            .unwrap()
            .into_reply()
            .unwrap();
        assert_eq!(invalid, PreviewOutcome::Invalid(NeedleError::Empty));
        let target = workspace.clone();
        let result = service
            .transcript_read(preview(), move |store, scan| {
                let hit = store.preview_match(&search("plan"), mode, (&target, newest_ms), 0, scan)?;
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
            let chat = new_chat(name, name);
            let id = chat.id.clone();
            hub.store().create_chat(&chat, crate::store::Creation::Seed).unwrap().unwrap();
            hub.store().seed_events(&id, &[(2, user_prompt("plan"))]).unwrap();
        }
        let client = hub.updates.clients.connection();
        let (mut service, _revoke) = revocable_service(hub, &client);
        let search = search("plan");
        let whole_session = application_session(service.clone(), None);
        let whole = TranscriptsClient::new(whole_session.client());
        let SearchOutcome::Found { groups, .. } = whole.search(search.clone()).await.unwrap() else { panic!() };
        assert_eq!(groups.len(), names.len());

        service.limits = Limits { frame_bytes: 256, ..Limits::default() };
        let narrow_session = application_session(service, None);
        let narrow = TranscriptsClient::new(narrow_session.client());
        assert_eq!(narrow.search(search).await, Err(Error::Unavailable));
    }
}
