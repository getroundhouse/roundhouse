use std::sync::Arc;

use protocol::attachment::NewAttachment;
use protocol::capability::settings::Settings;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{
    AgentKind, ClientRequestId, Draft, QueueDelivery, QueueIntent, QueuedPrompt, Rev, Seq, Session, SessionId,
    SessionStatus, StartedBy, TitleSource, ToolUseId, WorkspaceId,
};
use protocol::prompt::{ComposerSelection, ModelSelection, Prompt, PromptFrom, SelectionOrigin};

use super::super::{Hub, new_id};
use crate::attachment_files::FileFor;
use crate::hub::attachments::checked_files;
use crate::session::ChatSettings;
use crate::store::operations::Operation;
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
        let stored = self.fresh_session(workspace_id, agent, settings)?;
        match self.committing(move |store| store.insert_session(&stored, client_request_id.as_ref())).await? {
            Made::New(made) => {
                self.told_of_chat_made(made.session.clone()).await;
                Ok(made.session)
            }
            Made::Earlier(made) => Ok(made.session),
        }
    }

    /// An agent's new chat already has its first prompt in the queue when it becomes visible.
    pub(in crate::hub) async fn insert_agent_chat(
        self: &Arc<Self>,
        mut chat: StoredSession,
        sender: SessionId,
        follow: bool,
        call: Option<ToolUseId>,
        mut prompt: Prompt<NewAttachment>,
        operation: Operation,
    ) -> Result<(Session, crate::store::operations::Saved), ApiError> {
        prompt.check()?;
        checked_files(&prompt.files)?;
        let id = chat.session.id.clone();
        let follower = follow.then(|| sender.clone());
        chat.session.started_by = StartedBy::Session { session_id: sender.clone(), call };
        let save = async {
            let files =
                self.keep_prompt_files(&FileFor::Session(id.clone()), std::mem::take(&mut prompt.files)).await?;
            chat.session.queued.push(QueuedPrompt {
                intent: Some(QueueIntent::chat(QueueDelivery::Steer)),
                client_msg_id: new_id().into(),
                prompt: prompt
                    .with_files(files)
                    .with_selection(protocol::prompt::ModelSelection::execution(&chat.session)),
                from: PromptFrom::Session { session: sender },
                compaction: None,
            });
            operation
                .run(self.committing(move |store| store.insert_agent_chat(&chat, follower.as_ref())))
                .await?
                .ok_or_else(|| ApiError::new(ErrorCode::Conflict, "the workspace is no longer ready"))
        }
        .await;
        if save.is_err() {
            self.remove_session_files(&id).await;
        }
        save
    }

    pub(in crate::hub) fn fresh_session(
        &self,
        workspace_id: WorkspaceId,
        agent: AgentKind,
        settings: ChatSettings,
    ) -> Result<StoredSession, ApiError> {
        let id = new_id();
        let now = self.now_ms();
        let ChatSettings { model, mode, effort, speed } = settings;
        Ok(StoredSession {
            session: Session {
                composer: Some(Box::new(ComposerSelection {
                    origin: SelectionOrigin::Unknown,
                    selection: ModelSelection {
                        agent,
                        model: model.clone(),
                        effort: effort.clone(),
                        speed: speed.clone(),
                    },
                })),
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
                speed,
                status: SessionStatus::Idle,
                last_seq: Seq::default(),
                created_at_ms: now,
                started_by: StartedBy::Person,
                updated_at_ms: now,
                title: None,
                title_source: TitleSource::FirstLine,
                retry: None,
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
        })
    }

    pub(in crate::hub) async fn told_of_chat_made(&self, session: Session) {
        let workspace_id = session.workspace_id.clone();
        self.notify(HubNotice::Session(session));
        // Making it moved when the person last did something in its workspace.
        self.announce_workspace(&workspace_id).await;
    }

    pub(crate) fn fresh_conversation_id(
        &self,
        agent: AgentKind,
    ) -> Result<Option<protocol::model::AgentSessionId>, ApiError> {
        self.new_conversation_id(agent, &new_id())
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
        self.ensure_open_chat(workspace_id, agent, |_| true).await
    }

    pub(in crate::hub) async fn ensure_open_chat(
        self: &Arc<Self>,
        workspace_id: WorkspaceId,
        agent: AgentKind,
        accepts: impl Fn(&Session) -> bool,
    ) -> Result<Session, ApiError> {
        let open = |sessions: Vec<Session>| sessions.into_iter().rfind(|chat| chat.is_open() && accepts(chat));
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
