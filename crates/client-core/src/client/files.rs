use std::time::Instant;

use protocol::attachment::{Attachment, AttachmentBytes, MediaType};
use protocol::client::attachments::{AttachmentsClient, Location};
use protocol::client::{ApiError, ErrorCode, attachments, files};
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::model::{
    AttachmentId, CommitId, FileContents, FileOpened, FilePages, FilePatched, FileRange, SessionId, TextHash,
    WorkspaceId, WorktreeFiles,
};

use super::{Connection, Reply, Result};
use crate::Hub;

impl Hub {
    /// The full path to open in the worktree, or `None` while the attachment awaits placement.
    pub fn attachment_location(&self, chat: SessionId, id: AttachmentId) -> Reply<Option<String>> {
        let deadline = Instant::now() + RPC_TIMEOUT;
        self.start_read(move |connection| {
            let Some(client) = connection.application_client() else {
                // Goes at client protocol 7. Only a connection on six needs the JSON lookup.
                return Ok(connection.call(attachments::AttachmentLocate { session_id: chat, id })?.path);
            };
            let call = AttachmentsClient::new(client.clone()).location(chat, id.clone());
            match call.until(deadline).enqueue()?.wait()? {
                Location::Placed(path) => Ok(Some(path)),
                Location::NotPlaced => Ok(None),
                Location::NotFound => Err(ApiError::new(ErrorCode::NotFound, format!("no attachment {id}")).into()),
            }
        })
    }
}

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

    pub fn workspace_file_read(&self, id: &WorkspaceId, path: &str) -> Result<FileContents> {
        self.call(files::WorkspaceFileRead { id: id.clone(), path: path.to_string() })
    }

    /// Saves an edit of the file at `path` as the patch `hunks`, made from the text that `made_from` is the hash of. A
    /// hub or worker older than this refuses it as unsupported.
    pub fn workspace_file_patch(
        &self,
        id: &WorkspaceId,
        path: &str,
        hunks: String,
        made_from: TextHash,
    ) -> Result<FilePatched> {
        self.call(files::WorkspaceFilePatch { id: id.clone(), path: path.to_string(), patch: hunks, made_from })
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use protocol::client::ClientRequest;
    use protocol::client::v7::ClientToHub;
    use rrpc::Error;

    use super::*;
    use crate::ClientError;
    use crate::client::queries::{Peer, Query, control_pipe};

    #[test]
    fn a_failed_or_late_location_on_seven_never_asks_the_companion() {
        let (connection, legacy) = control_pipe("phone");
        let (send, requests) = flume::unbounded();
        connection.use_client_seven(ClientToHub::client(Peer(send)), |_| panic!("unexpected watch")).unwrap();
        let hub = Hub::caught_up_on(&connection);
        let (chat, id) = (SessionId::from("s"), AttachmentId::from("log"));
        let locate = |answer| {
            let before = Instant::now();
            let pending = hub.attachment_location(chat.clone(), id.clone());
            let submitted = Instant::now();
            let Query { request, respond } = requests.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(request.method.name, "Attachments.location");
            assert_eq!(request.input, rrpc::encode((&chat, &id)).unwrap());
            assert!((before + RPC_TIMEOUT..=submitted + RPC_TIMEOUT).contains(&request.deadline.unwrap()));
            respond.send(answer).unwrap();
            pending
        };

        assert!(locate(Err(Error::Unsupported)).wait().unwrap_err().is_unsupported());
        assert!(locate(Err(Error::Unauthorized)).wait().unwrap_err().is_unauthorized());
        assert!(
            matches!(locate(Err(Error::Timeout)).wait(), Err(ClientError::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut)
        );
        let reply = |location| rrpc::encode(rrpc::Reply::new(location));
        assert!(locate(reply(Location::NotFound)).wait().unwrap_err().is_not_found());
        let failed = locate(Err(Error::Internal)).wait().unwrap_err();
        assert_eq!(
            crate::refusals::couldnt("open build.log", &failed),
            "Couldn't open build.log: the service could not complete the exchange"
        );
        assert!(matches!(failed, ClientError::Api(e) if e.code == ErrorCode::Internal));
        let malformed = locate(Ok(Vec::new())).wait();
        assert!(matches!(malformed, Err(ClientError::Api(e)) if e.code == ErrorCode::Internal));

        let old = locate(reply(Location::Placed("/w/old.log".into())));
        hub.commands().finished().recv_timeout(Duration::from_secs(5)).unwrap();
        connection.disconnect();
        assert!(matches!(old.wait(), Err(ClientError::Disconnected)));
        assert!(!legacy.try_iter().any(|r| matches!(r, ClientRequest::AttachmentLocate(_))));
    }
}
