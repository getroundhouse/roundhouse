//! Agent switches, fresh retries and missing conversations use the same snapshot. Recent tools and the
//! last words of an unfinished turn can use space left after the conversation.

use std::collections::BTreeMap;

use hub_transcript::{Occurrence, Role};
use protocol::capability::calls::{Call, CallOutput};
use protocol::capability::conversation::HistoryItem;
use protocol::event::{ContentBlock, EventBody};
use protocol::model::{AgentKind, Seq, SessionId};
use rusqlite::{Connection, OptionalExtension as _, params};

use super::conversation::{Conversation, EVENT_BYTES, limited};
use crate::store::{ByColumn as _, Columns, OneValue, Store, StoreError, columns, lock, seq_column, seq_of, text_of};

const OUTPUT_BYTES: usize = 4 * 1024;

impl Store {
    /// Checked under the chat's recording lock. Even a dropped retry consumes the action on the old card.
    /// The transcript mirrors these events in `moved_on_after` so it can hide Retry before the record arrives.
    pub(crate) fn can_retry_fresh(&self, id: &SessionId, reply: Seq) -> Result<bool, StoreError> {
        let allowed = lock(&self.reader).query_row(
            "SELECT EXISTS(SELECT 1 FROM events WHERE session_id = ?1 AND seq = ?2 AND kind = 'turn_ended'
             AND json_extract(body, '$.request_failed') = 1)
             AND NOT EXISTS(SELECT 1 FROM events WHERE session_id = ?1 AND seq > ?2
             AND kind IN ('user_prompt', 'agent_changed', 'compaction_asked'))",
            params![id.as_str(), seq_column(reply)],
            |row| row.at(OneValue),
        )?;
        Ok(allowed)
    }

    /// The first prompt taken after a switch or a recovery ends the need to seed a new conversation.
    /// An opening alone can leave an empty conversation on disk.
    pub(crate) fn pending_history(&self, id: &SessionId) -> Result<Vec<HistoryItem>, StoreError> {
        let through = lock(&self.reader)
            .query_row(
                "SELECT seq FROM events WHERE session_id = ?1 AND kind IN ('agent_changed','agent_init','user_prompt')
                 AND seq > coalesce((SELECT max(seq) FROM events WHERE session_id = ?1 AND kind = 'prompt_taken'), 0)
                 AND (kind = 'agent_changed' OR (kind = 'agent_init' AND json_extract(body, '$.recovered') = 1)
                      OR (kind = 'user_prompt' AND run IS NULL AND json_extract(body, '$.from.from') = 'fresh_context'))
                 ORDER BY seq DESC LIMIT 1",
                [id.as_str()],
                |row| seq_of(row, OneValue),
            )
            .optional()?;
        match through {
            Some(seq) => self.history_through(id, Some(seq)),
            None => Ok(Vec::new()),
        }
    }

    /// Include the selected turn's end, or everything delivered so far if no end is given.
    pub(crate) fn history_through(&self, id: &SessionId, through: Option<Seq>) -> Result<Vec<HistoryItem>, StoreError> {
        let through = through.unwrap_or(Seq::new(u64::MAX));
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
        let mut history = Conversation::read(&tx, id, through)?;
        history.add_recent_work(&tx, id, through)?;
        tx.commit()?;
        Ok(history.into_items())
    }
}

// The boundary keeps calls paired within their turn. Its reply can be large and was already read.
columns! { struct Work { seq, original_bytes, body = "CASE WHEN kind != 'turn_ended' THEN body END" } }

