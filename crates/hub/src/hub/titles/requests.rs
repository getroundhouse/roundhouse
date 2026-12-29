//! Build a bounded request, retaining only the selection, input references and parsed answer.
use std::sync::Arc;

use protocol::attachment::{Attachment, NewAttachment};
use protocol::client::{ApiError, ErrorCode};
use protocol::event::titles::{ChatTitleCheck, Reason};
use protocol::model::{AgentKind, RunId, Seq, SessionId, Title, WorkspaceId};
use protocol::prompt::{ModelSelection, Prompt};
use protocol::worker::one_off::{CheckTitle, OneOffsClient, TitleReply};
use tracing::warn;

use super::answers;
use crate::hub::{Hub, ModelContext};
use crate::store::titles::decisions::ChatProposal;
use crate::store::titles::updates::{ChatInput, WorkspaceInput, check_workspace};
use crate::store::{SessionLogin, Store};
use crate::worker_link::worker_calls;

worker_calls!(OneOffsClient {
    CheckTitle => check_title -> TitleReply,
});

pub(super) enum ChatWork {
    First { input: Box<ChatInput>, images: Vec<(SessionId, Attachment)>, workspace: bool },
    Turn { end: Seq, run: Option<RunId> },
}

impl Hub {
    pub(super) async fn check_chat(
        self: &Arc<Self>,
        workspace: &WorkspaceId,
        id: SessionId,
        on: SessionLogin,
        work: ChatWork,
        event: &mut ChatTitleCheck,
    ) -> Result<ChatProposal, Reason> {
        let _permit = self.title_updates.calls.acquire().await.map_err(|_| Reason::Unavailable)?;
        let agent = event.agent;
        let (mut input, images) = match work {
            ChatWork::First { input, images, .. } => (*input, images),
            ChatWork::Turn { end, .. } => {
                let key = id.clone();
                let input = self
                    .blocking(move |store| store.chat_title_input(&key, agent, end))
                    .await
                    .map_err(|e| failed(e.code))??;
                (input, Vec::new())
            }
        };
        let model =
            self.title_selection(ModelContext::Session(id), Some(agent)).await.map_err(|e| selection_failed(e.code))?;
        let images = self.read_images(images).await;
        if let Some(prompt) = &input.first_prompt {
            if images.is_empty() && prompt.trim().is_empty() {
                return Err(Reason::Unavailable);
            }
            input.issue_headline = self.issue_headline(workspace, prompt).await;
        }
        let context = serde_json::to_string(&input).map_err(|_| Reason::RequestFailed)?;
        input.record(event, &model);
        let raw = self
            .ask_for_title(workspace, on, model, answers::CHAT, Prompt::carrying(context, images))
            .await
            .map_err(|e| failed(e.code))?;
        answers::chat(&raw, input.task).ok_or(Reason::InvalidReply)
    }

    pub(super) async fn check_workspace(
        self: &Arc<Self>,
        workspace: &WorkspaceId,
        sent: &mut Option<(ModelSelection, WorkspaceInput)>,
    ) -> Result<Option<Title>, Reason> {
        let current = self.workspace(workspace).await.map_err(|e| failed(e.code))?;
        check_workspace(&current)?;
        let model = self
            .title_selection(ModelContext::Workspace(workspace.clone()), None)
            .await
            .map_err(|e| selection_failed(e.code))?;
        let agent = model.agent;
        let key = workspace.clone();
        let input = self
            .blocking(move |store| store.workspace_title_input(&key, agent))
            .await
            .map_err(|e| failed(e.code))?
            .ok_or(Reason::InputsChanged)?;
        let context = serde_json::to_string(&input).map_err(|_| Reason::RequestFailed)?;
        *sent = Some((model.clone(), input));
        let raw = self
            .ask_for_title(workspace, SessionLogin::NoneYet, model, answers::WORKSPACE, Prompt::new(context))
            .await
            .map_err(|e| failed(e.code))?;
        answers::workspace(&raw)
    }

    pub(super) async fn title_selection(
        self: &Arc<Self>,
        context: ModelContext,
        agent: Option<AgentKind>,
    ) -> Result<ModelSelection, ApiError> {
        let prefs = self.blocking(Store::model_preferences).await?;
        let mut level = prefs
            .levels
            .first()
            .cloned()
            .ok_or_else(|| ApiError::new(ErrorCode::Unavailable, "No level 1 model is available."))?;
        if let Some(agent) = agent {
            level.choices.retain(|c| c.agent == agent);
        }
        self.choose_level(context, &prefs, &level, None).await
    }

    pub(super) async fn ask_for_title(
        self: &Arc<Self>,
        workspace: &WorkspaceId,
        on: SessionLogin,
        selection: ModelSelection,
        instructions: &str,
        prompt: Prompt<NewAttachment>,
    ) -> Result<String, ApiError> {
        let link = self.ensure_worker(workspace).await?;
        let login = self.login_for(selection.agent, on).await?.map(|handed| handed.login);
        let cli_source = self.cli_source(workspace, selection.agent).await?;
        let held = if prompt.files.is_empty() { None } else { Some(link.hold(prompt.files)?) };
        let (images, _offer) = held.unzip();
        let reply = link
            .call(CheckTitle {
                cli_source,
                selection,
                instructions: instructions.trim().to_owned(),
                context: prompt.text,
                login,
                images,
            })
            .await?;
        Ok(reply.title)
    }
}

fn selection_failed(code: ErrorCode) -> Reason {
    if code == ErrorCode::Unavailable { Reason::NoModel } else { failed(code) }
}

fn failed(code: ErrorCode) -> Reason {
    warn!(name: "title.request_failed", ?code, "Couldn't check an automatic title");
    Reason::RequestFailed
}
