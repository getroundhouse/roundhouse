use protocol::event::EventBody;
use protocol::model::{SessionId, SubagentId};
use rusqlite::Transaction;

use crate::store::{ByColumn, Columns, StoreError, columns, json_at, place_of, seq_of};

#[cfg(any(test, feature = "testing"))]
pub(in crate::store) fn rebuild(tx: &Transaction<'_>, id: &SessionId) -> Result<(), StoreError> {
    tx.execute("DELETE FROM transcript_sources WHERE session_id=?", [id.as_str()])?;
    tx.execute("DELETE FROM transcript_calls WHERE session_id=?", [id.as_str()])?;
    tx.execute("DELETE FROM transcript_documents WHERE session_id=?", [id.as_str()])?;
    replay(tx, Some(id))
}

columns! { struct Entry { session_id, subagent, seq, place, original_bytes, body } }

pub(in crate::store) fn replay(tx: &Transaction<'_>, session: Option<&SessionId>) -> Result<(), StoreError> {
    let filter = if session.is_some() { "WHERE session_id=?" } else { "" };
    let mut query = tx.prepare(&format!("SELECT {} FROM events {filter} ORDER BY session_id,seq", Entry::LIST))?;
    let mut rows = query.query(rusqlite::params_from_iter(session.map(SessionId::as_str)))?;
    let c = Entry::at(0);
    while let Some(row) = rows.next()? {
        let id = SessionId::from(row.at::<String>(c.session_id)?);
        let seq = seq_of(row, c.seq)?;
        // Even events without links need their body to decide which window includes them.
        let body = if row.at::<Option<usize>>(c.original_bytes)?.is_some() {
            json_at(row, c.body)?.and_then(|mut json| {
                // The index needs the command result but none of its output bytes.
                for (_, field) in super::output::commands(&mut json) {
                    *field = serde_json::Value::String(String::new());
                }
                serde_json::from_value(json).ok()
            })
        } else {
            json_at(row, c.body)?
        };
        // Older events can name their subagent only in the column.
        let subagent = row.at::<Option<String>>(c.subagent)?.map(SubagentId::from);
        // Keep an unreadable event's place without inferring links from it.
        let body = body.unwrap_or(EventBody::Unknown);
        super::positions::index(tx, &id, seq, place_of(row, c.place)?, subagent.as_ref(), &body)?;
    }
    Ok(())
}
