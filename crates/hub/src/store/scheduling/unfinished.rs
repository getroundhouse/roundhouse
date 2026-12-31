use protocol::model::{ChatId, WorkspaceId};
use rusqlite::params_from_iter;

use super::super::{OneValue, Store, StoreError, lock};
use super::rows::WAITING;

impl Store {
    /// Even a report that nothing was running goes stale on disconnect. A chat with no report yet
    /// asks for a worker when it has work.
    pub(crate) fn chats_with_execution(&self, workspace: &WorkspaceId) -> Result<Vec<ChatId>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(
            "SELECT c.id FROM chats c JOIN scheduled_sessions s ON s.session_id = c.id
             WHERE c.workspace_id = ? AND s.execution IS NOT NULL",
        )?;
        let chats = statement.query_map([workspace.as_str()], OneValue::read::<String>)?;
        Ok(chats.map(|id| id.map(Into::into)).collect::<rusqlite::Result<_>>()?)
    }

    /// Recovery observes live work even for closed chats. A held queue alone waits for another command.
    /// A failure holds queued prompts but pending ones still go.
    pub(crate) fn unfinished_chats(&self, workspace: Option<&WorkspaceId>) -> Result<Vec<ChatId>, StoreError> {
        let scope = if workspace.is_some() { "c.workspace_id = ? AND" } else { "" };
        let query = format!(
            "SELECT c.id FROM chats c LEFT JOIN scheduled_sessions s ON s.session_id = c.id
             WHERE {scope} ({WORKER} OR EXISTS (
                SELECT 1 FROM scheduled_prompts WHERE session_id = c.id AND {WAITING}
                  AND (json_extract(disposition, '$.state') = 'pending'
                    OR coalesce(json_extract(s.control, '$.state'), 'active') = 'active')))"
        );
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&query)?;
        let chats =
            statement.query_map(params_from_iter(workspace.map(WorkspaceId::as_str)), OneValue::read::<String>)?;
        Ok(chats.map(|id| id.map(Into::into)).collect::<rusqlite::Result<_>>()?)
    }
}

const WORKER: &str = "s.handoff IS NOT NULL
    OR s.launch IS NOT NULL
    OR json_extract(s.execution, '$.run') IS NOT NULL
    OR json_extract(s.execution, '$.foreground.state') = 'terminating'
    OR json_extract(s.control, '$.state') = 'stopping'";

/// Archive and deletion must also account for held queues and open follows.
pub(in crate::store) fn unfinished(chat: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM scheduled_prompts WHERE session_id = {chat} AND {WAITING})
            OR EXISTS (SELECT 1 FROM scheduled_sessions s WHERE s.session_id = {chat} AND ({WORKER}))
            OR EXISTS (SELECT 1 FROM follows WHERE session_id = {chat} AND ended_at_ms IS NULL)"
    )
}
