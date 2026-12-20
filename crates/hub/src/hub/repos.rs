use std::path::{Path, PathBuf};

use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::Repository;

use super::Hub;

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
}
