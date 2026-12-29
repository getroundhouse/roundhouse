//! What the hub does before it answers an agent's start: what it refuses, and what it records.

use std::sync::Arc;

use protocol::attachment::{Attachment, NewAttachment};
use protocol::capability::approvals::ModeChoice;
use protocol::client::{ApiError, HubNotice};
use protocol::model::{
    AskKey, Follow, FollowId, FollowOf, ProjectId, ProviderName, Repository, SessionId, StartedBy, Title, TitleSource,
    ToldBy, ToolUseId, Workspace, WorkspaceId,
};
use protocol::prompt::Prompt;
use providers::Provider;
use tracing::Instrument as _;

use super::super::super::{Hub, new_id};
use super::super::naming::Names;
use super::repositories;
use crate::attachment_files::FileFor;
use crate::hub::agents::{ChosenStart, StartModel};
use crate::hub::attachments::checked_files;
use crate::spans;
use crate::store::{PendingStart, StartRecorded, Store, WorkspacePlacement};

#[derive(Debug, PartialEq)]
pub(in crate::hub) struct StartWorkspace {
    pub(in crate::hub) follow_chat: bool,
    pub(in crate::hub) initial_title: Option<Title>,
    /// What the new chat's agent is sent, as the asking agent wrote it.
    pub(in crate::hub) prompt: String,
    /// The files the prompt carries, read from the asking worktree as they were when the agent called, which the hub
    /// keeps until it queues the prompt.
    pub(in crate::hub) attachments: Vec<NewAttachment>,
    /// The destination project. Defaults to the asking chat's project.
    pub(in crate::hub) project_id: Option<ProjectId>,
    /// One of the project's repositories, by its name or its ID. `None` in a project with one.
    pub(in crate::hub) repository: Option<String>,
    /// `None` for the mode a new chat starts in.
    pub(in crate::hub) mode: Option<ModeChoice>,
    /// What to start from, as git names it. `None` for the repository's default branch.
    pub(in crate::hub) base_ref: Option<String>,
    /// Where it runs, which the project must be able to use. `None` for the project's provider.
    pub(in crate::hub) provider: Option<ProviderName>,
    /// When the agent's CLI names its call, as Claude's does, which the workspace's `started_by` keeps.
    pub(in crate::hub) call: Option<ToolUseId>,
    pub(in crate::hub) key: AskKey,
}

/// What a start makes its workspace with, which goes on after the answer.
pub(super) struct Making {
    pub(super) repository: Repository,
    pub(super) placement: WorkspacePlacement,
    pub(super) workspace: Workspace,
    pub(super) names: Names,
    pub(super) base_ref: Option<String>,
    pub(super) provider: Arc<dyn Provider>,
}

impl Hub {
    /// Record the workspace and the caller's follow together before starting the worker.
    /// A retry gets the same follow even if the hub would refuse a new start.
    pub(in crate::hub) async fn start_workspace(
        self: &Arc<Self>,
        asking: &WorkspaceId,
        session: SessionId,
        mut asked: StartWorkspace,
        model: StartModel,
    ) -> Result<Follow, ApiError> {
        if let Some(earlier) = self.previous_start(&session, &asked.key).await? {
            return Ok(earlier);
        }
        let project_id = match asked.project_id.take() {
            Some(id) => id,
            None => self.workspace(asking).await?.project_id,
        };
        Prompt::carrying(asked.prompt.as_str(), asked.attachments.iter().collect()).check()?;
        checked_files(&asked.attachments)?;
        let repository =
            repositories::named(&self.project_repositories(&project_id).await?, asked.repository.as_deref())?;
        let project = self.blocking(move |store| store.get_project(&project_id)).await?;
        let providers = self.providers();
        let (provider_name, provider) = providers.for_project(&project, asked.provider.as_ref())?;
        let context =
            crate::hub::ModelContext::Project { project: project.id.clone(), provider: Some(provider_name.clone()) };
        let chosen = self.select_start(context, model, asked.mode).await?;
        // Refused here, before anything is recorded, as the app's New workspace is.
        let (repository, placement) = self.workspace_on(&project.id, Some(&repository.id), provider.as_ref()).await?;
        let started_by = StartedBy::Session { session_id: session.clone(), call: asked.call.clone() };
        let mut workspace = self.unmade_workspace(&repository, provider_name, started_by).await?;
        if let Some(title) = &asked.initial_title {
            workspace.title = Some(title.clone());
            workspace.title_source = TitleSource::Generated;
        }
        let follow = follow_of_start(asking, session, &asked, &workspace);
        let id = workspace.id.clone();
        let keeping = FileFor::Start(id.clone());
        let files = match self.keep_prompt_files(&keeping, std::mem::take(&mut asked.attachments)).await {
            Ok(files) => files,
            Err(e) => {
                self.remove_start_files(&id).await;
                return Err(e);
            }
        };
        let (start, kept, key) = (pending(&follow, &asked, chosen, files), placement.clone(), asked.key.clone());
        let recording =
            move |store: &Store, record: &Workspace| store.record_start(record, &kept, &start, &follow, &key);
        let mut names = Names::new(None);
        let recorded = self.insert_under_a_name(&project, &mut names, workspace, recording).await;
        let (workspace, follow) = match recorded {
            Ok(StartRecorded::Started { workspace, follow }) => (*workspace, follow),
            // Asked again while the first ask was being answered. The first's start keeps the files it wrote, so these
            // go.
            Ok(StartRecorded::Again(earlier)) => {
                self.remove_start_files(&id).await;
                return Ok(earlier);
            }
            Err(e) => {
                self.remove_start_files(&id).await;
                return Err(e);
            }
        };
        self.notify(HubNotice::Workspace(workspace.clone()));
        // A follow can send news even when the agent isn't running.
        self.work_changed();
        self.announce_chat_of(&follow).await;
        let span = spans::workspace(&workspace.id);
        let making = Making { repository, placement, workspace, names, base_ref: asked.base_ref, provider };
        tokio::spawn(self.clone().make_started(making).instrument(span));
        Ok(follow)
    }

    pub(in crate::hub) async fn previous_start(
        self: &Arc<Self>,
        session: &SessionId,
        key: &AskKey,
    ) -> Result<Option<Follow>, ApiError> {
        let (owned, key) = (session.clone(), key.clone());
        self.blocking(move |store| store.follow_of_key(&owned, &key)).await
    }
}

/// The asking chat's follow of the start of `workspace`.
fn follow_of_start(asking: &WorkspaceId, session: SessionId, asked: &StartWorkspace, workspace: &Workspace) -> Follow {
    Follow {
        id: FollowId::from(new_id()),
        session_id: session,
        workspace_id: asking.clone(),
        call: asked.call.clone(),
        started_at_ms: workspace.created_at_ms,
        ended: None,
        told_by: ToldBy::Prompt,
        of: FollowOf::Start { workspace: workspace.id.clone() },
    }
}

/// What the start `follow` follows makes and sends, with `files` kept already.
fn pending(follow: &Follow, asked: &StartWorkspace, chosen: ChosenStart, files: Vec<Attachment>) -> PendingStart {
    let ChosenStart { agent, settings, origin } = chosen;
    PendingStart {
        follow_chat: asked.follow_chat,
        initial_title: asked.initial_title.as_ref().map(ToString::to_string),
        follow: follow.id.clone(),
        prompt: asked.prompt.clone(),
        files,
        agent,
        model: Some(settings.model),
        effort: Some(settings.effort),
        speed: Some(settings.speed),
        origin: Some(origin),
        mode: asked.mode,
        session: None,
    }
}
