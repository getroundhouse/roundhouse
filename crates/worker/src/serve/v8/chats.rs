use protocol::model::{AttachmentId, ChatId};
use protocol::worker::executions::{
    ControlRequest, Executions, FilePart, LiveOutput, LiveUpdate, PromptDelivery, StopRequest, WorkerEvent,
};
use rrpc::{Context, EventFeed, Feed, HandlerResult};

use super::service::Service;

impl Executions for Service {
    async fn events(&self, cx: Context, chat: ChatId) -> rrpc::Result<EventFeed<WorkerEvent, u64>> {
        self.chats.chat(&chat, cx.incremental())?.events(cx, chat).await
    }

    async fn output(&self, cx: Context, chat: ChatId) -> rrpc::Result<Feed<LiveOutput, LiveUpdate>> {
        self.chats.chat(&chat, false)?.output(cx, chat).await
    }

    async fn file(&self, cx: Context, chat: ChatId, file: AttachmentId, from: u64) -> HandlerResult<FilePart> {
        self.chats.chat(&chat, false)?.file(cx, chat, file, from).await
    }

    async fn deliver(&self, cx: Context, chat: ChatId, delivery: PromptDelivery) -> HandlerResult<()> {
        let receipt = self.chats.chat(&chat, false)?.deliver(cx, chat, delivery).await?;
        #[cfg(test)]
        if let Some(asked) = &self.hold_reply {
            asked.notify_one();
            std::future::pending::<()>().await;
        }
        Ok(receipt)
    }

    async fn stop(&self, cx: Context, chat: ChatId, request: StopRequest) -> HandlerResult<()> {
        self.chats.chat(&chat, false)?.stop(cx, chat, request).await
    }

    async fn control(&self, cx: Context, chat: ChatId, request: ControlRequest) -> HandlerResult<()> {
        self.chats.chat(&chat, false)?.control(cx, chat, request).await
    }
}
