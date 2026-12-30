//! Giving Codex a prompt, and reading what came of it on the same ordered stream as everything else Codex says.

use std::sync::Arc;

use protocol::model::{AgentKind, ClientMessageId};
use protocol::prompt::ModelSelection;
use protocol::worker::executions::Intent;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::time::{Instant, timeout_at};

use super::running::Shared;
use super::state::{Conversation, ThreadId, TurnId};
use super::{control, goals, turn};
use crate::jsonrpc::REPLY_WAIT;
use crate::registry::Launch;
use crate::{AgentError, Handoff, HandoffOutcome, NotHandedOff, unattended};

/// Kept until Codex says what came of the prompt or its process has gone, however long that takes.
pub(super) struct InFlight {
    id: ClientMessageId,
    request: u64,
    /// The turn it steers. `None` where it starts one.
    steers: Option<TurnId>,
    /// What its turn runs with. The conversation's own settings change only once Codex has taken it.
    settings: Launch,
    /// Turns that ended since it was sent, so a late reply can't make one of them the active turn again.
    pub(super) ended: Vec<TurnId>,
    /// Dropped once there's an outcome, which is what its sender waits for. `None` from when that's unknown, which is
    /// said once.
    untold: Option<oneshot::Sender<()>>,
}

struct Request {
    id: u64,
    method: &'static str,
    params: Value,
    settled: oneshot::Receiver<()>,
}

/// Finishes within one [`REPLY_WAIT`] of sending the prompt, whether or not Codex takes it. A prompt that isn't all
/// sent by then goes on being sent, since Codex would read whatever came next as the rest of it, and exits if its input
/// is closed. So it's as uncertain as one Codex hasn't answered.
pub(super) async fn give(shared: &Arc<Shared>, handoff: &Handoff) -> Result<(), NotHandedOff> {
    let input = control::read_input(&handoff.prompt, handoff.context.as_deref()).await;
    let input = input.map_err(|_| NotHandedOff::Unreadable)?;
    let _ordered = shared.controls.lock().await;
    if shared.run.is_gone() {
        return Err(NotHandedOff::Gone);
    }
    let Request { id, method, params, settled } = match begin(shared, handoff, input) {
        Ok(request) => request,
        Err(outcome) => {
            shared.execution.lock().await.settled(shared, handoff.id.clone(), outcome).await;
            return Ok(());
        }
    };
    let by = Instant::now() + REPLY_WAIT;
    let sending = Arc::clone(shared);
    match unattended::within(by, async move { sending.rpc.write_request(id, method, params).await }).await {
        Ok(()) => {}
        // Its input was closed before this, so none of it was written.
        Err(AgentError::Exited) => {
            shared.state.lock().handoff = None;
            return Err(NotHandedOff::Gone);
        }
        // Some of it may have been written, and the rest may yet be.
        Err(error) => {
            unknown(shared, id, &error).await;
            return Ok(());
        }
    }
    if timeout_at(by, settled).await.is_err() {
        unknown(shared, id, &AgentError::NoAnswer).await;
    }
    Ok(())
}

/// Gives the outcome where Codex isn't to be asked. Decided under the lock the reader changes the conversation under,
/// so it's by the last thing Codex said before the request is written.
fn begin(shared: &Shared, handoff: &Handoff, input: Vec<Value>) -> Result<Request, HandoffOutcome> {
    let mut state = shared.state.lock();
    let settings = match handoff.prompt.selection.as_deref() {
        Some(selection) => asked_for(selection, &state.settings)?,
        None => state.settings.clone(),
    };
    // Codex takes other settings only with a turn's start.
    let differs = settings != state.settings;
    let joins = handoff.intent == Intent::Immediate && !differs;
    // Codex can start the goal's next turn first. It then adds the prompt to that turn, drops the prompt's settings,
    // and answers as if it had started one with them.
    let could_lose_them = differs && state.goal.as_ref().is_some_and(goals::is_active);
    if !state.takes_input() || state.handoff.is_some() || (state.turn.is_some() && !joins) || could_lose_them {
        return Err(HandoffOutcome::Blocked);
    }
    let thread = state.thread.clone().ok_or(HandoffOutcome::Blocked)?;
    let steers = state.turn.clone();
    let (method, mut params) = match &steers {
        Some(active) => ("turn/steer", json!({"threadId":thread,"expectedTurnId":active})),
        None => ("turn/start", starting(&mut state, &thread, &settings)),
    };
    params["input"] = Value::Array(input);
    // Comes back as the `clientId` of the message Codex records for it.
    params["clientUserMessageId"] = json!(handoff.id);
    let id = shared.rpc.next_id();
    let (settle, settled) = oneshot::channel();
    state.handoff = Some(InFlight {
        id: handoff.id.clone(),
        request: id,
        steers,
        settings,
        ended: Vec::new(),
        untold: Some(settle),
    });
    Ok(Request { id, method, params, settled })
}

/// What a turn has to run with for a prompt with `selection`. Refuses what this run could never be set to, rather than
/// give the prompt to an agent set to something else.
fn asked_for(selection: &ModelSelection, now: &Launch) -> Result<Launch, HandoffOutcome> {
    let ModelSelection { agent, model, effort, speed } = selection;
    let rejected = |error: AgentError| HandoffOutcome::Rejected { why: error.to_string() };
    if *agent != AgentKind::Codex {
        return Err(rejected(AgentError::Refused(
            "The prompt is for another agent, and Codex is still running".into(),
        )));
    }
    if speed.id().is_none() {
        return Err(rejected(AgentError::Refused(
            "Codex can't use the prompt's speed, which this build doesn't know".into(),
        )));
    }
    let effort = effort.known().ok_or_else(|| rejected(AgentError::UnknownEffort))?;
    Ok(Launch { model: model.clone(), effort, speed: speed.clone(), mode: now.mode })
}

