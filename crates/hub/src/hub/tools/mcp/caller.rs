use std::sync::Arc;

use protocol::client::ApiError;
use protocol::model::{AskKey, Session, ToolUseId};
use protocol::worker::{Answer, Ask, ReadToolFiles, TOOL_FILE_TRANSFER, ToolFile, ToolFileKind};

use crate::error::internal;
use crate::hub::Hub;
use crate::store::operations::{Operation, Saved};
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
        let operation =
            ask.operation_id(crate::hub::new_id).ok_or_else(|| internal("a tool write needs a durable operation"))?;
        let attempt = self
            .hub
            .worker_attempts
            .enter_ask(&self.session.id, &ask, Some(&operation))?
            .ok_or_else(|| internal("a tool write needs a key"))?;
        let reply =
            self.hub.run_attempt(attempt, true, || async move { work(request).await.map(Answer::tagged) }).await?;
        A::Answer::read(reply).map_err(|_| internal("wrong receipt for a tool write"))
    }

    /// Compare the inputs before reading files. A retry can arrive after the originals have gone.
    pub(super) async fn write_chat<A: serde::Serialize>(
        &self,
        method: &'static str,
        call: Option<&ToolUseId>,
        args: A,
        write: impl AsyncFnOnce(A, Operation) -> Result<Saved, ApiError>,
    ) -> Result<Saved, ApiError> {
        let key = key_of(call, &self.key);
        let retry = protocol::rpc::Retry::Keyed { method, key: key.as_str(), scope: None };
        let attempt = self
            .hub
            .chat_writes
            .enter(Some(self.session.id.as_str()), retry, true, &args)?
            .ok_or_else(|| internal("a chat write needs a key"))?;
        let operation = attempt.operation();
        attempt
            .run(async || {
                let operation = operation.ok_or_else(|| internal("a chat write needs a receipt"))?;
                if let Some(saved) = self.hub.recorded(operation).await? {
                    return Ok(saved);
                }
                write(args, operation).await
            })
            .await
    }

    pub(super) async fn files(&self, kind: ToolFileKind, paths: Vec<String>) -> Result<Vec<ToolFile>, ApiError> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let request = ReadToolFiles { session_id: self.session.id.clone(), key: self.key.clone(), paths, kind };
        Ok(self.link.call_within(TOOL_FILE_TRANSFER, request).await??.files)
    }
}
