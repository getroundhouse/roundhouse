//! `agy` has no method for compacting, so a bare `/compact` is sent as a prompt. Text after it would start a second
//! model turn once compacted, so the adapter claims `Keeping::Ignored`.

use std::sync::Arc;
use std::time::Instant;

use protocol::event::{CompactedBy, CompactionOutcome, EventBody, TurnOutcome};
use protocol::model::Seq;
use serde_json::{Value, json};

use super::control::{between_endings, write_prompt};
use super::handoff::{InFlight, Sent};
use super::running::Shared;
use super::state::PromptOrigin;
use super::swap::ensure_mode_process;
use super::{notifications, turn};
use crate::AgentError;
use crate::acp::{self, StopReason};

pub(super) async fn request(shared: &Arc<Shared>, asked: Seq) -> Result<(), AgentError> {
    between_endings(shared, |state| {
        if state.in_turn() || state.handoff.is_some() || !state.waiting.is_empty() {
            return Err(AgentError::Refused("Antigravity compacts only between turns".into()));
        }
        Ok(())
    })
    .await?;
    ensure_mode_process(shared).await?;
    notifications::flush_streams(shared).await;
    let rpc = shared.rpc();
    let ((session_id, rpc_id), _) = between_endings(shared, |state| {
        if state.in_turn() || state.handoff.is_some() || !state.waiting.is_empty() {
            return Err(AgentError::Refused("Antigravity compacts only between turns".into()));
        }
        let session_id = state.session_id.clone().ok_or(AgentError::Exited)?;
        state.reply = None;
        state.cancelling = false;
        let rpc_id = rpc.next_id();
        state.send(rpc_id, PromptOrigin::Compact { asked, started_at: Instant::now() });
        state.handoff = Some(InFlight::new(rpc_id, Sent::Compaction(asked)));
        Ok((session_id, rpc_id))
    })
    .await?;
    super::execution::report(shared).await;
    write_prompt(shared, &rpc, rpc_id, &session_id, vec![json!({ "type": "text", "text": "/compact" })]).await;
    Ok(())
}

pub(super) async fn taken(shared: &Shared, asked: Seq) {
    super::execution::report(shared).await;
    shared.run.event(EventBody::PromptTaken { prompt: asked }, None).await;
    shared.run.event(EventBody::AgentCompacting { written_chars: None }, None).await;
}

pub(super) async fn finish_ok(shared: &Arc<Shared>, asked: Seq, started_at: Instant, result: &Value, raw: String) {
    let parsed = acp::parse_prompt_response(result);
    let (was_cancelling, reply) = {
        let mut state = shared.state.lock();
        let was = state.cancelling;
        state.cancelling = false;
        (was, state.reply.take())
    };
    let cancelled = was_cancelling || parsed.stop_reason == StopReason::Cancelled;
    if cancelled {
        turn::settle_turn(shared).await;
        turn::record_compacted_end(shared, TurnOutcome::Cancelled, None, parsed.tokens, false, Some(raw)).await;
        return;
    }
    let error_text = reply.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty());
    let outcome = if let Some(error) = error_text {
        CompactionOutcome::Failed { error: Some(error) }
    } else if parsed.stop_reason != StopReason::EndTurn {
        CompactionOutcome::Failed { error: None }
    } else {
        let took_ms = u64::try_from(started_at.elapsed().as_millis()).ok();
        CompactionOutcome::Compacted {
            by: CompactedBy::Asked,
            before_tokens: None,
            after_tokens: None,
            took_ms,
            summary: None,
        }
    };
    shared.run.event(EventBody::AgentCompacted { asked: Some(asked), keeping: None, outcome }, None).await;
    turn::settle_turn(shared).await;
    let turn_outcome = parsed.stop_reason.outcome();
    let only_compacted = turn_outcome == TurnOutcome::Success;
    turn::record_compacted_end(shared, turn_outcome, None, parsed.tokens, only_compacted, Some(raw)).await;
}

pub(super) async fn finish_err(shared: &Arc<Shared>, asked: Seq, error: &AgentError, raw: String) {
    {
        let mut state = shared.state.lock();
        state.cancelling = false;
        state.reply = None;
    }
    let outcome = CompactionOutcome::Failed { error: Some(error.to_string()) };
    shared.run.event(EventBody::AgentCompacted { asked: Some(asked), keeping: None, outcome }, None).await;
    turn::settle_turn(shared).await;
    turn::record_compacted_end(shared, TurnOutcome::Error, Some(error.to_string()), None, false, Some(raw)).await;
}
