use std::sync::Arc;

use naming::{Names, name_taken, worktree_folder};
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{
    AgentKind, BranchName, Branches, ClientRequestId, GithubRepositoryName, Project, ProjectId, ProviderName,
    RecordKey, Repository, RepositoryId, Rev, SetupStatus, StartedBy, TitleSource, Workspace, WorkspaceId,
    WorkspaceStatus,
};
use protocol::worker::{PrepareWorkspace, WorkspaceReady};
use providers::Provider;
use tracing::{error, warn};

use super::super::ready::ReadyWorkspace;
use super::super::{Hub, new_id};
use super::naming;
use crate::error::internal;
use crate::store::{Made, Store, StoreError, WorkspacePlacement};

pub(in crate::hub) struct WorkspaceToMake {
    /// Image setup leaves this to the hub and can replay with only its request ID.
    pub workspace_id: Option<WorkspaceId>,
    pub project_id: ProjectId,
    pub section: Option<protocol::model::SectionId>,
    pub repository_id: Option<RepositoryId>,
    pub name: Option<String>,
    pub base_ref: Option<String>,
    pub client_request_id: Option<ClientRequestId>,
    pub provider: Option<ProviderName>,
}

impl Hub {
    #[cfg(test)]
    pub(crate) async fn workspace_create(
        self: &Arc<Self>,
        project_id: protocol::model::ProjectId,
        name: Option<String>,
        base_ref: Option<String>,
        client_request_id: Option<ClientRequestId>,
    ) -> Result<Workspace, ApiError> {
        self.make_workspace(project_id, None, name, base_ref, client_request_id, None).await
    }

    /// On the project's provider.
    #[cfg(test)]
    pub(crate) async fn make_workspace(
        self: &Arc<Self>,
        project_id: protocol::model::ProjectId,
        repository_id: Option<protocol::model::RepositoryId>,
        name: Option<String>,
        base_ref: Option<String>,
        client_request_id: Option<ClientRequestId>,
        first_chat: Option<AgentKind>,
    ) -> Result<Workspace, ApiError> {
        let request = WorkspaceToMake {
            workspace_id: None,
            project_id,
            repository_id,
            name,
            base_ref,
            client_request_id,
            provider: None,
            section: None,
        };
        self.make_workspace_on(request, first_chat).await
    }

    /// The first chat runs `first_chat`, if it names one, whoever asks for that chat.
    pub(in crate::hub) async fn make_workspace_on(
        self: &Arc<Self>,
        request: WorkspaceToMake,
        first_chat: Option<AgentKind>,
    ) -> Result<Workspace, ApiError> {
        let WorkspaceToMake {
            workspace_id,
            project_id,
            repository_id,
            name,
            base_ref,
            client_request_id,
            section,
            provider: chosen,
        } = request;
        if let Some(made) = self.made_earlier(client_request_id.as_ref()).await? {
            return under_the_id_asked_for(made, workspace_id.as_ref());
        }
        let project = self.blocking(move |store| store.get_project(&project_id)).await?;
        if let Some(name) = &name
            && !crate::names::is_valid(name)
        {
            return Err(ApiError::new(ErrorCode::InvalidRequest, format!("{name} isn't a valid workspace name")));
        }
        let providers = self.providers();
        let (provider_name, provider) = providers.for_project(&project, chosen.as_ref())?;
        // Resolve the placement (and refuse an unknown environment or missing remote address) before recording a
        // workspace or asking the provider for an instance.
        let (repository, placement) = self.workspace_on(&project.id, repository_id.as_ref(), provider.as_ref()).await?;
        let mut names = Names::new(name);
        let recorded = self.record_new_workspace(
            (&project, &repository),
            (provider_name, &placement),
            section,
            &mut names,
            (workspace_id.clone(), client_request_id),
            first_chat,
        );
        let workspace = match recorded.await? {
            Made::New(workspace) => workspace,
            // Sent again while the first request was making it.
            Made::Earlier(made) => return under_the_id_asked_for(made, workspace_id.as_ref()),
        };
        let made = self
            .prepare_new_workspace(&repository, &placement, workspace.clone(), &mut names, base_ref, provider.as_ref())
            .await;
        if let Err(e) = &made {
            self.discard_workspace(&workspace, provider.as_ref(), &e.message).await;
        }
        made
    }

