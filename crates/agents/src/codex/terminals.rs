//! A cancelled turn's yielded commands must be gone before its outcome becomes visible.
use std::time::Duration;

use serde_json::json;

use super::running::Shared;
use super::state::ThreadId;
use crate::AgentError;

#[expect(
    clippy::disallowed_methods,
    reason = "the pace a cancelled turn's commands are looked at again until they've gone"
)]
pub(super) async fn stop(shared: &Shared, thread: Option<&ThreadId>) -> Result<(), AgentError> {
    let mut terminals: Vec<_> = shared.state.lock().work(None).terminals.values().cloned().collect();
    terminals.sort();
    for terminal in &terminals {
        shared.rpc.ask("thread/backgroundTerminals/terminate", json!({"threadId":thread,"processId":terminal})).await?;
    }
    if terminals.is_empty() {
        return Ok(());
    }
    let stopped = async {
        while any_running(shared, thread, &terminals).await? {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok(())
    };
    tokio::time::timeout(Duration::from_secs(5), stopped).await.map_err(|_| AgentError::NoAnswer)?
}

async fn any_running(shared: &Shared, thread: Option<&ThreadId>, terminals: &[String]) -> Result<bool, AgentError> {
    let ours = |id: &str| terminals.iter().any(|t| t == id);
    any_listed(shared, thread, ours).await
}

/// Whether the thread has a command running in the background, whichever turn started it.
pub(super) async fn any_at_all(shared: &Shared, thread: &ThreadId) -> Result<bool, AgentError> {
    any_listed(shared, Some(thread), |_| true).await
}

async fn any_listed(
    shared: &Shared,
    thread: Option<&ThreadId>,
    counts: impl Fn(&str) -> bool,
) -> Result<bool, AgentError> {
    let mut cursor = None;
    loop {
        let mut params = json!({"threadId":thread});
        if let Some(cursor) = &cursor {
            params["cursor"] = json!(cursor);
        }
        let response = shared.rpc.ask("thread/backgroundTerminals/list", params).await?;
        let running =
            response["data"].as_array().ok_or_else(|| AgentError::Refused("Codex returned no terminal list".into()))?;
        if running.iter().any(|p| p["processId"].as_str().is_some_and(&counts)) {
            return Ok(true);
        }
        cursor = response["nextCursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            return Ok(false);
        }
    }
}
