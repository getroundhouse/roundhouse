use protocol::model::{Seq, SessionId};
use rusqlite::{Connection, OptionalExtension, params};

use super::super::sessions::{SessionColumns, session_from_row};
use super::super::{Columns, Saved, Store, StoreError, StoredSession, lock, seq_column};

pub struct Reading {
    pub session: StoredSession,
    pub changed: bool,
}

impl Store {
    /// Never past its newest event, so a reply that hasn't come yet can't count as read. It only ever moves forward.
    pub fn mark_read(&self, id: &SessionId, through_seq: Seq) -> Result<Reading, StoreError> {
        self.change_reading(
            id,
            "UPDATE sessions SET read_seq = MIN(?1, last_seq) WHERE id = ?2 AND read_seq < MIN(?1, last_seq)",
            params![seq_column(through_seq), id.as_str()],
        )
    }

    pub fn mark_unread(&self, id: &SessionId) -> Result<Reading, StoreError> {
        self.change_reading(
            id,
            "UPDATE sessions SET read_seq = reply_seq - 1 WHERE id = ?1 AND reply_seq > 0 AND read_seq >= reply_seq",
            params![id.as_str()],
        )
    }

    /// Runs `update` on the writer, so what comes back is what the update left.
    pub(in super::super) fn change_reading(
        &self,
        id: &SessionId,
        update: &str,
        params: impl rusqlite::Params,
    ) -> Result<Reading, StoreError> {
        let mut writer = lock(&self.writer);
        let conn = writer.transaction()?;
        let changed = conn.execute(update, params)? > 0;
        let result = Reading { session: session_on(&conn, id)?, changed };
        self.commit_rpc(conn, || Saved::Session(id.clone()))?;
        Ok(result)
    }
}

pub(in super::super) fn session_on(conn: &Connection, id: &SessionId) -> Result<StoredSession, StoreError> {
    conn.query_row(
        &format!("SELECT {} FROM sessions WHERE id = ?", SessionColumns::LIST),
        [id.as_str()],
        session_from_row,
    )
    .optional()?
    .ok_or_else(|| StoreError::NotFound { kind: "session", id: id.to_string() })
}
