use protocol::model::{ChatId, Ending, MessageId, ReplyHeard, Rev, SettledBy};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use super::super::{ByColumn, Columns, OneValue, Store, StoreError, columns, lock, maybe_text_at, rev_of, text_of};
#[cfg(any(test, feature = "testing"))]
use super::super::{Fact, chats::workspace_of};

columns! {
    struct ReplyHeardColumns { session_id, message, ending, rev, settled_by }
}

impl Store {
    /// As [`keep_reply_heard_on`] does.
    #[cfg(any(test, feature = "testing"))]
    pub fn keep_reply_heard(
        &self,
        chat_id: &ChatId,
        message: &MessageId,
        ending: Ending,
        by: SettledBy,
    ) -> Result<Option<ReplyHeard>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let heard = keep_reply_heard_on(&tx, chat_id, message, ending, by)?;
        let workspace = workspace_of(&tx, chat_id)?;
        tx.commit()?;
        if heard.is_some() {
            self.chat_changed(chat_id, &workspace, &[Fact::Heard]);
        }
        Ok(heard)
    }

    pub fn reply_heard(&self, chat_id: &ChatId, message: &MessageId) -> Result<Option<ReplyHeard>, StoreError> {
        reply_heard_on(&lock(&self.reader), chat_id, message)
    }
}

/// The first that's said of a reply is kept, but what the hub settled gives way to what the device says. A device
/// that says none of it was read out can't undo how far it was heard, as one that took the conversation over
/// partway through says. Returns the record if it changed.
pub(in crate::store) fn keep_reply_heard_on(
    tx: &Transaction<'_>,
    chat_id: &ChatId,
    message: &MessageId,
    ending: Ending,
    by: SettledBy,
) -> Result<Option<ReplyHeard>, StoreError> {
    let kept = tx.execute(
        "INSERT INTO replies_heard (session_id, message, ending, settled_by) VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT DO UPDATE SET ending = excluded.ending, settled_by = excluded.settled_by
            WHERE replies_heard.settled_by = 'hub' AND ?4 IS NULL
                AND NOT (?5 AND json_extract(replies_heard.ending, '$.through') IS NOT NULL)",
        params![
            chat_id.as_str(),
            message.as_str(),
            serde_json::to_string(&ending)?,
            settled_by_column(by),
            ending == Ending::NotReadOut,
        ],
    )?;
    if kept == 0 { Ok(None) } else { reply_heard_on(tx, chat_id, message) }
}

/// Recorded in conversation mode, with something to read out, oldest first. A reply recorded in parts is one of
/// them if any part was recorded in the mode and says something.
pub(in crate::store) fn replies_unheard_on(conn: &Connection, chat_id: &ChatId) -> Result<Vec<MessageId>, StoreError> {
    let mut statement = conn.prepare_cached(
        "SELECT r.message FROM (
            SELECT json_extract(e.body, '$.message_id') AS message, min(e.seq) AS first FROM events e
            WHERE e.session_id = ?1 AND e.kind = 'assistant' AND e.interaction = 'conversation'
                AND e.subagent IS NULL
                AND EXISTS (SELECT 1 FROM json_each(e.body, '$.blocks') WHERE json_extract(value, '$.type') = 'text')
            GROUP BY message
        ) r
        WHERE r.message IS NOT NULL
            AND NOT EXISTS (SELECT 1 FROM replies_heard h WHERE h.session_id = ?1 AND h.message = r.message)
        ORDER BY r.first",
    )?;
    let unheard = statement.query_map([chat_id.as_str()], OneValue::read::<String>)?;
    Ok(unheard.map(|message| message.map(MessageId::from)).collect::<rusqlite::Result<_>>()?)
}

fn reply_heard_on(conn: &Connection, chat_id: &ChatId, message: &MessageId) -> Result<Option<ReplyHeard>, StoreError> {
    let heard = conn
        .query_row(
            &format!("SELECT {} FROM replies_heard WHERE session_id = ? AND message = ?", ReplyHeardColumns::LIST),
            params![chat_id.as_str(), message.as_str()],
            reply_heard_from_row,
        )
        .optional()?;
    Ok(heard)
}

/// What the `settled_by` column holds for `by`: NULL for the device, as in every record from before.
fn settled_by_column(by: SettledBy) -> Option<String> {
    (!by.is_device()).then(|| text_of(&by))
}

/// Written only by this hub, as JSON. An ending it can't read is one it doesn't know.
fn reply_heard_from_row(row: &Row<'_>) -> rusqlite::Result<ReplyHeard> {
    let c = ReplyHeardColumns::at(0);
    Ok(ReplyHeard {
        chat_id: ChatId::from(row.at::<String>(c.session_id)?),
        message: MessageId::from(row.at::<String>(c.message)?),
        ending: serde_json::from_str(&row.at::<String>(c.ending)?).unwrap_or(Ending::Unknown),
        settled_by: maybe_text_at(row, c.settled_by)?.unwrap_or(SettledBy::Device),
        rev: rev_of(row, c.rev)?,
    })
}

/// Only those changed since `after`, if it's given.
pub(in crate::store) fn replies_heard_of(
    conn: &Connection,
    chat_id: &ChatId,
    after: Option<Rev>,
) -> Result<Vec<ReplyHeard>, StoreError> {
    let sql = format!(
        "SELECT {} FROM replies_heard WHERE session_id = ?1 AND (?2 IS NULL OR rev > ?2) ORDER BY rev",
        ReplyHeardColumns::LIST
    );
    let mut statement = conn.prepare_cached(&sql)?;
    let heard = statement
        .query_map(params![chat_id.as_str(), after.map(|rev| rev.get().cast_signed())], reply_heard_from_row)?;
    Ok(heard.collect::<rusqlite::Result<Vec<_>>>()?)
}
