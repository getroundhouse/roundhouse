//! Giving the CLI a prompt, and reading what came of it on the same ordered stream as everything else it says.

use std::sync::Arc;

use protocol::capability::settings::Settings;
use protocol::client::error_chain;
use protocol::model::{AgentKind, ClientMessageId};
use protocol::prompt::ModelSelection;
use serde_json::json;
use tokio::sync::oneshot;
use tokio::time::{Instant, timeout_at};

use super::super::covering::Covering;
use super::super::prompt::user_message;
use super::super::running::{change, send};
use super::super::{Shared, execution};
use crate::claude::normalize::PromptProgress;
use crate::jsonrpc::REPLY_WAIT;
use crate::registry::Launch;
use crate::{AgentError, Handoff, HandoffOutcome, NotHandedOff, unattended};

/// Kept until the CLI says what came of the prompt or its process has gone, however long that takes.
pub(in super::super) struct InFlight {
    id: ClientMessageId,
    /// The one it was sent with, new for each attempt, so what the CLI says of an earlier one isn't taken for this.
    uuid: String,
    /// Dropped once the CLI has said it read the prompt, which is what its sender waits for. `None` from when that's
    /// unknown, which is said once.
    unread: Option<oneshot::Sender<()>>,
}

enum Next {
    /// The CLI isn't to be given the prompt.
    Settled(HandoffOutcome),
    /// Its settings go first.
    Set(Settings),
    Send {
        uuid: String,
        read: oneshot::Receiver<()>,
    },
}

/// Returns once the CLI has read the prompt, which it can be long before it takes it into a turn, or within one
/// [`REPLY_WAIT`] of sending it. A prompt that isn't all sent by then goes on being sent, since the CLI would read
/// whatever came next as the rest of it.
pub(in super::super) async fn give(shared: &Arc<Shared>, handoff: &Handoff) -> Result<(), NotHandedOff> {
    let (prompt, context) = (handoff.prompt.clone(), handoff.context.clone());
    let reading = tokio::task::spawn_blocking(move || user_message(&prompt, context.as_deref()));
    let mut message = reading.await.map_err(|_| NotHandedOff::Unreadable)?;
    let _ordered = shared.controls.lock().await;
    let (uuid, read) = loop {
        if shared.run.is_gone() {
            return Err(NotHandedOff::Gone);
        }
        match next(shared, handoff) {
            Next::Settled(outcome) => {
                execution::settled(shared, handoff.id.clone(), outcome).await;
                return Ok(());
            }
            Next::Set(settings) => match change(shared, &settings).await {
                Ok(()) => {}
                // None of the prompt was written, so another process can have it once this one has exited.
                Err(AgentError::Exited | AgentError::Write(_)) => {
                    shared.run.terminate();
                    return Err(NotHandedOff::Gone);
                }
                Err(error) => {
                    let outcome = HandoffOutcome::Rejected { why: error_chain(&error) };
                    execution::settled(shared, handoff.id.clone(), outcome).await;
                    return Ok(());
                }
            },
            Next::Send { uuid, read } => break (uuid, read),
        }
    };
    message["uuid"] = json!(uuid);
    Covering::sent(shared, &handoff.id, &handoff.prompt.text, handoff.prompt.spoken);
    let by = Instant::now() + REPLY_WAIT;
    let sending = Arc::clone(shared);
    match unattended::within(by, async move { send(&sending, message).await }).await {
        Ok(()) => {}
        // Its input was closed before this, so none of it was written.
        Err(AgentError::Exited) => {
            shared.state.lock().handoff = None;
            return Err(NotHandedOff::Gone);
        }
        // Some of it may have been written, and the rest may yet be.
        Err(error) => {
            unknown(shared, &uuid, &error).await;
            return Ok(());
        }
    }
    if timeout_at(by, read).await.is_err() {
        unknown(shared, &uuid, &AgentError::NoAnswer).await;
    }
    Ok(())
}

