use protocol::attachment::{Attachment, AttachmentBytes, MediaType};
use protocol::client::{attachments, files};
use protocol::model::{
    AttachmentId, CommitId, FileContents, FileOpened, FilePages, FilePatched, FileRange, SessionId, TextHash,
    WorkspaceId, WorktreeFile, WorktreeFiles,
};

use super::{Connection, Result};

impl Connection {
    pub fn attachment_add(
        &self,
        session_id: &SessionId,
        id: &AttachmentId,
        name: &str,
        media_type: MediaType,
        data: Vec<u8>,
    ) -> Result<Attachment> {
        let attachment = self.call(attachments::AttachmentAdd {
            session_id: session_id.clone(),
            id: id.clone(),
            name: name.to_string(),
            media_type,
            data: AttachmentBytes::new(data),
        })?;
        self.inner.given.lock().insert((session_id.clone(), id.clone()));
        Ok(attachment)
    }

    /// The hub may have let go of it since.
    pub(crate) fn has_given(&self, session_id: &SessionId, id: &AttachmentId) -> bool {
        self.inner.given.lock().contains(&(session_id.clone(), id.clone()))
    }

    pub(crate) fn forget_given(&self, session_id: &SessionId, id: &AttachmentId) {
        self.inner.given.lock().remove(&(session_id.clone(), id.clone()));
    }

    pub fn attachment_read(&self, session_id: &SessionId, id: &AttachmentId) -> Result<Vec<u8>> {
        let attachments::AttachmentData { data } =
            self.call(attachments::AttachmentRead { session_id: session_id.clone(), id: id.clone() })?;
        self.inner.given.lock().insert((session_id.clone(), id.clone()));
        Ok(data.into_vec())
    }

    pub fn attachment_remove(&self, session_id: &SessionId, id: &AttachmentId) -> Result<()> {
        self.call(attachments::AttachmentRemove { session_id: session_id.clone(), id: id.clone() })?;
        self.forget_given(session_id, id);
        Ok(())
    }

    pub fn workspace_files(&self, id: &WorkspaceId) -> Result<WorktreeFiles> {
        self.call(files::WorkspaceFiles { id: id.clone() })
    }

    pub fn workspace_folder_read(&self, id: &WorkspaceId, path: &str) -> Result<WorktreeFiles> {
        self.call(files::WorkspaceFolderRead { id: id.clone(), path: path.to_string() })
    }

    pub fn attachment_read_range(
        &self,
        session_id: &SessionId,
        id: &AttachmentId,
        start: u64,
        length: u32,
    ) -> Result<FileRange> {
        self.call(attachments::AttachmentReadRange { session_id: session_id.clone(), id: id.clone(), start, length })
    }

    /// A hub whose worker is older refuses it.
    pub fn workspace_file_read_range(
        &self,
        id: &WorkspaceId,
        path: &str,
        start: u64,
        length: u32,
    ) -> Result<FileRange> {
        self.call(files::WorkspaceFileReadRange { id: id.clone(), path: path.to_string(), start, length })
    }

    pub fn workspace_file_read(&self, id: &WorkspaceId, path: &str) -> Result<WorktreeFile> {
        self.call(files::WorkspaceFileRead { id: id.clone(), path: path.into() })
    }

    /// Saves an edit of the file at `path` as the patch `hunks`, made from the text that `made_from` is the hash of. A
    /// hub or worker older than this refuses it as unsupported.
    pub fn workspace_file_patch(
        &self,
        id: &WorkspaceId,
        path: impl Into<protocol::model::FilePath>,
        hunks: String,
        made_from: TextHash,
    ) -> Result<FilePatched> {
        self.call(files::WorkspaceFilePatch { id: id.clone(), path: path.into(), patch: hunks, made_from })
    }

    pub fn workspace_file_read_at(&self, id: &WorkspaceId, commit: &CommitId, path: &str) -> Result<FileContents> {
        self.call(files::WorkspaceFileReadAt { id: id.clone(), commit: commit.clone(), path: path.to_string() })
    }

    /// Opens a file that can be too big for [`Self::workspace_file_read_at`] to send.
    pub fn workspace_file_open_at(&self, id: &WorkspaceId, commit: &CommitId, path: &str) -> Result<FileOpened> {
        self.call(files::WorkspaceFileOpenAt { id: id.clone(), commit: commit.clone(), path: path.to_string() })
    }

    /// Reads as many of `pages` as fit in a reply, so what's asked for and not sent is asked for again.
    pub fn workspace_file_pages(
        &self,
        id: &WorkspaceId,
        commit: &CommitId,
        path: &str,
        page_lines: u32,
        pages: &[u32],
    ) -> Result<FilePages> {
        let (id, commit, path, pages) = (id.clone(), commit.clone(), path.to_string(), pages.to_vec());
        self.call(files::WorkspaceFilePages { id, commit, path, page_lines, pages })
    }
}
