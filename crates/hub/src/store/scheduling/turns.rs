//! When the chat's turns start and end, for its record and for the transcript.

use protocol::event::{EventBody, ModelReroute, TurnOutcome};
use protocol::model::{ChatId, RunId, Seq};
use protocol::worker::executions::TurnEnd;
use rusqlite::{Transaction, params};

use super::super::database::bump;
use super::super::events::reroutes_on;
use super::super::{Fact, OneValue, StoreError, seq_column, text_of};

pub(super) fn turn_started_at(tx: &Transaction<'_>, chat: &ChatId) -> Result<Option<i64>, StoreError> {
    let started = "SELECT turn_started_at_ms FROM chats WHERE id = ?";
    Ok(tx.query_row(started, [chat.as_str()], OneValue::read)?)
}

pub(super) fn turn_started(tx: &Transaction<'_>, chat: &ChatId, at_ms: i64) -> Result<(), StoreError> {
    tx.prepare_cached("UPDATE chats SET turn_started_at_ms = ?, retry_seq = NULL WHERE id = ?")?
        .execute(params![at_ms, chat.as_str()])?;
    Ok(())
}

/// Makes what `seq` ended the chat's newest reply.
pub(super) fn turn_replied(
    tx: &super::Commit<'_>,
    chat: &ChatId,
    seq: Seq,
    outcome: TurnOutcome,
    request_failed: bool,
) -> Result<(), StoreError> {
    let since = bump(tx, "rev")?;
    tx.prepare_cached(
        "UPDATE chats SET reply_seq = ?1, reply_outcome = ?2,
        unread_since = ?5, blocked_since = CASE WHEN ?6 THEN ?5 ELSE 0 END,
        retry_seq = CASE WHEN ?4 THEN (SELECT max(seq) FROM events WHERE session_id = ?3
            AND kind = 'request_failed' AND subagent IS NULL AND seq > chats.reply_seq) END
        WHERE id = ?3",
    )?
    .execute(params![
        seq_column(seq),
        text_of(&outcome),
        chat.as_str(),
        request_failed && outcome == TurnOutcome::Error,
        since,
        outcome == TurnOutcome::Error
    ])?;
    tx.changed(Fact::Reading);
    Ok(())
}

/// Only a result for the observed turn can use its start time and reroutes.
pub(super) fn turn_ended(
    tx: &Transaction<'_>,
    chat: &ChatId,
    run: RunId,
    end: &TurnEnd,
    observed: bool,
) -> Result<EventBody, StoreError> {
    let (started_at_ms, reroutes): (Option<i64>, Vec<ModelReroute>) =
        if observed { (turn_started_at(tx, chat)?, reroutes_on(tx, chat, run)?) } else { (None, Vec::new()) };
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
