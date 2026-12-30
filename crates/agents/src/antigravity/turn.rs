use std::sync::Arc;

use protocol::event::{EventBody, NoticeLevel, TokenUsage, TurnOutcome};
use tracing::Instrument as _;

use super::running::Shared;
use super::state::{Conversation, Ending, InFlightPrompt, PromptOrigin, Turn};
use super::{approvals, handoff, notifications};
use crate::acp::{self, PromptResponse, StopReason};
use crate::jsonrpc::RpcReply;

pub(super) enum Completion {
    Last(PromptOrigin),
    RefusedSteer(StopReason),
    Rejected,
    NoEnd,
}

impl Conversation {
    /// A superseded RPC replies just like the last one. Keep its outcome in case the steer is refused.
    pub(super) fn complete(&mut self, prompt: &InFlightPrompt, rejected: bool, success: bool) -> Completion {
        if rejected {
            self.unrecorded.retain(|id| *id != prompt.rpc_id);
            if self.prompts.is_empty() {
                if let Some(reason) = self.replaced {
                    return Completion::RefusedSteer(reason);
                }
                if self.turn == Turn::Prompted {
                    // Output before a refused prompt came from a wakeup. Only the transcript can end it.
                    self.turn = Turn::Wakeup;
                }
            }
            return Completion::Rejected;
        }
        if !self.prompts.is_empty() {
            return Completion::NoEnd;
        }
        // A successful reply can be the first evidence of a turn. An internal error alone proves no intake.
        if self.turn == Turn::Prompted || success || prompt.is_compact() {
            Completion::Last(prompt.origin)
        } else {
            Completion::NoEnd
        }
    }
}

pub(super) async fn prompt_finished(shared: &Arc<Shared>, rpc_id: u64, reply: RpcReply, raw: String) {
    handoff::look(shared, handoff::Output::Answered(rpc_id)).await;
    let offset = read_transcript_len(shared).await;
    match handoff::answered(shared, rpc_id, &reply, offset).await {
        Completion::Last(origin) => finish_last(shared, origin, reply, raw).await,
        Completion::RefusedSteer(stop_reason) => {
            finish_last_ok(shared, PromptResponse { stop_reason, tokens: None }, raw).await;
        }
        Completion::NoEnd => finish_earlier(shared, reply, raw).await,
        Completion::Rejected => schedule_pending_mode_swap(shared),
    }
}

/// The turn goes on, if there is one.
async fn finish_earlier(shared: &Arc<Shared>, reply: RpcReply, raw: String) {
    match reply {
        Ok(result) => {
            let PromptResponse { stop_reason, tokens } = acp::parse_prompt_response(&result);
            let mut state = shared.state.lock();
            state.add_tokens(tokens);
            state.replaced = Some(stop_reason);
        }
        Err(error) => {
            let notice = EventBody::Notice { level: NoticeLevel::Error, message: error.to_string(), subagent: None };
            shared.run.event(notice, Some(raw)).await;
        }
    }
}

async fn finish_last(shared: &Arc<Shared>, origin: PromptOrigin, reply: RpcReply, raw: String) {
    match (reply, origin) {
        (Err(error), PromptOrigin::Compact { asked, .. }) => {
            super::compact::finish_err(shared, asked, &error, raw).await;
        }
        (Ok(result), PromptOrigin::Compact { asked, started_at }) => {
            super::compact::finish_ok(shared, asked, started_at, &result, raw).await;
        }
        (Err(error), PromptOrigin::HandedOff | PromptOrigin::Ours) => finish_last_err(shared, &error, raw).await,
        (Ok(result), PromptOrigin::HandedOff | PromptOrigin::Ours) => {
            finish_last_ok(shared, acp::parse_prompt_response(&result), raw).await;
        }
    }
}

async fn read_transcript_len(shared: &Shared) -> Option<u64> {
    let path = shared.state.lock().transcript.as_ref().map(|cursor| cursor.path.clone())?;
    tokio::fs::metadata(path).await.ok().map(|meta| meta.len())
}

async fn finish_last_err(shared: &Arc<Shared>, error: &crate::AgentError, raw: String) {
    notifications::flush_streams(shared).await;
    shared.state.lock().cancelling = false;
    settle_turn(shared).await;
    record_end(shared, TurnOutcome::Error, Some(error.to_string()), None, Some(raw)).await;
}

async fn finish_last_ok(shared: &Arc<Shared>, parsed: PromptResponse, raw: String) {
    notifications::flush_streams(shared).await;
    let was_cancelling = {
        let mut state = shared.state.lock();
        let was = state.cancelling;
        state.cancelling = false;
        was
    };
    let cancelled = was_cancelling || parsed.stop_reason == StopReason::Cancelled;
    if !cancelled && parsed.stop_reason == StopReason::EndTurn && hold_plan_for_approval(shared, parsed.tokens).await {
        return;
    }
    settle_turn(shared).await;
    let outcome = if cancelled { TurnOutcome::Cancelled } else { parsed.stop_reason.outcome() };
    record_end(shared, outcome, None, parsed.tokens, Some(raw)).await;
}

