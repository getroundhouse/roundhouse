use protocol::model::{ChatId, WorkspaceStatus};
use rusqlite::{Connection, params};

use super::{OneValue, StoreError, text_of};

/// Recheck under the same lock as the write. The chat may have closed or its workspace begun archiving
/// since the tool looked up the chat.
pub(in crate::store) fn check_prompt_target(conn: &Connection, id: &ChatId) -> Result<(), StoreError> {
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
