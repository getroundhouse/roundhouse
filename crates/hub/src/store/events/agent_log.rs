use protocol::event::{EventBody, SessionEvent};
use protocol::model::{Seq, SessionId};
use rusqlite::params;

use super::rows::{EventColumns, event_in};
use crate::store::sent::queued_by_the_person;
use crate::store::{Columns, OneValue, Store, StoreError, lock, seq_column, seq_of};

#[derive(Clone, Copy)]
pub(crate) enum AgentLog {
    Transcript { before: Option<Seq> },
    Prompts { before: Seq },
    Failure,
}

pub(crate) struct LaterEnd {
    pub(crate) seq: Seq,
    pub(crate) adjacent_reply: Option<String>,
}

const DROPPED: &str = "SELECT json_extract(body,'$.prompt') FROM events WHERE session_id=?1 AND kind='prompt_dropped'
                 AND json_extract(body,'$.prompt') IS NOT NULL";

impl Store {
    /// Even a page ending before the drop must hide the original prompt's text.
    pub(crate) fn visit_dropped_prompts(&self, id: &SessionId, mut visit: impl FnMut(Seq)) -> Result<(), StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(DROPPED)?;
        let mut rows = statement.query([id.as_str()])?;
        while let Some(row) = rows.next()? {
            visit(seq_of(row, OneValue)?);
        }
        Ok(())
    }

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
            AgentLog::Prompts { before } => ("'user_prompt','turn_ended'", Some(before)),
            AgentLog::Transcript { before } => {
                ("'user_prompt','own_turn','assistant','turn_ended','request_failed'", before)
            }
        };
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {}, NULL FROM events WHERE session_id=?1 AND subagent IS NULL
             AND seq < ?2 AND kind IN ({kinds})
             AND (kind != 'user_prompt' OR seq NOT IN ({DROPPED}))
             ORDER BY seq DESC",
            EventColumns::ROW
        ))?;
        let mut rows = statement.query(params![id.as_str(), before.map_or(i64::MAX, seq_column)])?;
        while let Some(row) = rows.next()? {
            let event = event_in(&conn, id, row)?.0;
            if matches!(log, AgentLog::Prompts { .. })
                && let EventBody::UserPrompt { from, .. } = &event.body
                && !queued_by_the_person(from)
            {
                continue;
            }
            if !visit(event) {
                break;
            }
        }
        Ok(())
    }

    /// A split turn can end after the caller's window. Its last passage may already have been sent
    /// as the reply. Compare only when there is no other passage between the cut and that end.
    pub(crate) fn end_beyond(&self, id: &SessionId, log: AgentLog) -> Result<Option<LaterEnd>, StoreError> {
        let (before, kinds) = match log {
            AgentLog::Prompts { before: seq } => (seq, "'turn_ended'"),
            AgentLog::Transcript { before: Some(seq) } => (seq, "'turn_ended','assistant'"),
            AgentLog::Transcript { before: None } | AgentLog::Failure => {
                return Ok(None);
            }
        };
        let conn = lock(&self.reader);
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {}, NULL FROM events WHERE session_id=?1 AND subagent IS NULL AND seq >= ?2
            AND kind IN ({kinds}) ORDER BY seq",
            EventColumns::ROW
        ))?;
        let mut rows = stmt.query(params![id.as_str(), seq_column(before)])?;
        let mut later_text = false;
        while let Some(row) = rows.next()? {
            let event = event_in(&conn, id, row)?.0;
            #[expect(
                clippy::wildcard_enum_match_arm,
                reason = "only the final text and the next turn end affect the boundary"
            )]
            match event.body {
                EventBody::TurnEnded { only_compacted: false, result, .. } => {
                    return Ok(Some(LaterEnd {
                        seq: event.seq,
                        adjacent_reply: result.filter(|_| !later_text && matches!(log, AgentLog::Transcript { .. })),
                    }));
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
