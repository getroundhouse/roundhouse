use protocol::model::{ChatId, ClientMessageId};
use rusqlite::{Connection, OptionalExtension};

use super::super::{ByColumn, Columns, StoreError, columns, seq_of};
use super::MessageDelivery;

/// Selects the prompts in the log of chat `?1` that its agent has only if a `prompt_taken` says so. Any other with no
/// outcome is from an older chat, whose agent got it where it's logged.
pub(in crate::store) const ONLY_IF_TAKEN: &str =
    "SELECT logged FROM scheduled_prompts WHERE session_id = ?1 AND logged IS NOT NULL";

columns! {
    struct Receipt { logged, queued = "json_extract(disposition, '$.state') = 'queued'" }
}

/// Only the log knows about prompts sent before the hub kept schedules.
pub(super) fn receipt(
    conn: &Connection,
    chat: &ChatId,
    id: &ClientMessageId,
) -> Result<Option<MessageDelivery>, StoreError> {
    let c = Receipt::at(0);
    let sql = format!(
        "SELECT {} FROM scheduled_prompts WHERE session_id = ?1 AND id = ?2
        UNION ALL SELECT seq, 0 FROM events WHERE session_id = ?1 AND client_msg_id = ?2 LIMIT 1",
        Receipt::LIST
    );
    let read = |row: &rusqlite::Row<'_>| {
        Ok(if row.at(c.queued)? {
            MessageDelivery::Queued
        } else if row.at::<Option<i64>>(c.logged)?.is_some() {
            MessageDelivery::Sent(seq_of(row, c.logged)?)
        } else {
            MessageDelivery::Removed
        })
    };
    Ok(conn.prepare_cached(&sql)?.query_row([chat.as_str(), id.as_str()], read).optional()?)
}
