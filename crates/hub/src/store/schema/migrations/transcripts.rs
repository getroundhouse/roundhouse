use rusqlite::Transaction;

use crate::store::StoreError;

/// The log only grows. Keep a stable key for FTS because VACUUM can reassign the implicit rowids of events.
/// Backfill through `events_by_kind` so the migration skips tool calls and their output.
pub(super) fn index(tx: &Transaction<'_>) -> Result<(), StoreError> {
    tx.execute_batch(&format!(
        "CREATE TABLE transcript_messages (id INTEGER PRIMARY KEY, chat TEXT NOT NULL, seq INTEGER NOT NULL);
         CREATE VIRTUAL TABLE transcript_grams USING fts5(
             text, tokenize='trigram case_sensitive 1', content='', detail=none, columnsize=0
         );

         INSERT INTO transcript_messages (chat, seq)
         SELECT e.session_id, e.seq FROM sessions s
         CROSS JOIN events e INDEXED BY events_by_kind ON e.session_id=s.id
         WHERE e.subagent IS NULL AND e.kind IN ('user_prompt','turn_ended')
            AND CASE WHEN json_valid(e.body) THEN {previous} ELSE 0 END;

         INSERT INTO transcript_grams (rowid, text)
         SELECT m.id, {stored} FROM transcript_messages m
         CROSS JOIN events e ON e.session_id=m.chat AND e.seq=m.seq;",
        previous = searchable("e"),
        stored = text("e"),
    ))?;
    install_trigger(tx)
}

/// Databases with the original index have no question replies to backfill.
pub(super) fn chat_questions(tx: &Transaction<'_>) -> Result<(), StoreError> {
    tx.execute_batch(super::questions::CHAT_QUESTIONS)?;
    tx.execute_batch("DROP TRIGGER index_transcript;")?;
    install_trigger(tx)
}

fn install_trigger(tx: &Transaction<'_>) -> Result<(), StoreError> {
    tx.execute_batch(&format!(
        "CREATE TRIGGER index_transcript AFTER INSERT ON events
         WHEN NEW.subagent IS NULL AND NEW.kind IN ('user_prompt','turn_ended') AND {incoming}
         BEGIN
             INSERT INTO transcript_messages (chat, seq) VALUES (NEW.session_id, NEW.seq);
             INSERT INTO transcript_grams (rowid, text) VALUES (last_insert_rowid(), {added});
         END;",
        incoming = searchable("NEW"),
        added = text("NEW"),
    ))?;
    Ok(())
}

fn searchable(row: &str) -> String {
    format!(
        "CASE {row}.kind
            WHEN 'user_prompt' THEN json_type({row}.body,'$.text')='text'
                AND coalesce(json_extract({row}.body,'$.from.from'),'person') IN ('person','session','proposal_response','question_reply')
            WHEN 'turn_ended' THEN json_type({row}.body,'$.result')='text'
                AND NOT coalesce(json_extract({row}.body,'$.only_compacted'),0)
         END"
    )
}

fn text(row: &str) -> String {
    format!(
        "transcript_lower(json_extract({row}.body, CASE {row}.kind WHEN 'user_prompt' THEN '$.text' ELSE '$.result' END))"
    )
}

/// A contentless FTS table needs the original words to delete a row.
pub(super) fn remove_indexed(tx: &Transaction<'_>) -> Result<(), StoreError> {
    tx.execute_batch(&format!(
        "CREATE INDEX messages_by_chat ON transcript_messages(chat,seq);
         CREATE TRIGGER unindex_transcript BEFORE DELETE ON events BEGIN
            INSERT INTO transcript_grams(transcript_grams,rowid,text)
            SELECT 'delete',id,{} FROM transcript_messages WHERE chat=OLD.session_id AND seq=OLD.seq;
            DELETE FROM transcript_messages WHERE chat=OLD.session_id AND seq=OLD.seq;
         END;",
        text("OLD")
    ))?;
    Ok(())
}
