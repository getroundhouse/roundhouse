use protocol::client::prompts::{PromptRefusal, Prompts, Saved, Timing};
use protocol::client::queue::{Queue, QueueCursor};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AttachmentId, ChatId, ClientMessageId, QueuedPrompt, Seq};
use protocol::prompt::{Prompt, PromptFrom};
use rrpc::{Context, Error, Feed, HandlerResult};

use super::lists::failure;
use super::rpc::Service;
use super::watch_rows::replacement;
use crate::hub::Counted;
use crate::scheduling::{PromptEdit, PromptEditor, SubmitError};
use crate::store::StoreError;

pub(super) type Asked<T> = HandlerResult<Result<T, PromptRefusal>>;

impl Prompts for Service {
    async fn queue(&self, cx: Context, chat: ChatId, after: Option<QueueCursor>) -> rrpc::Result<Feed<Queue, Queue>> {
        let key = chat.clone();
        self.watch_rows(
            cx,
            move |store| store.watch_queue(&key),
            move |store, scan| store.prompt_queue(scan, &chat, after.as_ref()),
            replacement,
        )
        .await
    }

    fn read_queued(
        &self,
        cx: Context,
        chat: ChatId,
        id: ClientMessageId,
        revision: u64,
    ) -> impl Future<Output = rrpc::Result<Feed<QueuedPrompt, ()>>> {
        std::future::ready(self.finite(
            cx,
            move |store, scan, _| store.read_queued(&scan, &chat, &id, revision),
            |prompt| prompt.revision,
        ))
    }

    async fn submit(
        &self,
        cx: Context,
        chat: ChatId,
        id: ClientMessageId,
        prompt: Prompt<AttachmentId>,
        timing: Timing,
    ) -> Asked<Saved> {
        let submitted = self.hub.submit_prompt(chat, id, prompt, timing, Some(&self.access.key));
        Box::pin(self.ask(cx, async { Ok(submitted.await?.at.map_or(Saved::Queued, |logged| Saved::Sent { logged })) }))
            .await
    }

    async fn send_now(&self, cx: Context, chat: ChatId, id: ClientMessageId) -> Asked<()> {
        self.ask(cx, self.hub.send_queued_now(chat, id)).await
    }

    async fn edit_queued(
        &self,
        cx: Context,
        chat: ChatId,
        id: ClientMessageId,
        revision: u64,
        text: String,
    ) -> Asked<u64> {
        let editor = PromptEditor::Person(self.access.key.clone());
        self.ask(cx, self.hub.edit_queued(chat, PromptEdit { id, revision, text, editor })).await
    }

    async fn withdraw(&self, cx: Context, chat: ChatId, id: ClientMessageId) -> Asked<()> {
        self.ask(cx, self.hub.withdraw_queued(chat, id, PromptFrom::Person)).await
    }

    async fn compact(
        &self,
        cx: Context,
        id: ChatId,
        client_msg_id: ClientMessageId,
        keeping: Option<String>,
    ) -> HandlerResult<Result<(), protocol::client::chats::ChatRefusal>> {
        self.edit_chat(cx, self.hub.compact_chat(id, client_msg_id, keeping)).await
    }

    async fn retry_fresh(
        &self,
        cx: Context,
        id: ChatId,
        reply: Seq,
    ) -> HandlerResult<Result<(), protocol::client::chats::ChatRefusal>> {
        self.edit_chat(cx, self.hub.retry_fresh(id, reply)).await
    }
}
impl Service {
    pub(super) async fn ask<T: rrpc::Message>(
        &self,
        cx: Context,
        change: impl Future<Output = Result<T, SubmitError>>,
    ) -> Asked<T> {
        let _count = Counted::request(&self.hub);
        self.access.registered()?;
        cx.reply(match change.await {
            Ok(saved) => Ok(saved),
            Err(e) => Err(refused(e)?),
        })
    }
}