    /// Announced at once, before the fetch, which can take a while, so every client can show it on its way. Before
    /// it's announced, the hub takes `first_chat` as what its first chat runs.
    pub(super) async fn record_new_workspace(
        &self,
        (project, repository): (&Project, &Repository),
        (provider_name, placement): (&ProviderName, &WorkspacePlacement),
        section: Option<protocol::model::SectionId>,
        names: &mut Names,
        (workspace_id, client_request_id): (Option<WorkspaceId>, Option<ClientRequestId>),
        first_chat: Option<AgentKind>,
    ) -> Result<Made<Workspace>, ApiError> {
        let id = workspace_id.unwrap_or_else(|| new_id().into());
        let workspace = self.unmade_workspace(id, repository, provider_name, StartedBy::Person).await?;
        let placement = placement.clone();
        let inserting = move |store: &Store, record: &Workspace| {
            store.insert_workspace_in(record, &placement, client_request_id.as_ref(), section.as_ref())
        };
        let made = self.insert_under_a_name(project, names, workspace, inserting).await?;
        if let Made::New(made) = &made {
            if let Some(agent) = first_chat {
                self.first_chats.lock().insert(made.id.clone(), agent);
            }
            self.notify(HubNotice::Workspace(made.clone()));
        }
        Ok(made)
    }

    /// A new workspace of `repository`'s, being made, before it's named.
    pub(super) async fn unmade_workspace(
        &self,
        id: WorkspaceId,
        repository: &Repository,
        provider_name: &ProviderName,
        started_by: StartedBy,
    ) -> Result<Workspace, ApiError> {
        let now = self.now_ms();
        Ok(Workspace {
            id,
            repository_id: Some(repository.id.clone()),
            project_id: repository.project_id.clone(),
            name: String::new(),
            branch: BranchName::from(""),
            base_ref: None,
            path: None,
            status: WorkspaceStatus::Creating,
            provider: provider_name.clone(),
            instance_id: new_id().into(),
            created_at_ms: now,
            // Making it is the first thing the person did in it, if they made it.
            user_active_at_ms: started_by.is_person().then_some(now),
            started_by,
            archived_at_ms: None,
            setup: SetupStatus::NotStarted,
            port_base: self.blocking(Store::next_port_base).await?,
            rev: Rev::default(),
            title: None,
            title_source: TitleSource::FirstLine,
            pull_request_link: None,
            comment_draft: None,
            pull_request_branch: None,
        })
    }

