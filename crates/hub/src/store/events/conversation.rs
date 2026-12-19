//! The conversation as the agent heard it, through a position in the chat. Read final replies from
//! turn endings so progress, repeated text and private reasoning never enter the conversation.

use std::fmt::Write as _;

use protocol::capability::approvals::Asks;
use protocol::capability::conversation::HistoryItem;
use protocol::event::{EventBody, TurnOutcome};
use protocol::model::{NamedAnswer, PromptFrom, Response, Seq, SessionId};
use rusqlite::{Connection, params};

use crate::store::proposals::answered_revision;
use crate::store::{Columns, StoreError, columns, required_json_at, seq_column, seq_of};

const HISTORY_BYTES: usize = 64 * 1024;
const EXCERPT_BYTES: usize = 12 * 1024;
pub(super) const EVENT_BYTES: usize = 512 * 1024;

columns! { struct Entry { seq, body } }

#[derive(Default)]
pub(super) struct Conversation {
    items: Vec<(Seq, HistoryItem)>,
    bytes: usize,
}

impl Conversation {
    pub(super) fn read(conn: &Connection, id: &SessionId, through: Seq) -> Result<Self, StoreError> {
        // A prompt can wait across a turn boundary. Use its delivery position even when the cutoff
        // precedes delivery. Only older chats have prompts with neither a settlement nor a queue entry.
        let mut query = conn.prepare_cached(&format!(
            "SELECT {} FROM (
               SELECT step.seq AS seq, p.body AS body FROM events step
               JOIN events p ON p.session_id = step.session_id AND p.seq = json_extract(step.body,'$.prompt')
               WHERE step.session_id = ?1 AND step.kind = 'prompt_taken' AND step.seq <= ?2
               AND p.kind = 'user_prompt' AND p.subagent IS NULL AND step.subagent IS NULL
               AND p.seq NOT IN (SELECT json_extract(body,'$.prompt') FROM events WHERE session_id = ?1
                 AND kind = 'prompt_dropped' AND seq <= ?2 AND json_extract(body,'$.prompt') IS NOT NULL)
               UNION ALL
               SELECT seq, body FROM events WHERE session_id = ?1 AND seq <= ?2 AND subagent IS NULL
               AND kind = 'user_prompt' AND seq NOT IN (
                 SELECT json_extract(body,'$.prompt') FROM events WHERE session_id = ?1
                 AND kind IN ('prompt_taken','prompt_dropped') AND json_extract(body,'$.prompt') IS NOT NULL
                 UNION ALL SELECT value FROM sessions, json_each(sessions.untaken) WHERE sessions.id = ?1)
               UNION ALL
               SELECT seq, body FROM events WHERE session_id = ?1 AND seq <= ?2 AND subagent IS NULL
               AND kind = 'turn_ended'
               UNION ALL
               SELECT seq, body FROM events WHERE session_id = ?1 AND seq <= ?2 AND subagent IS NULL
               AND kind = 'approval_requested'
             ) WHERE length(CAST(body AS BLOB)) <= ?3 ORDER BY seq DESC",
            Entry::LIST
        ))?;
        let mut rows = query.query(params![id.as_str(), seq_column(through), EVENT_BYTES])?;
        let c = Entry::at(0);
        let mut history = Self::default();
        let mut replies = Vec::new();
        let mut reply_bytes = 0;
        while let Some(row) = rows.next()? {
            let seq = seq_of(row, c.seq)?;
            let Some(item) = message(conn, id, required_json_at(row, c.body)?)? else { continue };
            // Read backwards, reserving room for the prompt before admitting its replies.
            if let HistoryItem::Assistant { text } = &item {
                if reply_bytes < HISTORY_BYTES {
                    reply_bytes += text.len();
                    replies.push((seq, item));
                }
                continue;
            }
            if !history.push(seq, item)? {
                break;
            }
            for (at, reply) in replies.drain(..) {
                if !history.push(at, reply)? {
                    return Ok(history);
                }
            }
            reply_bytes = 0;
        }
        Ok(history)
    }

    pub(super) fn first_prompt(&self) -> Option<Seq> {
        self.items.iter().rev().find_map(|(seq, item)| matches!(item, HistoryItem::User { .. }).then_some(*seq))
    }

    pub(super) fn into_items(mut self) -> Vec<HistoryItem> {
        // Blocks in a single event share a position and were read backwards.
        self.items.reverse();
        self.items.sort_by_key(|(seq, _)| *seq);
        self.items.into_iter().map(|(_, item)| item).collect()
    }

    pub(super) fn push(&mut self, seq: Seq, mut item: HistoryItem) -> Result<bool, StoreError> {
        // A comma per item, leaving one byte for the opening bracket.
        let mut bytes = serde_json::to_vec(&item)?.len() + 1;
        if self.bytes + bytes >= HISTORY_BYTES {
            let (HistoryItem::User { text } | HistoryItem::Assistant { text }) = &mut item else {
                return Ok(false);
            };
            *text = limited(std::mem::take(text), EXCERPT_BYTES);
            bytes = serde_json::to_vec(&item)?.len() + 1;
            if self.bytes + bytes >= HISTORY_BYTES {
                return Ok(false);
            }
        }
        self.bytes += bytes;
        self.items.push((seq, item));
        Ok(true)
    }
}

