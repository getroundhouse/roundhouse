use protocol::client::log::Exchange;
use protocol::event::{ContentBlock, EventBody};
use protocol::find::transcript::{Rank, TranscriptQuery};
use protocol::model::{Place, Seq};
use protocol::worker::reads::{MessageKind, SearchPosition, Speaker};
use rusqlite::{Connection, OptionalExtension, params};

use super::messages::{Message, MessageColumns};
use super::query::{dropped, snippet, surrounding};
use crate::store::scheduling::ONLY_IF_TAKEN;
use crate::store::{ByColumn, Columns, OneValue, Scan, StoreError, columns, place_of, seq_column, seq_of};

columns! { struct Location { place = "e.place" } }

pub(super) fn exchange(
    conn: &Connection,
    query: &TranscriptQuery,
    hit: &SearchPosition,
    scan: &Scan,
) -> Result<Exchange, StoreError> {
    let sql =
        format!("SELECT {}, {} FROM events e WHERE session_id=?1 AND seq=?2", MessageColumns::LIST, Location::LIST);
    let (message, place) =
        conn.prepare_cached(&sql)?.query_row(params![hit.chat.as_str(), seq_column(hit.seq)], |row| {
            let message = Message::read(row)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
            Ok((message, place_of(row, Location::at(MessageColumns::COUNT).place)?))
        })?;
    let matched_reply = message.kind == MessageKind::Reply;
    let (seq, place, prompt, reply) = if matched_reply {
        let (seq, drawn) = reply_location(conn, query, hit, &message.text, scan)?.unwrap_or((hit.seq, place));
        (seq, drawn, previous_prompt(conn, hit, scan)?, Some(message))
    } else {
        scan.check()?;
        let reply = match taken(conn, hit)? {
            None if untaken(conn, hit)? => None,
            taken => {
                scan.check()?;
                following_reply(conn, hit, taken.unwrap_or(hit.seq))?
            }
        };
        let (seq, drawn) = message.question.unwrap_or((hit.seq, place));
        (seq, drawn, Some(message), reply)
    };
    scan.check()?;
    let excerpt = |m: Message| preview_text(query, m.text);
    Ok(Exchange {
        chat: hit.chat.clone(),
        seq,
        place,
        at_ms: hit.at_ms,
        from_agent: prompt.as_ref().is_some_and(|m| m.from == Speaker::Agent),
        prompt: prompt.map(excerpt),
        reply: reply.map(excerpt),
        matched_reply,
    })
}

fn preview_text(query: &TranscriptQuery, text: String) -> String {
    if text.chars().take(501).count() <= 500 {
        return text;
    }
    let Some(found) = query.in_message(&text) else { return snippet(&text, 0..0) };
    let span = found.span;
    if found.rank == Rank::default() || text[span.clone()].chars().take(301).count() <= 300 {
        return snippet(&text, span);
    }
    // Keep every word in the preview even if a whole page separates two of them.
    let anchors = query.anchors(&text[span.clone()]);
    let context = 100 / anchors.len().max(1);
    let mut preview = String::new();
    let mut end = 0;
    for range in anchors {
        let area = surrounding(&text, span.start + range.start..span.start + range.end, context);
        if area.start > end {
            preview.push('…');
        }
        if area.end > end {
            preview.push_str(&text[area.start.max(end)..area.end]);
            end = area.end;
        }
    }
    if end < text.len() {
        preview.push('…');
    }
    preview
}

/// A queued prompt belongs to the turn where the agent took it, which can be later than the one
/// where it was typed. Older chats can lack both a queue entry and a `prompt_taken` event.
fn taken(conn: &Connection, hit: &SearchPosition) -> rusqlite::Result<Option<Seq>> {
    conn.prepare_cached(
        "SELECT seq FROM events WHERE session_id=?1 AND kind='prompt_taken' AND seq>?2
         AND json_extract(body,'$.prompt')=?2 ORDER BY seq DESC LIMIT 1",
    )?
    .query_row(params![hit.chat.as_str(), seq_column(hit.seq)], |row| seq_of(row, OneValue))
    .optional()
}