    /// Records `workspace` under the next of `names` that `insert` finds free in `project`, as `insert` returns `None`
    /// for a name another workspace there has.
    pub(super) async fn insert_under_a_name<T: Send + 'static>(
        &self,
        project: &Project,
        names: &mut Names,
        mut workspace: Workspace,
        insert: impl Fn(&Store, &Workspace) -> Result<Option<T>, StoreError> + Clone + Send + 'static,
    ) -> Result<T, ApiError> {
        let mut taken = None;
        while let Some(name) = names.next(self, &project.id).await? {
            (workspace.name, workspace.branch) = (name.clone(), crate::names::start_branch(&name));
            let (record, insert) = (workspace.clone(), insert.clone());
            match self.blocking(move |store| insert(store, &record)).await? {
                Some(inserted) => return Ok(inserted),
                None => taken = Some(name_taken(&name, project)),
            }
        }
        Err(taken.unwrap_or_else(|| internal("no names were tried")))
    }

    /// A name git already has is refused before anything is fetched, so the workspace tries the next of `names` in
    /// place, keeping its ID, its instance and worker, since an instance is known only by its ID.
    pub(super) async fn prepare_new_workspace(
        self: &Arc<Self>,
        repository: &Repository,
        placement: &WorkspacePlacement,
        mut workspace: Workspace,
        names: &mut Names,
        base_ref: Option<String>,
        provider: &dyn Provider,
    ) -> Result<Workspace, ApiError> {
        let image = self.make_workspace_instance(&workspace, provider).await?;
        let link = self.ensure_worker(&workspace.id).await?;
        let reply = loop {
            let prepare = PrepareWorkspace {
                repo_name: repository.name.clone(),
                source: placement.source.clone(),
                workspace_name: workspace.name.clone(),
                branch: workspace.branch.clone(),
                base_ref: base_ref.clone(),
                folder: worktree_folder(placement),
            };
            let asked = match self.refuse_a_name_git_has(&link, repository, placement, &workspace.name, names).await {
                Ok(()) => link.call(prepare).await,
                Err(refused) => Err(refused),
            };
            match asked {
                Err(e) if e.code == ErrorCode::NameTaken => {
                    workspace = self.rename_unready(workspace, names, e).await?;
                }
                asked => break asked?,
            }
        };
        // Where the repository's default branch is, which the workspace's branch is at if it started there.
        let on = reply.branches.as_ref().and_then(Branches::checked_out).filter(|_| base_ref.is_none());
        let default_tip = on.map(|on| on.tip.clone());
        let WorkspaceReady { path, branch, base_ref, warnings, branches } = reply;
        for warning in &warnings {
            warn!(
                name: "workspace.made_with_warning",
                workspace_id = %workspace.id,
                warning,
                "A workspace was made with a warning"
            );
        }
        let id = workspace.id.clone();
        // Before it's ready on the record, since the reads nobody asks for start at once on a ready one with no
        // schedule.
        self.nothing_to_read_yet(&id);
        let ready = self.committing(move |store| store.workspace_ready(&id, &path, &branch, &base_ref)).await?;
        let ready = ReadyWorkspace::new(ready)?;
        // Before it's announced, so a client is told which branch it's on as it's ready.
        if let Some(branches) = branches {
            self.branches_known(ready.id(), branches).await;
        }
        self.notify(HubNotice::Workspace(ready.workspace().clone()));
        // Once it's announced, so what the watch sees comes after.
        self.watches_changed(ready.id());
        self.renew_base_image(ready.workspace(), image.as_ref(), default_tip.as_ref()).await;
        self.start_setup(ready).await
    }

    /// Its making failed for `why`, which the agent that started it, if one did, is told.
    pub(in super::super) async fn discard_workspace(
        self: &Arc<Self>,
        workspace: &Workspace,
        provider: &dyn Provider,
        why: &str,
    ) {
        let id = &workspace.id;
        self.first_chats.lock().remove(id);
        self.close_worker(workspace, provider).await;
        if let Err(e) = self.destroy_instance(provider, &workspace.instance_id).await {
            warn!(
                name: "workspace.failed_uncleaned",
                workspace_id = %id,
                error = %e,
                "Couldn't clean up a failed workspace"
            );
        }
        let (owned, why) = (id.clone(), why.to_string());
        match self.blocking(move |store| store.discard_workspace(&owned, &why)).await {
            Ok((rev, told)) => {
                if let Some(rev) = rev {
                    self.notify(HubNotice::Removed { record: RecordKey::Workspace { id: id.clone() }, rev });
                }
                self.after_judging(told).await;
            }
            Err(e) => {
                return error!(
                    name: "workspace.failed_unremoved",
                    workspace_id = %id,
                    error = %e,
                    "Couldn't remove a failed workspace"
                );
            }
        }
        self.workspace_observations_gone(id).await;
    }

    pub(crate) async fn repo_of(&self, workspace: &Workspace) -> Result<Repository, ApiError> {
        let project_id = workspace.project_id.clone();
        let repository_id = workspace.repository_id.clone();
        self.blocking(move |store| store.repository_in(&project_id, repository_id.as_ref())).await
    }

    pub(crate) async fn github_repository_of(
        &self,
        workspace: &Workspace,
    ) -> Result<Option<GithubRepositoryName>, ApiError> {
        Ok(self.github_name_of(&self.repo_of(workspace).await?))
    }

    pub(crate) async fn announce_workspace(&self, id: &WorkspaceId) {
        match self.workspace(id).await {
            Ok(workspace) => self.notify(HubNotice::Workspace(workspace)),
            Err(e) => {
                error!(
                    name: "workspace.change_untold",
                    workspace_id = %id,
                    error = %e,
                    "Couldn't announce a change to a workspace"
                );
            }
        }
    }

    pub(crate) async fn workspace_list(&self, include_archived: bool) -> Result<Vec<Workspace>, ApiError> {
        self.blocking(move |store| store.list_workspaces(include_archived)).await
    }
}

/// A client may be showing the workspace under the ID it chose, so a reply never names another.
fn under_the_id_asked_for(made: Workspace, chosen: Option<&WorkspaceId>) -> Result<Workspace, ApiError> {
    if chosen.is_some_and(|id| *id != made.id) {
        return Err(ApiError::new(ErrorCode::Conflict, "this request already made a workspace with another ID"));
    }
    Ok(made)
}