#[expect(clippy::wildcard_enum_match_arm, reason = "only delivered prompts, plans and successful replies travel")]
fn message(conn: &Connection, id: &SessionId, event: EventBody) -> Result<Option<HistoryItem>, StoreError> {
    let item = match event {
        EventBody::UserPrompt { prompt, from, .. } if !prompt.text.is_empty() => {
            let mut text = prompt.text;
            match from {
                PromptFrom::Person | PromptFrom::FreshContext | PromptFrom::QuestionReply { .. } => {}
                PromptFrom::Session { .. } => {
                    if let Some(sender) = from.hidden_context() {
                        text = format!("{sender}\n{text}");
                    }
                }
                PromptFrom::ProposalResponse { proposal, revision, .. } => {
                    if let Some(answered) = answered_revision(conn, id, &proposal, revision)? {
                        append_answers(&mut text, answered);
                    }
                }
                PromptFrom::Follow { .. } | PromptFrom::Unknown => return Ok(None),
            }
            HistoryItem::User { text }
        }
        EventBody::TurnEnded {
            outcome: TurnOutcome::Success,
            only_compacted: false,
            request_failed: false,
            result: Some(text),
            ..
        } if !text.is_empty() => HistoryItem::Assistant { text },
        EventBody::ApprovalRequested { request, asked_by: None, .. } => {
            let Asks::Plan { plan, .. } = request.asks else { return Ok(None) };
            if plan.is_empty() {
                return Ok(None);
            }
            HistoryItem::Assistant { text: format!("Proposed plan\n\n{plan}") }
        }
        _ => return Ok(None),
    };
    Ok(Some(item))
}

/// The delivered prompt already names the person's choices. Free text normally takes a second read.
fn append_answers(text: &mut String, revision: protocol::model::ProposalRevision) {
    let note = match revision.response {
        Some(Response::Replied(reply)) => {
            for answer in reply.named(&revision.proposed) {
                if let NamedAnswer::Written { header, text: answer } = answer {
                    let _ = write!(text, "\n\n{header}\n{answer}");
                }
            }
            reply.note
        }
        Some(Response::Chose(choice)) => choice.note,
        Some(Response::AnotherRound(round)) => round.note,
        Some(Response::Unknown) | None => return,
    };
    if !note.is_empty() {
        text.push_str("\n\nNote\n");
        text.push_str(&note);
    }
}

pub(super) fn limited(mut text: String, bytes: usize) -> String {
    if text.len() > bytes {
        text.truncate(text.floor_char_boundary(bytes));
        text.push('…');
    }
    text
}
