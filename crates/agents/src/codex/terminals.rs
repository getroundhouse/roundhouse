//! A cancelled turn's yielded commands must be gone before its outcome becomes visible.
use std::time::Duration;

use protocol::model::ToolUseId;
use serde::Deserialize;
use serde_json::json;

use super::running::Shared;
use super::state::{ProcessId, Terminal, ThreadId};
use crate::AgentError;

#[expect(
    clippy::disallowed_methods,
    reason = "the pace a cancelled turn's commands are looked at again until they've gone"
)]
pub(super) async fn stop(shared: &Shared, thread: Option<&ThreadId>) -> Result<(), AgentError> {
    let mut terminals = this_turn(shared, thread).await?;
    terminals.sort();
    for terminal in &terminals {
        shared.rpc.ask("thread/backgroundTerminals/terminate", json!({"threadId":thread,"processId":terminal})).await?;
    }
    if terminals.is_empty() {
        return Ok(());
    }
    let stopped = async {
        while listed(shared, thread).await?.iter().any(|running| terminals.contains(&running.process_id)) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok(())
    };
    tokio::time::timeout(Duration::from_secs(5), stopped).await.map_err(|_| AgentError::NoAnswer)?
}

async fn this_turn(shared: &Shared, thread: Option<&ThreadId>) -> Result<Vec<ProcessId>, AgentError> {
    let mut processes = Vec::new();
    let mut approved = Vec::new();
    for (id, terminal) in &shared.state.lock().work(None).terminals {
        match terminal {
            Terminal::Started(process) => processes.push(process.clone()),
            Terminal::Approved => approved.push(id.clone()),
        }
    }
    if !approved.is_empty() {
        for terminal in listed(shared, thread).await? {
            if terminal.item_id.is_some_and(|call| approved.contains(&call)) {
                processes.push(terminal.process_id);
            }
        }
    }
    Ok(processes)
}

/// Whether the thread has a command running in the background, whichever turn started it.
pub(super) async fn any_at_all(shared: &Shared, thread: &ThreadId) -> Result<bool, AgentError> {
    Ok(!listed(shared, Some(thread)).await?.is_empty())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    item_id: Option<ToolUseId>,
    process_id: ProcessId,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    data: Vec<Listed>,
    next_cursor: Option<String>,
}

async fn listed(shared: &Shared, thread: Option<&ThreadId>) -> Result<Vec<Listed>, AgentError> {
    let mut terminals = Vec::new();
    let mut cursor = None;
    loop {
        let mut params = json!({"threadId":thread});
        if let Some(cursor) = &cursor {
            params["cursor"] = json!(cursor);
        }
        let response = shared.rpc.ask("thread/backgroundTerminals/list", params).await?;
        let page: Page = serde_json::from_value(response)?;
        terminals.extend(page.data);
        cursor = page.next_cursor;
        if cursor.is_none() {
            return Ok(terminals);
        }
    }
}
