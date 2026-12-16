use std::time::Duration;

use serde_json::{Value, json};

use super::running::Shared;
use super::state::TurnId;
use crate::AgentError;

/// Codex sends a turn's end as it finishes, so this only bounds a Codex that broke that. It's as long as any answer
/// from Codex is waited for, since a busy machine slows both alike.
pub(super) const END_WAIT: Duration = super::rpc::REPLY_WAIT;

pub(super) async fn send(shared: &Shared, input: Vec<Value>, separate_turn: bool) -> Result<(), AgentError> {
    let (thread, active) = {
        let state = shared.state.lock();
        (state.thread.clone().ok_or(AgentError::Exited)?, state.turn.clone())
    };
    if let Some(active) = active {
        if separate_turn {
            return Err(AgentError::AfterTheTurn);
        }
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
    let mut params = settings_for(shared, &thread, &settings);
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
pub(super) fn settings_for(
    shared: &Shared,
    thread: &super::state::ThreadId,
    settings: &crate::registry::Launch,
) -> Value {
    let plan = settings.mode.plan;
    let question_tool = if shared.questions.enabled() { "Roundhouse's ask_question" } else { "request_user_input" };
    let instructions = plan.then(|| {
        format!(
            "Present your finished plan inside <proposed_plan>...</proposed_plan>. \
        Ask any blocking questions with {question_tool}. Do not carry out the plan until it is approved."
        )
    });
    json!({
        "threadId":thread,"model":settings.model.as_str(),"effort":settings.effort.as_str(),"summary":"auto",
        "approvalPolicy":if plan {"on-request"} else {"never"},
        "sandboxPolicy":if plan {json!({"type":"readOnly"})} else {json!({"type":"dangerFullAccess"})},
        "collaborationMode":{"mode":if plan {"plan"} else {"default"},
            "settings":{"model":settings.model.as_str(),"reasoning_effort":settings.effort.as_str(),
                "developer_instructions":instructions}}
    })
}
