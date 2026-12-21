use std::time::Instant;

use protocol::client::{ClientRequest, Reply as _, Request};
use protocol::frame::{self, Invocation};

use super::frames::end_connection;
use super::{ClientError, Connection, Result};
use crate::diagnostics::Progress;

impl Connection {
    pub(crate) fn comment_ranges(&self) -> bool {
        self.inner.comment_ranges.get().is_some()
    }

    pub(super) fn exchange<R: Request>(
        &self,
        call: &Invocation<ClientRequest>,
        deadline: Option<Instant>,
        progress: Option<&mut Progress>,
    ) -> Result<R::Reply> {
        // Goes at client protocol 8. A reconnect can send a pending range to an older JSON hub.
        if !self.comment_ranges()
            && (matches!(&call.request, ClientRequest::CommentAdd(add) if add.range.is_some())
                || matches!(&call.request, ClientRequest::WorkspaceCommentDraft(keep)
                    if keep.draft.as_ref().is_some_and(|d| d.range.is_some())))
        {
            return Err(protocol::client::ApiError::new(
                protocol::client::ErrorCode::InvalidRequest,
                "update the hub to comment on several lines",
            )
            .into());
        }
        // Goes at client protocol 7. Clients on 6 can send bare JSON on separate streams.
        let route = call.request.route();
        let response = if self.inner.streams.get().is_some()
            && route != protocol::rpc::Route::Ordered
            && let Some(streams) = self.closer.streams()
        {
            if self.is_disconnected() {
                return Err(ClientError::Disconnected);
            }
            let unexpected = |e: serde_json::Error| {
                ClientError::Unexpected(format!("{:?} error at line {}, column {}", e.classify(), e.line(), e.column()))
            };
            let bytes =
                if self.inner.durable.get().is_some() { frame::encode(call) } else { frame::encode(&call.request) }
                    .map_err(unexpected)?;
            let reply = streams.call(&bytes, route, progress).inspect_err(|error| {
                if matches!(error, ClientError::Disconnected) {
                    end_connection(&self.inner);
                }
            })?;
            frame::decode::<protocol::client::Outcome<R::Reply>>(&reply).map_err(unexpected)?.into_result()?
        } else {
            let response = self.exchange_until(call, deadline)?;
            R::Reply::read(response).map_err(|response| ClientError::Unexpected(format!("{response:?}")))?
        };
        Ok(response)
    }
}
