use protocol::capability::conversation::HistoryFormat;
use protocol::capability::settings::Settings;
use protocol::client::sessions::SessionSwitchAgent;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::EventBody;
use protocol::model::{AgentKind, Seq, Session, SwitchBlock};
use protocol::prompt::{Prompt, PromptFrom};

use super::record::Admitted;
use super::{LiveSession, LiveState, Origin};
use crate::hub::{Hub, SessionContext, SessionGoal, SessionTodos};
use crate::store::{AgentChange, FreshConversation, SessionLogin};

fn busy() -> ApiError {
    ApiError::new(ErrorCode::Conflict, "wait for the chat and its queue to finish")
}

#[derive(Clone, Copy)]
struct Handoff {
    from: AgentKind,
    new_agent: Option<AgentKind>,
    reply_seq: Seq,
}

impl LiveSession {
    pub(crate) async fn switch_agent(&self, asked: SessionSwitchAgent) -> Result<Session, ApiError> {
        let _slot = self.reserve()?;
        let hub = self.hub()?;
        let SessionSwitchAgent { from, to, reply_seq, .. } = asked;
        let handoff = Handoff { from, new_agent: Some(to), reply_seq };
        let plan = self.check_handoff(&hub, handoff).await?;
        let switch = Self::agent_change(&hub, from, to)?;
        let target = hub.agent(to)?;
        let Some(mode) = target.mode_for(plan) else {
            return Err(ApiError::new(ErrorCode::Unsupported, "this agent can't keep the chat's approval mode"));
        };
        let chosen = Settings { mode: Some(mode), ..Settings::default() };
        let settings = hub.initial_settings(to, self.workspace_id.clone(), chosen).await?;
        hub.selected_login(to, SessionLogin::NoneYet).await?;
        let chosen = Settings { speed: Some(settings.speed.clone()), ..settings.settings() };
        self.handoff(&hub, handoff, plan, switch.event(), Some((switch, chosen))).await?;
        hub.session_get(self.id.clone()).await
    }

    pub(super) fn agent_change(hub: &Hub, from: AgentKind, to: AgentKind) -> Result<AgentChange, ApiError> {
        let target = hub.agent(to)?;
        let Some(history @ (HistoryFormat::Messages | HistoryFormat::Text)) = target.capabilities.conversation.handoff
        else {
            return Err(ApiError::new(ErrorCode::Unsupported, "this agent can't take over a chat"));
        };
        Ok(AgentChange { from, to, from_name: hub.agent(from)?.name.clone(), to_name: target.name.clone(), history })
    }

    /// The first prompt marks the new conversation. Committing both together leaves no gap for another
    /// prompt to go first or for a second client to retry the same failed request.
    pub(crate) async fn retry_fresh(&self, reply_seq: Seq) -> Result<(), ApiError> {
        let hub = self.hub()?;
        let slot = self.reserve()?;
        let _order = self.submitting.lock().await;
        let from = self.agent();
        let handoff = Handoff { from, new_agent: None, reply_seq };
        let plan = self.check_handoff(&hub, handoff).await?;
        if !matches!(
            hub.agent(from)?.capabilities.conversation.handoff,
            Some(HistoryFormat::Messages | HistoryFormat::Text)
        ) {
            return Err(ApiError::new(ErrorCode::Unsupported, "this agent can't start with recent chat history"));
        }
        hub.ready_workspace(&self.workspace_id).await?;
        let _guard = hub.prompt_guard().await?;
        let event = EventBody::UserPrompt {
            client_msg_id: None,
            prompt: Prompt::new("Continue"),
            from: PromptFrom::FreshContext,
        };
        let seq = self.handoff(&hub, handoff, plan, event, None).await?;
        self.hand_over_line(seq, Some(slot)).await;
        Ok(())
    }

