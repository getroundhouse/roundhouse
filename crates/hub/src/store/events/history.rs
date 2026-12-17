//! A new conversation starts with recent main-chat exchanges. Read only normalized events, never the raw
//! agent lines, approval answers, credentials from the launch or private reasoning.

use std::collections::HashMap;

use protocol::capability::approvals::Asks;
use protocol::capability::calls::{Call, CallOutput};
use protocol::capability::conversation::HistoryItem;
use protocol::event::{ContentBlock, EventBody};
use protocol::model::{AgentKind, SessionId, ToolUseId};
use rusqlite::params;

use crate::store::{ByColumn as _, OneValue, Store, StoreError, lock, text_of};

const HISTORY_BYTES: usize = 64 * 1024;
const HISTORY_ITEMS: usize = 128;
const MESSAGE_BYTES: usize = 12 * 1024;
const OUTPUT_BYTES: usize = 4 * 1024;

impl Store {
    /// The first prompt taken after a switch or a recovery ends the need to seed a new conversation.
    /// An opening alone can leave an empty conversation on disk.
    pub(crate) fn pending_history(&self, id: &SessionId) -> Result<Vec<HistoryItem>, StoreError> {
        let before: Option<i64> = lock(&self.reader).query_row(
            "SELECT max(seq) FROM events WHERE session_id = ?1 AND kind IN ('agent_changed','agent_init')
             AND seq > coalesce((SELECT max(seq) FROM events WHERE session_id = ?1 AND kind = 'prompt_taken'), 0)
             AND (kind = 'agent_changed' OR json_extract(body, '$.recovered') = 1)",
            [id.as_str()],
            OneValue::read,
        )?;
        match before {
            Some(seq) => self.history_before(id, seq),
            None => Ok(Vec::new()),
        }
    }

    pub(crate) fn recent_history(&self, id: &SessionId) -> Result<Vec<HistoryItem>, StoreError> {
        self.history_before(id, i64::MAX)
    }

    /// The prompt starting a launch may already be in the log. It and any others still waiting go
    /// through normal delivery, even if a recovery needs to be tried again.
    fn history_before(&self, id: &SessionId, before: i64) -> Result<Vec<HistoryItem>, StoreError> {
        let conn = lock(&self.reader);
        let mut query = conn.prepare_cached(
            "WITH eligible AS NOT MATERIALIZED (
             SELECT seq, kind FROM events WHERE session_id = ?1 AND subagent IS NULL
             AND seq < ?3
             AND kind IN ('user_prompt','assistant','agent_user','turn_ended','approval_requested')
             AND (kind != 'user_prompt' OR seq NOT IN (
                SELECT json_extract(body,'$.prompt') FROM events WHERE session_id = ?1
                AND kind = 'prompt_dropped' AND json_extract(body,'$.prompt') IS NOT NULL
                UNION ALL SELECT value FROM sessions, json_each(sessions.untaken) WHERE sessions.id = ?1))
             AND length(CAST(body AS BLOB)) <= ?2),
             recent AS (SELECT seq FROM eligible ORDER BY seq DESC LIMIT 256)
             SELECT body FROM events WHERE session_id = ?1 AND seq IN (
               SELECT seq FROM recent UNION ALL SELECT max(seq) FROM eligible WHERE kind = 'user_prompt'
             ) ORDER BY seq DESC",
        )?;
        let mut rows = query.query(params![id.as_str(), 512 * 1024, before])?;
        let mut recent = Recent::default();
        while let Some(row) = rows.next()? {
            let body: String = row.at(OneValue)?;
            recent.take(serde_json::from_str(&body)?)?;
            if recent.full {
                break;
            }
        }
        recent.items.reverse();
        Ok(recent.items)
    }
}

#[derive(Default)]
struct Recent {
    items: Vec<HistoryItem>,
    exchange: Vec<(HistoryItem, usize)>,
    bytes: usize,
    full: bool,
    results: HashMap<ToolUseId, (String, bool)>,
    reply: Option<String>,
}

impl Recent {
    fn push(&mut self, item: HistoryItem) -> Result<(), StoreError> {
        // A comma per item, leaving one byte for the opening bracket.
        let bytes = serde_json::to_vec(&item)?.len() + 1;
        if matches!(item, HistoryItem::User { .. }) {
            self.finish_exchange(item, bytes);
        } else if self.exchange.len() < HISTORY_ITEMS {
            self.exchange.push((item, bytes));
        }
        Ok(())
    }

