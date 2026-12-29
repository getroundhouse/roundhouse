use std::sync::Arc;

use protocol::attachment::NewAttachment;
use protocol::capability::settings::Settings;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{
    AgentKind, ClientRequestId, Draft, Rev, Seq, Session, SessionId, SessionStatus, StartedBy, TitleSource, ToolUseId,
    WorkspaceId,
};
use protocol::prompt::{ComposerSelection, ModelSelection, Prompt, PromptFrom, SelectionOrigin};

use super::super::{Hub, new_id};
use crate::attachment_files::FileFor;
use crate::hub::attachments::checked_files;
use crate::scheduling::{Submission, Timing};
use crate::session::ChatSettings;
use crate::store::operations::Operation;
use crate::store::{Made, Store, StoredSession};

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
    ) -> Result<(SessionId, crate::store::operations::Saved), ApiError> {
        prompt.check()?;
        checked_files(&prompt.files)?;
        let id = chat.session.id.clone();
        let follower = follow.then(|| sender.clone());
        chat.session.started_by = StartedBy::Session { session_id: sender.clone(), call };
        let save = async {
            let files =
                self.keep_prompt_files(&FileFor::Session(id.clone()), std::mem::take(&mut prompt.files)).await?;
            let prompt = prompt
                .with_files(files.iter().map(|file| file.id.clone()).collect())
                .with_selection(ModelSelection::execution(&chat.session));
            let from = PromptFrom::Session { session: sender };
            let submission = Submission::new(new_id().into(), prompt, from, Timing::Now);
            let insert = move |store: &Store| {
                let made = store.insert_agent_chat(&chat, &submission, &files, follower.as_ref())?;
                Ok((made, submission.prompt.with_files(files)))
            };
            let (made, prompt) = operation.run(self.committing(insert)).await?;
            let (chat, saved) =
                made.ok_or_else(|| ApiError::new(ErrorCode::Conflict, "the workspace is no longer ready"))?;
            let workspace = chat.workspace_id.clone();
            let supplied = chat.title.is_some();
            if supplied {
                self.chat_title_changed(&chat, None);
            }
            self.notify(HubNotice::Session(chat));
            if !supplied {
                self.title_from_prompt(&id, &workspace, &prompt).await;
            }
            Ok((id.clone(), saved))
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

    pub(super) fn new_conversation_id(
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
        accepts: fn(&Session) -> bool,
    ) -> Result<Session, ApiError> {
        let id = workspace_id.clone();
        if let Some(open) = self.blocking(move |store| store.open_session(&id, accepts)).await? {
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
        let settings = self.initial_settings(agent, workspace_id.clone(), Settings::default()).await?;
        self.ready_workspace(&workspace_id).await?;
        let stored = self.fresh_session(workspace_id.clone(), agent, settings)?;
        match self.committing(move |store| store.ensure_session(&stored, accepts)).await? {
            Some(Made::Earlier(chat)) => Ok(chat),
            Some(Made::New(chat)) => {
                self.first_chats.lock().remove(&workspace_id);
                self.told_of_chat_made(chat.clone()).await;
                Ok(chat)
            }
            None => Err(ApiError::new(ErrorCode::Conflict, "the workspace is no longer ready")),
        }
    }
}
