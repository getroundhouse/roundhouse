use std::sync::Arc;

use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::Settings;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AgentKind, Seq, Session, SwitchBlock};
use protocol::prompt::{ModelSelection, Prompt};
use tokio::sync::MutexGuard;

use super::super::LiveSession;
use super::super::conversation::Sending;
use super::super::record::Admitted;
use crate::hub::{Hub, ModelContext};
use crate::store::{FreshConversation, SessionLogin};

/// No launch or settings edit may slip between choosing the destination and committing the prompt.
pub(super) struct Prepared<'a> {
    delivery: Option<MutexGuard<'a, ()>>,
    starts: Option<MutexGuard<'a, ()>>,
    change: Option<Change>,
}

struct Change {
    from: AgentKind,
    through: Seq,
    mode: ApprovalMode,
    settings: Settings,
    fresh: Option<FreshConversation>,
}

impl Prepared<'_> {
    /// Called under the recording lock. A worker can report a new turn while we look up the catalog or stop it.
    pub(super) async fn admit(&mut self, live: &LiveSession, hub: &Hub) -> Result<Admitted, ApiError> {
        let Some(change) = self.change.take() else { return Ok(Admitted::default()) };
        change.check(live, hub).await?;
        Ok(Admitted { settings: Some(change.settings), fresh: change.fresh, ..Admitted::default() })
    }
}

impl Change {
    async fn check(&self, live: &LiveSession, hub: &Hub) -> Result<(), ApiError> {
        let chat = hub.session_get(live.id.clone()).await?;
        if self.from != chat.agent || self.through != chat.reply_seq || self.mode != chat.mode {
            return Err(ApiError::new(ErrorCode::Conflict, "the chat changed while preparing this prompt"));
        }
        live.check_boundary(hub, chat.delivery_block())?;
        Ok(())
    }
}

impl LiveSession {
    pub(super) async fn prepare_prompt<'a, F>(
        &'a self,
        hub: &Arc<Hub>,
        prompt: &Prompt<F>,
        sending: Sending<'_>,
    ) -> Result<Prepared<'a>, ApiError> {
        let mut prepared = Prepared { delivery: None, starts: None, change: None };
        let Some(choice) = prompt.selection.as_deref() else { return Ok(prepared) };
        if self.matches_selection(choice) {
            prepared.starts = Some(self.configuring.lock().await);
            if self.matches_selection(choice) {
                return Ok(prepared);
            }
            return Err(ApiError::new(ErrorCode::Conflict, "the chat changed while sending"));
        }
        self.check_selection_boundary(hub, &hub.session_get(self.id.clone()).await?)?;
        prepared.delivery = Some(self.handing.lock().await);
        prepared.starts = Some(self.configuring.lock().await);
        let chat = hub.session_get(self.id.clone()).await?;
        if *choice == ModelSelection::execution(&chat) {
            return Ok(prepared);
        }
        self.check_selection_boundary(hub, &chat)?;
        let change = self.selection_change(hub, &chat, choice).await?;
        // Multi-setting live controls can fail after changing just the model. Resume the same
        // conversation with one complete launch instead. Only an agent change starts a new conversation.
        let stop = {
            let _order = self.recording.lock().await;
            change.check(self, hub).await?;
            sending.check(&self.state.lock(), prompt.spoken)?;
            let run = self.state.lock().agent;
            if let Some(run) = run {
                self.letting_go(run.run, false, "the agent is still at work")?;
            }
            run.is_some()
        };
        if stop {
            self.handle_stop_now().await?;
        }
        prepared.change = Some(change);
        Ok(prepared)
    }

    fn matches_selection(&self, choice: &ModelSelection) -> bool {
        let state = self.state.lock();
        let execution = &state.execution;
        execution.conversation.agent == choice.agent
            && execution.settings.model == choice.model
            && execution.settings.effort == choice.effort
            && choice.speed == execution.settings.speed
    }

    fn check_selection_boundary(&self, hub: &Hub, chat: &Session) -> Result<(), ApiError> {
        let block = chat.delivery_block();
        if matches!(block, Some(SwitchBlock::Turn | SwitchBlock::Queue)) {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "use the current model, effort and speed to steer, or queue this prompt for the next turn",
            ));
        }
        self.check_boundary(hub, block).map(drop)
    }

    async fn selection_change(
        &self,
        hub: &Arc<Hub>,
        chat: &Session,
        choice: &ModelSelection,
    ) -> Result<Change, ApiError> {
        let agent = choice.agent;
        let (mode, context, fresh) = if agent == chat.agent {
            (chat.mode, ModelContext::Session(self.id.clone()), None)
        } else {
            if let Some(worker) = hub.running_worker(&self.workspace_id) {
                worker.check_handoff(agent)?;
            }
            let switch = Self::agent_change(hub, chat.agent, agent)?;
            let mode = hub.agent(agent)?.mode_for(chat.mode.plan).ok_or_else(|| {
                ApiError::new(ErrorCode::Unsupported, "this agent can't keep the chat's approval mode")
            })?;
            hub.selected_login(agent, SessionLogin::NoneYet).await?;
            let fresh = FreshConversation { new_agent: Some(Box::new(switch)), id: hub.fresh_conversation_id(agent)? };
            (mode, ModelContext::Workspace(self.workspace_id.clone()), Some(fresh))
        };
        let settings = Settings {
            model: Some(choice.model.clone()),
            effort: Some(choice.effort.clone()),
            mode: Some(mode),
            speed: (!choice.speed.is_standard()).then(|| choice.speed.clone()),
            ..Settings::default()
        };
        let (description, catalog) = hub.agent_for(agent, context).await?;
        if catalog.offer(&choice.model).is_none() {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "the agent doesn't offer that model here"));
        }
        description
            .takes(Some(&catalog), &settings)
            .map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))?;
        // Explicitly clear a previous tier even if the next agent has no speed setting.
        let settings = Settings { speed: Some(choice.speed.clone()), ..settings };
        Ok(Change { from: chat.agent, through: chat.reply_seq, mode: chat.mode, settings, fresh })
    }
}
