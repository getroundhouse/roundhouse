use std::time::Duration;

use serde_json::{Value, json};

use super::running::Shared;
use super::state::{ThreadId, TurnId};
use crate::AgentError;

/// Give turn notifications as long as RPC replies, since a busy machine slows both alike.
const END_WAIT: Duration = super::rpc::REPLY_WAIT;

pub(super) async fn interrupt(shared: &Shared, thread: &ThreadId, turn: &TurnId) -> Result<(), AgentError> {
    let mut started = shared.turn_started.subscribe();
    let mut done = shared.turn_done.subscribe();
    let target = |id: &Option<TurnId>| id.as_ref() == Some(turn);
    // Between the turn/start reply and turn/started, Codex can refuse an interrupt with the same
    // "no active turn" it sends after completion. Only after the start is it safe to wait for the end.
    let interrupt = async {
        tokio::select! {
            biased;
            ended = done.wait_for(target) => return ended.map(drop).map_err(|_| AgentError::Exited),
            ready = started.wait_for(target) => drop(ready.map_err(|_| AgentError::Exited)?),
        }
        let result = shared.rpc.ask("turn/interrupt", json!({"threadId":thread,"turnId":turn})).await;
        if let Err(error) = result
            && !super::rpc::no_active_turn(&error)
        {
            return Err(error);
        }
        done.wait_for(target).await.map(drop).map_err(|_| AgentError::Exited)
    };
    tokio::time::timeout(END_WAIT, interrupt).await.map_err(|_| AgentError::NoAnswer)?
}

pub(super) async fn send(shared: &Shared, input: Vec<Value>, separate_turn: bool) -> Result<(), AgentError> {
    let (thread, active) = {
        let state = shared.state.lock();
        // A steer makes Codex abandon the answer without completing its message.
        if state.turn.is_some() && (separate_turn || state.writing_final_answer()) {
            return Err(AgentError::AfterTheTurn);
        }
        (state.thread.clone().ok_or(AgentError::Exited)?, state.turn.clone())
    };
    if let Some(active) = active {
        let mut done = shared.turn_done.subscribe();
        match shared.rpc.ask("turn/steer", json!({"threadId":thread,"expectedTurnId":active,"input":input})).await {
            Ok(_) => return Ok(()),
            // Taking a prompt and ending a turn can cross on the wire, which Codex refuses as having no turn to steer.
            // The prompt then starts the next turn once this one's end is heard.
            Err(refusal) if super::rpc::no_active_turn(&refusal) => {
                match tokio::time::timeout(END_WAIT, done.wait_for(|id| id.as_ref() == Some(&active))).await {
                    Ok(Ok(_)) => {}
                    Ok(Err(_)) => return Err(AgentError::Exited),
                    Err(_) => return Err(refusal),
                }
            }
            Err(refusal) if super::rpc::refused(&refusal) => return Err(AgentError::AfterTheTurn),
            Err(error) => return Err(error),
        }
    }
    start(shared, input).await
}

async fn start(shared: &Shared, input: Vec<Value>) -> Result<(), AgentError> {
    let (thread, settings, last_ended) = {
        let mut state = shared.state.lock();
        if state.asking() {
            return Err(AgentError::Refused("Answer Codex's open request before sending another prompt".into()));
        }
        state.turn_mode = Some(state.settings.mode);
        state.usage.model = Some(state.settings.model.clone());
        (state.thread.clone().ok_or(AgentError::Exited)?, state.settings.clone(), state.last_ended.clone())
    };
    let mut params = settings_for(&thread, &settings);
    params["input"] = Value::Array(input);
    let response = shared.rpc.ask("turn/start", params).await?;
    let id: TurnId = serde_json::from_value(response["turn"]["id"].clone())?;
    let mut state = shared.state.lock();
    // By the time the caller takes the reply, the reader can have finished this turn and even the next one.
    if state.turn.is_none() && state.last_ended == last_ended {
        state.turn = Some(id);
    }
    Ok(())
}

/// The same settings must reach turns that Codex starts for a goal, without a turn/start from here.
pub(super) fn settings_for(thread: &super::state::ThreadId, settings: &crate::registry::Launch) -> Value {
    let plan = settings.mode.plan;
    let instructions = plan.then_some(
        "Present your finished plan inside <proposed_plan>...</proposed_plan>. \
         Do not carry out the plan until it is approved.",
    );
    json!({
        "threadId":thread,"model":settings.model.as_str(),
        "serviceTier":super::launch::service_tier(settings),"effort":settings.effort.as_str(),"summary":"auto",
        "approvalPolicy":if plan {"on-request"} else {"never"},
        "sandboxPolicy":if plan {json!({"type":"readOnly"})} else {json!({"type":"dangerFullAccess"})},
        "collaborationMode":{"mode":if plan {"plan"} else {"default"},
            "settings":{"model":settings.model.as_str(),"reasoning_effort":settings.effort.as_str(),
                "developer_instructions":instructions}}
    })
}
