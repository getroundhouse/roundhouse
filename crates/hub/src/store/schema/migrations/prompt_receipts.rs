use protocol::event::EventBody;
use protocol::model::ChatId;
use rusqlite::Transaction;

use crate::store::events::insert_migrated;
use crate::store::{ByColumn, Columns, StoreError, columns, now_ms, seq_of};

columns! {
    struct Missing {
        chat = "p.session_id", prompt = "p.logged",
        withdrawn = "json_extract(p.disposition, '$.how.withdrawn') IS NOT NULL"
    }
}

/// The first scheduler migration ended delivery of outstanding prompts without settling their transcript rows.
/// Append the missing evidence even on a hub that has already run that migration.
pub(super) fn finish(tx: &Transaction<'_>) -> Result<(), StoreError> {
    let c = Missing::at(0);
    let sql = format!(
        "SELECT {} FROM scheduled_prompts p
         JOIN transcript_documents d ON d.session_id = p.session_id AND d.child IS NULL
         JOIN transcript_items i ON i.doc = d.doc AND i.seq = p.logged AND i.member = 0
         JOIN events e ON e.session_id = p.session_id AND e.seq = p.logged
         WHERE json_extract(p.disposition, '$.state') = 'ended'
           AND coalesce(json_extract(p.disposition, '$.how.failed.failed'),
                        json_extract(p.disposition, '$.how.withdrawn.failed.failed')) = 'unconfirmed'
           AND e.kind = 'user_prompt' AND e.subagent IS NULL AND i.settled IS NULL
         ORDER BY p.session_id, p.logged",
        Missing::LIST
    );
    let pending = tx
        .prepare(&sql)?
        .query_map([], |row| {
            let chat = ChatId::from(row.at::<String>(c.chat)?);
            let body = EventBody::PromptUnconfirmed { prompt: seq_of(row, c.prompt)?, withdrawn: row.at(c.withdrawn)? };
            Ok((chat, body))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let now = now_ms();
    for (chat, body) in pending {
        insert_migrated(tx, &chat, now, None, &body, None)?;
    }
    Ok(())
}
