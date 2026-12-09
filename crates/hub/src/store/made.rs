//! Records a client makes with a request ID, so the same request sent again finds what it made.

use protocol::model::{ClientRequestId, DiffComment, Workspace};
use rusqlite::{Connection, OptionalExtension, Row};

use super::comments::{CommentColumns, comment_from_row};
use super::sessions::{SessionColumns, session_from_row};
use super::workspaces::{WorkspaceColumns, workspace_from_row};
use super::{Columns, Store, StoreError, StoredSession, lock};

/// Just now, or the first time the same request was sent.
#[derive(Debug, PartialEq)]
pub enum Made<T> {
    New(T),
    Earlier(T),
}

pub trait MadeByRequest: Sized {
    const TABLE: &'static str;
    /// With its revision, as [`Self::from_row`] reads it.
    const COLUMNS: &'static str;
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self>;
}

impl MadeByRequest for Workspace {
    const COLUMNS: &'static str = WorkspaceColumns::LIST;
    const TABLE: &'static str = "workspaces";

    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        workspace_from_row(row)
    }
}

impl MadeByRequest for StoredSession {
    const COLUMNS: &'static str = SessionColumns::LIST;
    const TABLE: &'static str = "sessions";

    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        session_from_row(row)
    }
}

impl MadeByRequest for DiffComment {
    const COLUMNS: &'static str = CommentColumns::LIST;
    const TABLE: &'static str = "diff_comments";

    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        comment_from_row(row)
    }
}

impl Store {
    pub fn made_by<T: MadeByRequest>(&self, client_request_id: &ClientRequestId) -> Result<Option<T>, StoreError> {
        Ok(made_by(&lock(&self.reader), Some(client_request_id))?)
    }
}

/// Each insert calls this on the writer before it inserts, so two of the same request can't both insert.
pub(super) fn made_by<T: MadeByRequest>(
    conn: &Connection,
    client_request_id: Option<&ClientRequestId>,
) -> rusqlite::Result<Option<T>> {
    let Some(id) = client_request_id else { return Ok(None) };
    let query = format!("SELECT {} FROM {} WHERE client_request_id = ?", T::COLUMNS, T::TABLE);
    conn.query_row(&query, [id.as_str()], T::from_row).optional()
}

/// Reads back the record just inserted with `id`, as stored, with its revision.
pub(super) fn inserted<T: MadeByRequest>(conn: &Connection, id: &str) -> rusqlite::Result<Made<T>> {
    let query = format!("SELECT {} FROM {} WHERE id = ?", T::COLUMNS, T::TABLE);
    Ok(Made::New(conn.query_row(&query, [id], T::from_row)?))
}