impl Conversation {
    fn add_recent_work(&mut self, conn: &Connection, id: &SessionId, through: Seq) -> Result<(), StoreError> {
        let Some(first) = self.first_prompt() else { return Ok(()) };
        let mut query = conn.prepare_cached(&format!(
            "SELECT {} FROM events WHERE session_id = ?1 AND subagent IS NULL
             AND seq BETWEEN ?2 AND ?3 AND kind IN ('assistant','agent_user','turn_ended')
             AND (kind = 'turn_ended' OR coalesce(original_bytes, length(CAST(body AS BLOB))) <= ?4)
             ORDER BY seq DESC LIMIT 256",
            Work::LIST
        ))?;
        let mut rows = query.query(params![id.as_str(), seq_column(first), seq_column(through), EVENT_BYTES])?;
        let c = Work::at(0);
        let mut tools = Tools::default();
        let mut unfinished = true;
        while let Some(row) = rows.next()? {
            let seq = seq_of(row, c.seq)?;
            let Some(body) = row.at::<Option<String>>(c.body)? else {
                unfinished = false;
                tools.results.clear();
                continue;
            };
            let event = super::output::decode(
                conn,
                id,
                seq,
                c.body,
                &body,
                row.at::<Option<usize>>(c.original_bytes)?.is_some(),
            )?;
            let assistant = matches!(event, EventBody::Assistant { subagent: None, .. });
            let (EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. }) = event else { continue };
            for (member, block) in blocks.into_iter().enumerate().rev() {
                if let ContentBlock::Text { text, .. } = block {
                    if assistant && unfinished && !text.is_empty() {
                        unfinished = false;
                        self.push(seq, HistoryItem::Assistant { text })?;
                    }
                } else if let Some(pair) = tools.pair(conn, id, Occurrence { seq, member }, block)?
                    && !self.push(seq, pair)?
                {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct Tools {
    results: BTreeMap<Occurrence, (String, bool)>,
}

impl Tools {
    fn pair(
        &mut self,
        conn: &Connection,
        session: &SessionId,
        at: Occurrence,
        block: ContentBlock,
    ) -> Result<Option<HistoryItem>, StoreError> {
        if let ContentBlock::CallResult { ref output, is_error, .. } = block
            && !matches!(output, CallOutput::Encrypted | CallOutput::Unknown | CallOutput::Mcp { .. })
        {
            columns! { struct Owner { seq, member } }
            let c = Owner::at(0);
            let owner = conn.prepare_cached(&format!(
                "SELECT {} FROM transcript_sources WHERE session_id=? AND source_seq=? AND source_member=? AND role=?",
                Owner::LIST
            ))?.query_row(params![session.as_str(), seq_column(at.seq), at.member, super::links::name(Role::Result)],
               |row| Ok(Occurrence { seq: seq_of(row, c.seq)?, member: row.at(c.member)? })).optional()?;
            if let Some(owner) = owner {
                let text = limited(serde_json::to_string(output)?, OUTPUT_BYTES);
                self.results.insert(owner, (text, is_error));
            }
        } else if let ContentBlock::Call { call, .. } = block
            && let Some((output, failed)) = self.results.remove(&at)
            && !matches!(call, Call::Questions | Call::Mcp { .. } | Call::Other { .. } | Call::Unknown)
        {
            let name = text_of(&call.kind());
            let mut input = serde_json::to_string(&call)?;
            if input.len() > OUTPUT_BYTES {
                input = serde_json::json!({"excerpt":limited(input, OUTPUT_BYTES)}).to_string();
            }
            return Ok(Some(HistoryItem::Tool { name, input, output, failed }));
        }
        Ok(None)
    }
}

/// A turn keeps its agent even on a read bounded before a later switch. The first switch past the page
/// names the agent at its end. Without one, that's still the chat's agent.
pub(super) fn show_agents(
    conn: &rusqlite::Connection,
    id: &SessionId,
    events: &mut [protocol::event::SessionEvent],
) -> Result<(), StoreError> {
    let answer = |body: &EventBody| matches!(body, EventBody::TurnEnded { .. } | EventBody::ModelRerouted(_));
    let Some(last) = events.iter().rposition(|event| answer(&event.body)) else { return Ok(()) };
    let mut query = conn.prepare_cached(
        "SELECT coalesce((SELECT json_extract(body, '$.from') FROM events
         WHERE session_id = ?1 AND kind = 'agent_changed' AND seq > ?2 ORDER BY seq LIMIT 1),
         (SELECT agent FROM chat_execution WHERE chat_id = ?1))",
    )?;
    let at = params![id.as_str(), seq_column(events[last].seq)];
    let name: String = query.query_row(at, OneValue::read)?;
    let mut agent = AgentKind::parse(&name).unwrap_or(AgentKind::Unknown);
    for event in events[..=last].iter_mut().rev() {
        if let EventBody::AgentChanged { from, .. } = event.body {
            agent = from;
        } else if answer(&event.body) {
            event.answered_by = Some(agent);
        }
    }
    Ok(())
}
