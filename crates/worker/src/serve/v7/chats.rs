use protocol::model::{AttachmentId, SessionId};
use protocol::worker::sessions::{
    ControlRequest, FilePart, LiveOutput, LiveUpdate, PromptDelivery, Sessions, StopRequest, WorkerEvent,
};
use rrpc::{Context, EventFeed, Feed, HandlerResult};

use super::service::Service;

impl Sessions for Service {
    async fn events(&self, cx: Context, session: SessionId) -> rrpc::Result<EventFeed<WorkerEvent, u64>> {
        self.chats.chat(&session, cx.incremental())?.events(cx, session).await
    }

    async fn output(&self, cx: Context, session: SessionId) -> rrpc::Result<Feed<LiveOutput, LiveUpdate>> {
        self.chats.chat(&session, false)?.output(cx, session).await
    }

    async fn file(&self, cx: Context, session: SessionId, file: AttachmentId, from: u64) -> HandlerResult<FilePart> {
        self.chats.chat(&session, false)?.file(cx, session, file, from).await
    }

    async fn deliver(&self, cx: Context, session: SessionId, delivery: PromptDelivery) -> HandlerResult<()> {
        let receipt = self.chats.chat(&session, false)?.deliver(cx, session, delivery).await?;
        #[cfg(test)]
        if let Some(asked) = &self.hold_reply {
            asked.notify_one();
            std::future::pending::<()>().await;
        }
        Ok(receipt)
    }

    async fn stop(&self, cx: Context, session: SessionId, request: StopRequest) -> HandlerResult<()> {
        self.chats.chat(&session, false)?.stop(cx, session, request).await
    }

    async fn control(&self, cx: Context, session: SessionId, request: ControlRequest) -> HandlerResult<()> {
        self.chats.chat(&session, false)?.control(cx, session, request).await
    }
}
