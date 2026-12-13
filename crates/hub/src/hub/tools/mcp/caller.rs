use std::sync::Arc;

use protocol::client::ApiError;
use protocol::model::{AskKey, Session, ToolUseId};
use protocol::worker::{Answer, Ask, ReadToolFiles, TOOL_FILE_TRANSFER, ToolFile, ToolFileKind};

use crate::hub::Hub;
use crate::worker_link::WorkerLink;

/// Constructed only after the hub checks that the session belongs to this worker.
pub(super) struct Caller<'a> {
    pub(super) hub: &'a Arc<Hub>,
    pub(super) session: &'a Session,
    pub(super) link: &'a WorkerLink,
    pub(super) key: AskKey,
}

pub(super) fn key_of(call: Option<&ToolUseId>, fallback: &AskKey) -> AskKey {
    call.map_or_else(|| fallback.clone(), |call| call.as_str().into())
}

impl Caller<'_> {
    /// Use the same receipts as a worker serving an earlier build. Compare the parsed arguments before
    /// reading files, whose contents and attachment IDs can change between attempts.
    /// The tag is part of the stored digest for follows. No per-tool ask crosses the worker link.
    pub(super) async fn commit<A: Ask + Clone>(
        &self,
        request: A,
        work: impl AsyncFnOnce(A) -> Result<A::Answer, ApiError>,
    ) -> Result<A::Answer, ApiError> {
        let ask = request.clone().into_ask();
        let operation = ask
            .operation_id(crate::hub::new_id)
            .ok_or_else(|| crate::error::internal("a tool write needs a durable operation"))?;
        let attempt = self
            .hub
            .worker_attempts
            .enter_ask(&self.session.id, &ask, Some(&operation))?
            .ok_or_else(|| crate::error::internal("a tool write needs a key"))?;
        let reply =
            self.hub.run_attempt(attempt, true, || async move { work(request).await.map(Answer::tagged) }).await?;
        A::Answer::read(reply).map_err(|_| crate::error::internal("wrong receipt for a tool write"))
    }

    pub(super) async fn files(&self, kind: ToolFileKind, paths: Vec<String>) -> Result<Vec<ToolFile>, ApiError> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let request = ReadToolFiles { session_id: self.session.id.clone(), key: self.key.clone(), paths, kind };
        Ok(self.link.call_within(TOOL_FILE_TRANSFER, request).await??.files)
    }
}
