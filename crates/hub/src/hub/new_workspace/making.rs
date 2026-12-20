use std::sync::Arc;

use protocol::attachment::{Attachment, AttachmentBytes};
use protocol::capability::settings::Settings;
use protocol::client::new_workspace::{NewWorkspaceMade, UnsentPrompt};
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{
    AttachmentId, ClientMessageId, ClientRequestId, DraftToKeep, NewWorkspaceDraftToKeep, Session, Workspace,
    WorkspaceId,
};
use protocol::prompt::{Prompt, PromptProblem, says_or_carries};
use tracing::warn;

use super::super::Hub;
use crate::attachment_files::FileFor;
use crate::store::AddedBy;

/// Only a workspace made from the dialog empties it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    FromTheDialog,
    ForImageSetup,
}

impl Hub {
    /// Empties the dialog only once its first chat has the prompt, in its log or its composer, so a client that stops
    /// meanwhile loses nothing.
    pub(crate) async fn new_workspace_create(
        self: &Arc<Self>,
        made_of: NewWorkspaceDraftToKeep,
        client_request_id: ClientRequestId,
    ) -> Result<NewWorkspaceMade, ApiError> {
        self.new_workspace_on(made_of, client_request_id, Asked::FromTheDialog).await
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
            "Help set up the base image for this project on provider {:?}. Read get_project for the current script, latest build and repository folders. Check what this project needs and test the commands in this workspace. Use update_project to propose a complete image script with a reason for my approval. It runs once in the parent folder of all the repositories. Keep secrets out of it.",
            asked.provider.as_str()
        );
        let draft = NewWorkspaceDraftToKeep {
            project_id: Some(asked.project),
            text,
            provider: Some(asked.provider),
            ..Default::default()
        };
        self.new_workspace_on(draft, asked.client_request_id, Asked::ForImageSetup).await
    }

    async fn new_workspace_on(
        self: &Arc<Self>,
        made_of: NewWorkspaceDraftToKeep,
        client_request_id: ClientRequestId,
        asked: Asked,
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
        if !again
            && let (Some(agent), Some(model)) = (made_of.agent, made_of.model.as_ref())
            && self.agent_offer(agent)?.discovers_models()
        {
            let context =
                crate::hub::ModelContext::Project { project: project_id.clone(), provider: made_of.provider.clone() };
            let (description, catalog) = self.agent_for(agent, context).await?;
            if catalog.label(model).is_none() {
                return Err(ApiError::new(
                    ErrorCode::InvalidRequest,
                    "the selected model is no longer offered; choose another before sending",
                ));
            }
            description
                .takes(
                    Some(&catalog),
                    &Settings { model: Some(model.clone()), effort: made_of.effort.clone(), ..Settings::default() },
                )
                .map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))?;
        }
        let files = self.dialog_files(&made_of, again).await?;
        // Its first chat is the one chosen, even if a client showing the workspace asks for it first.
        let first_chat = Some(made_of.agent.unwrap_or_else(|| self.new_chat_kind()));
        let request = crate::hub::workspaces::WorkspaceToMake {
            project_id,
            repository_id: made_of.repository_id.clone(),
            name: None,
            base_ref: None,
            client_request_id: Some(client_request_id.clone()),
            provider: made_of.provider.clone(),
        };
        let workspace = self.make_workspace_on(request, first_chat).await?;
        let (session, unchosen) = self.first_chat(&workspace.id, &made_of).await?;
        let first = self.first_prompt(session, unchosen.clone(), &made_of, &files, &client_request_id);
        let (session, unsent, taken) = first.await;
        if taken && asked == Asked::FromTheDialog {
            self.done_with_dialog(&made_of).await;
        }
        Ok(NewWorkspaceMade { workspace, session, unchosen, unsent })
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

    /// Found or made as a client opening the workspace would, so two at once share it. The error says why it couldn't
    /// be given the model, effort and mode picked.
    pub(super) async fn first_chat(
        self: &Arc<Self>,
        workspace: &WorkspaceId,
        made_of: &NewWorkspaceDraftToKeep,
    ) -> Result<(Session, Option<ApiError>), ApiError> {
        let session =
            self.session_ensure(workspace.clone(), made_of.agent.unwrap_or_else(|| self.new_chat_kind())).await?;
        let as_chosen = made_of.agent.is_none_or(|agent| agent == session.agent)
            && made_of.model.as_ref().is_none_or(|model| *model == session.model)
            && made_of.effort.clone().is_none_or(|effort| effort == session.effort)
            && made_of.mode.is_none_or(|mode| mode == session.mode);
        if as_chosen {
            return Ok((session, None));
        }
        if made_of.agent.is_some_and(|agent| agent != session.agent) {
            return Ok((
                session,
                Some(ApiError::new(
                    protocol::client::ErrorCode::Conflict,
                    "the workspace already has a chat with another agent",
                )),
            ));
        }
        let (model, mode, effort) = (made_of.model.clone(), made_of.mode, made_of.effort.clone());
        let chosen = Settings { model, mode, effort, ..Settings::default() };
        match self.session_configure(session.id.clone(), chosen).await {
            Ok(configured) => Ok((configured, None)),
            Err(unchosen) => Ok((session, Some(unchosen))),
        }
    }

    /// Sends the chat its first prompt, unless it couldn't be given the model, effort and mode picked, so one that's to
    /// plan doesn't start on it with full access. It goes to the chat only whole, so if a file can't be copied, it
    /// stays in the dialog.
    pub(super) async fn first_prompt(
        self: &Arc<Self>,
        session: Session,
        unchosen: Option<ApiError>,
        made_of: &NewWorkspaceDraftToKeep,
        files: &[Attachment],
        client_request_id: &ClientRequestId,
    ) -> (Session, Option<UnsentPrompt>, bool) {
        if !says_or_carries(&made_of.text, made_of.files.len()) {
            return (session, None, true);
        }
        if let Err(error) = self.copy_files(&session, files).await {
            return (session, Some(UnsentPrompt { error, in_composer: false }), false);
        }
        let sent = match unchosen {
            None => {
                let message = ClientMessageId::from(client_request_id.as_str());
                // Typed, in a chat that's only now made, so no device has its conversation.
                let prompt =
                    first_prompt_of(made_of).with_selection(protocol::prompt::ModelSelection::execution(&session));
                self.session_prompt(session.id.clone(), Some(message), prompt, None).await.map(drop)
            }
            Some(unchosen) => Err(unchosen),
        };
        let Err(error) = sent else { return (session, None, true) };
        let draft = DraftToKeep { text: made_of.text.clone(), files: made_of.files.clone(), ..Default::default() };
        // Typed as it's kept, since nothing else has been typed in a chat that's only now made.
        match self.session_draft(session.id.clone(), draft, None).await {
            Ok(kept) => (kept, Some(UnsentPrompt { error, in_composer: true }), true),
            Err(e) => {
                warn!(
                    name: "new_workspace.prompt_unkept",
                    session_id = %session.id,
                    error = %e,
                    "Couldn't keep a new workspace's first prompt in its composer"
                );
                (session, Some(UnsentPrompt { error, in_composer: false }), false)
            }
        }
    }

    pub(super) async fn copy_files(&self, session: &Session, files: &[Attachment]) -> Result<(), ApiError> {
        for file in files {
            let (session_id, id) = (session.id.clone(), file.id.clone());
            if self.blocking(move |store| store.attachment(&session_id, &id)).await?.is_some() {
                continue;
            }
            let Some(data) = self.attachment_files.read(&FileFor::NewWorkspace, &file.id).await? else {
                return Err(ApiError::new(ErrorCode::NotFound, format!("the hub no longer has {}", file.name)));
            };
            let (id, name, data) = (file.id.clone(), file.name.clone(), AttachmentBytes::new(data));
            let kept_for = FileFor::Session(session.id.clone());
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
            agent: made_of.agent,
            model: made_of.model.clone(),
            effort: made_of.effort.clone(),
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
