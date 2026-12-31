use protocol::model::ChatId;
use rusqlite::{Transaction, params};

use crate::store::events::output::{Encoded, INLINE};
use crate::store::schema::Progress;
use crate::store::{ByColumn, Columns, OneValue, StoreError, columns, seq_of};

columns! { struct ResultRow { rowid, session_id, seq, body } }

pub(super) fn install(tx: &Transaction<'_>, progress: &mut Progress<'_>) -> Result<(), StoreError> {
    tx.execute_batch(
        "ALTER TABLE events ADD COLUMN original_bytes INTEGER;
         CREATE TABLE command_output (
            session_id TEXT NOT NULL,
            result_seq INTEGER NOT NULL,
            member INTEGER NOT NULL,
            chunk INTEGER NOT NULL,
            data BLOB NOT NULL,
            PRIMARY KEY (session_id, result_seq, member, chunk),
            FOREIGN KEY (session_id, result_seq) REFERENCES events(session_id, seq) ON DELETE CASCADE
         );",
    )?;
    split(tx, |done, of| progress.at(done, of * 2))?;
    tx.execute_batch(include_str!("links.sql"))?;
    tx.execute_batch(include_str!("order.sql"))?;
    crate::store::events::backfill::replay(tx, None, |done, of| progress.at(of + done, of * 2))
}

fn split(tx: &Transaction<'_>, mut at: impl FnMut(u64, u64)) -> Result<(), StoreError> {
    // Finish each read before rewriting the event. Only one candidate body has to fit in memory.
    let mut select = tx.prepare(&format!(
        "SELECT {} FROM events WHERE rowid > ? AND kind IN ('assistant','agent_user')
         AND length(CAST(body AS BLOB)) > ? ORDER BY rowid LIMIT 1",
        ResultRow::LIST
    ))?;
    let mut update = tx.prepare("UPDATE events SET body=?, original_bytes=? WHERE rowid=?")?;
    let last = tx.query_row("SELECT coalesce(max(rowid), 0) FROM events", [], OneValue::read::<u64>)?;
    let c = ResultRow::at(0);
    let mut after = 0_i64;
    loop {
        let mut rows = select.query(params![after, INLINE])?;
        let Some(row) = rows.next()? else { break };
        after = row.at(c.rowid)?;
        at(after.unsigned_abs(), last);
        let id = ChatId::from(row.at::<String>(c.session_id)?);
        let seq = seq_of(row, c.seq)?;
        let body = row.borrowed_at(c.body)?.as_str().map_err(rusqlite::Error::from)?;
        // Keep unrecognised historical bodies verbatim.
        let Ok(value) = serde_json::from_str(body) else { continue };
        let bytes = body.len();
        drop(rows);
        if let Some(encoded) = Encoded::split(value, bytes)? {
            update.execute(params![encoded.body, encoded.original_bytes, after])?;
            encoded.write(tx, &id, seq)?;
        }
    }
    Ok(())
}
