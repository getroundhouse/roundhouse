use protocol::client::log::ReadLimit;
use protocol::event::{ChatEvent, EventBody, EventClock, EventTiming, ModelReroute};
use protocol::model::{ApprovalId, ChatId, ClientMessageId, InteractionMode, Place, RunId, Seq, SubagentId};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::super::approvals::note_approvals;
use super::super::sent::{Sent, note_sent};
use super::super::subagents::note_subagents;
use super::super::{
    Appended, ByColumn, Columns, OneValue, Store, StoreError, lock, place_column, place_of, seq_column, seq_of, text_of,
};
use super::earlier::At;
use super::rows::{EventColumns, event_in};

/// The agent's events, or those of the subagent `subagent`, from `from` on, and none recorded after `through`, if it's
/// set.
#[derive(Clone, Copy, Debug)]
pub struct Places<'a> {
    pub subagent: Option<&'a SubagentId>,
    pub from: Place,
    pub through: Option<Seq>,
}

/// Whoever decided it, since nobody can send it now.
pub(super) fn clear_decision_draft(conn: &Connection, chat_id: &ChatId, body: &EventBody) -> Result<(), StoreError> {
    let EventBody::ApprovalResolved { approval_id, .. } = body else { return Ok(()) };
    conn.execute(
        "UPDATE chats SET decision_draft = NULL WHERE id = ?1 AND json_extract(decision_draft, '$.approval_id') = ?2",
        params![chat_id.as_str(), approval_id.as_str()],
    )?;
    Ok(())
}

/// When nobody can answer it any more.
pub fn cancelled_approval(approval_id: ApprovalId) -> EventBody {
    EventBody::ApprovalResolved { approval_id, decision: None, by_setting: false }
}

#[derive(Clone, Copy)]
pub(super) struct Recording<'a> {
    pub(super) ts_ms: i64,
    pub(super) run: Option<RunId>,
    pub(super) body: &'a EventBody,
    pub(super) raw: Option<&'a str>,
    pub(super) client_msg_id: Option<&'a ClientMessageId>,
    pub(super) timing: Option<EventTiming>,
}

pub(super) const REROUTES: &str = "SELECT body FROM events WHERE session_id = ?1 AND kind = 'model_rerouted'
     AND seq > (SELECT reply_seq FROM chats WHERE id = ?1) AND run = ?2 ORDER BY seq";

/// Since the chat's newest reply, so read before the next takes its place.
pub(in crate::store) fn reroutes_on(
    tx: &Connection,
    chat_id: &ChatId,
    run: RunId,
) -> Result<Vec<ModelReroute>, StoreError> {
    let mut statement = tx.prepare_cached(REROUTES)?;
    let mut rows = statement.query(params![chat_id.as_str(), run.get().cast_signed()])?;
    let mut reroutes = Vec::new();
    while let Some(row) = rows.next()? {
        let encoded: String = row.at(OneValue)?;
        if let EventBody::ModelRerouted(route) = serde_json::from_str(&encoded)? {
            reroutes.push(route);
        }
    }
    Ok(reroutes)
}

fn next_seq(tx: &Connection, chat_id: &ChatId) -> Result<Seq, StoreError> {
    let last_seq = tx
        .query_row("SELECT last_seq FROM chats WHERE id = ?", [chat_id.as_str()], |row| seq_of(row, OneValue))
        .optional()?;
    let last_seq = last_seq.ok_or_else(|| StoreError::NotFound { kind: "chat", id: chat_id.to_string() })?;
    Ok(last_seq.next())
}