/// Decided under the lock the reader changes the conversation under, so it's by the last thing the CLI said before the
/// prompt is written.
fn next(shared: &Shared, handoff: &Handoff) -> Next {
    let mut state = shared.state.lock();
    let wanted = match handoff.prompt.selection.as_deref() {
        Some(selection) => match asked_for(selection, &state.settings.agreed) {
            Ok(wanted) => wanted,
            Err(outcome) => return Next::Settled(outcome),
        },
        None => state.settings.agreed.clone(),
    };
    let model = state.settings.needs_model(&wanted.model).then_some(wanted.model);
    let effort = state.settings.needs_effort(&wanted.effort).then_some(wanted.effort);
    // A turn keeps its model, and takes another effort at its next request.
    let joins = !handoff.prompt.separate_turn && model.is_none();
    if !state.takes_input() || state.handoff.is_some() || (state.turn().is_some() && !joins) {
        return Next::Settled(HandoffOutcome::Blocked);
    }
    if model.is_some() || effort.is_some() {
        return Next::Set(Settings { model, effort, ..Settings::default() });
    }
    let uuid = uuid::Uuid::new_v4().to_string();
    let (unread, read) = oneshot::channel();
    state.handoff = Some(InFlight { id: handoff.id.clone(), uuid: uuid.clone(), unread: Some(unread) });
    Next::Send { uuid, read }
}

/// What a turn has to run with for a prompt with `selection`. Refuses what this run could never be set to, rather than
/// give the prompt to an agent set to something else.
fn asked_for(selection: &ModelSelection, now: &Launch) -> Result<Launch, HandoffOutcome> {
    let ModelSelection { agent, model, effort, speed } = selection;
    let rejected = |why: String| HandoffOutcome::Rejected { why };
    if *agent != AgentKind::Claude {
        return Err(rejected("The prompt is for another agent, and Claude is still running".into()));
    }
    if *speed != now.speed {
        return Err(rejected("Claude can't use the prompt's speed".into()));
    }
    crate::claude::effort::level(effort).map_err(|error| rejected(error.to_string()))?;
    Ok(Launch { model: model.clone(), effort: effort.clone(), speed: speed.clone(), mode: now.mode })
}

/// Says so if nothing has been said of the prompt. It stays in flight, since the CLI can still take it.
async fn unknown(shared: &Shared, uuid: &str, why: &AgentError) {
    let prompt = {
        let mut state = shared.state.lock();
        let handoff = state.handoff.as_mut().filter(|handoff| handoff.uuid == uuid);
        handoff.and_then(|handoff| handoff.unread.take().map(|_| handoff.id.clone()))
    };
    if let Some(prompt) = prompt {
        execution::settled(shared, prompt, HandoffOutcome::Unknown { why: error_chain(why) }).await;
    }
}

pub(in super::super) fn is_in_flight(shared: &Shared, uuid: &str) -> bool {
    shared.state.lock().handoff.as_ref().is_some_and(|handoff| handoff.uuid == uuid)
}

/// The CLI said what it has done with the prompt in flight.
pub(in super::super) async fn moved(shared: &Shared, progress: PromptProgress) {
    let settled = {
        let mut state = shared.state.lock();
        let outcome = match progress {
            PromptProgress::Started => {
                let Some(uuid) = state.handoff.as_ref().map(|handoff| handoff.uuid.clone()) else { return };
                HandoffOutcome::Accepted { turn: Some(state.in_a_turn(&uuid)) }
            }
            // It never said it had started.
            PromptProgress::Completed => HandoffOutcome::Accepted { turn: state.turn().cloned() },
            PromptProgress::Cancelled | PromptProgress::Discarded => HandoffOutcome::Blocked,
            PromptProgress::Refused => HandoffOutcome::Rejected { why: "Claude Code wouldn't take the prompt".into() },
            PromptProgress::Queued => {
                if let Some(handoff) = &mut state.handoff {
                    handoff.unread = None;
                }
                return;
            }
            PromptProgress::Other => return,
        };
        state.handoff.take().map(|handoff| (handoff.id, outcome))
    };
    if let Some((prompt, outcome)) = settled {
        execution::settled(shared, prompt, outcome).await;
    }
}
