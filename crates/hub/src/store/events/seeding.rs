use std::collections::HashMap;

use protocol::event::{AgentTask, EventBody, SessionEvent};
use protocol::model::{InteractionMode, Place, Seq, SessionId, SubagentId};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use super::super::approvals::note_approvals;
use super::super::claims::clear_claims;
use super::super::prompts::note_prompts;
use super::super::sent::note_sent;
use super::super::subagents::note_subagents;
use super::super::{OneValue, Store, StoreError, lock, place_column, seq_column, seq_of};
use super::recording::{clear_decision_draft, interaction_column, interaction_of, last_place};

impl Store {
    /// Appends deterministic events in a single transaction, preserving every real SQL invariant (`seq`, `place`,
    /// `last_seq`, prompts, approvals, subagents, background tasks) without per-event session row updates.
    pub(crate) fn seed_events(
        &self,
        session_id: &SessionId,
        events: &[(i64, EventBody)],
    ) -> Result<Vec<SessionEvent>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let last_seq = tx
            .query_row("SELECT last_seq FROM sessions WHERE id = ?", [session_id.as_str()], |row| seq_of(row, OneValue))
            .optional()?;
        let mut seq = last_seq.ok_or_else(|| StoreError::NotFound { kind: "session", id: session_id.to_string() })?;
        let interaction = interaction_of(&tx, session_id)?;
        let interaction_col = interaction_column(interaction);
        let mut places = HashMap::new();
        let mut recorded = Vec::with_capacity(events.len());
        let mut last_ts = None;
        let mut background_tasks: Option<Vec<AgentTask>> = None;
        for (ts_ms, body) in events {
            seq = seq.next();
            let place = next_place(&tx, &mut places, session_id, body.subagent())?;
            let event = insert_one(&tx, session_id, seq, *ts_ms, place, interaction, interaction_col.as_deref(), body)?;
            if let Some(tasks) = body.sets_background() {
                background_tasks = Some(tasks.to_vec());
            }
            last_ts = Some(*ts_ms);
            recorded.push(event);
        }
        finish_session(&tx, session_id, seq, last_ts, background_tasks.as_deref())?;
        tx.commit()?;
        Ok(recorded)
    }
}

fn finish_session(
    tx: &Connection,
    session_id: &SessionId,
    seq: Seq,
    last_ts: Option<i64>,
    background_tasks: Option<&[AgentTask]>,
) -> Result<(), StoreError> {
    if let Some(ts_ms) = last_ts {
        tx.execute(
            "UPDATE sessions SET last_seq = ?, updated_at_ms = ? WHERE id = ?",
            params![seq_column(seq), ts_ms, session_id.as_str()],
        )?;
    }
    if let Some(tasks) = background_tasks {
        tx.execute(
            "UPDATE sessions SET background_tasks = ? WHERE id = ?",
            params![serde_json::to_string(tasks)?, session_id.as_str()],
        )?;
    }
    Ok(())
}

#[expect(clippy::too_many_arguments, reason = "mirrors the columns written for one seeded event")]
fn insert_one(
    tx: &Connection,
    session_id: &SessionId,
    seq: Seq,
    ts_ms: i64,
    place: Place,
    interaction: InteractionMode,
    interaction_col: Option<&str>,
    body: &EventBody,
) -> Result<SessionEvent, StoreError> {
    let subagent = body.subagent();
    let encoded = serde_json::to_string(body)?;
    tx.prepare_cached(
        "INSERT INTO events (session_id, seq, ts_ms, kind, client_msg_id, run, subagent, place, interaction, body, raw)
         VALUES (?, ?, ?, ?, NULL, NULL, ?, ?, ?, ?, NULL)",
    )?
    .execute(params![
        session_id.as_str(),
        seq_column(seq),
        ts_ms,
        body.kind(),
        subagent.map(SubagentId::as_str),
        place_column(place),
        interaction_col,
        encoded,
    ])?;
    let _ = note_sent(tx, session_id, ts_ms, None, body, None)?;
    let _ = note_prompts(tx, session_id, (seq, ts_ms), body)?;
    let _ = note_approvals(tx, session_id, seq, body)?;
    let event = SessionEvent {
        timing: None,
        answered_by: None,
        session_id: session_id.clone(),
        seq,
        ts_ms,
        run: None,
        subagent: subagent.cloned(),
        place,
        interaction,
        body: body.clone(),
        raw: None,
    };
    let _ = note_subagents(tx, &event)?;
    let _ = super::super::questions::record(tx, &event)?;
    clear_decision_draft(tx, session_id, body)?;
    let _ = clear_claims(tx, session_id, None, body)?;
    Ok(event)
}

fn next_place(
    tx: &Connection,
    places: &mut HashMap<Option<SubagentId>, Place>,
    session_id: &SessionId,
    subagent: Option<&SubagentId>,
) -> Result<Place, StoreError> {
    let key = subagent.cloned();
    let current = match places.get(&key) {
        Some(&place) => place,
        None => last_place(tx, session_id, subagent)?,
    };
    let next = current.next();
    places.insert(key, next);
    Ok(next)
}
