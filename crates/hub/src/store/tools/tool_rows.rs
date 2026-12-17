use std::time::Instant;

use protocol::model::{InstanceId, SessionId, WorkspaceId};
use protocol::worker::ToolsToken;
use rusqlite::{Connection, OptionalExtension, params};

use super::super::{OneValue, Store, StoreError, WorkerScope, lock};

impl Store {
    /// `None` if it never has.
    pub fn tools_port(&self, id: &WorkspaceId) -> Result<Option<u16>, StoreError> {
        Ok(lock(&self.reader)
            .query_row("SELECT port FROM tools_ports WHERE workspace_id = ?", [id.as_str()], OneValue::read)
            .optional()?)
    }

    pub fn set_tools_port(&self, id: &WorkspaceId, port: u16) -> Result<(), StoreError> {
        set_port(&lock(&self.writer), id, port)
    }

    /// The first time, that's `made`, which is kept from then on.
    pub fn tools_token(&self, id: &SessionId, made: &ToolsToken) -> Result<ToolsToken, StoreError> {
        token_for(&lock(&self.writer), id, made)
    }

    /// Admission uses the same writer. An older reply cannot overwrite the next worker's port,
    /// even when both dials presented the same key.
    pub(crate) fn record_tools_if(
        &self,
        worker: (&InstanceId, &str),
        chat: &SessionId,
        port: u16,
        made: &ToolsToken,
        deadline: Instant,
        current: impl FnOnce(&WorkspaceId) -> bool,
    ) -> Result<Option<ToolsToken>, StoreError> {
        let Some(mut conn) = self.writer.try_lock_until(deadline) else { return Ok(None) };
        let tx = conn.transaction()?;
        let Some((_, WorkerScope::Workspace(owner))) = Self::scope_on(&tx, worker.0, worker.1, Some(chat))? else {
            return Ok(None);
        };
        if !current(&owner) || Instant::now() >= deadline {
            return Ok(None);
        }
        set_port(&tx, &owner, port)?;
        let token = token_for(&tx, chat, made)?;
        tx.commit()?;
        Ok(Some(token))
    }
}

fn set_port(conn: &Connection, id: &WorkspaceId, port: u16) -> Result<(), StoreError> {
    conn.execute(
        "INSERT INTO tools_ports (workspace_id, port) VALUES (?1, ?2)
                 ON CONFLICT (workspace_id) DO UPDATE SET port = excluded.port",
        params![id.as_str(), port],
    )?;
    Ok(())
}

fn token_for(conn: &Connection, id: &SessionId, made: &ToolsToken) -> Result<ToolsToken, StoreError> {
    conn.execute(
        "INSERT INTO tools_tokens (session_id, token) VALUES (?, ?) ON CONFLICT (session_id) DO NOTHING",
        params![id.as_str(), made.as_str()],
    )?;
    let token: String =
        conn.query_row("SELECT token FROM tools_tokens WHERE session_id = ?", [id.as_str()], OneValue::read)?;
    Ok(ToolsToken::new(token))
}
