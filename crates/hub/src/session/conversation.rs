//! Conversation mode: which device has a chat's conversation, the one that hears and speaks, and what the person
//! sending a prompt does to it.

use protocol::client::{ApiError, ErrorCode};
use protocol::event::EventBody;
use protocol::model::{ClientDevice, DeviceId, Interaction, Session};
use protocol::prompt::Prompt;

use super::record::Admitted;
use super::{LiveSession, LiveState, Origin};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Sending<'a> {
    /// Typed, it turns conversation mode off, so every prompt sent while it's on was said out loud. Said out loud, it
    /// has to come from the device that has the conversation.
    Sent { device: Option<&'a ClientDevice> },
    /// The person picked this prompt to send now, even from a held queue.
    Now,
    /// The next turn, only while the queue is still ready as the prompt is recorded.
    Automatic,
    /// A prompt the hub wrote, sent at the agent's next chance as one from the queue is, and refused while the agent
    /// can't take it, which is decided in order with what's recorded, so an approval recorded first holds it.
    TheHubs,
    /// An explicit `send_now` can pick a prompt from a held queue, but can't answer an approval.
    Agent,
}

impl Sending<'_> {
    pub(super) fn check(self, state: &LiveState, spoken: bool) -> Result<(), ApiError> {
        if let Sending::Sent { device } = self
            && spoken
        {
            return has_the_conversation(&state.interaction, device);
        }
        self.refusal(state).map_or(Ok(()), Err)
    }

    pub(super) fn admit<F>(
        self,
        state: &LiveState,
        prompt: Prompt<F>,
    ) -> Result<(Prompt<F>, Option<Interaction>), ApiError> {
        self.check(state, prompt.spoken)?;
        let interaction = &state.interaction;
        match self {
            Sending::Sent { .. } if prompt.spoken => Ok((prompt, None)),
            Sending::Sent { .. } => Ok((prompt, (!interaction.is_typing()).then_some(Interaction::Typing))),
            Sending::Now | Sending::Automatic | Sending::TheHubs | Sending::Agent => {
                // Nobody is listening for a reply once conversation mode is off.
                let spoken = prompt.spoken && !interaction.is_typing();
                Ok((Prompt { spoken, ..prompt }, None))
            }
        }
    }

    /// Recheck as the prompt or compaction is recorded. An approval may have arrived during the queue read.
    pub(super) fn refusal(self, state: &LiveState) -> Option<ApiError> {
        let why = match self {
            Sending::Sent { .. } | Sending::Now => None,
            Sending::Automatic => (!state.ready_for_queue()).then_some("the queue is no longer ready"),
            Sending::Agent => (!state.progress.approvals.is_empty()).then_some("the agent is waiting for approval"),
            Sending::TheHubs => (!state.takes_the_hubs()).then_some("the agent can't take the hub's prompts now"),
        }?;
        Some(ApiError::new(ErrorCode::Conflict, why))
    }
}

/// Refuses a device other than the one with the conversation, since only that one can say anything out loud, or say how
/// a reply was heard, while conversation mode is on. Devices are the same by their IDs, so a renamed one still has it.
pub(super) fn has_the_conversation(interaction: &Interaction, device: Option<&ClientDevice>) -> Result<(), ApiError> {
    let why = match (interaction.device(), device) {
        (Some(has_it), Some(asking)) if has_it.id == asking.id => return Ok(()),
        (Some(_), _) => "another device has the conversation",
        (None, _) => "conversation mode is off",
    };
    Err(ApiError::new(ErrorCode::Conflict, why))
}

/// The mode ended, or another device took it over. What `had` was reading out is settled then, since it won't say.
pub(super) fn left_conversation(had: Option<&DeviceId>, now: &Interaction) -> bool {
    had.is_some_and(|had| now.device().is_none_or(|has| has.id != *had))
}

/// A line said for the agent goes with the mode, and stays when the conversation moves.
pub(super) fn set_interaction(state: &mut LiveState, now: Interaction) -> bool {
    let left = left_conversation(state.interaction.device().map(|had| &had.id), &now);
    state.interaction = now;
    if state.interaction.is_typing() {
        super::cover_lines::nobody_listening(state);
    }
    left
}

impl LiveSession {
    /// Records the rule across the chat, or moves the conversation to `device` if the mode is on already. Decided in
    /// order with everything the chat records, so two devices turning it on at once record the rule once.
    pub(crate) async fn start_conversation(&self, device: ClientDevice) -> Result<Session, ApiError> {
        let hub = self.hub()?;
        {
            let _in_order = self.recording.lock().await;
            let on = self.state.lock().interaction.device().map(|on| on.id == device.id);
            match on {
                None => {
                    let started = EventBody::ConversationStarted { device };
                    let closed = |state: &LiveState| {
                        if state.is_open() {
                            Ok(Admitted::default())
                        } else {
                            Err(ApiError::new(ErrorCode::Conflict, "this chat is closed"))
                        }
                    };
                    self.record_in_order(Origin::Hub, started, None, closed).await?;
                }
                Some(true) => {}
                Some(false) => {
                    let (id, moving) = (self.id.clone(), device.clone());
                    hub.blocking(move |store| store.move_conversation(&id, &moving)).await?;
                    let moved = Interaction::Conversation { device: Box::new(device) };
                    if set_interaction(&mut self.state.lock(), moved) {
                        self.settle_hearing(&hub).await;
                    }
                }
            }
        }
        self.announce(&hub).await
    }

    /// Turns conversation mode off, whichever device asks.
    pub(crate) async fn end_conversation(&self) -> Result<Session, ApiError> {
        let hub = self.hub()?;
        {
            let _in_order = self.recording.lock().await;
            let id = self.id.clone();
            hub.blocking(move |store| store.end_conversation(&id)).await?;
            let was_on = !self.state.lock().interaction.is_typing();
            if set_interaction(&mut self.state.lock(), Interaction::Typing) {
                self.settle_hearing(&hub).await;
            }
            if was_on {
                self.wake_the_mode();
            }
        }
        self.announce(&hub).await
    }
}
