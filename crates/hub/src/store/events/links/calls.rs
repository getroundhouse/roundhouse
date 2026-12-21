use hub_transcript::{CallSite, Occurrence};
use protocol::model::{Seq, SubagentId, ToolUseId};
use rusqlite::{OptionalExtension, params};

use super::recording::Index;
use crate::store::{ByColumn, Columns, OneValue, StoreError, columns, seq_column, seq_of};

columns! { struct Site { member, launch, untranslated, target, seq = "c.seq", document = "e.subagent" } }

impl Index<'_> {
    pub(super) fn add(&self, id: &ToolUseId, call: &CallSite) -> Result<(), StoreError> {
        self.db
            .prepare_cached(
                "INSERT INTO transcript_calls(session_id,seq,member,call,launch,untranslated,target)
            VALUES (?,?,?,?,?,?,?)",
            )?
            .execute(params![
                self.session,
                seq_column(call.at.seq),
                call.at.member,
                id.as_str(),
                call.launch,
                call.untranslated,
                call.target.as_ref().map(SubagentId::as_str)
            ])?;
        Ok(())
    }

    pub(super) fn resolve(&self, id: &ToolUseId) -> Result<Option<CallSite>, StoreError> {
        if id.as_str().is_empty() {
            return Ok(None);
        }
        let mut query = self.db.prepare_cached(&lookup())?;
        let mut rows = query.query(params![self.session, id.as_str()])?;
        let Some(row) = rows.next()? else { return Ok(None) };
        let c = Site::at(0);
        let at = Occurrence { seq: seq_of(row, c.seq)?, member: row.at(c.member)? };
        let site = CallSite {
            at,
            launch: row.at(c.launch)?,
            untranslated: row.at(c.untranslated)?,
            target: row.at::<Option<String>>(c.target)?.map(Into::into),
            document: row.at::<Option<String>>(c.document)?.map(Into::into),
        };
        if rows.next()?.is_some() || !self.compatible(at.seq)? {
            return Ok(None);
        }
        Ok(Some(site))
    }

    pub(super) fn compatible(&self, from: Seq) -> Result<bool, StoreError> {
        let source = self.source.seq;
        let interrupted = self
            .db
            .prepare_cached(INTERRUPTED)?
            .query_row(params![self.session, seq_column(from), seq_column(source)], OneValue::read::<bool>)?;
        if interrupted {
            return Ok(false);
        }
        let mut ids = self.db.prepare_cached(CONVERSATION)?;
        let mut at = |seq| ids.query_row(params![self.session, seq_column(seq)], OneValue::read::<String>).optional();
        Ok(at(from)?.zip(at(source)?).is_none_or(|(a, b)| a == b))
    }
}

const CONVERSATION: &str = "SELECT json_extract(body,'$.agent_session_id') FROM events INDEXED BY conversation_ids
    WHERE session_id=?1 AND run IS (SELECT run FROM events WHERE session_id=?1 AND seq=?2) AND seq<=?2
    AND kind='agent_init' AND CASE WHEN json_valid(body) THEN json_type(body,'$.agent_session_id')='text' END
    ORDER BY seq DESC LIMIT 1";

const INTERRUPTED: &str = "SELECT EXISTS(
    SELECT 1 FROM events INDEXED BY events_by_kind
    WHERE session_id=?1 AND kind='agent_changed' AND seq>?2 AND seq<=?3
) OR EXISTS(
    SELECT 1 FROM events INDEXED BY fresh_conversations
    WHERE session_id=?1 AND run IS (SELECT run FROM events WHERE session_id=?1 AND seq=?3) AND seq>?2 AND seq<=?3
    AND CASE WHEN kind IN ('agent_started','agent_init') THEN CASE
        WHEN NOT json_valid(body) THEN 1
        WHEN kind='agent_started' THEN json_extract(body,'$.resumed') IS NOT 1
        ELSE json_extract(body,'$.recovered')=1 END END
)";

fn lookup() -> String {
    // Without the index SQLite can scan every earlier call in the session for each return.
    format!(
        "SELECT {} FROM transcript_calls c INDEXED BY calls_by_id
         CROSS JOIN events e ON e.session_id=c.session_id AND e.seq=c.seq
         WHERE c.session_id=? AND c.call=? LIMIT 2",
        Site::LIST
    )
}

#[cfg(test)]
mod tests {
    use crate::store::events::tests::plans::plan;
    use crate::store::tests::store_with_session;

    #[test]
    fn lookup_reads_only_the_named_call_in_one_session() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        for (sql, index) in [
            (super::lookup(), "calls_by_id (session_id=? AND call=?)"),
            (super::CONVERSATION.into(), "conversation_ids (session_id=? AND run=? AND seq<?)"),
            (super::INTERRUPTED.into(), "fresh_conversations (session_id=? AND run=? AND seq>? AND seq<?)"),
        ] {
            let steps = plan(&store.reader.lock(), &sql);
            assert!(steps.iter().any(|s| s.contains(index)), "{steps:?}");
            assert!(steps.iter().all(|s| !s.starts_with("SCAN events") && !s.contains("TEMP B-TREE")), "{steps:?}");
        }
    }
}
