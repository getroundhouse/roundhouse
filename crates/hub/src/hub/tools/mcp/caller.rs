use std::sync::Arc;

use protocol::client::ApiError;
use protocol::model::{AskKey, ToolUseId};
use protocol::rpc::Retry;
use protocol::worker::tool_proxy::ToolProxyClient;
use protocol::worker::{ReadToolFiles, ToolFile, ToolFileKind, ToolFiles};
use serde::Serialize;

use crate::error::internal;
use crate::hub::{ChatKey, Hub};
use crate::retries::{Attempt, Attempts};
use crate::scheduling::RunCaller;
use crate::store::operations::{Operation, Saved};
use crate::worker_link::{failed, worker_calls};

/// Constructed only after the hub checks that this run is the chat's, on its worker's current connection.
pub(super) struct Caller<'a> {
    pub(super) hub: &'a Arc<Hub>,
    pub(super) chat: ChatKey,
    pub(super) can_ask: bool,
    pub(super) from: RunCaller,
    pub(super) key: AskKey,
}

pub(super) fn key_of(call: Option<&ToolUseId>, fallback: &AskKey) -> AskKey {
    call.map_or_else(|| fallback.clone(), |call| call.as_str().into())
}

impl Caller<'_> {
    /// Every try of one write enters here before it reads any files, since a retry can arrive after the originals have
    /// gone. A later hub compares `input` with what this one keeps, so its JSON and `method` have to stay as they are.
    pub(super) fn attempt<'a, R>(
        &self,
        attempts: &'a Attempts<R>,
        method: &'static str,
        key: &AskKey,
        input: &impl Serialize,
    ) -> Result<Attempt<'a, R>, ApiError> {
        let retry = Retry::Keyed { method, key: key.as_str(), scope: None };
        attempts
            .enter(Some(self.chat.chat_id.as_str()), retry, true, input)?
            .ok_or_else(|| internal("a tool write needs a key"))
    }

    /// Writes once, with the receipt in the same commit. Another try reads what the receipt names with `replay`.
    pub(super) async fn commit<R: Clone>(
        &self,
        attempt: Attempt<'_, R>,
        write: impl AsyncFnOnce(Operation) -> Result<R, ApiError>,
        replay: impl AsyncFnOnce(Saved) -> Result<R, ApiError>,
    ) -> Result<R, ApiError> {
        let operation = attempt.operation();
        attempt
            .run(async || {
                let operation = operation.ok_or_else(|| internal("a tool write needs a receipt"))?;
                match self.hub.recorded(operation).await? {
                    Some(saved) => replay(saved).await,
                    None => write(operation).await,
                }
            })
            .await
    }

    pub(super) async fn write_chat<A: Serialize>(
        &self,
        method: &'static str,
        call: Option<&ToolUseId>,
        args: A,
        write: impl AsyncFnOnce(A, Operation) -> Result<Saved, ApiError>,
    ) -> Result<Saved, ApiError> {
        let attempt = self.attempt(&self.hub.chat_writes, method, &key_of(call, &self.key), &args)?;
        self.commit(attempt, async |operation| write(args, operation).await, async |saved| Ok(saved)).await
    }

    pub(super) async fn files(&self, kind: ToolFileKind, paths: Vec<String>) -> Result<Vec<ToolFile>, ApiError> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let request = ReadToolFiles { chat_id: self.chat.chat_id.clone(), key: self.key.clone(), paths, kind };
        let link = self.hub.held_link(self.from.link).ok_or_else(|| failed(rrpc::Error::Disconnected))?;
        Ok(link.call(request).await?.files)
    }
}

worker_calls!(ToolProxyClient {
    ReadToolFiles => snapshot files -> ToolFiles,
});
