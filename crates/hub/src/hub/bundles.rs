//! Archived git state for workspaces whose provider destroys repository clones on archive. The `<id>.json` metadata
//! is written after the `<id>.bundle` bytes, as the commit marker.

use std::collections::{HashMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use parking_lot::Mutex;
use protocol::client::ApiError;
use protocol::model::{BranchName, CommitId, WorkspaceId, WorkspaceStatus};
use protocol::paths::file_name_id;
use protocol::worker::{ArchivedBranch, ArchivedBundle, ArchivedGit};
use serde::{Deserialize, Serialize};
use tracing::warn;

use super::{Hub, new_id, off_thread};
use crate::error::{JsonProblem, internal};
use crate::lasting;

enum Backing {
    Disk(PathBuf),
    Memory(Mutex<HashMap<WorkspaceId, (ArchivedGit, SystemTime)>>),
}

pub(crate) struct ArchiveBundles {
    backing: Backing,
}

impl ArchiveBundles {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self { backing: Backing::Disk(dir) }
    }

    pub(crate) fn in_memory() -> Self {
        Self { backing: Backing::Memory(Mutex::new(HashMap::new())) }
    }

    fn paths(dir: &Path, id: &WorkspaceId) -> Result<(PathBuf, PathBuf), ApiError> {
        let safe = file_name_id("a workspace's", id.as_str())?;
        Ok((dir.join(format!("{safe}.json")), dir.join(format!("{safe}.bundle"))))
    }

    async fn save(&self, id: &WorkspaceId, archived: &ArchivedGit) -> Result<(), ApiError> {
        file_name_id("a workspace's", id.as_str())?;
        match &self.backing {
            Backing::Disk(dir) => save_on_disk(dir, id, archived).await,
            Backing::Memory(kept) => {
                kept.lock().insert(id.clone(), (archived.clone(), SystemTime::now()));
                Ok(())
            }
        }
    }

    async fn load(&self, id: &WorkspaceId) -> Result<Option<ArchivedGit>, ApiError> {
        file_name_id("a workspace's", id.as_str())?;
        match &self.backing {
            Backing::Disk(dir) => {
                let (meta_path, bundle_path) = Self::paths(dir, id)?;
                let owned = id.clone();
                off_thread(move || load_stored(&owned, &meta_path, &bundle_path)).await
            }
            Backing::Memory(kept) => Ok(kept.lock().get(id).map(|(archived, _)| archived.clone())),
        }
    }

    async fn has(&self, id: &WorkspaceId) -> bool {
        if file_name_id("a workspace's", id.as_str()).is_err() {
            return false;
        }
        match &self.backing {
            Backing::Disk(dir) => {
                let Ok((meta_path, _)) = Self::paths(dir, id) else { return false };
                off_thread(move || Ok::<_, ApiError>(meta_path.exists())).await.unwrap_or(false)
            }
            Backing::Memory(kept) => kept.lock().contains_key(id),
        }
    }

    async fn remove(&self, id: &WorkspaceId) -> Result<(), ApiError> {
        file_name_id("a workspace's", id.as_str())?;
        match &self.backing {
            Backing::Disk(dir) => {
                let (meta_path, bundle_path) = Self::paths(dir, id)?;
                let owned = id.clone();
                off_thread(move || {
                    remove_if_present(&meta_path)
                        .map_err(|e| internal(format!("removing archive metadata for {owned}: {e}")))?;
                    remove_if_present(&bundle_path)
                        .map_err(|e| internal(format!("removing archive bundle for {owned}: {e}")))
                })
                .await
            }
            Backing::Memory(kept) => {
                kept.lock().remove(id);
                Ok(())
            }
        }
    }

    async fn tidy(&self, keep: HashSet<String>, started_at: SystemTime) -> Result<(), ApiError> {
        match &self.backing {
            Backing::Disk(dir) => {
                let dir = dir.clone();
                off_thread(move || {
                    remove_stale_bundles(&dir, &keep, started_at)
                        .map_err(|e| internal(format!("tidying archive bundles failed: {e}")))
                })
                .await
            }
            Backing::Memory(kept) => {
                kept.lock().retain(|id, (_, saved_at)| *saved_at >= started_at || keep.contains(id.as_str()));
                Ok(())
            }
        }
    }
}

async fn save_on_disk(dir: &Path, id: &WorkspaceId, archived: &ArchivedGit) -> Result<(), ApiError> {
    let (meta_path, bundle_path) = ArchiveBundles::paths(dir, id)?;
    let dir = dir.to_path_buf();
    let stored = StoredArchive {
        branches: archived
            .branches
            .iter()
            .map(|b| StoredBranch {
                name: b.name.clone(),
                commit: b.commit.clone(),
                origin_branch: b.origin_branch.clone(),
            })
            .collect(),
        has_bundle: archived.bundle.is_some(),
        bundle_omitted: archived.bundle_omitted,
    };
    let meta_bytes =
        serde_json::to_vec(&stored).map_err(|e| internal(format!("encoding archived git metadata for {id}: {e}")))?;
    let bundle_bytes = archived.bundle.as_ref().map(|b| b.as_slice().to_vec());
    let (tmp_bundle, tmp_meta) = (
        dir.join(format!(".{}.{}.bundle.tmp", id.as_str(), new_id())),
        dir.join(format!(".{}.{}.json.tmp", id.as_str(), new_id())),
    );
    let owned = id.clone();
    off_thread(move || {
        lasting::create_dir_all(&dir)
            .map_err(|e| internal(format!("creating archive bundle directory for {owned}: {e}")))?;
        match bundle_bytes {
            Some(bytes) => write_atomic(&dir, &tmp_bundle, &bundle_path, &bytes)
                .map_err(|e| internal(format!("saving archive bundle for {owned}: {e}")))?,
            None => remove_if_present(&bundle_path)
                .map_err(|e| internal(format!("clearing stale archive bundle for {owned}: {e}")))?,
        }
        write_atomic(&dir, &tmp_meta, &meta_path, &meta_bytes)
            .map_err(|e| internal(format!("saving archive metadata for {owned}: {e}")))
    })
    .await
}

