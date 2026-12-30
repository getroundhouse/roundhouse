use std::sync::Arc;

use protocol::event::{AgentRunState, EventBody, NoticeLevel, TurnOutcome};
use serde_json::Value;
use tokio::sync::mpsc;

use super::notices::TurnError;
use super::plans::Plan;
use super::running::Shared;
use super::state::{Ended, ThreadId, TurnId};
use super::{approvals, control, items, notices, streaming, subagents, tasks, tool_servers, turn_reports, usage};
use crate::AgentError;

pub(super) async fn read(shared: Arc<Shared>, mut input: mpsc::Receiver<(Value, String)>) {
    while let Some((value, raw)) = input.recv().await {
        if value.get("method").is_none() {
            // Read a goal in wire order. A newer update can arrive before the caller wakes up.
            if let Some(goal) = value.pointer("/result/goal") {
                super::goals::answer(&shared, goal).await;
            }
            if !super::handoff::answered(&shared, &value).await {
                shared.rpc.answered(&value);
            }
            continue;
        }
        // Kept with the notice, so the line can be read again once a newer Codex's shape is known.
        let line = raw.clone();
        if let Err(error) = notification(&shared, &value, raw).await {
            shared
                .run
                .event(
                    EventBody::Notice {
                        level: NoticeLevel::Error,
                        message: format!("Could not read Codex's message: {error}"),
                        subagent: subagents::scope(&shared, &value["params"]).and_then(|scope| scope.parent),
                    },
                    Some(line),
                )
                .await;
        }
    }
}

async fn notification(shared: &Arc<Shared>, value: &Value, raw: String) -> Result<(), AgentError> {
    let method = value["method"].as_str().unwrap_or_default();
    let params = &value["params"];
    // app-server also emits its older event protocol. The v2 item stream is authoritative.
    if method.starts_with("codex/event/") {
        return Ok(());
    }
    if method == "turn/started" {
        subagents::turn_started(shared, params).await?;
    }
    let scope = subagents::scope(shared, params);
    // Before any line is kept, whichever thread it's of, since what Codex says of one that failed can hold secrets.
    if method == tool_servers::STARTUP_MOVED {
        if let Some(scope) = &scope {
            tool_servers::moved(shared, params, scope).await;
        }
        return Ok(());
    }
    let Some(scope) = scope else {
        // With no call that started its thread, it can't be normalized without taking a prompt or settling the turn.
        shared
            .run
            .event(
                EventBody::AgentOther {
                    kind: format!("unassociated Codex thread: {method}"),
                    // Named by its thread, as a subagent is, so it's kept apart from the agent's own events.
                    subagent: params["threadId"].as_str().map(|thread| ThreadId(thread.into()).subagent()),
                },
                Some(raw),
            )
            .await;
        if value.get("id").is_some() {
            approvals::unsupported(shared, &value["id"], method).await?;
        }
        return Ok(());
    };
    if value.get("id").is_some() {
        return approvals::requested(shared, method, &value["id"], params, &scope, raw).await;
    }
    dispatch(shared, method, params, &scope, raw).await
}

/// Codex is asked not to send these as it initializes.
pub(super) const UNUSED: [&str; 11] = [
    // Idle can precede turn/completed. Only the normalized outcome makes Roundhouse idle.
    "thread/status/changed",
    "thread/started",
    // What the finished item says whole, in chunks that can number thousands between a call and its result.
    "item/reasoning/textDelta",
    "item/commandExecution/outputDelta",
    "item/reasoning/summaryPartAdded",
    // The turn's diff, which its file changes and the worktree hold.
    "turn/diff/updated",
    // State Codex keeps for its own interfaces.
    "thread/readState/changed",
    "remoteControl/status/changed",
    "turn/moderationMetadata",
    // Echoes the settings the adapter supplies for the thread and its turns.
    "thread/settings/updated",
    // A compaction, as its `contextCompaction` item says too, which Codex's schema calls the one to read.
    "thread/compacted",
];