pub(super) fn insert_event(
    tx: &Transaction<'_>,
    chat_id: &ChatId,
    recording: Recording<'_>,
) -> Result<ChatEvent, StoreError> {
    let seq = next_seq(tx, chat_id)?;
    let subagent = recording.body.subagent();
    let place = last_place(tx, chat_id, subagent)?.next();
    let at = At { conn: tx, chat: chat_id, seq, place, ts_ms: recording.ts_ms };
    let mut recorded = recording.body.clone();
    at.describe(&mut recorded)?;
    if let EventBody::UserPrompt { prompt, .. } = &mut recorded {
        super::super::chats::capture(tx, chat_id, prompt)?;
    }
    let Recording { ts_ms, run, raw, client_msg_id, timing, .. } = recording;
    let body = &recorded;
    let encoded = super::output::Encoded::new(body)?;
    let timing = timing.unwrap_or_else(|| EventTiming::hub(ts_ms));
    tx.execute("UPDATE chats SET last_seq = ? WHERE id = ?", params![seq_column(seq), chat_id.as_str()])?;
    // Even a dropped prompt uses up Retry on the preceding failure.
    if matches!(body, EventBody::UserPrompt { .. } | EventBody::AgentChanged { .. } | EventBody::CompactionAsked { .. })
    {
        tx.execute("UPDATE chats SET retry_seq = NULL WHERE id = ? AND retry_seq IS NOT NULL", [chat_id.as_str()])?;
    }
    let interaction = interaction_of(tx, chat_id)?;
    tx.execute(
        "INSERT INTO events (session_id, seq, ts_ms, kind, client_msg_id, run, subagent, place, interaction, body, raw,
                                 occurred_at_ms, worker_clock, replayed, original_bytes)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            chat_id.as_str(),
            seq_column(seq),
            ts_ms,
            body.kind(),
            client_msg_id.map(ClientMessageId::as_str),
            run.map(|run| run.get().cast_signed()),
            subagent.map(SubagentId::as_str),
            place_column(place),
            interaction_column(interaction),
            encoded.body,
            raw,
            timing.occurred_at_ms,
            timing.clock == EventClock::Worker,
            timing.replayed,
            encoded.original_bytes,
        ],
    )?;
    encoded.write(tx, chat_id, seq)?;
    super::positions::index(tx, chat_id, seq, place, subagent, body)?;
    super::groups::note(tx, chat_id, seq)?;
    Ok(ChatEvent {
        answered_by: None,
        chat_id: chat_id.clone(),
        seq,
        ts_ms,
        timing: Some(timing),
        run,
        subagent: subagent.cloned(),
        place,
        interaction,
        body: recorded,
        raw: None,
    })
}

pub(super) fn append_in(
    tx: &Transaction<'_>,
    chat_id: &ChatId,
    recording: Recording<'_>,
) -> Result<Appended, StoreError> {
    let event = insert_event(tx, chat_id, recording)?;
    let (seq, ts_ms, run, body) = (event.seq, event.ts_ms, event.run, &event.body);
    let Sent { by_the_person, account } = note_sent(tx, chat_id, ts_ms, run, body)?;
    note_approvals(tx, chat_id, seq, body)?;
    let subagents = note_subagents(tx, &event)?;
    let question = super::super::questions::record(tx, &event)?;
    clear_decision_draft(tx, chat_id, &event.body)?;
    Ok(Appended { event, by_the_person, account, subagents, question })
}

impl Store {
    pub fn read_events(
        &self,
        chat_id: &ChatId,
        from_seq: Seq,
        limit: u32,
        max_bytes: u64,
        include_raw: bool,
    ) -> Result<Vec<ChatEvent>, StoreError> {
        Self::events_on(&lock(&self.reader), chat_id, from_seq, limit, max_bytes, include_raw)
    }

    /// Process tests check original CLI lines and recording order across subagents. A transcript window
    /// projects one document and omits raw output and some events, including prompt acceptance.
    #[cfg(any(test, feature = "testing"))]
    pub fn recorded_events(path: &std::path::Path, chat: &ChatId) -> Result<Vec<ChatEvent>, StoreError> {
        let reader = super::super::schema::Database::File(path.to_owned()).read_only()?;
        Self::events_on(&reader, chat, Seq::FIRST, u32::MAX, u64::MAX, true)
    }

