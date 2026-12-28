use protocol::model::{ClientMessageId, Seq, SessionId, WorkspaceStatus};
use rusqlite::{Connection, OptionalExtension, params};

use super::super::{OneValue, Store, StoreError, lock, seq_of, text_of};

/// Recheck under the same lock as the write. The chat may have closed or its workspace begun archiving
/// since the tool looked up the chat.
pub(in crate::store) fn check_prompt_target(conn: &Connection, id: &SessionId) -> Result<(), StoreError> {
    let ready = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM chats s JOIN workspaces w ON s.workspace_id = w.id
          WHERE s.id = ? AND s.closed_at_ms IS NULL AND w.status = ?)",
        params![id.as_str(), text_of(&WorkspaceStatus::Ready)],
        OneValue::read::<bool>,
    )?;
    if ready {
        Ok(())
    } else {
        Err(StoreError::NotFound { kind: "open chat in a ready workspace", id: id.to_string() })
    }
}

impl Store {
    /// Where the prompt with `client_msg_id` was recorded, if it was, so a request sent again can be told what the
    /// first one did.
    pub fn sent_at(&self, id: &SessionId, client_msg_id: &ClientMessageId) -> Result<Option<Seq>, StoreError> {
        sent_at(&lock(&self.reader), id, client_msg_id)
    }
}

pub(in crate::store) fn sent_at(
    conn: &Connection,
    id: &SessionId,
    client_msg_id: &ClientMessageId,
) -> Result<Option<Seq>, StoreError> {
    let query = "SELECT seq FROM events WHERE session_id = ? AND client_msg_id = ?";
    let mut statement = conn.prepare_cached(query)?;
    Ok(statement.query_row(params![id.as_str(), client_msg_id.as_str()], |row| seq_of(row, OneValue)).optional()?)
}
