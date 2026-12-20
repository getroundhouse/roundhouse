use protocol::client::{ApiError, ErrorCode};
use protocol::model::Rev;
use protocol::terminal::reads::{ReadFailure, ReadResult, SelectionPage, Terminals};
use protocol::terminal::{TerminalBounds, TerminalBoundsReply, TerminalRows, TerminalRowsReply, TerminalText};
use rrpc::{Context, Error, HandlerResult};

use crate::server::rpc::Service;

impl Terminals for Service {
    async fn rows(&self, cx: Context, request: TerminalRows) -> HandlerResult<ReadResult<TerminalRowsReply>> {
        let answer = self.terminal_read(cx.deadline(), self.hub.terminal_rows(request)).await?;
        cx.reply(answer)
    }

    async fn bounds(&self, cx: Context, request: TerminalBounds) -> HandlerResult<ReadResult<TerminalBoundsReply>> {
        let answer = self.terminal_read(cx.deadline(), self.hub.terminal_bounds(request)).await?;
        cx.reply(answer)
    }

    async fn text(
        &self,
        cx: Context,
        request: TerminalText,
        continuing: Option<Rev>,
    ) -> HandlerResult<ReadResult<SelectionPage>> {
        let read = self.hub.terminal_selection(request, continuing);
        let answer = self.terminal_read(cx.deadline(), read).await?;
        cx.reply(answer.and_then(|page| page.ok_or(ReadFailure::SelectionLost)))
    }
}

impl Service {
    // Goes with the last JSON worker. Pass its errors through to Client 6 and translate them only here on 7.
    async fn terminal_read<T>(
        &self,
        deadline: std::time::Instant,
        read: impl Future<Output = Result<T, ApiError>>,
    ) -> rrpc::Result<ReadResult<T>> {
        let error = match self.read_until(deadline, Box::pin(read)).await? {
            Ok(value) => return Ok(Ok(value)),
            Err(error) => error,
        };
        Ok(Err(match error.code {
            ErrorCode::NotFound => ReadFailure::NotOpen,
            ErrorCode::InvalidRequest => ReadFailure::InvalidRange,
            ErrorCode::Worker | ErrorCode::Unavailable => ReadFailure::Unavailable,
            ErrorCode::Unauthorized => return Err(Error::Unauthorized),
            ErrorCode::Unsupported => return Err(Error::Unsupported),
            ErrorCode::Unknown
            | ErrorCode::Conflict
            | ErrorCode::Internal
            | ErrorCode::VersionMismatch
            | ErrorCode::NeedsForce
            | ErrorCode::NameTaken => return Err(Error::Internal),
        }))
    }
}
