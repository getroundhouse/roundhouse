use protocol::client::sessions::{MarkOutcome, ReadMarks, SessionMarkRead, SessionMarkUnread};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::Session;
use rrpc::{Context, HandlerResult};

use super::lists::failure;
use super::rpc::Service;
use crate::hub::Counted;

impl ReadMarks for Service {
    async fn mark_read(&self, cx: Context, request: SessionMarkRead) -> HandlerResult<MarkOutcome> {
        self.mark(cx, self.hub.session_mark_read(request.id, request.through_seq)).await
    }

    async fn mark_unread(&self, cx: Context, request: SessionMarkUnread) -> HandlerResult<MarkOutcome> {
        self.mark(cx, self.hub.session_mark_unread(request.id)).await
    }
}

impl Service {
    async fn mark(
        &self,
        cx: Context,
        change: impl Future<Output = Result<Session, ApiError>>,
    ) -> HandlerResult<MarkOutcome> {
        let _count = Counted::request(&self.hub);
        self.access.authorize_registered().map_err(|e| failure(e.code))?;
        match change.await {
            Ok(_) => cx.reply(MarkOutcome::Applied),
            Err(e) if e.code == ErrorCode::NotFound => cx.reply(MarkOutcome::Missing(e.message)),
            Err(e) => Err(failure(e.code)),
        }
    }
}