/// Returns `true` where the wakeup was settled, for the watcher to go back to `Idle`.
pub(super) async fn settle_idle_wakeup(shared: &Arc<Shared>, outcome: TurnOutcome, watch_offset: u64) -> bool {
    let _ordered = shared.controls.lock().await;
    let active = {
        let mut state = shared.state.lock();
        if !state.prompts.is_empty() || state.ending != Ending::Not || !state.waiting.is_empty() {
            return false;
        }
        if let Some(cursor) = state.transcript.as_mut() {
            // Cancellation or a prompt reply may have consumed this result while the watcher waited on controls.
            if watch_offset <= cursor.wakeup_floor {
                return true;
            }
            cursor.advance(watch_offset);
        }
        let active = state.turn == Turn::Wakeup;
        if active {
            state.ending = Ending::Recording;
        }
        active
    };
    if !active {
        return true;
    }
    notifications::flush_streams(shared).await;
    if outcome == TurnOutcome::Success && hold_plan_for_approval(shared, None).await {
        return true;
    }
    settle_turn(shared).await;
    record_end(shared, outcome, None, None, None).await;
    true
}

async fn hold_plan_for_approval(shared: &Shared, tokens: Option<TokenUsage>) -> bool {
    let artifact = {
        let mut state = shared.state.lock();
        if !(state.hold_plans
            && state.process_mode.plan
            && state.waiting.is_empty()
            && !state.awaiting_background_work())
        {
            return false;
        }
        state.plan_artifact.take()
    };
    let Some(artifact) = artifact else { return false };
    let content = tokio::fs::read_to_string(&artifact.path).await.ok().or(artifact.written_content);
    let Some(plan) = content.as_deref().map(str::trim).filter(|text| !text.is_empty()) else { return false };
    {
        let mut state = shared.state.lock();
        state.reply = None;
        state.turn = Turn::Prompted;
        state.add_tokens(tokens);
    }
    approvals::ask_plan(shared, plan.to_owned(), artifact.path.to_string_lossy().into_owned()).await;
    true
}

pub(super) async fn record_end(
    shared: &Arc<Shared>,
    outcome: TurnOutcome,
    error: Option<String>,
    tokens: Option<TokenUsage>,
    raw: Option<String>,
) {
    record_compacted_end(shared, outcome, error, tokens, false, raw).await;
}

pub(super) async fn record_compacted_end(
    shared: &Arc<Shared>,
    outcome: TurnOutcome,
    error: Option<String>,
    tokens: Option<TokenUsage>,
    only_compacted: bool,
    raw: Option<String>,
) {
    let (reply, model, tokens) = {
        let mut state = shared.state.lock();
        state.add_tokens(tokens);
        (state.reply.take(), state.model.clone(), state.earlier_tokens.take())
    };
    let models = if outcome == TurnOutcome::Cancelled && reply.is_none() { Vec::new() } else { vec![model] };
    let result = EventBody::TurnEnded {
        outcome,
        result: reply.filter(|_| outcome != TurnOutcome::Cancelled),
        errors: error.into_iter().collect(),
        duration_ms: None,
        cost_usd: None,
        num_turns: None,
        started_at_ms: None,
        models,
        tokens,
        reroutes: Vec::new(),
        only_compacted,
        request_failed: false,
        reply: None,
    };
    super::execution::finish(shared, result, raw).await;
    super::usage::at_a_turns_end(shared);
    schedule_pending_mode_swap(shared);
}

fn schedule_pending_mode_swap(shared: &Arc<Shared>) {
    if !shared.state.lock().needs_mode_swap() {
        return;
    }
    let shared = shared.clone();
    let span = shared.run.span();
    tokio::spawn(
        async move {
            let _ordered = shared.controls.lock().await;
            let _ = super::swap::ensure_mode_process(&shared).await;
        }
        .instrument(span),
    );
}

pub(super) async fn settle_replaced_child(shared: &Shared) {
    notifications::flush_streams(shared).await;
    let (dropped, stopped) = shared.state.lock().take_replaced_child_tasks();
    for tool_use_id in dropped {
        shared.run.event(EventBody::ToolCallDropped { tool_use_id }, None).await;
    }
    if let Some(stopped) = stopped {
        shared.run.event(EventBody::AgentTasks { tasks: Vec::new(), stopped }, None).await;
    }
}

pub(super) async fn settle_all(shared: &Shared) {
    {
        let mut state = shared.state.lock();
        state.prompts.clear();
        state.handoff = None;
        for open in state.calls.values_mut() {
            open.outlives_turn = false;
        }
    }
    settle_turn(shared).await;
}

pub(super) async fn settle_turn(shared: &Shared) {
    let (requests, calls, surviving_tasks) = {
        let mut guard = shared.state.lock();
        let state = &mut *guard;
        let requests: Vec<_> = state.waiting.drain().map(|(id, _)| id).collect();
        let mut calls = Vec::new();
        state.calls.retain(|id, open| {
            if open.outlives_turn {
                true
            } else {
                calls.push(id.clone());
                false
            }
        });
        state.denied_calls.retain(|id| state.calls.contains_key(id));
        state.plan_artifact = None;
        let surviving_tasks = state.list_surviving_commands();
        (requests, calls, surviving_tasks)
    };
    for approval_id in requests {
        shared.run.event(EventBody::ApprovalResolved { approval_id, decision: None, by_setting: false }, None).await;
    }
    for tool_use_id in calls {
        shared.run.event(EventBody::ToolCallDropped { tool_use_id }, None).await;
    }
    if let Some(tasks) = surviving_tasks {
        shared.run.event(EventBody::AgentTasks { tasks, stopped: Vec::new() }, None).await;
    }
}
