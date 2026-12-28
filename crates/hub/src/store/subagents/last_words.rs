//! A report often says a subagent's last message again. Its tab shows those words once.

use protocol::event::{ContentBlock, EventBody};
use protocol::model::{Seq, SessionId, SubagentId};
use rusqlite::{Connection, params};

use crate::store::{Columns, StoreError, columns, json_at, seq_of};

columns! { struct Said { seq, body } }

/// The events to leave out, which hold only words of its last message. Empty unless the report says all of them. An
/// event with a thought or a call still draws all its blocks.
pub(in crate::store) fn repeated_by(
    report: &str,
    conn: &Connection,
    session: &SessionId,
    subagent: &SubagentId,
) -> Result<Vec<Seq>, StoreError> {
    let message = last_message(conn, session, subagent)?;
    let words = message.iter().flat_map(|(_, blocks)| blocks).filter_map(text).flat_map(str::split_whitespace);
    if !words.eq(report.split_whitespace()) {
        return Ok(Vec::new());
    }
    Ok(message
        .iter()
        .filter(|(_, blocks)| blocks.iter().all(|block| text(block).is_some()))
        .map(|(seq, _)| *seq)
        .collect())
}

/// Oldest first. An agent can send each block of a message as an event. Without an ID, a message is one event.
fn last_message(
    conn: &Connection,
    session: &SessionId,
    subagent: &SubagentId,
) -> Result<Vec<(Seq, Vec<ContentBlock>)>, StoreError> {
    let mut query = conn.prepare_cached(&format!(
        "SELECT {} FROM events INDEXED BY events_by_subagent
         WHERE session_id=? AND subagent=? AND kind='assistant' ORDER BY place DESC",
        Said::LIST
    ))?;
    let c = Said::at(0);
    let mut rows = query.query(params![session.as_str(), subagent.as_str()])?;
    let mut message = Vec::new();
    let mut last = None;
    while let Some(row) = rows.next()? {
        let Some(EventBody::Assistant { message_id, blocks, .. }) = json_at(row, c.body)? else { break };
        if !message.is_empty() && (message_id.is_none() || message_id != last) {
            break;
        }
        last = message_id;
        message.push((seq_of(row, c.seq)?, blocks));
    }
    message.reverse();
    Ok(message)
}

fn text(block: &ContentBlock) -> Option<&str> {
    if let ContentBlock::Text { text, .. } = block { Some(text) } else { None }
}
