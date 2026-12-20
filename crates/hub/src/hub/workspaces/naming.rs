use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{Project, ProjectId, Repository, Workspace};
use protocol::provider::{WorkerEnvironment, WorkerFilesystem, WorkerMachines};
use protocol::worker::{NamesGitHas, NamesGitHasReply, WorktreeFolder};

use crate::hub::Hub;
use crate::names::Picked;
use crate::store::WorkspacePlacement;
use crate::worker_link::WorkerLink;

/// Where a provider says each workspace has its own machine, a workspace's worktree is its repository's folder, at the
/// same path as the worktree of every other workspace of that repository. Anywhere else the repository's workspaces are
/// side by side, each in a folder of its name. So are workspaces that share the hub's filesystem, whatever their
/// provider says of machines, since the hub's other workspaces are there.
pub(super) fn worktree_folder(placement: &WorkspacePlacement) -> WorktreeFolder {
    let WorkerEnvironment { filesystem, machines, .. } = placement.environment;
    if machines == WorkerMachines::PerWorkspace && filesystem == WorkerFilesystem::Separate {
        WorktreeFolder::Repository
    } else {
        WorktreeFolder::Workspace
    }
}

/// The first name can be one git has, which the hub learns only once the workspace's worker is up, and one picked after
/// that can still be taken by the time its worktree is made.
pub(super) struct Names {
    chosen: Option<String>,
    left: usize,
    last: Option<Picked>,
    /// Lowercased, since git's names count whatever their case.
    git_has: Vec<String>,
}

impl Names {
    pub(super) fn new(chosen: Option<String>) -> Self {
        let left = if chosen.is_some() { 1 } else { 8 };
        Self { chosen, left, last: None, git_has: Vec::new() }
    }

    /// `None` once there are no tries left.
    pub(super) async fn next(&mut self, hub: &Hub, project_id: &ProjectId) -> Result<Option<String>, ApiError> {
        let Some(left) = self.left.checked_sub(1) else { return Ok(None) };
        self.left = left;
        if let Some(name) = &self.chosen {
            return Ok(Some(name.clone()));
        }
        let picked = hub.next_name(project_id, &self.git_has, self.last).await?;
        self.last = Some(picked);
        Ok(Some(picked.to_string()))
    }
}

pub(in crate::hub) fn name_taken(name: &str, project: &Project) -> ApiError {
    ApiError::new(ErrorCode::NameTaken, format!("{name} is already taken in {}", project.name))
}

impl Hub {
    async fn next_name(
        &self,
        project_id: &ProjectId,
        git_has: &[String],
        last: Option<Picked>,
    ) -> Result<Picked, ApiError> {
        let owned = project_id.clone();
        let mut taken = self.blocking(move |store| store.names_in_project(&owned)).await?;
        taken.extend_from_slice(git_has);
        Ok(match last {
            None => Picked::new(&taken, fastrand::usize(..)),
            Some(last) => last.next(&taken),
        })
    }

    /// A new workspace's worker is always the hub's own build, so it can say.
    pub(super) async fn refuse_a_name_git_has(
        &self,
        link: &WorkerLink,
        repository: &Repository,
        placement: &WorkspacePlacement,
        name: &str,
        names: &mut Names,
    ) -> Result<(), ApiError> {
        let (source, folder) = (placement.source.clone(), worktree_folder(placement));
        let asking = NamesGitHas { repo_name: repository.name.clone(), source, folder };
        let NamesGitHasReply { names: said } = link.call(asking).await?;
        names.git_has = said.iter().map(|had| had.to_ascii_lowercase()).collect();
        if names.git_has.contains(&name.to_ascii_lowercase()) {
            let taken = format!(
                "{name} is taken: git has a branch, a folder of branches, a remote or a directory by it, or a remote's \
                 HEAD, in {}",
                repository.name
            );
            return Err(ApiError::new(ErrorCode::NameTaken, taken));
        }
        Ok(())
    }

    /// Fails with `refused`, what refused the name it has, once there are none left to try.
    pub(super) async fn rename_unready(
        &self,
        workspace: Workspace,
        names: &mut Names,
        mut refused: ApiError,
    ) -> Result<Workspace, ApiError> {
        while let Some(name) = names.next(self, &workspace.project_id).await? {
            let (id, new_name, branch) = (workspace.id.clone(), name.clone(), crate::names::start_branch(&name));
            match self.blocking(move |store| store.rename_unready_workspace(&id, &new_name, &branch)).await? {
                Some(renamed) => {
                    self.notify(HubNotice::Workspace(renamed.clone()));
                    return Ok(renamed);
                }
                None => refused = ApiError::new(ErrorCode::NameTaken, format!("{name} is already taken")),
            }
        }
        Err(refused)
    }
}