/// What the person can be told, rather than a failure of the hub.
fn refused(error: SubmitError) -> rrpc::Result<PromptRefusal> {
    match error {
        SubmitError::Refused(refusal) => Ok(refusal.into()),
        SubmitError::Store(StoreError::NotFound { .. })
        | SubmitError::Api(ApiError { code: ErrorCode::NotFound, .. }) => Ok(PromptRefusal::Missing),
        SubmitError::Store(error) => Err(error.rpc_failure()),
        SubmitError::Api(ApiError {
            code: ErrorCode::InvalidRequest | ErrorCode::Conflict | ErrorCode::Unsupported,
            message,
            ..
        }) => Ok(PromptRefusal::Other(message)),
        SubmitError::Api(error) => Err(failure(error.code)),
        SubmitError::Closing => Err(Error::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::prompts::PromptsClient;
    use protocol::model::{PromptLine, QueuedCompaction};
    use rrpc::Update;
    use waiting::task::for_signal;

    use super::*;
    use crate::hub::tests::{hub_in, hub_in_again};
    use crate::server::tests::{application_session, revocable_service};
    use crate::store::{ChatSeed, Schedule};

    fn queued(id: usize, text: String) -> QueuedPrompt {
        QueuedPrompt {
            client_msg_id: format!("q{id}").into(),
            prompt: Prompt::new(text),
            from: PromptFrom::Person,
            revision: 0,
            compaction: None,
        }
    }

    #[tokio::test]
    async fn a_held_queue_larger_than_a_snapshot_reopens_and_the_editor_reads_one_prompt_across_frames() {
        let dir = tempfile::tempdir().unwrap();
        let chat = ChatId::from("s");
        {
            let hub = hub_in(dir.path());
            let mut prompts: Vec<_> = (0..8).map(|n| queued(n, format!("{n} {}", "x".repeat(4 << 20)))).collect();
            let keeping = "y".repeat(4 << 20);
            prompts[0].prompt.text = format!("/compact {keeping}");
            prompts[0].compaction = Some(QueuedCompaction { keeping: Some(keeping) });
            hub.store().seed_change(&mut Schedule::new(chat.clone()), ChatSeed::Queue { prompts, held: true }).unwrap();
        }
        let hub = hub_in_again(dir.path());
        let client = hub.updates.clients.connection();
        let (mut service, _revoke) = revocable_service(hub.clone(), &client);
        service.limits.frame_bytes = 2 * service.limits.page_bytes;
        let connection = application_session(service, None);
        let api = PromptsClient::new(connection.client());

        let mut watch = api.queue(chat.clone(), None).watch().await.unwrap();
        let page = &watch.initial;
        assert_eq!(page.rows.len(), 8);
        assert_eq!(page.next, None);
        for (n, row) in page.rows.iter().enumerate().skip(1) {
            assert_eq!(row.preview, format!("{n} {}", "x".repeat(PromptLine::MOST_CHARS - 2)));
        }
        let first = &page.rows[0];
        let keeping = |compact: &QueuedCompaction| compact.keeping.as_ref().unwrap().len();
        assert_eq!(keeping(first.compaction.as_ref().unwrap()), PromptLine::MOST_CHARS);
        let full = api.read_queued(chat.clone(), first.client_msg_id.clone(), first.revision).snapshot().await.unwrap();
        assert_eq!(full.prompt.text, format!("/compact {}", "y".repeat(4 << 20)));
        assert_eq!(keeping(full.compaction.as_ref().unwrap()), 4 << 20);
        assert!(!hub.has_scheduler(&chat));

        let edit = api.edit_queued(chat, full.client_msg_id, full.revision, "revised".into());
        assert_eq!(edit.await.unwrap(), Ok(1));
        let Update::Value(edited) = for_signal("the edited preview", watch.next()).await.unwrap() else { panic!() };
        assert_eq!(edited.rows[0].preview, "revised");
        assert!(edited.rows[0].compaction.is_none());
    }

    #[tokio::test]
    async fn a_prompt_keeps_its_revision_across_page_shifts_and_an_edit_expires_the_previous_read() {
        let dir = tempfile::tempdir().unwrap();
        let chat = ChatId::from("s");
        let hub = hub_in(dir.path());
        let prompts = (0..=Queue::PAGE_SIZE).map(|n| queued(n, format!("prompt {n}"))).collect();
        hub.store().seed_change(&mut Schedule::new(chat.clone()), ChatSeed::Queue { prompts, held: true }).unwrap();
        let client = hub.updates.clients.connection();
        let (service, _revoke) = revocable_service(hub.clone(), &client);
        let connection = application_session(service, None);
        let api = PromptsClient::new(connection.client());
        let mut head = api.queue(chat.clone(), None).watch().await.unwrap();
        assert_eq!(head.initial.rows.len(), Queue::PAGE_SIZE);
        let cursor = head.initial.next.unwrap();
        let mut tail = api.queue(chat.clone(), Some(cursor)).watch().await.unwrap();
        assert_eq!(tail.initial.next, None);
        let [last] = &tail.initial.rows[..] else { panic!("expected one more prompt") };
        assert_eq!(last.preview, format!("prompt {}", Queue::PAGE_SIZE));
        let (id, original) = (last.client_msg_id.clone(), last.revision);
        assert!(!hub.has_scheduler(&chat));

        let revision = api.edit_queued(chat.clone(), id.clone(), original, "changed".into()).await.unwrap().unwrap();
        let Update::Value(changed) = for_signal("the edit on the second page", tail.next()).await.unwrap() else {
            panic!()
        };
        assert_eq!(changed.rows[0].preview, "changed");
        assert_eq!(changed.rows[0].revision, revision);
        let read = |revision| api.read_queued(chat.clone(), id.clone(), revision).snapshot();
        assert_eq!(read(original).await, Err(Error::Expired));

        api.withdraw(chat.clone(), "q0".into()).await.unwrap().unwrap();
        let Update::Value(shifted) = for_signal("the last prompt to move up", head.next()).await.unwrap() else {
            panic!()
        };
        assert_eq!(shifted.next, None);
        assert_eq!(shifted.rows.len(), Queue::PAGE_SIZE);
        assert_eq!(shifted.rows.last(), Some(&changed.rows[0]));
        assert_eq!(read(revision).await.unwrap().prompt.text, "changed");
        assert_eq!(api.queue(chat.clone(), Some(cursor)).snapshot().await.unwrap(), changed);
        api.send_now(chat.clone(), id.clone()).await.unwrap().unwrap();
        assert_eq!(read(revision).await, Err(Error::Expired));
        let Update::Value(empty) = for_signal("the sent prompt to leave", tail.next()).await.unwrap() else { panic!() };
        assert!(empty.rows.is_empty());
    }

    #[tokio::test]
    async fn an_empty_queue_expires_with_its_chat() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = hub.updates.clients.connection();
        let (service, _revoke) = revocable_service(hub.clone(), &client);
        let connection = application_session(service, None);
        let api = PromptsClient::new(connection.client());
        let mut watch = api.queue("s".into(), None).watch().await.unwrap();
        assert!(watch.initial.rows.is_empty());

        hub.close_chat("s".into()).await.unwrap();

        assert!(matches!(for_signal("the queue to expire", watch.next()).await, Err(Error::Expired)));
        assert_eq!(api.queue("s".into(), None).snapshot().await, Err(Error::Expired));
    }
}
