use protocol::client::chat_view::{ChatView, ChatViews, PromptRefusal, Saved, Timing};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AttachmentId, ClientDevice, ClientMessageId, SessionId, StoppedBy};
use protocol::prompt::{Prompt, PromptFrom};
use rrpc::{Change, Context, Error, Feed, HandlerResult};
use tokio::sync::watch;

use super::lists::failure;
use super::rpc::Service;
use crate::hub::Counted;
use crate::scheduling::{SessionHandle, SubmitError};
use crate::store::StoreError;

type Asked<T> = HandlerResult<Result<T, PromptRefusal>>;

impl ChatViews for Service {
    async fn view(&self, cx: Context, session: SessionId) -> rrpc::Result<Feed<ChatView, ChatView>> {
        self.scan_until(cx.open_deadline(), |_| async {
            let chat = self.chat(&session).await?;
            let mut view = chat.view();
            let feed = Feed::new(view.borrow_and_update().clone(), 0);
            if !cx.watching() {
                return Ok(feed);
            }
            Ok(feed.follow(Watching { service: self.clone(), _chat: chat, view, sent: 0 }))
        })
        .await
    }

    async fn submit(
        &self,
        cx: Context,
        session: SessionId,
        id: ClientMessageId,
        prompt: Prompt<AttachmentId>,
        timing: Timing,
    ) -> Asked<Saved> {
        // Devices are the same by their IDs.
        let device = ClientDevice { id: self.access.key.clone(), name: String::new() };
        let submitted = self.hub.submit_prompt(session, id, prompt, timing, Some(&device));
        Box::pin(self.ask(cx, async { Ok(submitted.await?.at.map_or(Saved::Queued, |logged| Saved::Sent { logged })) }))
            .await
    }

    async fn send_now(&self, cx: Context, session: SessionId, id: ClientMessageId) -> Asked<()> {
        self.ask(cx, self.hub.send_queued_now(session, id)).await
    }

    async fn edit(&self, cx: Context, session: SessionId, id: ClientMessageId, text: String) -> Asked<()> {
        self.ask(cx, self.hub.edit_queued(session, id, text, PromptFrom::Person)).await
    }

    async fn withdraw(&self, cx: Context, session: SessionId, id: ClientMessageId) -> Asked<()> {
        self.ask(cx, self.hub.withdraw_queued(session, id, PromptFrom::Person)).await
    }

    async fn stop(&self, cx: Context, session: SessionId) -> Asked<()> {
        self.ask(cx, self.hub.stop_chat(session, StoppedBy::Person)).await
    }
}

impl Service {
    async fn ask<T: rrpc::Message>(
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
        SubmitError::Api(ApiError { code: ErrorCode::InvalidRequest | ErrorCode::Conflict, message, .. }) => {
            Ok(PromptRefusal::Other(message))
        }
        SubmitError::Api(error) => Err(failure(error.code)),
        SubmitError::Closing => Err(Error::Unavailable),
    }
}

struct Watching {
    service: Service,
    /// Keeps the chat's task going while a client follows it.
    _chat: SessionHandle,
    view: watch::Receiver<ChatView>,
    sent: u64,
}

impl rrpc::FeedSource<ChatView> for Watching {
    /// A slow client skips to the newest view.
    async fn next(&mut self) -> rrpc::Result<Change<ChatView>> {
        let mut revoked = self.service.access.revoked().clone();
        tokio::select! {
            biased;
            ended = revoked.wait_for(|v| *v) => return Err(if ended.is_ok() { Error::Unauthorized } else { Error::Unavailable }),
            changed = self.view.changed() => changed.map_err(|_| Error::Expired)?,
        }
        self.service.access.registered()?;
        self.sent += 1;
        Ok(Change::Value { value: self.view.borrow_and_update().clone(), through: self.sent })
    }
}