    /// Until the request is found, none of its replies or tool calls can travel. Keep the request and the
    /// newest words of the answer first, then fit complete calls into the space left in their original order.
    fn finish_exchange(&mut self, request: HistoryItem, bytes: usize) {
        if !self.fits(bytes) {
            self.full = true;
            return;
        }
        self.bytes += bytes;
        let mut remaining = HISTORY_ITEMS - self.items.len() - 1;
        let mut exchange = std::mem::take(&mut self.exchange);
        for tools in [false, true] {
            exchange.retain(|(item, size)| {
                if matches!(item, HistoryItem::Tool { .. }) != tools {
                    return true;
                }
                if remaining == 0 || !self.fits(*size) {
                    self.full = true;
                    return false;
                }
                remaining -= 1;
                self.bytes += size;
                true
            });
        }
        self.items.extend(exchange.into_iter().map(|(item, _)| item));
        self.items.push(request);
    }

    fn fits(&self, bytes: usize) -> bool {
        self.items.len() < HISTORY_ITEMS && self.bytes + bytes < HISTORY_BYTES
    }

    /// Read backwards so a call without its result can be skipped. A turn's result often repeats the final text.
    #[expect(clippy::wildcard_enum_match_arm, reason = "the query selects only main-chat exchanges")]
    fn take(&mut self, event: EventBody) -> Result<(), StoreError> {
        match event {
            EventBody::UserPrompt { prompt, .. } => {
                if !prompt.text.is_empty() {
                    self.push(HistoryItem::User { text: limited(prompt.text, MESSAGE_BYTES) })?;
                }
            }
            // Some agents show their plan only when asking to leave Plan mode.
            EventBody::ApprovalRequested { request, asked_by: None, .. } => {
                if let Asks::Plan { plan, .. } = request.asks
                    && !plan.is_empty()
                {
                    let text = limited(format!("Proposed plan\n\n{plan}"), MESSAGE_BYTES);
                    self.push(HistoryItem::Assistant { text })?;
                }
            }
            EventBody::TurnEnded { result, .. } => {
                self.results.clear();
                self.reply = result.filter(|text| !text.is_empty()).map(|text| limited(text, MESSAGE_BYTES));
                if let Some(text) = self.reply.clone() {
                    self.push(HistoryItem::Assistant { text })?;
                }
            }
            EventBody::Assistant { blocks, .. } => {
                for block in blocks.into_iter().rev() {
                    if let ContentBlock::Text { text, .. } = block {
                        let text = limited(text, MESSAGE_BYTES);
                        if !text.is_empty() && self.reply.take().as_ref() != Some(&text) {
                            self.push(HistoryItem::Assistant { text })?;
                        }
                    } else {
                        self.tool(block)?;
                    }
                }
            }
            EventBody::AgentUser { blocks, .. } => {
                for block in blocks.into_iter().rev() {
                    self.tool(block)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn tool(&mut self, block: ContentBlock) -> Result<(), StoreError> {
        if let ContentBlock::CallResult { ref tool_use_id, ref output, is_error, .. } = block
            && !matches!(output, CallOutput::Encrypted | CallOutput::Unknown | CallOutput::Mcp { .. })
        {
            let text = limited(serde_json::to_string(output)?, OUTPUT_BYTES);
            self.results.insert(tool_use_id.clone(), (text, is_error));
        } else if let ContentBlock::Call { id, call } = block
            && let Some((output, failed)) = self.results.remove(&id)
            && !matches!(call, Call::Questions | Call::Mcp { .. } | Call::Other { .. } | Call::Unknown)
        {
            let name = text_of(&call.kind());
            let mut input = serde_json::to_string(&call)?;
            if input.len() > OUTPUT_BYTES {
                input = serde_json::json!({"excerpt":limited(input, OUTPUT_BYTES)}).to_string();
            }
            self.push(HistoryItem::Tool { name, input, output, failed })?;
        }
        Ok(())
    }
}

fn limited(mut text: String, bytes: usize) -> String {
    if text.len() > bytes {
        text.truncate(text.floor_char_boundary(bytes));
        text.push('…');
    }
    text
}

/// A turn keeps its agent even on a read bounded before a later switch. The first switch past the page
/// names the agent at its end. Without one, that's still the chat's agent.
pub(super) fn show_agents(
    conn: &rusqlite::Connection,
    id: &SessionId,
    events: &mut [protocol::event::SessionEvent],
) -> Result<(), StoreError> {
    use crate::store::seq_column;

    let answer = |body: &EventBody| matches!(body, EventBody::TurnEnded { .. } | EventBody::ModelRerouted(_));
    let Some(last) = events.iter().rposition(|event| answer(&event.body)) else { return Ok(()) };
    let mut query = conn.prepare_cached(
        "SELECT coalesce((SELECT json_extract(body, '$.from') FROM events
         WHERE session_id = ?1 AND kind = 'agent_changed' AND seq > ?2 ORDER BY seq LIMIT 1),
         (SELECT agent FROM sessions WHERE id = ?1))",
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
