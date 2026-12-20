use std::io;
use std::path::{Path, PathBuf};

use private_files::managed_clones;
use protocol::model::{InstanceId, ProjectId};
use protocol::worker::RepoSource;
use providers::ProviderError;
use providers::local::LocalFolders;

use super::folders;
use crate::store::{CloneLocation, LocalPlacement, Store, StoreError};

/// Older workspaces and workers that don't serve a workspace keep the original launch arguments.
pub(crate) fn for_worker(store: &Store, id: &InstanceId, legacy: &Path) -> Result<Option<LocalFolders>, ProviderError> {
    let Some(placement) = store.local_placement(id).map_err(storage_error)? else { return Ok(None) };
    let root = &placement.root;
    let workspaces = folders::workspaces(root, placement.default_workspaces.as_deref())
        .map_err(|e| ProviderError::io(format!("opening Local storage in {}", root.display()), e))?;
    let clones = match &placement.source {
        RepoSource::ProjectClone { project_id, url } => clone_root(store, id, &placement, project_id, url, legacy)?,
        RepoSource::Checkout { .. } | RepoSource::Clone { .. } => legacy.to_owned(),
    };
    Ok(Some(LocalFolders { workspaces, clones, temporary: root.join("tmp") }))
}

fn clone_root(
    store: &Store,
    id: &InstanceId,
    placement: &LocalPlacement,
    project: &ProjectId,
    url: &str,
    legacy: &Path,
) -> Result<PathBuf, ProviderError> {
    let location = if let Some(saved) = store.clone_location(project, url).map_err(storage_error)? {
        saved
    } else {
        // A clone can predate the setting and outlive its last workspace.
        let old = clone_path(legacy, project, url);
        let exists = old.try_exists().map_err(|e| ProviderError::io(format!("checking {}", old.display()), e))?;
        let first = if exists { CloneLocation::Legacy } else { CloneLocation::Folder(placement.root.clone()) };
        store.reserve_clone(id, project, url, first).map_err(storage_error)?
    };
    let CloneLocation::Folder(root) = location else { return Ok(legacy.to_owned()) };
    let path = root.join("clones");
    let default = placement.default_workspaces.is_some() && placement.root == root;
    folders::clones(&path, default).map_err(|e| {
        ProviderError::io(
            format!("This project uses a clone in {}. Reconnect its drive and try again.", path.display()),
            e,
        )
    })?;
    Ok(path)
}

fn clone_path(clones: &Path, project: &ProjectId, url: &str) -> PathBuf {
    clones.join(managed_clones::project(project.as_str())).join(managed_clones::name(url))
}

/// The worker has stopped. A successful fetch can precede a failed checkout or a hub restart.
/// Release the reservation only if the drive is here and the worker left no finished clone.
pub(crate) fn instance_destroyed(store: &Store, id: &InstanceId) -> Result<(), StoreError> {
    if let Some(start) = store.starting_clone(id)? {
        let clones = start.root.join("clones");
        let path = clone_path(&clones, &start.project, &start.url);
        if !matches!(path.try_exists(), Ok(false)) || !start.root.is_dir() {
            store.keep_clone(id)?;
        }
    }
    store.instance_destroyed(id)
}

fn storage_error(e: StoreError) -> ProviderError {
    ProviderError::io("reading Local storage", io::Error::other(e))
}

#[cfg(test)]
mod tests {
    use protocol::model::{Workspace, WorkspaceStatus};
    use protocol::provider::WorkerEnvironment;

    use super::*;
    use crate::store::WorkspacePlacement;
    use crate::store::tests::store_with_session;

    #[test]
    fn concurrent_first_starts_share_one_clone_until_the_last_worker_stops() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let legacy = dir.path().join("legacy");
        let first = dir.path().join("one");
        let second = dir.path().join("two");
        store.local_defaults(&first.join("workspaces")).unwrap();
        let start = |id: &str| {
            let workspace = Workspace { status: WorkspaceStatus::Creating, ..protocol::fixtures::workspace(id) };
            let placement = WorkspacePlacement {
                source: RepoSource::ProjectClone { project_id: "r".into(), url: "repo".into() },
                environment: WorkerEnvironment::HUB_MACHINE,
            };
            store.insert_workspace(&workspace, &placement, None).unwrap().unwrap();
            for_worker(&store, &workspace.instance_id, &legacy).unwrap().unwrap()
        };

        let original = start("a");
        store.local_defaults(&second.join("workspaces")).unwrap();
        let concurrent = start("b");
        assert_eq!(concurrent.workspaces, second.join("workspaces"));
        assert_eq!(concurrent.clones, original.clones);
        assert!(!second.join("clones").exists());
        instance_destroyed(&store, &"a".into()).unwrap();
        assert_eq!(start("c").clones, original.clones);

        // A restart discards the workspaces first. The workers can still finish a fetch until stopped.
        store.take_unfinished_workspaces().unwrap();
        for id in ["b", "c"] {
            instance_destroyed(&store, &id.into()).unwrap();
        }
        let retry = start("d");
        assert_eq!(retry.clones, second.join("clones"));

        // Git finished cloning but the worker failed before it could make the worktree.
        std::fs::create_dir_all(clone_path(&retry.clones, &"r".into(), "repo")).unwrap();
        instance_destroyed(&store, &"d".into()).unwrap();
        store.local_defaults(&first.join("workspaces")).unwrap();
        assert_eq!(start("e").clones, retry.clones);
    }
}
