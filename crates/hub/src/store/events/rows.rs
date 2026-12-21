use protocol::event::{EventClock, EventTiming, SessionEvent};
use protocol::model::{InteractionMode, RunId, SessionId, SubagentId};

use crate::store::{ByColumn, StoreError, columns, maybe_text_at, place_of, seq_of};

columns! {
    /// An event's columns, then its raw line, which a query reads as `raw` or leaves out as `NULL`, after
    /// [`crate::store::Columns::ROW`].
    pub(super) struct EventColumns {
        seq, ts_ms, run, subagent, place, interaction, body, occurred_at_ms, worker_clock, replayed, original_bytes,
    } then {
        raw,
    }
}

/// The event, and how many bytes its body and raw line take.
pub(super) fn event_in(
    conn: &rusqlite::Connection,
    session_id: &SessionId,
    row: &rusqlite::Row<'_>,
) -> Result<(SessionEvent, u64), StoreError> {
    let c = EventColumns::at(0);
    let body: String = row.at(c.body)?;
    let raw: Option<String> = row.at(c.raw)?;
    let original: Option<usize> = row.at(c.original_bytes)?;
    let seq = seq_of(row, c.seq)?;
    let size = (original.unwrap_or(body.len()) + raw.as_ref().map_or(0, String::len)) as u64;
    let timing = if let Some(occurred_at_ms) = row.at(c.occurred_at_ms)? {
        let clock = if row.at(c.worker_clock)? { EventClock::Worker } else { EventClock::Hub };
        Some(EventTiming { occurred_at_ms, clock, replayed: row.at(c.replayed)? })
    } else {
        None
    };
    let event = SessionEvent {
        timing,
        answered_by: None,
        session_id: session_id.clone(),
        seq,
        ts_ms: row.at(c.ts_ms)?,
        run: row.at::<Option<i64>>(c.run)?.map(|run| RunId::new(run.cast_unsigned())),
        subagent: row.at::<Option<String>>(c.subagent)?.map(SubagentId::from),
        place: place_of(row, c.place)?,
        interaction: maybe_text_at(row, c.interaction)?.unwrap_or(InteractionMode::Typing),
        body: super::output::decode(conn, session_id, seq, c.body, &body, original.is_some())?,
        raw,
    };
    Ok((event, size))
}