/// Codex can start the turn before it answers, so the mode, which a prompt can't change, is noted first.
fn starting(state: &mut Conversation, thread: &ThreadId, settings: &Launch) -> Value {
    state.turn_mode = Some(settings.mode);
    turn::settings_for(thread, settings)
}

/// Says so if nothing has been said of the prompt. It stays in flight, since Codex can still answer.
async fn unknown(shared: &Shared, request: u64, why: &AgentError) {
    let mut reports = shared.execution.lock().await;
    let prompt = {
        let mut state = shared.state.lock();
        let handoff = state.handoff.as_mut().filter(|handoff| handoff.request == request);
        handoff.and_then(|handoff| handoff.untold.take().map(|_| handoff.id.clone()))
    };
    if let Some(prompt) = prompt {
        let why = protocol::client::error_chain(why);
        reports.settled(shared, prompt, HandoffOutcome::Unknown { why }).await;
    }
}

/// `true` when `reply` answers the prompt in flight.
pub(super) async fn answered(shared: &Shared, reply: &Value) -> bool {
    // Launch replies can arrive while the missing-thread notice still waits for room in the output.
    if shared.state.lock().handoff.is_none() {
        return false;
    }
    let Some((request, answer)) = shared.rpc.decode_reply(reply) else { return false };
    let mut reports = shared.execution.lock().await;
    let settled = {
        let mut state = shared.state.lock();
        let Some(mut handoff) = state.handoff.take_if(|handoff| handoff.request == request) else { return false };
        let outcome = match answer {
            Ok(result) => taken(&mut state, &handoff, &result),
            Err(_) => refused(&mut state, &handoff, &reply["error"]),
        };
        let prompt = handoff.id.clone();
        if matches!(outcome, HandoffOutcome::Unknown { .. }) {
            let untold = handoff.untold.take();
            state.handoff = Some(handoff);
            if untold.is_none() {
                return true;
            }
        }
        (prompt, outcome)
    };
    reports.settled(shared, settled.0, settled.1).await;
    true
}

fn taken(state: &mut Conversation, handoff: &InFlight, result: &Value) -> HandoffOutcome {
    if handoff.steers.is_none() {
        let Ok(turn) = serde_json::from_value::<TurnId>(result["turn"]["id"].clone()) else {
            return HandoffOutcome::Unknown { why: "Codex started a turn without naming it".into() };
        };
        if state.turn.is_none() && !handoff.ended.contains(&turn) {
            state.turn = Some(turn);
        }
    }
    confirmed(state, handoff);
    HandoffOutcome::Accepted
}

/// Codex can start a turn without a prompt, so only confirmation changes the conversation's settings.
/// If the prompt joined such a turn, that turn keeps its earlier settings. Codex gives the same reply either way.
fn confirmed(state: &mut Conversation, handoff: &InFlight) {
    let before = std::mem::replace(&mut state.settings, handoff.settings.clone());
    // Any other model is one Codex has said the turn runs on.
    if state.usage.model.as_ref() == Some(&before.model) {
        state.usage.model = Some(state.settings.model.clone());
    }
}

fn refused(state: &mut Conversation, handoff: &InFlight, error: &Value) -> HandoffOutcome {
    let why = error["message"].as_str().unwrap_or("Codex refused the prompt without saying why").to_owned();
    // JSON-RPC's internal error. Codex can have queued the prompt before it failed.
    if error["code"] == -32603 || !error["code"].is_i64() {
        return HandoffOutcome::Unknown { why };
    }
    if handoff.steers.is_none() && state.turn.is_none() {
        state.turn_mode = None;
    }
    if handoff.steers.is_some() && turn_took_no_steer(error, &why) {
        // Codex says nothing when such a turn starts taking steers again, so this lasts until its end is read.
        state.refuses_steers.clone_from(&handoff.steers);
        return HandoffOutcome::Blocked;
    }
    HandoffOutcome::Rejected { why }
}

/// Whether the refusal is of the turn rather than of the prompt. If Codex's words change, the prompt is rejected with
/// them, which the person can read and send again.
fn turn_took_no_steer(error: &Value, why: &str) -> bool {
    !error["data"]["codexErrorInfo"]["activeTurnNotSteerable"].is_null()
        || why.starts_with("no active turn")
        || why.starts_with("expected active turn id")
}

/// Codex recorded a message in the conversation. It can say so before it answers the request.
pub(super) async fn echoed(shared: &Shared, params: &Value) {
    let Some(client) = params["item"]["clientId"].as_str() else { return };
    let mut reports = shared.execution.lock().await;
    let taken = {
        let mut state = shared.state.lock();
        let taken = state.handoff.take_if(|handoff| handoff.id.as_str() == client);
        if let Some(handoff) = &taken {
            confirmed(&mut state, handoff);
        }
        taken
    };
    if let Some(handoff) = taken {
        reports.settled(shared, handoff.id, HandoffOutcome::Accepted).await;
    }
}