async fn dispatch(
    shared: &Arc<Shared>,
    method: &str,
    params: &Value,
    scope: &subagents::Scope,
    raw: String,
) -> Result<(), AgentError> {
    match method {
        "thread/goal/updated" | "thread/goal/cleared" => {
            if scope.parent.is_none() {
                super::goals::changed(shared, method, params).await?;
            }
        }
        "turn/started" => {
            if scope.parent.is_some() {
                return Ok(());
            }
            started(shared, params, raw).await?;
        }
        "turn/completed" => {
            if let Some(call) = &scope.parent {
                subagents::complete(shared, call, &params["turn"], raw).await;
            } else {
                complete(shared, &params["turn"], raw).await?;
            }
        }
        "item/started" | "item/completed" => {
            if scope.parent.is_none() && (method == "item/started" || params["item"]["type"] == "agentMessage") {
                shared.state.lock().retries = 0;
            }
            items::Reader { shared, scope }.item(params, method == "item/completed", raw).await?;
            if scope.parent.is_none() {
                super::execution::report(shared).await;
            }
        }
        "item/agentMessage/delta" | "item/plan/delta" | "item/reasoning/summaryTextDelta" => {
            delta(shared, method, params, scope).await;
        }
        "serverRequest/resolved" => approvals::resolved(shared, &params["requestId"]).await,
        "thread/tokenUsage/updated" => usage::tokens(shared, params, scope, raw).await,
        "model/rerouted" if scope.parent.is_none() => usage::rerouted(shared, params).await?,
        "account/rateLimits/updated" => usage::limits(shared, params, scope, raw).await,
        "warning" => notices::warning(shared, params, scope, raw).await,
        "error" => {
            notices::error(shared, params, scope, raw).await;
            super::execution::report(shared).await;
        }
        "turn/plan/updated" => turn_reports::plan(shared, params, scope).await?,
        // From a Codex that sends them though it was asked not to.
        method if UNUSED.contains(&method) => {}
        // Codex waiting on a running command with nothing to write to it, which the finished command says whole.
        "item/commandExecution/terminalInteraction" if params["stdin"] == "" => {}
        _ => {
            shared
                .run
                .event(EventBody::AgentOther { kind: method.into(), subagent: scope.parent.clone() }, Some(raw))
                .await;
        }
    }
    Ok(())
}

async fn started(shared: &Shared, params: &Value, raw: String) -> Result<(), AgentError> {
    let id: TurnId = serde_json::from_value(params["turn"]["id"].clone())?;
    let (compacting, for_goal) = {
        let mut state = shared.state.lock();
        if state.last_ended.as_ref() == Some(&id) || shared.turn_started.borrow().as_ref() == Some(&id) {
            return Ok(());
        }
        let for_goal = state.goal.as_ref().is_some_and(|g| g.status == protocol::capability::turns::GoalStatus::Active)
            && state.compaction.is_none()
            && state.turn_mode.is_none();
        if for_goal {
            state.turn_mode = Some(state.settings.mode);
            state.usage.model = Some(state.settings.model.clone());
        }
        (state.started(id.clone()), for_goal)
    };
    super::execution::report(shared).await;
    shared.turn_started.send_replace(Some(id));
    if for_goal {
        shared.run.event(EventBody::OwnTurn(protocol::capability::turns::OwnTurn::Goal), None).await;
    }
    shared.run.event(EventBody::AgentState { state: AgentRunState::Running }, Some(raw)).await;
    tool_servers::turn_started(shared).await;
    if let Some(prompt) = compacting {
        shared.run.event(EventBody::PromptTaken { prompt }, None).await;
    }
    Ok(())
}

async fn delta(shared: &Shared, method: &str, params: &Value, scope: &subagents::Scope) {
    let Some(id) = params["itemId"].as_str() else { return };
    let Some(text) = params["delta"].as_str() else { return };
    let kind = if method.starts_with("item/reasoning/") { streaming::Kind::Thinking } else { streaming::Kind::Text };
    streaming::write(shared, scope, id.into(), kind, Some(text)).await;
}