#[derive(Serialize, Deserialize)]
struct StoredBranch {
    name: BranchName,
    commit: CommitId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin_branch: Option<BranchName>,
}

#[derive(Serialize, Deserialize)]
struct StoredArchive {
    branches: Vec<StoredBranch>,
    #[serde(default)]
    has_bundle: bool,
    #[serde(default)]
    bundle_omitted: bool,
}

impl Hub {
    pub(super) async fn save_archived_git(&self, id: &WorkspaceId, archived: &ArchivedGit) -> Result<(), ApiError> {
        self.bundles.save(id, archived).await
    }

    /// `None` if no committed metadata file exists.
    pub(super) async fn load_archived_git(&self, id: &WorkspaceId) -> Result<Option<ArchivedGit>, ApiError> {
        self.bundles.load(id).await
    }

    pub(super) async fn has_archived_git(&self, id: &WorkspaceId) -> bool {
        self.bundles.has(id).await
    }

    /// Removes the metadata, the commit marker, first.
    pub(super) async fn remove_archived_git(&self, id: &WorkspaceId) {
        if let Err(e) = self.bundles.remove(id).await {
            warn!(
                name: "bundle.unremoved",
                workspace_id = %id,
                error = e.message,
                "Couldn't remove an archived workspace's bundle"
            );
        }
    }

    /// Files modified at or after `started_at` are skipped, so concurrent archives can never be raced.
    pub(crate) async fn tidy_bundles(&self) {
        self.tidy_bundles_at(SystemTime::now()).await;
    }

    pub(super) async fn tidy_bundles_at(&self, started_at: SystemTime) {
        let keep: HashSet<String> = match self.blocking(|store| store.list_workspaces(true)).await {
            Ok(workspaces) => workspaces
                .into_iter()
                .filter(|w| {
                    matches!(
                        w.status,
                        WorkspaceStatus::Archived | WorkspaceStatus::Archiving | WorkspaceStatus::Restoring
                    )
                })
                .map(|w| w.id.to_string())
                .collect(),
            Err(e) => {
                return warn!(
                    name: "bundle.tidy_skipped",
                    error = e.message,
                    "Skipping a tidy of the archive bundles"
                );
            }
        };
        if let Err(e) = self.bundles.tidy(keep, started_at).await {
            warn!(name: "bundle.untidied", error = e.message, "Couldn't tidy the archive bundles");
        }
    }
}

fn load_stored(id: &WorkspaceId, meta_path: &Path, bundle_path: &Path) -> Result<Option<ArchivedGit>, ApiError> {
    let raw_meta = match std::fs::read(meta_path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(internal(format!("reading archive metadata for {id}: {e}"))),
    };
    let stored: StoredArchive = serde_json::from_slice(&raw_meta)
        .map_err(|e| internal(format!("decoding archive metadata for {id}: {}", JsonProblem::from(e))))?;
    let bundle = if stored.has_bundle {
        let bytes =
            std::fs::read(bundle_path).map_err(|e| internal(format!("reading archive bundle for {id}: {e}")))?;
        Some(ArchivedBundle::new(bytes))
    } else {
        None
    };
    Ok(Some(ArchivedGit {
        branches: stored
            .branches
            .into_iter()
            .map(|b| ArchivedBranch { name: b.name, commit: b.commit, origin_branch: b.origin_branch })
            .collect(),
        bundle,
        bundle_omitted: stored.bundle_omitted,
    }))
}

fn write_atomic(dir: &Path, tmp: &Path, dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let write_result = (|| {
        let mut file = private_files::file_options().create_new(true).write(true).open(tmp)?;
        file.write_all(bytes)?;
        file.sync_all()
    })();
    if let Err(e) = write_result {
        let _ = std::fs::remove_file(tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(tmp, dest) {
        let _ = std::fs::remove_file(tmp);
        return Err(e);
    }
    lasting::sync_dir(dir)
}

fn remove_if_present(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn remove_stale_bundles(dir: &Path, keep: &HashSet<String>, started_at: SystemTime) -> std::io::Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let entry = entry?;
        let modified = entry.metadata().and_then(|meta| meta.modified());
        if !modified.is_ok_and(|mtime| mtime < started_at) {
            continue;
        }
        let name = entry.file_name();
        let Some(text) = name.to_str() else { continue };
        let keep_file =
            text.strip_suffix(".json").or_else(|| text.strip_suffix(".bundle")).is_some_and(|id| keep.contains(id));
        if !keep_file && let Err(e) = std::fs::remove_file(entry.path()) {
            warn!(
                name: "bundle.stale_unremoved",
                path = %entry.path().display(),
                error = %e,
                "Couldn't remove a stale archive file"
            );
        }
    }
    Ok(())
}