fn untaken(conn: &Connection, hit: &SearchPosition) -> rusqlite::Result<bool> {
    conn.prepare_cached(&format!("SELECT ?2 IN ({ONLY_IF_TAKEN})"))?
        .query_row(params![hit.chat.as_str(), seq_column(hit.seq)], OneValue::read)
}

/// Stop at a turn boundary even when a turn had no final answer.
fn following_reply(conn: &Connection, hit: &SearchPosition, after: Seq) -> rusqlite::Result<Option<Message>> {
    let sql = format!(
        "SELECT {} FROM events e WHERE session_id=?1 AND subagent IS NULL AND kind='turn_ended'
         AND NOT coalesce(json_extract(body,'$.only_compacted'),0) AND seq>?2 ORDER BY seq LIMIT 1",
        MessageColumns::LIST
    );
    Ok(conn
        .prepare_cached(&sql)?
        .query_row(params![hit.chat.as_str(), seq_column(after)], Message::read)
        .optional()?
        .flatten())
}

fn previous_prompt(conn: &Connection, hit: &SearchPosition, scan: &Scan) -> Result<Option<Message>, StoreError> {
    columns! { struct Kind { kind = "step.kind" } }
    let sql = format!(
        "SELECT {}, {} FROM events step JOIN events e ON e.session_id=step.session_id
         AND e.seq=CASE WHEN step.kind='prompt_taken' THEN json_extract(step.body,'$.prompt') ELSE step.seq END
         WHERE step.session_id=?1 AND step.subagent IS NULL AND step.seq<?2
         AND step.kind IN ('user_prompt','prompt_taken','turn_ended')
         AND NOT coalesce(json_extract(step.body,'$.only_compacted'),0)
         AND (step.kind!='user_prompt' OR step.seq NOT IN ({}))
         ORDER BY step.seq DESC",
        MessageColumns::LIST,
        Kind::LIST,
        ONLY_IF_TAKEN
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let mut rows = stmt.query(params![hit.chat.as_str(), seq_column(hit.seq)])?;
    while let Some(row) = rows.next()? {
        scan.check()?;
        let kind = row.at::<String>(Kind::at(MessageColumns::COUNT).kind)?;
        if kind == "turn_ended" {
            break;
        }
        let Some(message) = Message::read(row)? else { continue };
        let prompt = SearchPosition { seq: message.seq, ..hit.clone() };
        if kind == "user_prompt" && taken(conn, &prompt)?.is_some() {
            continue;
        }
        if !dropped(conn, &prompt.chat, prompt.seq, message.question.is_some())? {
            return Ok(Some(message));
        }
    }
    Ok(None)
}

/// The result is indexed on the turn end. Its text is drawn on an assistant row before it.
fn reply_location(
    conn: &Connection,
    query: &TranscriptQuery,
    hit: &SearchPosition,
    result: &str,
    scan: &Scan,
) -> Result<Option<(Seq, Place)>, StoreError> {
    columns! { struct Text { seq, place, body, original_bytes } }
    let sql = format!(
        "SELECT {} FROM events WHERE session_id=?1 AND subagent IS NULL
        AND kind IN ('assistant','turn_ended') AND seq < ?2 ORDER BY seq DESC",
        Text::LIST
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let mut rows = stmt.query(params![hit.chat.as_str(), seq_column(hit.seq)])?;
    let c = Text::at(0);
    let mut part = None;
    while let Some(row) = rows.next()? {
        scan.check()?;
        let body = super::super::events::output::decode(
            conn,
            &hit.chat,
            seq_of(row, c.seq)?,
            c.body,
            row.borrowed_at(c.body)?.as_str().map_err(rusqlite::Error::from)?,
            row.at::<Option<usize>>(c.original_bytes)?.is_some(),
        )?;
        let EventBody::Assistant { blocks, .. } = body else { break };
        for block in blocks {
            scan.check()?;
            let ContentBlock::Text { text, .. } = block else { continue };
            // An earlier progress update can contain every word of a match split across the final reply.
            if !result.contains(&text) {
                continue;
            }
            if query.in_message(&text).is_some() {
                return Ok(Some((seq_of(row, c.seq)?, place_of(row, c.place)?)));
            }
            if part.is_none() && !query.highlights(&text).is_empty() {
                part = Some((seq_of(row, c.seq)?, place_of(row, c.place)?));
            }
        }
    }
    Ok(part)
}