async fn complete(shared: &Shared, turn: &Value, raw: String) -> Result<(), AgentError> {
    let id: TurnId = serde_json::from_value(turn["id"].clone())?;
    let outcome = match turn["status"].as_str() {
        Some("completed") => TurnOutcome::Success,
        Some("interrupted") => TurnOutcome::Cancelled,
        _ => TurnOutcome::Error,
    };
    // Block steering before saving a plan. Its approval keeps the logical turn open.
    let submitted = {
        let mut state = shared.state.lock();
        match &state.turn {
            Some(current) if current != &id => return Ok(()),
            None if state.finishing || state.last_ended.as_ref() == Some(&id) => return Ok(()),
            // A completion can be the first evidence of a turn.
            Some(_) | None => {}
        }
        state.finishing = true;
        state.take_plan().filter(|_| outcome == TurnOutcome::Success && !state.cancelling)
    };
    let saved = match submitted {
        Some(text) => {
            super::execution::report(shared).await;
            Plan::save(shared, text).await.map(Some)
        }
        None => Ok(None),
    };
    let (left_running, error) = {
        let mut state = shared.state.lock();
        let error = TurnError::take(state.work(None), turn);
        state.turn = None;
        state.last_ended = Some(id.clone());
        if let Some(handoff) = &mut state.handoff {
            handoff.ended.push(id.clone());
        }
        if state.cancelling {
            // The cancel waiting for this turn records how it ended, since the turn can have finished before Codex
            // read the interrupt.
            state.held_end = Some(Ended { outcome, error, raw });
            drop(state);
            shared.turn_done.send_replace(Some(id));
            return Ok(());
        }
        (state.work(None).leave_running(), error)
    };
    // Publish before the turn ends so the hub goes straight to background work, even for a turn ending in a plan.
    if left_running {
        tasks::publish(shared).await;
    }
    let (outcome, error) = match saved {
        Ok(Some(plan)) => {
            approvals::plan(shared, plan).await;
            shared.turn_done.send_replace(Some(id));
            return Ok(());
        }
        Err(e) => (TurnOutcome::Error, Some(TurnError::Other(format!("Could not save the Codex plan: {e}")))),
        Ok(None) => (outcome, error),
    };
    control::settle(shared, None).await;
    if outcome == TurnOutcome::Success {
        super::goals::finished(shared, &id).await;
    }
    record_end(shared, outcome, error, Some(raw)).await;
    shared.turn_done.send_replace(Some(id));
    Ok(())
}

/// A cancelled turn has no reply, since what it last said was cut off.
pub(super) async fn record_end(shared: &Shared, outcome: TurnOutcome, error: Option<TurnError>, raw: Option<String>) {
    let (reply, met, compacted, (models, tokens)) = {
        let mut state = shared.state.lock();
        (
            state.reply.take(),
            state.pending_completion.take(),
            state.compaction.take_if(|asked| asked.turn.is_some()),
            state.usage.finish(),
        )
    };
    if let Some(met) = met {
        shared.run.event(EventBody::GoalMet(met), None).await;
    }
    // Codex compacts in a new turn, whose end is drawn as the compaction's. One that went wrong is drawn, to say
    // what went wrong.
    let only_compacted = outcome == TurnOutcome::Success && compacted.is_some_and(|asked| asked.answered);
    let (errors, request_failed) = match error {
        Some(error @ TurnError::Request(_)) => {
            shared.run.event(error.event(None), None).await;
            (Vec::new(), true)
        }
        Some(TurnError::Other(message)) => (vec![message], false),
        None => (Vec::new(), false),
    };
    let end = EventBody::TurnEnded {
        outcome,
        result: reply.filter(|_| outcome != TurnOutcome::Cancelled),
        errors,
        duration_ms: None,
        cost_usd: None,
        num_turns: None,
        started_at_ms: None,
        models,
        tokens,
        reroutes: Vec::new(),
        only_compacted,
        request_failed,
        reply: None,
    };
    super::execution::finish(shared, end, raw).await;
    control::report_state(shared).await;
}
