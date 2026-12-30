use std::sync::Arc;

use protocol::attachment::NewAttachment;
use protocol::capability::settings::Settings;
use protocol::client::chats::{ChatCreate, InitialSettings};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AgentKind, ChatId, StartedBy, ToolUseId, WorkspaceId};
use protocol::prompt::{ComposerSelection, ModelSelection, Prompt, PromptFrom, SelectionOrigin};

use super::super::coordinator::is_uuid;
use super::super::{ChatKey, Hub, new_id};
use crate::attachment_files::FileFor;
use crate::chat::ChatSettings;
use crate::hub::attachments::checked_files;
use crate::retries::digest;
use crate::scheduling::{Submission, Timing};
use crate::store::operations::Operation;
use crate::store::{Chat, Creation, Made, NewChat, Store};

impl Hub {
    pub(crate) async fn create_chat(self: &Arc<Self>, request: ChatCreate) -> Result<(), ApiError> {
        let ChatCreate { id, request_id, workspace_id, agent, settings } = request;
        if !is_uuid(id.as_str()) {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "a new chat's ID must be a UUID"));
        }
        if request_id.as_str().is_empty() {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "an operation needs a nonempty ID"));
        }
        let InitialSettings { model, mode, effort, speed } = settings;
        let settings = Settings { model, mode, effort, speed, ..Settings::default() };
        // Request IDs are unique across devices. A retry can come after the catalog changed or the chat was deleted.
        let operation =
            Operation::new(digest(&("Chats.create", &request_id))?, digest(&(&id, &workspace_id, agent, &settings))?);
        if self.recorded(operation).await?.is_some() {
            return Ok(());
        }
        self.ready_workspace(&workspace_id).await?;
        let settings = self.initial_settings(agent, workspace_id.clone(), settings).await?;
        let chat = self.chat_with_id(id, workspace_id.clone(), agent, settings)?;
        let insert = move |store: &Store| store.create_chat(&chat, Creation::Requested(&request_id));
        match operation.run(self.committing(insert)).await? {
            Some(Made::New(_)) => self.announce_workspace(&workspace_id).await,
            Some(Made::Earlier(_)) => {}
            None => return Err(ApiError::new(ErrorCode::Conflict, "the workspace is no longer ready")),
        }
        Ok(())
    }

    pub(in crate::hub) fn new_chat(
        &self,
        workspace: WorkspaceId,
        agent: AgentKind,
        settings: ChatSettings,
    ) -> Result<NewChat, ApiError> {
        self.chat_with_id(new_id().into(), workspace, agent, settings)
    }

    fn chat_with_id(
        &self,
        id: ChatId,
        workspace: WorkspaceId,
        agent: AgentKind,
        settings: ChatSettings,
    ) -> Result<NewChat, ApiError> {
        // The client can choose a chat ID that names an existing conversation. Claude resumes an ID already in use.
        let conversation = hub_scheduling::new_conversation_id(&self.agent(agent)?.capabilities.conversation);
        let ChatSettings { model, mode, effort, speed } = settings;
        let selection = ModelSelection { agent, model, effort, speed };
        let composer = ComposerSelection { selection, origin: SelectionOrigin::Unknown };
        Ok(NewChat { id, workspace, by: StartedBy::Person, initial_title: None, composer, mode, conversation })
    }

    /// An agent's new chat already has its first prompt in the queue when it becomes visible.
    pub(in crate::hub) async fn insert_agent_chat(
        self: &Arc<Self>,
        mut chat: NewChat,
        sender: ChatId,
        follow: bool,
        call: Option<ToolUseId>,
        mut prompt: Prompt<NewAttachment>,
        operation: Operation,
    ) -> Result<(ChatId, crate::store::operations::Saved), ApiError> {
        prompt.check()?;
        checked_files(&prompt.files)?;
        let id = chat.id.clone();
        let follower = follow.then(|| sender.clone());
        chat.by = StartedBy::Chat { chat_id: sender.clone(), call };
        let save = async {
            let files = self.keep_prompt_files(&FileFor::Chat(id.clone()), std::mem::take(&mut prompt.files)).await?;
            let prompt = prompt
                .with_files(files.iter().map(|file| file.id.clone()).collect())
                .with_selection(chat.composer.selection.clone());
            let from = PromptFrom::Chat { chat: sender };
            let submission = Submission::new(new_id().into(), prompt, from, Timing::Now);
            let insert = move |store: &Store| {
                let made = store.insert_agent_chat(&chat, &submission, &files, follower.as_ref())?;
                Ok((made, chat.workspace, chat.initial_title, submission.prompt.with_files(files)))
            };
            let (made, workspace, title, prompt) = operation.run(self.committing(insert)).await?;
            let saved = made.ok_or_else(|| ApiError::new(ErrorCode::Conflict, "the workspace is no longer ready"))?;
            if title.is_some() {
                let key = ChatKey { workspace_id: workspace, chat_id: id.clone() };
                self.chat_title_changed(&key, None, title);
            } else {
                self.title_from_prompt(&id, &workspace, &prompt).await;
            }
            Ok(saved)
        }
        .await;
        if save.is_err() {
            self.remove_chat_files(&id).await;
        }
        save.map(|saved| (id, saved))
    }

    pub(crate) async fn ensure_open_chat(
        self: &Arc<Self>,
        workspace_id: WorkspaceId,
        agent: AgentKind,
        accepts: fn(&Chat) -> bool,
    ) -> Result<ChatId, ApiError> {
        let id = workspace_id.clone();
        if let Some(open) = self.blocking(move |store| store.open_chat(&id, accepts)).await? {
            return Ok(open.id);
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
        let stored = self.new_chat(workspace_id.clone(), agent, settings)?;
        match self.committing(move |store| store.create_chat(&stored, Creation::FirstOpen(accepts))).await? {
            Some(Made::Earlier(chat)) => Ok(chat),
            Some(Made::New(chat)) => {
                self.first_chats.lock().remove(&workspace_id);
                self.announce_workspace(&workspace_id).await;
                Ok(chat)
            }
            None => Err(ApiError::new(ErrorCode::Conflict, "the workspace is no longer ready")),
        }
    }
}
