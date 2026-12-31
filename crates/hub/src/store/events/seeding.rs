use std::collections::HashMap;

use protocol::event::{ChatEvent, EventBody};
#[cfg(test)]
use protocol::model::RunId;
use protocol::model::{ChatId, InteractionMode, Place, Seq, SubagentId};
#[cfg(test)]
use protocol::worker::executions::Said;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use super::super::approvals::note_approvals;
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
    pub(crate) fn append(&self, chat: &ChatId, run: Option<RunId>, body: &EventBody) -> Result<Appended, StoreError> {
        let mut schedule = Schedule::new(chat.clone());
        schedule.change(self, |tx, chat, now, _| match run {
            Some(run) => {
                let said = Said { body: body.clone(), timing: None, raw: Some(RAW.into()), files: Vec::new() };
                insert_said(tx, chat, now, run, body, &said)
            }
            None => insert_scheduled(tx, chat, now, None, body, None),
        })?;
        let mut committed = self.publishes(&mut schedule);
        Ok(committed.events.pop().expect("it was logged"))
    }

    /// Records a test chat's history in one transaction, assigning positions separately for each subagent.
    pub fn seed_events(&self, chat_id: &ChatId, events: &[(i64, EventBody)]) -> Result<Vec<ChatEvent>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let last_seq = tx
            .query_row("SELECT last_seq FROM chats WHERE id = ?", [chat_id.as_str()], |row| seq_of(row, OneValue))
            .optional()?;
        let mut seq = last_seq.ok_or_else(|| StoreError::NotFound { kind: "chat", id: chat_id.to_string() })?;
        let interaction = interaction_of(&tx, chat_id)?;
        let interaction_col = interaction_column(interaction);
        let mut places = HashMap::new();
        let mut recorded = Vec::with_capacity(events.len());
        for (ts_ms, body) in events {
            seq = seq.next();
            let event =
                insert_one(&tx, chat_id, seq, *ts_ms, &mut places, interaction, interaction_col.as_deref(), body)?;
            recorded.push(event);
        }
        if !events.is_empty() {
            tx.execute("UPDATE chats SET last_seq = ? WHERE id = ?", params![seq_column(seq), chat_id.as_str()])?;
        }
        tx.commit()?;
        Ok(recorded)
    }
}

#[expect(clippy::too_many_arguments, reason = "mirrors the columns written for one seeded event")]
fn insert_one(
    tx: &Transaction<'_>,
    chat_id: &ChatId,
    seq: Seq,
    ts_ms: i64,
    places: &mut HashMap<Option<SubagentId>, Place>,
    interaction: InteractionMode,
    interaction_col: Option<&str>,
    body: &EventBody,
) -> Result<ChatEvent, StoreError> {
    let subagent = body.subagent();
    let place = next_place(tx, places, chat_id, subagent)?;
    let mut recorded = body.clone();
    super::earlier::At { conn: tx, chat: chat_id, seq, place, ts_ms }.describe(&mut recorded)?;
    let body = &recorded;
    let encoded = super::output::Encoded::new(body)?;
    tx.prepare_cached(
        "INSERT INTO events (session_id, seq, ts_ms, kind, client_msg_id, run, subagent, place, interaction,
                            body, original_bytes)
         VALUES (?, ?, ?, ?, NULL, NULL, ?, ?, ?, ?, ?)",
    )?
    .execute(params![
        chat_id.as_str(),
        seq_column(seq),
        ts_ms,
        body.kind(),
        subagent.map(SubagentId::as_str),
        place_column(place),
        interaction_col,
        encoded.body,
        encoded.original_bytes,
    ])?;
    encoded.write(tx, chat_id, seq)?;
    super::positions::index(tx, chat_id, seq, place, subagent, body)?;
    super::groups::note(tx, chat_id, seq)?;
    let _ = note_sent(tx, chat_id, ts_ms, None, body)?;
    note_approvals(tx, chat_id, seq, body)?;
    let event = ChatEvent {
        timing: None,
        answered_by: None,
        chat_id: chat_id.clone(),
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
    clear_decision_draft(tx, chat_id, body)?;
    Ok(event)
}

fn next_place(
    tx: &Connection,
    places: &mut HashMap<Option<SubagentId>, Place>,
    chat_id: &ChatId,
    subagent: Option<&SubagentId>,
) -> Result<Place, StoreError> {
    let key = subagent.cloned();
    let current = match places.get(&key) {
        Some(&place) => place,
        None => last_place(tx, chat_id, subagent)?,
    };
    let next = current.next();
    places.insert(key, next);
    Ok(next)
}
