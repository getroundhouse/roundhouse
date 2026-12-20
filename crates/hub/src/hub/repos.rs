//! Adding and listing repositories.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{Repo, RepoId, Workspace, WorkspaceStatus};
use protocol::worker::RepairCheckout;

use super::ready::ReadyWorkspace;

use super::{Hub, new_id};
use crate::store::{Store, now_ms};

fn find_repo_root(path: &Path) -> Result<PathBuf, ApiError> {
    let canonical = path
        .canonicalize()
        .map_err(|e| ApiError::new(ErrorCode::InvalidRequest, format!("{}: {e}", path.display())))?;
    canonical.ancestors().find(|dir| dir.join(".git").exists()).map(Path::to_path_buf).ok_or_else(|| {
        ApiError::new(ErrorCode::InvalidRequest, format!("{} isn't in a git repository", path.display()))
    })
}

impl Hub {
    /// Adds the repository whose checkout `path` is in, and has a worker on this machine read its address, as
    /// [`Hub::read_repo_urls_here`] says. Adding it again returns the first record, and reads its address again.
    pub(crate) async fn repo_add(self: &Arc<Self>, path: String) -> Result<Repo, ApiError> {
        let root = find_repo_root(Path::new(&path))?;
        let name = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, format!("{path} has no directory name")))?;
        let (id, checkout) = (RepoId::from(new_id()), root.to_string_lossy().into_owned());
        let repo = self.blocking(move |store| store.add_repo(&id, &name, &checkout, now_ms())).await?;
        self.notify(HubNotice::Repo(repo.clone()));
        self.read_repo_urls_here().await;
        Ok(repo)
    }

    /// Reconnects the original project with its workspaces and chats. Only the worker runs git, and only a
    /// checkout whose old path is gone can move. Refresh the watches which started with broken worktree links.
    pub(crate) async fn repo_reconnect(self: &Arc<Self>, id: RepoId, path: String) -> Result<Repo, ApiError> {
        let key = id.clone();
        let repo = self.blocking(move |store| store.get_repo(&key)).await?;
        let Some(old) = repo.origin.checkout() else {
            return Err(ApiError::new(ErrorCode::Conflict, "the project has no local checkout"));
        };
        let root = find_repo_root(Path::new(&path))?;
        let new = root.to_string_lossy().into_owned();
        if new == old {
            return Ok(repo);
        }
        if Path::new(old).try_exists().map_err(|e| ApiError::new(ErrorCode::Unavailable, e.to_string()))? {
            return Err(ApiError::new(ErrorCode::Conflict, format!("the project is still at {old}")));
        }
        if self.repo_list().await?.iter().any(|other| other.origin.checkout() == Some(new.as_str())) {
            return Err(ApiError::new(ErrorCode::Conflict, "that checkout already belongs to another project"));
        }
        let mut local = self.workspace_list(true).await?;
        local.retain(|w| w.repo_id == id && w.provider.is_local());
        if local.iter().any(|w| !matches!(w.status, WorkspaceStatus::Ready | WorkspaceStatus::Archived)) {
            return Err(ApiError::new(ErrorCode::Conflict, "wait for the project's workspace change to finish"));
        }
        let worktrees = self.paths_to_repair(&local).await?;
        let repair = RepairCheckout { path: new.clone(), url: repo.origin.url().cloned(), worktrees };
        self.repair_checkout(repair, &local).await?;
        let previous = old.to_owned();
        let changed = self
            .blocking(move |store| store.reconnect_repo(&id, &previous, &new))
            .await?
            .ok_or_else(|| ApiError::new(ErrorCode::Conflict, "the project or checkout changed during reconnect"))?;
        self.notify(HubNotice::Repo(changed.clone()));
        self.read_repo_urls_here().await;
        for workspace in local {
            if let Ok(ready) = ReadyWorkspace::new(workspace)
                && let Some(link) = self.existing_worker(ready.id())
            {
                self.watch_branches(&ready, &link).await;
            }
        }
        Ok(changed)
    }

    async fn paths_to_repair(&self, local: &[Workspace]) -> Result<Vec<String>, ApiError> {
        let ready: Vec<_> = local
            .iter()
            .filter(|w| w.status == WorkspaceStatus::Ready)
            .map(|w| (w.id.clone(), w.path.clone()))
            .collect();
        self.blocking(move |store| {
            let mut paths = Vec::new();
            for (id, path) in ready {
                paths.extend(path);
                paths.extend(store.children_of(&id)?.into_iter().map(|child| child.path));
            }
            Ok(paths)
        })
        .await
    }

    async fn repair_checkout(self: &Arc<Self>, repair: RepairCheckout, local: &[Workspace]) -> Result<(), ApiError> {
        if let Some(link) = self.worker_here().await {
            return link.call(repair).await;
        }
        // A project that's never had a workspace has no links to repair. As for Add, the first local worker
        // will read its origin.
        let Some(workspace) = local.first() else { return Ok(()) };
        let held = self.worker_to_read(&workspace.id).await?;
        let link = held.link().clone();
        let answer = link.call(repair).await;
        drop(held);
        self.stop_worker_only_read(workspace, &link).await;
        answer
    }

    pub(crate) async fn repo_list(&self) -> Result<Vec<Repo>, ApiError> {
        self.blocking(Store::list_repos).await
    }
}
