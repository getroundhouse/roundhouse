//! What an event says of the events before it. The hub adds this as it records one, so a client can draw it without
//! the rest of the chat.

use protocol::capability::approvals::ApprovalMode;
use protocol::capability::turns::OwnTurn;
use protocol::event::{Again, EventBody, Started, Try};
use protocol::model::{MessageId, Place, Seq, SessionId};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::store::{ByColumn, Columns, OneValue, StoreError, columns, json_at, place_column, seq_column, seq_of};

/// More than a card has room for. Each failure repeats the tries before it, so this bounds what a long row stores.
const MOST_TRIES: usize = 32;

const LAST_REPLY: &str =
    "SELECT CASE WHEN kind='assistant' AND json_valid(body) THEN json_extract(body,'$.message_id') END
    FROM events INDEXED BY events_by_subagent WHERE session_id=? AND subagent IS NULL AND place<?
    AND kind IN ('assistant','turn_ended') ORDER BY place DESC LIMIT 1";

const LAST_MODE: &str = "SELECT body FROM (
    SELECT * FROM (SELECT seq, body FROM events INDEXED BY events_by_kind
        WHERE session_id=?1 AND kind='agent_mode' AND seq<?2 ORDER BY seq DESC LIMIT 1)
    UNION ALL
    SELECT * FROM (SELECT seq, body FROM events INDEXED BY events_by_kind
        WHERE session_id=?1 AND kind='agent_init' AND seq<?2
        AND CASE WHEN json_valid(body) THEN json_extract(body,'$.mode') END IS NOT NULL ORDER BY seq DESC LIMIT 1)
    ) ORDER BY seq DESC LIMIT 1";

columns! { struct Entry {
    seq = "e.seq", ts_ms = "e.ts_ms", kind = "e.kind", own_turn = "CASE WHEN e.kind='own_turn' THEN e.body END",
} }

/// Where an event is, or where the one being recorded goes.
pub(in crate::store) struct At<'a> {
    pub(in crate::store) conn: &'a Connection,
    pub(in crate::store) session: &'a SessionId,
    pub(in crate::store) seq: Seq,
    pub(in crate::store) place: Place,
    pub(in crate::store) ts_ms: i64,
}

impl At<'_> {
    /// Replaces whatever the event came with, since only the hub has the whole log.
    #[expect(clippy::wildcard_enum_match_arm, reason = "only these say anything of the events before them")]
    pub(in crate::store) fn describe(&self, body: &mut EventBody) -> Result<(), StoreError> {
        match body {
            EventBody::AgentMode { from, .. } => *from = self.last_mode()?,
            EventBody::TurnEnded { reply, .. } => *reply = self.last_reply()?,
            EventBody::RequestFailed { subagent: Some(_), tries, .. } => tries.clear(),
            EventBody::RequestFailed { subagent: None, again, tries, .. } => *tries = self.tries(*again)?,
            _ => {}
        }
        Ok(())
    }

    fn last_mode(&self) -> Result<Option<ApprovalMode>, StoreError> {
        let mut query = self.conn.prepare_cached(LAST_MODE)?;
        let said = query
            .query_row(params![self.session.as_str(), seq_column(self.seq)], |row| json_at(row, OneValue))
            .optional()?
            .flatten();
        Ok(match said {
            Some(EventBody::AgentMode { mode, .. }) => Some(mode),
            Some(EventBody::AgentInit { mode, .. }) => mode,
            _ => None,
        })
    }

    /// `None` for a turn that sent none.
    fn last_reply(&self) -> Result<Option<MessageId>, StoreError> {
        let mut query = self.conn.prepare_cached(LAST_REPLY)?;
        let id = query
            .query_row(params![self.session.as_str(), place_column(self.place)], OneValue::read::<Option<String>>)
            .optional()?;
        Ok(id.flatten().map(MessageId::from))
    }

    fn tries(&self, again: Option<Again>) -> Result<Vec<Try>, StoreError> {
        let mut tries = match again {
            Some(again) if again.previous < self.seq => self.tries_of(again.previous)?,
            Some(_) | None => Vec::new(),
        };
        tries.extend(self.tried()?);
        tries.drain(..tries.len().saturating_sub(MOST_TRIES));
        Ok(tries)
    }

    fn tries_of(&self, failure: Seq) -> Result<Vec<Try>, StoreError> {
        let mut query = self.conn.prepare_cached("SELECT body FROM events WHERE session_id=? AND seq=?")?;
        let body = query
            .query_row(params![self.session.as_str(), seq_column(failure)], |row| json_at(row, OneValue))
            .optional()?
            .flatten();
        let Some(EventBody::RequestFailed { tries, .. }) = body else { return Ok(Vec::new()) };
        Ok(tries)
    }

    /// In reading order, where a prompt the agent took partway through its work comes after that work.
    fn tried(&self) -> Result<Option<Try>, StoreError> {
        let mut query = self.conn.prepare_cached(&format!(
            "SELECT {} FROM transcript_items i INDEXED BY reading_order
             CROSS JOIN events e ON e.session_id=?1 AND e.seq=i.seq
             WHERE i.doc=(SELECT doc FROM transcript_documents WHERE session_id=?1 AND child IS NULL) AND i.position<?2
             ORDER BY i.position DESC, i.seq DESC, i.member DESC",
            Entry::LIST
        ))?;
        let c = Entry::at(0);
        let mut rows = query.query(params![self.session.as_str(), place_column(self.place)])?;
        let mut turn_started = self.ts_ms;
        while let Some(row) = rows.next()? {
            let mut at_ms: i64 = row.at(c.ts_ms)?;
            let started = match row.at::<String>(c.kind)?.as_str() {
                "own_turn" => own_turn(json_at(row, c.own_turn)?),
                "user_prompt" => Started::Prompt,
                "assistant" | "agent_user" => Started::Partway,
                "turn_ended" => {
                    at_ms = turn_started;
                    Started::ByItself
                }
                "agent_init" => {
                    turn_started = at_ms;
                    continue;
                }
                _ => continue,
            };
            return Ok(Some(Try { from: seq_of(row, c.seq)?, started, at_ms }));
        }
        Ok(None)
    }
}

fn own_turn(body: Option<EventBody>) -> Started {
    if let Some(EventBody::OwnTurn(OwnTurn::TaskEnded { ended })) = body {
        Started::Tasks { ended }
    } else {
        Started::ByItself
    }
}
