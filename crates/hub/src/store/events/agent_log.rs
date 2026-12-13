use protocol::event::{EventBody, SessionEvent};
use protocol::model::{Seq, SessionId};
use rusqlite::params;

use super::recording::{EventColumns, event_in};
use crate::store::{Columns, Store, StoreError, lock, seq_column};

#[derive(Clone, Copy)]
pub(crate) enum AgentLog {
    Transcript { before: Option<Seq> },
    Failure,
}

pub(crate) struct LaterEnd {
    pub(crate) adjacent_reply: Option<String>,
}

impl Store {
    /// Visit top-level events newest first. Stop at the caller's turn or byte boundary. Exclude dropped
    /// prompts even when the event dropping one falls after the requested window.
    pub(crate) fn visit_agent_log(
        &self,
        id: &SessionId,
        log: AgentLog,
        mut visit: impl FnMut(SessionEvent) -> bool,
    ) -> Result<(), StoreError> {
        let conn = lock(&self.reader);
        let (kinds, before) = match log {
            AgentLog::Failure => ("'turn_ended','request_failed','agent_exited'", None),
            AgentLog::Transcript { before } => {
                ("'user_prompt','own_turn','assistant','turn_ended','request_failed'", before)
            }
        };
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {}, NULL FROM events WHERE session_id=?1 AND subagent IS NULL
             AND seq < ?2 AND kind IN ({kinds})
             AND (kind != 'user_prompt' OR seq NOT IN (
                 SELECT json_extract(body,'$.prompt') FROM events WHERE session_id=?1 AND kind='prompt_dropped'
                 AND json_extract(body,'$.prompt') IS NOT NULL))
             ORDER BY seq DESC",
            EventColumns::ROW
        ))?;
        let mut rows = statement.query(params![id.as_str(), before.map_or(i64::MAX, seq_column)])?;
        while let Some(row) = rows.next()? {
            if !visit(event_in(id, row)?.0) {
                break;
            }
        }
        Ok(())
    }

    /// A split turn can end after the caller's window. Its last passage may already have been sent
    /// as the reply. Compare only when there is no other passage between the cut and that end.
    pub(crate) fn end_beyond(&self, id: &SessionId, before: Seq) -> Result<Option<LaterEnd>, StoreError> {
        let conn = lock(&self.reader);
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {}, NULL FROM events WHERE session_id=?1 AND subagent IS NULL AND seq >= ?2
            AND kind IN ('turn_ended','assistant') ORDER BY seq",
            EventColumns::ROW
        ))?;
        let mut rows = stmt.query(params![id.as_str(), seq_column(before)])?;
        let mut later_text = false;
        while let Some(row) = rows.next()? {
            #[expect(
                clippy::wildcard_enum_match_arm,
                reason = "only the final text and the next turn end affect the boundary"
            )]
            match event_in(id, row)?.0.body {
                EventBody::TurnEnded { only_compacted: false, result, .. } => {
                    return Ok(Some(LaterEnd { adjacent_reply: result.filter(|_| !later_text) }));
                }
                EventBody::Assistant { subagent: None, blocks, .. } => {
                    later_text |= blocks
                        .iter()
                        .any(|b| matches!(b,protocol::event::ContentBlock::Text{text,..} if !text.is_empty()));
                }
                _ => {}
            }
        }
        Ok(None)
    }
}
