use std::collections::BTreeMap;

use protocol::client::log::{Exchange, Preview, TranscriptGroup, TranscriptGroups, TranscriptPreview};
use protocol::event::{ContentBlock, EventBody};
use protocol::find::Needle;
use protocol::model::{Place, Seq, WorkspaceId};
use protocol::worker::reads::{MessageKind, SearchPosition, Speaker};
use rusqlite::{Connection, OptionalExtension, params};

use super::index::terms;
use super::messages::{Message, MessageColumns};
use super::query::{dropped, messages, snippet};
use crate::store::{
    ByColumn, Columns, OneValue, Store, StoreError, columns, json_from, lock, place_of, seq_column, seq_of,
};

impl Store {
    pub(crate) fn transcript_groups(&self, needle: &Needle) -> Result<TranscriptGroups, StoreError> {
        let mut conn = lock(&self.finder);
        let tx = conn.transaction()?;
        let mut groups = BTreeMap::new();
        matching(&tx, needle, None, |workspace, hit| {
            let group = groups.entry(workspace.clone()).or_insert(TranscriptGroup {
                workspace,
                count: 0,
                newest_ms: hit.at_ms,
            });
            group.count += 1;
            group.newest_ms = group.newest_ms.max(hit.at_ms);
        })?;
        Ok(TranscriptGroups { groups: groups.into_values().collect() })
    }

    pub(crate) fn transcript_preview(&self, ask: &TranscriptPreview, needle: &Needle) -> Result<Preview, StoreError> {
        let mut conn = lock(&self.finder);
        let tx = conn.transaction()?;
        let mut positions = Vec::new();
        matching(&tx, needle, Some(&ask.workspace), |_, hit| {
            if hit.at_ms <= ask.newest_ms {
                positions.push(hit);
            }
        })?;
        positions.sort_unstable_by(|a, b| b.cmp(a));
        let hit = usize::try_from(ask.offset).ok().and_then(|at| positions.get(at));
        Ok(Preview { exchange: hit.map(|p| exchange(&tx, needle, p)).transpose()? })
    }
}

fn matching(
    conn: &Connection,
    needle: &Needle,
    workspace: Option<&WorkspaceId>,
    mut visit: impl FnMut(WorkspaceId, SearchPosition),
) -> rusqlite::Result<()> {
    // Reading one workspace directly avoids walking the entire hub's posting list on each arrow press.
    let indexed = if workspace.is_none() { terms(needle.query()) } else { None };
    messages(conn, None, workspace, None, indexed.as_deref(), |id, chat, message| {
        let hit = SearchPosition { chat, at_ms: message.at_ms, seq: message.seq };
        if needle.ranges(&message.text).next().is_some()
            && (message.kind == MessageKind::Reply || !dropped(conn, &hit, &message)?)
        {
            visit(id, hit);
        }
        Ok(())
    })
}

columns! { struct Location { place = "e.place" } }

fn exchange(conn: &Connection, needle: &Needle, hit: &SearchPosition) -> rusqlite::Result<Exchange> {
    let sql =
        format!("SELECT {}, {} FROM events e WHERE session_id=?1 AND seq=?2", MessageColumns::LIST, Location::LIST);
    let (message, place) =
        conn.prepare_cached(&sql)?.query_row(params![hit.chat.as_str(), seq_column(hit.seq)], |row| {
            let message = Message::read(row)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
            Ok((message, place_of(row, Location::at(MessageColumns::COUNT).place)?))
        })?;
    let matched_reply = message.kind == MessageKind::Reply;
    let (seq, place, prompt, reply) = if matched_reply {
        let (seq, drawn) = reply_location(conn, needle, hit)?.unwrap_or((hit.seq, place));
        (seq, drawn, previous_prompt(conn, hit)?, Some(message))
    } else {
        let reply = if let Some(taken) = taken(conn, hit)? {
            following_reply(conn, hit, taken)?
        } else if waiting(conn, hit)? {
            None
        } else {
            following_reply(conn, hit, hit.seq)?
        };
        let (seq, drawn) = message.question.unwrap_or((hit.seq, place));
        (seq, drawn, Some(message), reply)
    };
    let excerpt = |m: Message| {
        let range = needle.ranges(&m.text).next().unwrap_or(0..0);
        if m.text.chars().take(501).count() > 500 { snippet(&m.text, range) } else { m.text }
    };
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

fn waiting(conn: &Connection, hit: &SearchPosition) -> rusqlite::Result<bool> {
    conn.prepare_cached("SELECT ?2 IN (SELECT value FROM json_each(untaken)) FROM sessions WHERE id=?1")?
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

fn previous_prompt(conn: &Connection, hit: &SearchPosition) -> rusqlite::Result<Option<Message>> {
    columns! { struct Kind { kind = "step.kind" } }
    let sql = format!(
        "SELECT {}, {} FROM events step JOIN events e ON e.session_id=step.session_id
         AND e.seq=CASE WHEN step.kind='prompt_taken' THEN json_extract(step.body,'$.prompt') ELSE step.seq END
         WHERE step.session_id=?1 AND step.subagent IS NULL AND step.seq<?2
         AND step.kind IN ('user_prompt','prompt_taken','turn_ended')
         AND NOT coalesce(json_extract(step.body,'$.only_compacted'),0)
         ORDER BY step.seq DESC",
        MessageColumns::LIST,
        Kind::LIST
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let mut rows = stmt.query(params![hit.chat.as_str(), seq_column(hit.seq)])?;
    while let Some(row) = rows.next()? {
        let kind = row.at::<String>(Kind::at(MessageColumns::COUNT).kind)?;
        if kind == "turn_ended" {
            break;
        }
        let Some(message) = Message::read(row)? else { continue };
        let prompt = SearchPosition { seq: message.seq, ..hit.clone() };
        if kind == "user_prompt" && (waiting(conn, &prompt)? || taken(conn, &prompt)?.is_some()) {
            continue;
        }
        if !dropped(conn, &prompt, &message)? {
            return Ok(Some(message));
        }
    }
    Ok(None)
}

/// The result is indexed on the turn end. Its text is drawn on an assistant row before it.
fn reply_location(conn: &Connection, needle: &Needle, hit: &SearchPosition) -> rusqlite::Result<Option<(Seq, Place)>> {
    columns! { struct Text { seq, place, body } }
    let sql = format!(
        "SELECT {} FROM events WHERE session_id=?1 AND subagent IS NULL
        AND kind IN ('assistant','turn_ended') AND seq < ?2 ORDER BY seq DESC",
        Text::LIST
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let mut rows = stmt.query(params![hit.chat.as_str(), seq_column(hit.seq)])?;
    let c = Text::at(0);
    while let Some(row) = rows.next()? {
        let body = json_from(c.body, row.borrowed_at(c.body)?.as_str().map_err(rusqlite::Error::from)?)?;
        let EventBody::Assistant { blocks, .. } = body else { break };
        if blocks
            .iter()
            .any(|block| matches!(block, ContentBlock::Text { text, .. } if needle.ranges(text).next().is_some()))
        {
            return Ok(Some((seq_of(row, c.seq)?, place_of(row, c.place)?)));
        }
    }
    Ok(None)
}
