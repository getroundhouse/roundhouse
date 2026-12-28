//! What a mode change, a failed request and a turn's end say of the events before them.

use protocol::event::EventBody;
use protocol::model::{Place, Seq, SessionId};
use rusqlite::{Transaction, params};

use crate::store::events::{earlier, links};
use crate::store::{ByColumn, Columns, OneValue, StoreError, columns, json_at, place_of, seq_column, seq_of};

/// An agent's opening mode now comes with the first change from it, so nothing reads the opening.
const NAMES: &str = "UPDATE transcript_sources SET role='said_in' WHERE role='repeat';
    UPDATE transcript_items SET context_only=1 WHERE context_only=0 AND (doc,seq) IN (
        SELECT d.doc, e.seq FROM transcript_documents d
        CROSS JOIN events e INDEXED BY events_by_kind ON e.session_id=d.session_id AND e.kind='agent_init'
        WHERE d.child IS NULL);";

columns! { struct Entry { session_id = "e.session_id", seq = "e.seq", place = "e.place", ts_ms = "e.ts_ms" } }

pub(super) fn describe(tx: &Transaction<'_>) -> Result<(), StoreError> {
    tx.execute_batch(NAMES)?;
    // In order, since a failure's tries start from the one before it.
    for (chat, seq, place, ts_ms) in entries(tx)? {
        let Some(mut body) = tx
            .prepare_cached("SELECT body FROM events WHERE session_id=? AND seq=?")?
            .query_row(params![chat.as_str(), seq_column(seq)], |row| json_at::<EventBody>(row, OneValue))?
        else {
            continue;
        };
        earlier::At { conn: tx, session: &chat, seq, place, ts_ms }.describe(&mut body)?;
        tx.prepare_cached("UPDATE events SET body=? WHERE session_id=? AND seq=?")?.execute(params![
            serde_json::to_string(&body)?,
            chat.as_str(),
            seq_column(seq)
        ])?;
        links::record(tx, &chat, seq, None, &body)?;
    }
    Ok(())
}

/// A turn's last reply only matters where replies were read aloud.
fn entries(tx: &Transaction<'_>) -> Result<Vec<(SessionId, Seq, Place, i64)>, StoreError> {
    let mut select = tx.prepare(&format!(
        "SELECT {} FROM chats c CROSS JOIN events e INDEXED BY events_by_kind ON e.session_id=c.id
         WHERE e.subagent IS NULL AND (e.kind IN ('agent_mode','request_failed')
             OR e.kind='turn_ended' AND EXISTS(SELECT 1 FROM replies_heard h WHERE h.session_id=c.id))
         ORDER BY e.session_id, e.seq",
        Entry::LIST
    ))?;
    let c = Entry::at(0);
    let entries = select
        .query_map([], |row| {
            let chat = SessionId::from(row.at::<String>(c.session_id)?);
            Ok((chat, seq_of(row, c.seq)?, place_of(row, c.place)?, row.at(c.ts_ms)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(entries)
}
