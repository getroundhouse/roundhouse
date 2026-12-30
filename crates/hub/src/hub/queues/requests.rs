//! Every prompt waits in its chat's one queue. An answer here says that a change is saved, and nothing of delivery.

use std::sync::Arc;

use protocol::capability::Capabilities;
use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::Settings;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AttachmentId, ChatId, ClientMessageId, DeviceId, WorkspaceId};
use protocol::prompt::{ModelSelection, Prompt, PromptFrom};

use crate::chat::{compaction, read_as_compaction};
use crate::hub::{Hub, ModelContext};
use crate::scheduling::{Agents, PromptEdit, Submission, SubmitError, Timing};
use crate::store::{ChatLogin, PromptTarget, Submitted};

impl Hub {
    pub(crate) async fn submit_prompt(
        self: &Arc<Self>,
        chat: ChatId,
        id: ClientMessageId,
        prompt: Prompt<AttachmentId>,
        timing: Timing,
        device: Option<&DeviceId>,
    ) -> Result<Submitted, SubmitError> {
        prompt.check().map_err(ApiError::from)?;
        let (key, repeated) = (chat.clone(), id.clone());
        // Looking up what an agent offers can fail, and a retry has to get the first one's answer all the same.
        let before = self.blocking(move |store| store.submitted(&key, &repeated)).await?;
        if let Some(submitted) = before {
            return Ok(submitted);
        }
        let target = chat.clone();
        let target = self.blocking(move |store| store.prompt_target(&target)).await?;
        let from = PromptFrom::Person;
        let compaction = read_as_compaction(&prompt, &from, self.prompt_claims(&target));
        let PromptTarget { workspace, current, mode, .. } = target;
        if compaction.is_none() {
            let choice = prompt.selection.as_deref();
            let choice =
                choice.ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "choose a model before sending"))?;
            self.check_selection(&chat, &workspace, &current, mode, choice).await?;
        }
        let names_the_chat = compaction.is_none().then(|| prompt.clone());
        let submission =
            Submission { device: device.cloned(), compaction, ..Submission::new(id, prompt, from, timing) };
        let submitted = self.scheduler(&chat).await?.submit(submission).await?;
        if let Some(prompt) = names_the_chat.filter(|_| !submitted.again) {
            let (key, named) = (chat.clone(), prompt.files.clone());
            // It's saved whether or not its files can name it.
            let files = self.blocking(move |store| store.attachments(&key, &named)).await.unwrap_or_default();
            self.title_from_prompt(&chat, &workspace, &prompt.with_files(files)).await;
        }
        Ok(submitted)
    }

    pub(crate) async fn compact_chat(
        self: &Arc<Self>,
        chat: ChatId,
        id: ClientMessageId,
        keeping: Option<String>,
    ) -> Result<(), ApiError> {
        let target = chat.clone();
        let target = self.blocking(move |store| store.prompt_target(&target)).await?;
        self.compacts(target.current.agent)?;
        let compact = compaction(keeping.as_deref(), self.prompt_claims(&target));
        let text = compact.keeping.as_ref().map_or_else(|| "/compact".to_owned(), |k| format!("/compact {k}"));
        let asked = Submission::new(id, Prompt::new(text), PromptFrom::Person, Timing::Now);
        let submission = Submission { compaction: Some(compact), ..asked };
        self.scheduler(&chat).await?.submit(submission).await?;
        Ok(())
    }

    fn prompt_claims<'a>(&'a self, target: &'a PromptTarget) -> Option<&'a Capabilities> {
        target
            .run
            .as_ref()
            .and_then(|run| run.capabilities.as_ref())
            .or_else(|| self.agent(target.current.agent).ok().map(|agent| &agent.capabilities))
    }

    pub(crate) async fn edit_queued(self: &Arc<Self>, chat: ChatId, edit: PromptEdit) -> Result<u64, SubmitError> {
        self.scheduler(&chat).await?.edit(edit).await
    }

    pub(crate) async fn withdraw_queued(
        self: &Arc<Self>,
        chat: ChatId,
        id: ClientMessageId,
        by: PromptFrom,
    ) -> Result<(), SubmitError> {
        self.scheduler(&chat).await?.withdraw(id, by).await
    }

    pub(crate) async fn send_queued_now(
        self: &Arc<Self>,
        chat: ChatId,
        id: ClientMessageId,
    ) -> Result<(), SubmitError> {
        self.scheduler(&chat).await?.send_now(id).await
    }

    /// Whether the chat could go on with `choice` as it is now. The scheduler looks again before it changes the agent.
    pub(in crate::hub) async fn check_selection(
        self: &Arc<Self>,
        id: &ChatId,
        workspace: &WorkspaceId,
        current: &ModelSelection,
        mode: ApprovalMode,
        choice: &ModelSelection,
    ) -> Result<(), ApiError> {
        if choice == current {
            return Ok(());
        }
        let (mode, context) = if choice.agent == current.agent {
            (mode, ModelContext::Chat(id.clone()))
        } else {
            let agents = Agents::new(self.agents.iter().map(|offer| offer.description.clone()).collect());
            let (_, settings) = agents.change(current.agent, choice, mode).ok_or_else(|| {
                ApiError::new(ErrorCode::Unsupported, "this agent can't take over the chat in its approval mode")
            })?;
            self.selected_login(choice.agent, ChatLogin::NoneYet).await?;
            (settings.mode.unwrap_or(mode), ModelContext::Workspace(workspace.clone()))
        };
        let (description, catalog) = self.agent_for(choice.agent, context).await?;
        if catalog.offer(&choice.model).is_none() {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "the agent doesn't offer that model here"));
        }
        let settings = Settings {
            model: Some(choice.model.clone()),
            effort: Some(choice.effort.clone()),
            mode: Some(mode),
            speed: (!choice.speed.is_standard()).then(|| choice.speed.clone()),
            ..Settings::default()
        };
        description
            .takes(Some(&catalog), &settings)
            .map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))
    }
}
