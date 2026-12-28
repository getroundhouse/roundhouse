//! When the chat's turns start and end, for its record and for the transcript.

use protocol::event::{EventBody, ModelReroute, TurnOutcome};
use protocol::model::{RunCapabilities, RunId, Seq, SessionId};
use protocol::worker::sessions::{Execution, TurnEnd};
use rusqlite::{Transaction, params};

use super::super::claims::set_claims;
use super::super::events::reroutes_on;
use super::super::{OneValue, StoreError, seq_column, text_of};
use crate::scheduling::Ended;

/// Before the hub has recorded `now`. `ended` is what it recorded of `before` since.
pub(super) fn starts_a_turn(before: Option<&Execution>, ended: Option<Ended>, now: &Execution) -> bool {
    let Some(before) = before else { return now.in_turn() };
    let another = ended.is_some() && now.foreground != before.foreground;
    now.in_turn() && (another || !before.in_turn())
}

pub(super) fn turn_started_at(tx: &Transaction<'_>, chat: &SessionId) -> Result<Option<i64>, StoreError> {
    let started = "SELECT turn_started_at_ms FROM chats WHERE id = ?";
    Ok(tx.query_row(started, [chat.as_str()], OneValue::read)?)
}

pub(super) fn turn_started(tx: &Transaction<'_>, chat: &SessionId, at_ms: i64) -> Result<(), StoreError> {
    tx.prepare_cached("UPDATE chats SET turn_started_at_ms = ?, retry_seq = NULL WHERE id = ?")?
        .execute(params![at_ms, chat.as_str()])?;
    Ok(())
}

/// Makes what `seq` ended the chat's newest reply.
pub(super) fn turn_replied(
    tx: &Transaction<'_>,
    chat: &SessionId,
    seq: Seq,
    outcome: TurnOutcome,
    request_failed: bool,
) -> Result<(), StoreError> {
    tx.prepare_cached(
        "UPDATE chats SET reply_seq = ?1, reply_outcome = ?2,
        retry_seq = CASE WHEN ?4 THEN (SELECT max(seq) FROM events WHERE session_id = ?3
            AND kind = 'request_failed' AND subagent IS NULL AND seq > chats.reply_seq) END
        WHERE id = ?3",
    )?
    .execute(params![
        seq_column(seq),
        text_of(&outcome),
        chat.as_str(),
        request_failed && outcome == TurnOutcome::Error
    ])?;
    Ok(())
}

pub(super) fn running_claims(tx: &Transaction<'_>, chat: &SessionId, now: &Execution) -> Result<(), StoreError> {
    if let Some(run) = &now.run
        && let Some(claims) = &run.capabilities
    {
        set_claims(tx, chat, &RunCapabilities::new(run.id, claims.clone()))?;
    }
    Ok(())
}

/// The agent knows neither when the hub saw the turn start nor what the log says it was moved to meanwhile. Only the
/// `current` run's turns are the chat's.
pub(super) fn turn_ended(
    tx: &Transaction<'_>,
    chat: &SessionId,
    run: RunId,
    end: &TurnEnd,
    current: bool,
) -> Result<EventBody, StoreError> {
    let (started_at_ms, reroutes): (Option<i64>, Vec<ModelReroute>) =
        if current { (turn_started_at(tx, chat)?, reroutes_on(tx, chat, run)?) } else { (None, Vec::new()) };
    let TurnEnd {
        outcome,
        errors,
        result,
        duration_ms,
        cost_usd,
        num_turns,
        models,
        tokens,
        only_compacted,
        request_failed,
    } = end.clone();
    Ok(EventBody::TurnEnded {
        reply: None,
        outcome,
        errors,
        result,
        duration_ms,
        cost_usd,
        num_turns,
        started_at_ms,
        reroutes,
        models,
        tokens,
        only_compacted,
        request_failed,
    })
}
