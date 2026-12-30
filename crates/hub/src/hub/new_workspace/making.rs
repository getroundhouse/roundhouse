use std::sync::Arc;

use protocol::attachment::{Attachment, AttachmentBytes};
use protocol::client::new_workspace::{NewWorkspaceCreate, NewWorkspaceMade, UnsentPrompt};
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{
    AttachmentId, ChatId, ClientMessageId, ClientRequestId, DeviceId, DraftToKeep, NewWorkspaceDraftToKeep, SectionId,
    Workspace, WorkspaceId,
};
use protocol::prompt::{ModelSelection, Prompt, PromptProblem, SelectionOrigin, says_or_carries};
use tracing::warn;

use super::super::Hub;
use super::super::coordinator::is_uuid;
use crate::attachment_files::FileFor;
use crate::store::AddedBy;

struct Dialog {
    device: DeviceId,
    workspace_id: WorkspaceId,
    section: Option<SectionId>,
}

impl Hub {
    /// Empties the dialog only once its first chat has the prompt, in its log or its composer, so a client that stops
    /// meanwhile loses nothing.
    pub(crate) async fn new_workspace_create(
        self: &Arc<Self>,
        device: DeviceId,
        request: NewWorkspaceCreate,
    ) -> Result<NewWorkspaceMade, ApiError> {
        let NewWorkspaceCreate { made_of, client_request_id, section, workspace_id } = request;
        if !is_uuid(workspace_id.as_str()) {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "a new workspace's ID must be a UUID"));
        }
        self.new_workspace_on(made_of, client_request_id, Some(Dialog { device, workspace_id, section })).await
    }

    pub(crate) async fn start_image_setup(
        self: &Arc<Self>,
        asked: protocol::client::machines::StartImageSetup,
    ) -> Result<NewWorkspaceMade, ApiError> {
        let provider = self.project_provider(&asked.project, &asked.provider)?;
        provider.environment().await.map_err(|e| crate::error::provider_failed(&e))?;
        if !provider.capabilities().has(protocol::provider::Feature::BaseImages) {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "This provider has no base images."));
        }
        let text = format!(
            "Help set up the base image for this project on provider {:?}. Read get_project for the current script, latest build and repository folders. Check what this project needs and test the commands in this workspace. Use configure_project to propose a complete image script with a reason for my approval. It runs once in the parent folder of all the repositories. Keep secrets out of it.",
            asked.provider.as_str()
        );
        let draft = NewWorkspaceDraftToKeep {
            project_id: Some(asked.project),
            text,
            provider: Some(asked.provider),
            ..Default::default()
        };
        self.new_workspace_on(draft, asked.client_request_id, None).await
    }

    async fn new_workspace_on(
        self: &Arc<Self>,
        made_of: NewWorkspaceDraftToKeep,
        client_request_id: ClientRequestId,
        dialog: Option<Dialog>,
    ) -> Result<NewWorkspaceMade, ApiError> {
        let Some(project_id) = made_of.project_id.clone() else {
            let message = "a workspace is made in a repository, and none was named";
            return Err(ApiError::new(ErrorCode::InvalidRequest, message));
        };
        if let Err(problem @ PromptProblem::TooManyFiles) = first_prompt_of(&made_of).check() {
            return Err(problem.into());
        }
        // Sent again, the first may have taken the dialog's files to the chat, and let go of them.
        let again = self.made_earlier::<Workspace>(Some(&client_request_id)).await?.is_some();
        let files = self.dialog_files(&made_of, again).await?;
        let original = made_of;
        let mut made_of = original.clone();
        let from_dialog = dialog.is_some();
        if !again && from_dialog {
            self.choose_first(&project_id, &mut made_of).await?;
        }
        // Its first chat is the one chosen, even if a client showing the workspace asks for it first.
        let first_chat = Some(made_of.agent.unwrap_or_else(|| self.new_chat_kind()));
        let (workspace_id, section, device) = match dialog {
            Some(d) => (Some(d.workspace_id), d.section, Some(d.device)),
            None => (None, None, None),
        };
        let request = crate::hub::workspaces::WorkspaceToMake {
            workspace_id,
            project_id,
            section,
            repository_id: made_of.repository_id.clone(),
            name: None,
            base_ref: None,
            client_request_id: Some(client_request_id.clone()),
            provider: made_of.provider.clone(),
        };
        let workspace = self.make_workspace_on(request, first_chat).await?;
        let (id, selection, unchosen) = self.first_chat(&workspace.id, &made_of).await?;
        if !again && unchosen.is_none() && made_of.agent.is_some() && made_of.model.is_some() {
            let origin = made_of.level_id.map_or(SelectionOrigin::Manual, SelectionOrigin::Level);
            self.seed_origin(id.clone(), selection.clone(), origin).await?;
        }
        let choice = unchosen.clone().map_or(Ok(selection), Err);
        let (unsent, taken) =
            self.first_prompt(id.clone(), choice, &made_of, &files, &client_request_id, device.as_ref()).await;
        if taken && from_dialog {
            self.done_with_dialog(&original).await;
        }
        Ok(NewWorkspaceMade { workspace, first_chat: id, unchosen, unsent })
    }

    /// A file the hub doesn't keep is refused, unless the request was sent `again`, when the chat may have it already.
    /// Each is renewed, so one the dialog has had for long isn't let go of while the workspace is made.
    pub(super) async fn dialog_files(
        &self,
        made_of: &NewWorkspaceDraftToKeep,
        again: bool,
    ) -> Result<Vec<Attachment>, ApiError> {
        let ids = made_of.files.clone();
        let files = self.blocking(move |store| {
            store.renew_new_workspace_draft_files(&ids)?;
            ids.iter().map(|id| store.new_workspace_draft_file(id)).collect()
        });
        let files: Vec<Option<Attachment>> = files.await?;
        let mut found = Vec::new();
        for (file, id) in files.into_iter().zip(&made_of.files) {
            match file {
                Some(file) => found.push(file),
                None if again => {}
                None => {
                    let message = format!("the dialog has no file {id} on the hub");
                    return Err(ApiError::new(ErrorCode::NotFound, message));
                }
            }
        }
        Ok(found)
    }

    /// Sends the chat its first prompt, unless it couldn't be given the model, effort and mode picked, so one that's to
    /// plan doesn't start on it with full access. It goes to the chat only whole, so if a file can't be copied, it
    /// stays in the dialog.
    pub(super) async fn first_prompt(
        self: &Arc<Self>,
        id: ChatId,
        choice: Result<ModelSelection, ApiError>,
        made_of: &NewWorkspaceDraftToKeep,
        files: &[Attachment],
        client_request_id: &ClientRequestId,
        device: Option<&DeviceId>,
    ) -> (Option<UnsentPrompt>, bool) {
        if !says_or_carries(&made_of.text, made_of.files.len()) {
            return (None, true);
        }
        if let Err(error) = self.copy_files(&id, files).await {
            return (Some(UnsentPrompt { error, in_composer: false }), false);
        }
        let sent = match choice {
            Ok(selection) => {
                let message = ClientMessageId::from(client_request_id.as_str());
                let prompt = first_prompt_of(made_of).with_selection(selection);
                self.submit_prompt(id.clone(), message, prompt, crate::scheduling::Timing::Now, device)
                    .await
                    .map(drop)
                    .map_err(ApiError::from)
            }
            Err(unchosen) => Err(unchosen),
        };
        let Err(error) = sent else { return (None, true) };
        let draft = DraftToKeep { text: made_of.text.clone(), files: made_of.files.clone(), ..Default::default() };
        // Typed as it's kept, since nothing else has been typed in a chat that's only now made.
        let target = id.clone();
        match self.committing(move |store| store.set_draft(&target, &draft, None)).await {
            Ok(_) => (Some(UnsentPrompt { error, in_composer: true }), true),
            Err(e) => {
                warn!(
                    name: "new_workspace.prompt_unkept",
                    chat_id = %id,
                    error = %e,
                    "Couldn't keep a new workspace's first prompt in its composer"
                );
                (Some(UnsentPrompt { error, in_composer: false }), false)
            }
        }
    }

    pub(super) async fn copy_files(&self, chat: &ChatId, files: &[Attachment]) -> Result<(), ApiError> {
        for file in files {
            let (chat_id, id) = (chat.clone(), file.id.clone());
            if self.blocking(move |store| store.attachment(&chat_id, &id)).await?.is_some() {
                continue;
            }
            let Some(data) = self.attachment_files.read(&FileFor::NewWorkspace, &file.id).await? else {
                return Err(ApiError::new(ErrorCode::NotFound, format!("the hub no longer has {}", file.name)));
            };
            let (id, name, data) = (file.id.clone(), file.name.clone(), AttachmentBytes::new(data));
            let kept_for = FileFor::Chat(chat.clone());
            self.file_add(kept_for, id, name, file.media_type, data, AddedBy::Client).await?;
        }
        Ok(())
    }

    /// Keeps what's typed in the dialog since, such as in another client, with the files it names.
    pub(super) async fn done_with_dialog(&self, made_of: &NewWorkspaceDraftToKeep) {
        let now = made_of.clone();
        let emptied = NewWorkspaceDraftToKeep {
            project_id: made_of.project_id.clone(),
            repository_id: made_of.repository_id.clone(),
            provider: made_of.provider.clone(),
            ..NewWorkspaceDraftToKeep::default()
        };
        match self.blocking(move |store| store.replace_new_workspace_draft(&now, &emptied)).await {
            Ok((kept, true)) => self.notify(HubNotice::NewWorkspaceDraft(kept)),
            Ok((_, false)) => {}
            Err(e) => {
                warn!(name: "new_workspace.dialog_unemptied", error = %e, "Couldn't empty the new-workspace dialog");
            }
        }
        for id in &made_of.files {
            if let Err(e) = self.file_remove(FileFor::NewWorkspace, id.clone()).await {
                warn!(
                    name: "new_workspace.file_not_let_go",
                    attachment = %id,
                    error = %e,
                    "Couldn't let go of a file of the new-workspace dialog's"
                );
            }
        }
    }
}

fn first_prompt_of(made_of: &NewWorkspaceDraftToKeep) -> Prompt<AttachmentId> {
    Prompt::carrying(made_of.text.clone(), made_of.files.clone())
}
