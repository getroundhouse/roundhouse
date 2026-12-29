use protocol::model::{SessionId, WorkspaceId};
use rusqlite::params;

use super::super::{OneValue, Store, StoreError, lock};
use super::rows::WAITING;

impl Store {
    /// Even a report that nothing was running goes stale on disconnect. A chat with no report yet
    /// asks for a worker when it has work.
    pub(crate) fn chats_with_execution(&self, workspace: &WorkspaceId) -> Result<Vec<SessionId>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(
            "SELECT c.id FROM chats c JOIN scheduled_sessions s ON s.session_id = c.id
             WHERE c.workspace_id = ? AND s.execution IS NOT NULL",
        )?;
        let chats = statement.query_map([workspace.as_str()], OneValue::read::<String>)?;
        Ok(chats.map(|id| id.map(Into::into)).collect::<rusqlite::Result<_>>()?)
    }

    /// Chats with an agent that may still be running or starting, a prompt yet to be settled or a Stop to finish, even
    /// closed ones. `None` looks in every workspace.
    pub(crate) fn unfinished_chats(&self, workspace: Option<&WorkspaceId>) -> Result<Vec<SessionId>, StoreError> {
        let query = format!(
            "SELECT id FROM chats c WHERE (?1 IS NULL OR workspace_id = ?1) AND (
                EXISTS (SELECT 1 FROM scheduled_prompts WHERE session_id = c.id AND {WAITING})
                OR EXISTS (SELECT 1 FROM scheduled_sessions WHERE session_id = c.id AND (
                    handoff IS NOT NULL
                    OR launch IS NOT NULL
                    OR json_extract(execution, '$.run') IS NOT NULL
                    OR json_extract(control, '$.state') = 'stopping')))"
        );
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&query)?;
        let chats = statement.query_map(params![workspace.map(WorkspaceId::as_str)], OneValue::read::<String>)?;
        Ok(chats.map(|id| id.map(Into::into)).collect::<rusqlite::Result<_>>()?)
    }
}
