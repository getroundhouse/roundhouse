//! What the hub does before it answers an agent's start: what it refuses, and what it records.

use std::sync::Arc;

use protocol::attachment::Attachment;
use protocol::client::admin::ModelTarget;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{
    AgentKind, AskKey, Follow, FollowId, FollowOf, ProjectId, Repository, SessionId, StartedBy, ToldBy, Workspace,
    WorkspaceId,
};
use protocol::prompt::Prompt;
use protocol::worker::{StartWorkspace, WorkspaceStarted};
use providers::Provider;
use tracing::Instrument as _;

use super::super::super::{Hub, new_id};
use super::super::naming::Names;
use super::repositories;
use crate::attachment_files::FileFor;
use crate::hub::attachments::checked_files;
use crate::spans;
use crate::store::{PendingStart, StartRecorded, Store, WorkspacePlacement};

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
    /// A retry gets the same workspace even if the hub would refuse a new start.
    pub(crate) async fn start_workspace(
        self: &Arc<Self>,
        asking: &WorkspaceId,
        session: SessionId,
        mut asked: StartWorkspace,
    ) -> Result<WorkspaceStarted, ApiError> {
        if let Some(earlier) = self.previous_start(&session, &asked.key).await? {
            return Ok(earlier);
        }
        let project_id = match asked.project_id.take() {
            Some(id) => id,
            None => self.workspace(asking).await?.project_id,
        };
        let (repository, agent) = self.checked(&project_id, &asked).await?;
        let project = self.blocking(move |store| store.get_project(&project_id)).await?;
        let providers = self.providers();
        let (provider_name, provider) = providers.for_project(&project, asked.provider.as_ref())?;
        // Refused here, before anything is recorded, as the app's New workspace is.
        let (repository, placement) = self.workspace_on(&project.id, Some(&repository.id), provider.as_ref()).await?;
        let started_by = StartedBy::Session { session_id: session.clone(), call: asked.call.clone() };
        let workspace = self.unmade_workspace(&repository, provider_name, started_by).await?;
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
        let (start, kept, key) = (pending(&follow, &asked, agent, files), placement.clone(), asked.key.clone());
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
                return self.started_earlier(earlier).await;
            }
            Err(e) => {
                self.remove_start_files(&id).await;
                return Err(e);
            }
        };
        self.notify(HubNotice::Workspace(workspace.clone()));
        // An open follow told through the queue is work that goes on with no agent running.
        self.work_changed();
        self.announce_chat_of(&follow).await;
        let making =
            Making { repository, placement, workspace: workspace.clone(), names, base_ref: asked.base_ref, provider };
        let span = spans::workspace(&workspace.id);
        tokio::spawn(self.clone().make_started(making).instrument(span));
        Ok(WorkspaceStarted { workspace: Some(workspace), follow })
    }

    /// The repository `asked` names, and the agent its chat runs, once the agent offers what it asks for. Refused in
    /// words the agent can act on, as `start_workspace`'s tool says them.
    async fn checked(
        self: &Arc<Self>,
        project: &ProjectId,
        asked: &StartWorkspace,
    ) -> Result<(Repository, AgentKind), ApiError> {
        Prompt::carrying(asked.prompt.as_str(), asked.attachments.iter().collect()).check()?;
        checked_files(&asked.attachments)?;
        let agent = asked.agent.unwrap_or_else(|| self.new_chat_kind());
        let repository = repositories::named(&self.project_repositories(project).await?, asked.repository.as_deref())?;
        let target = ModelTarget::Repository { project: project.clone(), repository: repository.id.clone() };
        self.settings_for_start(agent, target, asked.model.clone(), asked.effort.clone(), asked.mode).await?;
        Ok((repository, agent))
    }

    pub(in crate::hub) async fn previous_start(
        self: &Arc<Self>,
        session: &SessionId,
        key: &AskKey,
    ) -> Result<Option<WorkspaceStarted>, ApiError> {
        let (owned, key) = (session.clone(), key.clone());
        let Some(earlier) = self.blocking(move |store| store.follow_of_key(&owned, &key)).await? else {
            return Ok(None);
        };
        self.started_earlier(earlier).await.map(Some)
    }

    /// The answer to an ask heard again, with the workspace as it is now, or `None` once it's gone.
    async fn started_earlier(self: &Arc<Self>, follow: Follow) -> Result<WorkspaceStarted, ApiError> {
        let workspace = match &follow.of {
            FollowOf::Start { workspace } => match self.workspace(workspace).await {
                Ok(workspace) => Some(workspace),
                Err(e) if e.code == ErrorCode::NotFound => None,
                Err(e) => return Err(e),
            },
            // A follow of something else under the same key, which no worker sends.
            FollowOf::PullRequests(_) | FollowOf::Chat { .. } | FollowOf::Unknown => {
                return Err(ApiError::new(ErrorCode::Conflict, "that key started something else"));
            }
        };
        Ok(WorkspaceStarted { workspace, follow })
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
        told_by: ToldBy::Queue,
        of: FollowOf::Start { workspace: workspace.id.clone() },
    }
}

/// What the start `follow` follows makes and sends, with `files` kept already.
fn pending(follow: &Follow, asked: &StartWorkspace, agent: AgentKind, files: Vec<Attachment>) -> PendingStart {
    PendingStart {
        follow_chat: asked.follow_chat,
        follow: follow.id.clone(),
        prompt: asked.prompt.clone(),
        files,
        agent,
        model: asked.model.clone(),
        effort: asked.effort.clone(),
        mode: asked.mode,
        session: None,
    }
}