    async fn handoff(
        &self,
        hub: &Hub,
        asked: Handoff,
        plan: bool,
        event: EventBody,
        switch: Option<(AgentChange, Settings)>,
    ) -> Result<Seq, ApiError> {
        let (new_agent, settings) = switch.unzip();
        let fresh = FreshConversation {
            new_agent: new_agent.map(Box::new),
            id: hub.fresh_conversation_id(asked.new_agent.unwrap_or(asked.from))?,
        };
        // An idle turn wakes a reader even on an empty queue. Let it finish, then recheck under the recording lock.
        let _queue = self.queue_lock.lock().await;
        // Never wait for a restart while holding delivery. A prompt admitted during the stop keeps its original agent.
        let _delivery = self.handing.try_lock().map_err(|_| busy())?;
        let _starts = self.configuring.try_lock().map_err(|_| busy())?;
        self.release_agent(hub, asked, plan).await?;
        let _order = self.recording.lock().await;
        self.check_handoff(hub, asked).await?;
        let (recorded, _) = self
            .record_in_order(Origin::Hub, event, None, |state| {
                if state.agent.is_some() {
                    return Err(busy());
                }
                let interaction = if asked.new_agent.is_none() && !state.interaction.is_typing() {
                    Some(protocol::model::Interaction::Typing)
                } else {
                    None
                };
                Ok(Admitted { fresh: Some(fresh), settings, interaction, ..Admitted::default() })
            })
            .await?;
        self.forget_conversation(hub).await;
        Ok(recorded.seq)
    }

    pub(super) async fn forget_conversation(&self, hub: &Hub) {
        self.cache_forgotten().await;
        hub.observation_gone::<SessionContext>(self.observed_as()).await;
        hub.observation_gone::<SessionGoal>(self.observed_as()).await;
        hub.observation_gone::<SessionTodos>(self.observed_as()).await;
    }

    async fn release_agent(&self, hub: &Hub, asked: Handoff, plan: bool) -> Result<(), ApiError> {
        {
            let _order = self.recording.lock().await;
            if self.check_handoff(hub, asked).await? != plan {
                return Err(ApiError::new(ErrorCode::Conflict, "the chat's approval mode changed"));
            }
            let run = self.state.lock().agent;
            let Some(run) = run else { return Ok(()) };
            self.letting_go(run.run, false, "the agent is still at work")?;
        }
        self.handle_stop_now().await
    }

    async fn check_handoff(&self, hub: &Hub, asked: Handoff) -> Result<bool, ApiError> {
        if let Some(worker) = hub.running_worker(&self.workspace_id) {
            worker.check_handoff(asked.new_agent.unwrap_or(asked.from))?;
        }
        let chat = hub.session_get(self.id.clone()).await?;
        let changed = asked.from != self.agent() || chat.reply_seq != asked.reply_seq;
        if let Some(to) = asked.new_agent {
            if changed || asked.from == to {
                return Err(ApiError::new(ErrorCode::Conflict, "the chat has changed since you chose the agent"));
            }
        } else {
            let id = self.id.clone();
            if changed
                || !chat.turn_failed()
                || !hub.blocking(move |store| store.can_retry_fresh(&id, asked.reply_seq)).await?
            {
                return Err(ApiError::new(ErrorCode::Conflict, "this failed request can no longer be retried"));
            }
        }
        self.check_boundary(hub, chat.switch_block())
    }

    pub(super) fn check_boundary(&self, hub: &Hub, block: Option<SwitchBlock>) -> Result<bool, ApiError> {
        let state = self.state.lock();
        if let Some(block) = block {
            let reason = match block {
                SwitchBlock::Turn => "try again when this turn ends",
                SwitchBlock::Background => "wait for background work to finish",
                SwitchBlock::Queue => "send or remove queued prompts first",
                SwitchBlock::Unavailable => "the chat is unavailable",
            };
            return Err(ApiError::new(ErrorCode::Conflict, reason));
        }
        if state.pending_stop.is_some() {
            return Err(ApiError::new(ErrorCode::Conflict, "wait for the agent to stop"));
        }
        // During recovery the worker can still have the old agent even before it reports that run to the hub.
        if hub.is_disconnected(&self.workspace_id) {
            return Err(ApiError::new(ErrorCode::Conflict, "the agent's machine can't be reached"));
        }
        // A prompt held for the turn's end stays untaken. Live progress covers older records too.
        if !state.is_open() || !state.progress.queue.untaken().is_empty() {
            return Err(busy());
        }
        Ok(state.execution.settings.mode.plan)
    }
}

impl LiveState {
    pub(super) fn start_fresh(&mut self, fresh: FreshConversation) {
        self.execution.start_fresh(fresh);
        self.capabilities = None;
        self.recorded = None;
        self.hearing = None;
        self.had_servers = None;
        self.reloading = None;
        self.mode_told = None;
    }
}
