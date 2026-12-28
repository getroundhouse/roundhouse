use std::collections::HashMap;

use protocol::event::{AgentTask, EventBody, SessionEvent};
#[cfg(test)]
use protocol::model::RunId;
use protocol::model::{InteractionMode, Place, Seq, SessionId, SubagentId};
#[cfg(test)]
use protocol::worker::sessions::Said;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use super::super::approvals::note_approvals;
use super::super::claims::clear_claims;
use super::super::sent::note_sent;
use super::super::subagents::note_subagents;
#[cfg(test)]
use super::super::{Appended, Schedule};
use super::super::{OneValue, Store, StoreError, lock, place_column, seq_column, seq_of};
use super::recording::{clear_decision_draft, interaction_column, interaction_of, last_place};
#[cfg(test)]
use super::{insert_said, insert_scheduled};

#[cfg(test)]
pub(super) const RAW: &str = "hidden private raw🌱";

impl Store {
    /// Logs `body` in one commit, as the chat's task would. What a `run` says has [`RAW`] beside it.
    #[cfg(test)]
    pub(crate) fn append(
        &self,
        chat: &SessionId,
        run: Option<RunId>,
        body: &EventBody,
    ) -> Result<Appended, StoreError> {
        let mut schedule = Schedule::new(chat.clone());
        schedule.change(self, |tx, chat, now, _| match run {
            Some(run) => {
                let said = Said { body: body.clone(), timing: None, raw: Some(RAW.into()), files: Vec::new() };
                insert_said(tx, chat, now, run, body, &said)
            }
            None => insert_scheduled(tx, chat, now, None, body, None),
        })?;
        Ok(schedule.take_committed().and_then(|mut committed| committed.events.pop()).expect("it was logged"))
    }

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
            .query_row("SELECT last_seq FROM chats WHERE id = ?", [session_id.as_str()], |row| seq_of(row, OneValue))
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
            let event =
                insert_one(&tx, session_id, seq, *ts_ms, &mut places, interaction, interaction_col.as_deref(), body)?;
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
            "UPDATE chats SET last_seq = ?, updated_at_ms = ? WHERE id = ?",
            params![seq_column(seq), ts_ms, session_id.as_str()],
        )?;
    }
    if let Some(tasks) = background_tasks {
        tx.execute(
            "UPDATE chats SET background_tasks = ? WHERE id = ?",
            params![serde_json::to_string(tasks)?, session_id.as_str()],
        )?;
    }
    Ok(())
}

#[expect(clippy::too_many_arguments, reason = "mirrors the columns written for one seeded event")]
fn insert_one(
    tx: &Transaction<'_>,
    session_id: &SessionId,
    seq: Seq,
    ts_ms: i64,
    places: &mut HashMap<Option<SubagentId>, Place>,
    interaction: InteractionMode,
    interaction_col: Option<&str>,
    body: &EventBody,
) -> Result<SessionEvent, StoreError> {
    let subagent = body.subagent();
    let place = next_place(tx, places, session_id, subagent)?;
    let mut recorded = body.clone();
    super::earlier::At { conn: tx, session: session_id, seq, place, ts_ms }.describe(&mut recorded)?;
    let body = &recorded;
    let encoded = super::output::Encoded::new(body)?;
    tx.prepare_cached(
        "INSERT INTO events (session_id, seq, ts_ms, kind, client_msg_id, run, subagent, place, interaction,
                            body, original_bytes)
         VALUES (?, ?, ?, ?, NULL, NULL, ?, ?, ?, ?, ?)",
    )?
    .execute(params![
        session_id.as_str(),
        seq_column(seq),
        ts_ms,
        body.kind(),
        subagent.map(SubagentId::as_str),
        place_column(place),
        interaction_col,
        encoded.body,
        encoded.original_bytes,
    ])?;
    encoded.write(tx, session_id, seq)?;
    super::positions::index(tx, session_id, seq, place, subagent, body)?;
    super::groups::note(tx, session_id, seq)?;
    let _ = note_sent(tx, session_id, ts_ms, None, body)?;
    note_approvals(tx, session_id, seq, body)?;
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
    clear_claims(tx, session_id, None, body)?;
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