    fn events_on(
        conn: &Connection,
        chat_id: &ChatId,
        from_seq: Seq,
        limit: u32,
        max_bytes: u64,
        include_raw: bool,
    ) -> Result<Vec<ChatEvent>, StoreError> {
        let raw_column = if include_raw { "raw" } else { "NULL" };
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {}, {raw_column} FROM events WHERE session_id = ? AND seq >= ? ORDER BY seq LIMIT ?",
            EventColumns::ROW
        ))?;
        let rows = statement.query(params![chat_id.as_str(), seq_column(from_seq), limit])?;
        let mut events = events_in(conn, chat_id, rows, limit, max_bytes)?;
        super::history::show_agents(conn, chat_id, &mut events)?;
        Ok(events)
    }

    /// Reads the events of one agent or subagent, with the place of the newest from the same agent or subagent,
    /// recorded after `through` or not. Always returns at least one event if any exist there, however large.
    pub fn read_places(
        &self,
        chat_id: &ChatId,
        places: Places<'_>,
        limit: u32,
        max_bytes: u64,
        include_raw: bool,
    ) -> Result<(Vec<ChatEvent>, Place), StoreError> {
        let Places { subagent, from, through } = places;
        let mut conn = lock(&self.reader);
        // One transaction, so the newest place is as of the events read, and an event the agent records between the
        // two can't put it past them when nothing else does.
        let tx = conn.transaction()?;
        let raw_column = if include_raw { "raw" } else { "NULL" };
        let mut events = {
            let mut statement = tx.prepare_cached(&format!(
                "SELECT {}, {raw_column} FROM events
                 WHERE session_id = ? AND subagent IS ? AND place >= ? AND seq <= ? ORDER BY place LIMIT ?",
                EventColumns::ROW
            ))?;
            let (from, through) = (place_column(from), through.map_or(i64::MAX, seq_column));
            let rows =
                statement.query(params![chat_id.as_str(), subagent.map(SubagentId::as_str), from, through, limit])?;
            events_in(&tx, chat_id, rows, limit, max_bytes)?
        };
        super::history::show_agents(&tx, chat_id, &mut events)?;
        super::goals::show_resolutions(&tx, chat_id, &mut events, through)?;
        super::super::questions::show_replies(&tx, chat_id, &mut events, through)?;
        let last = last_place(&tx, chat_id, subagent)?;
        tx.commit()?;
        Ok((events, last))
    }
}

/// The newest event's place, or 0 if there's none.
pub(super) fn last_place(
    conn: &Connection,
    chat_id: &ChatId,
    subagent: Option<&SubagentId>,
) -> rusqlite::Result<Place> {
    conn.query_row(
        "SELECT ifnull(max(place), 0) FROM events WHERE session_id = ? AND subagent IS ?",
        params![chat_id.as_str(), subagent.map(SubagentId::as_str)],
        |row| place_of(row, OneValue),
    )
}

/// The chat's events in `rows`, as far as a read of `limit` of them and `max_bytes` goes, as [`ReadLimit::cut`]
/// says.
fn events_in(
    conn: &Connection,
    chat_id: &ChatId,
    rows: rusqlite::Rows<'_>,
    limit: u32,
    max_bytes: u64,
) -> Result<Vec<ChatEvent>, StoreError> {
    ReadLimit { events: limit, bytes: max_bytes }.cut(rows.and_then(|row| event_in(conn, chat_id, row)))
}

pub(super) fn interaction_of(tx: &Connection, chat_id: &ChatId) -> Result<InteractionMode, StoreError> {
    let on: bool =
        tx.query_row("SELECT conversation IS NOT NULL FROM chats WHERE id = ?", [chat_id.as_str()], OneValue::read)?;
    Ok(if on { InteractionMode::Conversation } else { InteractionMode::Typing })
}

/// NULL for typing, as in every event from before it was recorded.
pub(super) fn interaction_column(mode: InteractionMode) -> Option<String> {
    (!mode.is_typing()).then(|| text_of(&mode))
}
