use protocol::event::EventBody;
use protocol::model::{ChatId, SubagentId};
use rusqlite::Transaction;

use crate::store::{ByColumn, Columns, OneValue, StoreError, columns, json_at, place_of, seq_of};

pub(in crate::store) fn rebuild(tx: &Transaction<'_>, id: &ChatId) -> Result<(), StoreError> {
    tx.execute("DELETE FROM transcript_sources WHERE session_id=?", [id.as_str()])?;
    tx.execute("DELETE FROM transcript_calls WHERE session_id=?", [id.as_str()])?;
    tx.execute("DELETE FROM transcript_documents WHERE session_id=?", [id.as_str()])?;
    replay(tx, Some(id), |_, _| {})
}

columns! { struct Entry { session_id, subagent, seq, place, original_bytes, body } }

/// Tells `at` how many events it has read, of how many.
pub(in crate::store) fn replay(
    tx: &Transaction<'_>,
    chat: Option<&ChatId>,
    mut at: impl FnMut(u64, u64),
) -> Result<(), StoreError> {
    let filter = if chat.is_some() { "WHERE session_id=?" } else { "" };
    let of = tx.query_row(
        &format!("SELECT count(*) FROM events {filter}"),
        rusqlite::params_from_iter(chat.map(ChatId::as_str)),
        OneValue::read,
    )?;
    let mut done = 0;
    let mut query = tx.prepare(&format!("SELECT {} FROM events {filter} ORDER BY session_id,seq", Entry::LIST))?;
    let mut rows = query.query(rusqlite::params_from_iter(chat.map(ChatId::as_str)))?;
    let c = Entry::at(0);
    while let Some(row) = rows.next()? {
        let id = ChatId::from(row.at::<String>(c.session_id)?);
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
        done += 1;
        at(done, of);
    }
    Ok(())
}
