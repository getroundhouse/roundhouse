use std::path::{Path, PathBuf};
use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{Project, ProjectId, Repository};

use super::{Hub, new_id};
use crate::store::Store;

pub(super) fn find_repo_root(path: &Path) -> Result<PathBuf, ApiError> {
    let (canonical, root) = folder_and_root(path)?;
    root.ok_or_else(|| {
        ApiError::new(ErrorCode::InvalidRequest, format!("{} isn't in a git repository", canonical.display()))
    })
}

pub(super) fn folder_and_root(path: &Path) -> Result<(PathBuf, Option<PathBuf>), ApiError> {
    let canonical = path
        .canonicalize()
        .map_err(|e| ApiError::new(ErrorCode::InvalidRequest, format!("{}: {e}", path.display())))?;
    if !canonical.is_dir() {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "Choose a folder."));
    }
    for dir in canonical.ancestors() {
        match dir.join(".git").symlink_metadata() {
            Ok(_) => return Ok((canonical.clone(), Some(dir.to_path_buf()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(ApiError::new(ErrorCode::InvalidRequest, e.to_string())),
        }
    }
    Ok((canonical, None))
}

impl Hub {
    /// Adding it again returns the first record, and reads its address again.
    pub(crate) async fn repo_add(self: &Arc<Self>, path: String) -> Result<Project, ApiError> {
        let root = find_repo_root(Path::new(&path))?;
        let name = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, format!("{path} has no directory name")))?;
        let (id, checkout) = (ProjectId::from(new_id()), root.to_string_lossy().into_owned());
        let project = self
            .blocking(move |store| store.add_project(&id, &new_id().into(), &name, &checkout, store.clock().now_ms()))
            .await?;
        self.announce_added_project(&project).await?;
        self.read_repo_urls_here().await;
        Ok(project)
    }

    pub(super) async fn announce_added_project(&self, project: &Project) -> Result<(), ApiError> {
        let id = project.id.clone();
        let repository = self.blocking(move |store| store.repository_in(&id, None)).await?;
        self.notify(HubNotice::Repository(repository));
        self.notify(HubNotice::Project(project.clone()));
        Ok(())
    }

    pub(super) async fn announce_repository(&self, repository: Repository) {
        let project_id = repository.project_id.clone();
        self.notify(HubNotice::Repository(repository));
        match self.blocking(move |store| store.get_project(&project_id)).await {
            Ok(project) => self.notify(HubNotice::Project(project)),
            Err(e) => {
                tracing::warn!(name: "project.unread", error=e.message, "Couldn't read the project for older clients");
            }
        }
    }

    pub(crate) async fn project_list(&self) -> Result<protocol::client::records::Projects, ApiError> {
        self.blocking(Store::list_project_records).await
    }
}
