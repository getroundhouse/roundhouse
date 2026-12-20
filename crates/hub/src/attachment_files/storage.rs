use std::collections::HashSet;
use std::io;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use protocol::attachment::AttachmentBytes;
use protocol::client::ApiError;
use protocol::model::{AttachmentId, ByteRange, FileRange, SessionId, WorkspaceId};
use protocol::paths;

use super::AttachmentsInMemory;
use crate::error::internal;

/// Has a `.`, so no session's directory can be it. Kept as it was first named, since a hub may have files there.
pub(super) const NEW_WORKSPACE_DRAFT_DIR: &str = "workspace-draft.files";

/// Holds a folder for each start's files, named for its workspace. Has a `.`, as [`NEW_WORKSPACE_DRAFT_DIR`] has.
pub(super) const STARTS_DIR: &str = "starts.files";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FileFor {
    Session(SessionId),
    NewWorkspace,
    /// An agent's start of the workspace, whose files wait here until its prompt is queued. No client reads them.
    Start(WorkspaceId),
}

enum Backing {
    Disk {
        dir: PathBuf,
        /// Numbers each write's partial file, so two writes of the same attachment can't mix.
        writes: AtomicU64,
    },
    Memory(AttachmentsInMemory),
}

pub(crate) struct AttachmentFiles {
    backing: Backing,
}

impl AttachmentFiles {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self { backing: Backing::Disk { dir, writes: AtomicU64::new(0) } }
    }

    pub(crate) fn in_memory(files: AttachmentsInMemory) -> Self {
        Self { backing: Backing::Memory(files) }
    }

    pub(crate) fn check(kept_for: &FileFor, id: &AttachmentId) -> Result<(), ApiError> {
        check_ids(kept_for, id)
    }

    /// Written under a temporary name and then moved into place, so a reader never finds half of it.
    pub(crate) async fn write(&self, kept_for: &FileFor, id: &AttachmentId, data: Vec<u8>) -> Result<(), ApiError> {
        check_ids(kept_for, id)?;
        match &self.backing {
            Backing::Disk { dir, writes } => {
                let path = path_in(dir, kept_for, id)?;
                let partial = path.with_extension(format!("{}.partial", writes.fetch_add(1, Ordering::Relaxed)));
                on_disk(move || write_whole(&path, &partial, &data))
                    .await
                    .map_err(|e| internal(format!("couldn't keep an attachment: {e}")))
            }
            Backing::Memory(files) => {
                files.lock().insert((kept_for.clone(), id.clone()), data);
                Ok(())
            }
        }
    }

    /// `None` if the hub doesn't have its bytes, either because it never did or because it let them go.
    pub(crate) async fn read(&self, kept_for: &FileFor, id: &AttachmentId) -> Result<Option<Vec<u8>>, ApiError> {
        check_ids(kept_for, id)?;
        match &self.backing {
            Backing::Disk { dir, .. } => {
                let path = path_in(dir, kept_for, id)?;
                match on_disk(move || std::fs::read(path)).await {
                    Ok(bytes) => Ok(Some(bytes)),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                    Err(e) => Err(internal(format!("couldn't read an attachment: {e}"))),
                }
            }
            Backing::Memory(files) => Ok(files.lock().get(&(kept_for.clone(), id.clone())).cloned()),
        }
    }

    /// `None` as [`Self::read`] says.
    pub(crate) async fn read_range(
        &self,
        kept_for: &FileFor,
        id: &AttachmentId,
        range: ByteRange,
    ) -> Result<Option<FileRange>, ApiError> {
        check_ids(kept_for, id)?;
        match &self.backing {
            Backing::Disk { dir, .. } => {
                let path = path_in(dir, kept_for, id)?;
                match on_disk(move || read_part(&path, range)).await {
                    Ok(part) => Ok(Some(part)),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                    Err(e) => Err(internal(format!("couldn't read an attachment: {e}"))),
                }
            }
            Backing::Memory(files) => Ok(files.lock().get(&(kept_for.clone(), id.clone())).map(|bytes| {
                let file_bytes = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
                let within = range.within(file_bytes);
                let start = usize::try_from(within.start).unwrap_or(bytes.len());
                let end = usize::try_from(within.end).unwrap_or(bytes.len());
                FileRange { start: range.start(), data: AttachmentBytes::new(bytes[start..end].to_vec()), file_bytes }
            })),
        }
    }

    pub(crate) async fn remove(&self, kept_for: &FileFor, id: &AttachmentId) -> Result<(), ApiError> {
        check_ids(kept_for, id)?;
        match &self.backing {
            Backing::Disk { dir, .. } => {
                let path = path_in(dir, kept_for, id)?;
                match on_disk(move || std::fs::remove_file(path)).await {
                    Err(e) if e.kind() != io::ErrorKind::NotFound => {
                        Err(internal(format!("couldn't remove an attachment: {e}")))
                    }
                    _ => Ok(()),
                }
            }
            Backing::Memory(files) => {
                files.lock().remove(&(kept_for.clone(), id.clone()));
                Ok(())
            }
        }
    }

    pub(crate) async fn remove_draft_files_except(&self, kept: HashSet<AttachmentId>) -> Result<(), ApiError> {
        match &self.backing {
            Backing::Disk { dir, .. } => {
                let dir = dir.join(NEW_WORKSPACE_DRAFT_DIR);
                on_disk(move || {
                    let entries = match std::fs::read_dir(&dir) {
                        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                        entries => entries?,
                    };
                    for entry in entries {
                        let entry = entry?;
                        let name = entry.file_name();
                        if !name.to_str().is_some_and(|name| kept.contains(&AttachmentId::from(name))) {
                            std::fs::remove_file(entry.path())?;
                        }
                    }
                    Ok(())
                })
                .await
                .map_err(|e| internal(format!("couldn't let go of the new-workspace dialog's files: {e}")))
            }
            Backing::Memory(files) => {
                files.lock().retain(|(for_what, id), _| *for_what != FileFor::NewWorkspace || kept.contains(id));
                Ok(())
            }
        }
    }

    /// Removes the folder of the start of `workspace`, with whatever it holds.
    pub(crate) async fn remove_start(&self, workspace: &WorkspaceId) -> Result<(), ApiError> {
        let kept_for = FileFor::Start(workspace.clone());
        match &self.backing {
            Backing::Disk { dir, .. } => {
                let dir = folder_in(dir, &kept_for)?;
                match on_disk(move || std::fs::remove_dir_all(dir)).await {
                    Err(e) if e.kind() != io::ErrorKind::NotFound => {
                        Err(internal(format!("couldn't remove a start's files: {e}")))
                    }
                    _ => Ok(()),
                }
            }
            Backing::Memory(files) => {
                files.lock().retain(|(for_what, _), _| *for_what != kept_for);
                Ok(())
            }
        }
    }

    /// Removes the folder of each start but those of the workspaces `kept` has.
    pub(crate) async fn remove_starts_except(&self, kept: HashSet<WorkspaceId>) -> Result<(), ApiError> {
        match &self.backing {
            Backing::Disk { dir, .. } => {
                let dir = dir.join(STARTS_DIR);
                on_disk(move || {
                    let entries = match std::fs::read_dir(&dir) {
                        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                        entries => entries?,
                    };
                    for entry in entries {
                        let entry = entry?;
                        let name = entry.file_name();
                        if !name.to_str().is_some_and(|name| kept.contains(&WorkspaceId::from(name))) {
                            std::fs::remove_dir_all(entry.path())?;
                        }
                    }
                    Ok(())
                })
                .await
                .map_err(|e| internal(format!("couldn't remove the files of starts that have gone: {e}")))
            }
            Backing::Memory(files) => {
                files.lock().retain(|(for_what, _), _| match for_what {
                    FileFor::Start(workspace) => kept.contains(workspace),
                    FileFor::Session(_) | FileFor::NewWorkspace => true,
                });
                Ok(())
            }
        }
    }

    pub(crate) async fn remove_session(&self, session_id: &SessionId) -> Result<(), ApiError> {
        paths::file_name_id("a session's", session_id.as_str())?;
        match &self.backing {
            Backing::Disk { dir, .. } => {
                let dir = session_dir_in(dir, session_id)?;
                match on_disk(move || std::fs::remove_dir_all(dir)).await {
                    Err(e) if e.kind() != io::ErrorKind::NotFound => {
                        Err(internal(format!("couldn't remove a deleted session's attachments: {e}")))
                    }
                    _ => Ok(()),
                }
            }
            Backing::Memory(files) => {
                files.lock().retain(|(for_what, _), _| !matches!(for_what, FileFor::Session(s) if s == session_id));
                Ok(())
            }
        }
    }
}

