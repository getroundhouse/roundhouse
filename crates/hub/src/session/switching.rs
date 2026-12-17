use protocol::capability::conversation::HistoryFormat;
use protocol::capability::settings::Settings;
use protocol::client::sessions::SessionSwitchAgent;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::EventBody;
use protocol::model::{AgentKind, AgentSessionId, Session, SwitchBlock};

use super::record::Admitted;
use super::{LiveSession, LiveState, Origin};
use crate::hub::{Hub, SessionContext, SessionGoal, SessionTodos};
use crate::store::SessionLogin;

fn busy() -> ApiError {
    ApiError::new(ErrorCode::Conflict, "wait for the chat and its queue to finish before switching agents")
}

impl LiveSession {
    pub(crate) async fn switch_agent(&self, asked: SessionSwitchAgent) -> Result<Session, ApiError> {
        let hub = self.hub()?;
        let SessionSwitchAgent { from, to, .. } = asked;
        let plan = self.check_switch(&hub, &asked).await?;
        let target = hub.agent(to)?;
        let Some(history @ (HistoryFormat::Messages | HistoryFormat::Text)) = target.capabilities.conversation.handoff
        else {
            return Err(ApiError::new(ErrorCode::Unsupported, "this agent can't take over a chat"));
        };
        let Some(mode) = target.mode_for(plan) else {
            return Err(ApiError::new(ErrorCode::Unsupported, "this agent can't keep the chat's approval mode"));
        };
        let chosen = Settings { mode: Some(mode), ..Settings::default() };
        let settings = hub.initial_settings(to, self.workspace_id.clone(), chosen).await?;
        hub.selected_login(to, SessionLogin::NoneYet).await?;
        let event = EventBody::AgentChanged {
            from,
            to,
            from_name: hub.agent(from)?.name.clone(),
            to_name: target.name.clone(),
            history,
        };
        let admitted = Admitted {
            switched: Some((to, hub.fresh_conversation_id(to)?)),
            settings: Some(settings.settings()),
            ..Admitted::default()
        };

        // An idle turn wakes a reader even on an empty queue. Let it finish, then recheck under the recording lock.
        let _queue = self.queue_lock.lock().await;
        // Never wait for a restart while holding delivery. A prompt admitted during the stop keeps its original agent.
        let _delivery = self.handing.try_lock().map_err(|_| busy())?;
        let _starts = self.configuring.try_lock().map_err(|_| busy())?;
        self.release_agent(&hub, &asked, plan).await?;
        let _order = self.recording.lock().await;
        self.check_switch(&hub, &asked).await?;
        self.record_in_order(
            Origin::Hub,
            event,
            None,
            |state| {
                if state.agent.is_some() { Err(busy()) } else { Ok(admitted) }
            },
        )
        .await?;
        self.cache_forgotten().await;
        hub.observation_gone::<SessionContext>(self.observed_as()).await;
        hub.observation_gone::<SessionGoal>(self.observed_as()).await;
        hub.observation_gone::<SessionTodos>(self.observed_as()).await;
        hub.session_get(self.id.clone()).await
    }

    async fn release_agent(&self, hub: &Hub, asked: &SessionSwitchAgent, plan: bool) -> Result<(), ApiError> {
        {
            let _order = self.recording.lock().await;
            if self.check_switch(hub, asked).await? != plan {
                return Err(ApiError::new(ErrorCode::Conflict, "the chat's approval mode changed"));
            }
            let run = self.state.lock().agent;
            let Some(run) = run else { return Ok(()) };
            self.letting_go(run.run, false, "the agent is still at work")?;
        }
        self.handle_stop_now().await
    }

    async fn check_switch(&self, hub: &Hub, asked: &SessionSwitchAgent) -> Result<bool, ApiError> {
        if let Some(worker) = hub.running_worker(&self.workspace_id) {
            worker.check_handoff(asked.to)?;
        }
        let chat = hub.session_get(self.id.clone()).await?;
        let state = self.state.lock();
        if asked.from == asked.to || asked.from != state.kind || chat.reply_seq != asked.reply_seq {
            return Err(ApiError::new(ErrorCode::Conflict, "the chat has changed since you chose the agent"));
        }
        if let Some(block) = chat.switch_block() {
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
        // A prompt held for the turn's end stays untaken. Fall back to live progress for older records.
        if !state.is_open() || (chat.untaken.is_none() && !state.progress.queue.untaken().is_empty()) {
            return Err(busy());
        }
        Ok(state.settings.mode.plan)
    }
}

impl LiveState {
    pub(super) fn switched(&mut self, kind: AgentKind, conversation: Option<AgentSessionId>) {
        self.kind = kind;
        self.agent_opened = false;
        self.agent_session_id = conversation;
        self.login = SessionLogin::NoneYet;
        self.capabilities = None;
        self.recorded = None;
        self.hearing = None;
        self.had_servers = None;
        self.reloading = None;
        self.mode_told = None;
    }
}
