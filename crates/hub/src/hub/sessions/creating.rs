use std::sync::Arc;

use protocol::capability::settings::Settings;
use protocol::client::{ApiError, HubNotice};
use protocol::model::{
    AgentKind, ClientRequestId, Draft, Rev, Seq, Session, SessionStatus, StartedBy, TitleSource, WorkspaceId,
};

use super::super::{Hub, new_id};
use crate::session::ChatSettings;
use crate::store::{Made, StoredSession};

impl Hub {
    pub(crate) async fn session_create(
        self: &Arc<Self>,
        workspace_id: WorkspaceId,
        agent: AgentKind,
        chosen: Settings,
        client_request_id: Option<ClientRequestId>,
    ) -> Result<Session, ApiError> {
        if let Some(made) = self.made_earlier::<StoredSession>(client_request_id.as_ref()).await? {
            return Ok(made.session);
        }
        let settings = self.initial_settings(agent, workspace_id.clone(), chosen).await?;
        self.insert_session(workspace_id, agent, settings, client_request_id).await
    }

    async fn insert_session(
        self: &Arc<Self>,
        workspace_id: WorkspaceId,
        agent: AgentKind,
        settings: ChatSettings,
        client_request_id: Option<ClientRequestId>,
    ) -> Result<Session, ApiError> {
        self.ready_workspace(&workspace_id).await?;
        let id = new_id();
        let now = self.now_ms();
        let ChatSettings { model, mode, effort } = settings;
        let stored = StoredSession {
            session: Session {
                account: None,
                account_source: None,
                agent_capabilities: None,
                reply_outcome: None,
                id: id.clone().into(),
                workspace_id,
                agent,
                model,
                mode,
                effort,
                status: SessionStatus::Idle,
                last_seq: Seq::default(),
                created_at_ms: now,
                started_by: StartedBy::Person,
                updated_at_ms: now,
                title: None,
                title_source: TitleSource::FirstLine,
                closed_at_ms: None,
                reply_seq: Seq::default(),
                read_seq: Seq::default(),
                turn_started_at_ms: None,
                user_active_at_ms: None,
                background_tasks: Vec::new(),
                follows: Vec::new(),
                queued: Vec::new(),
                queue_held: false,
                placed_automatically: false,
                needs_an_account: false,
                interaction: protocol::model::Interaction::Typing,
                draft: Draft::default(),
                decision_draft: None,
                open_approvals: Vec::new(),
                untaken: Some(Vec::new()),
                agent_opened: Some(false),
                rev: Rev::default(),
            },
            agent_session_id: self.new_conversation_id(agent, &id)?,
            agent_opened: false,
        };
        match self.committing(move |store| store.insert_session(&stored, client_request_id.as_ref())).await? {
            Made::New(made) => {
                self.told_of_chat_made(made.session.clone()).await;
                Ok(made.session)
            }
            Made::Earlier(made) => Ok(made.session),
        }
    }

    pub(in crate::hub) async fn told_of_chat_made(&self, session: Session) {
        let workspace_id = session.workspace_id.clone();
        self.notify(HubNotice::Session(session));
        // Making it moved when the person last did something in its workspace.
        self.announce_workspace(&workspace_id).await;
    }

    fn new_conversation_id(
        &self,
        agent: AgentKind,
        id: &str,
    ) -> Result<Option<protocol::model::AgentSessionId>, ApiError> {
        let claims = &self.agent(agent)?.capabilities;
        let named = matches!(
            claims.conversation.resume.as_ref().map(|resume| &resume.ids),
            Some(protocol::capability::conversation::ConversationIds::Given)
        );
        Ok(named.then(|| id.into()))
    }

    /// Returns the workspace's open chat, or makes a chat with `agent`. A workspace being made for another agent's
    /// chat gets a chat with that agent, so a client that asks as it shows the workspace makes the one chosen in the
    /// new-workspace dialog, or the one an agent's start asked for, which is kept across a restart.
    pub(crate) async fn session_ensure(
        self: &Arc<Self>,
        workspace_id: WorkspaceId,
        agent: AgentKind,
    ) -> Result<Session, ApiError> {
        let open = |sessions: Vec<Session>| sessions.into_iter().rfind(Session::is_open);
        if let Some(open) = open(self.session_list(workspace_id.clone()).await?) {
            return Ok(open);
        }
        let chosen = self.first_chats.lock().get(&workspace_id).copied();
        let agent = if let Some(chosen) = chosen {
            chosen
        } else {
            let id = workspace_id.clone();
            let start = self.blocking(move |store| store.pending_start(&id)).await?;
            start.map_or(agent, |start| start.agent)
        };
        // Before the lock, which every workspace's first chat takes, since the agent may be asked what it offers.
        let settings = self.initial_settings(agent, workspace_id.clone(), Settings::default()).await?;
        let _one_at_a_time = self.ensuring_session.lock().await;
        if let Some(open) = open(self.session_list(workspace_id.clone()).await?) {
            return Ok(open);
        }
        let made = self.insert_session(workspace_id.clone(), agent, settings, None).await?;
        self.first_chats.lock().remove(&workspace_id);
        Ok(made)
    }
}