fn check_ids(kept_for: &FileFor, id: &AttachmentId) -> Result<(), ApiError> {
    match kept_for {
        FileFor::Session(session_id) => {
            paths::file_name_id("a session's", session_id.as_str())?;
        }
        FileFor::Start(workspace) => {
            paths::file_name_id("a workspace's", workspace.as_str())?;
        }
        FileFor::NewWorkspace => {}
    }
    paths::file_name_id("an attachment's", id.as_str())?;
    Ok(())
}

fn path_in(dir: &Path, kept_for: &FileFor, id: &AttachmentId) -> Result<PathBuf, ApiError> {
    Ok(folder_in(dir, kept_for)?.join(paths::file_name_id("an attachment's", id.as_str())?))
}

fn folder_in(dir: &Path, kept_for: &FileFor) -> Result<PathBuf, ApiError> {
    match kept_for {
        FileFor::Session(session_id) => session_dir_in(dir, session_id),
        FileFor::NewWorkspace => Ok(dir.join(NEW_WORKSPACE_DRAFT_DIR)),
        FileFor::Start(workspace) => {
            Ok(dir.join(STARTS_DIR).join(paths::file_name_id("a workspace's", workspace.as_str())?))
        }
    }
}

fn session_dir_in(dir: &Path, session_id: &SessionId) -> Result<PathBuf, ApiError> {
    Ok(dir.join(paths::file_name_id("a session's", session_id.as_str())?))
}

/// Off the async threads, since a file can be large.
async fn on_disk<T: Send + 'static>(f: impl FnOnce() -> io::Result<T> + Send + 'static) -> io::Result<T> {
    tokio::task::spawn_blocking(f).await.unwrap_or_else(|e| Err(io::Error::other(e)))
}

fn read_part(path: &Path, range: ByteRange) -> io::Result<FileRange> {
    let mut file = std::fs::File::open(path)?;
    let file_bytes = file.metadata()?.len();
    let within = range.within(file_bytes);
    file.seek(SeekFrom::Start(within.start))?;
    let mut data = Vec::new();
    file.take(within.end - within.start).read_to_end(&mut data)?;
    Ok(FileRange { start: range.start(), data: AttachmentBytes::new(data), file_bytes })
}

fn write_whole(path: &Path, partial: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(partial, data)?;
    let moved = std::fs::rename(partial, path);
    if moved.is_err() {
        let _ = std::fs::remove_file(partial);
    }
    moved
}
