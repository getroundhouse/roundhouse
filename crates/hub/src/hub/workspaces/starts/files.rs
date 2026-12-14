//! A start's files on the hub. Their bytes are written into the start's folder before the start is recorded, and into
//! its chat's folder before the commit that queues the prompt makes them the chat's. Once nothing will send them, they
//! go.

use protocol::attachment::Attachment;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{SessionId, WorkspaceId};
use tracing::warn;

use super::super::super::Hub;
use crate::attachment_files::FileFor;
use crate::store::{FilesLetGo, Store};

impl Hub {
    /// Writes each of `files` from the folder of the start of `workspace` into `chat`'s, under the same IDs, before
    /// the commit that records them as the chat's. Refused, naming it, for a file whose bytes are gone.
    pub(super) async fn give_start_files(
        &self,
        workspace: &WorkspaceId,
        chat: &SessionId,
        files: &[Attachment],
    ) -> Result<(), ApiError> {
        let (from, to) = (FileFor::Start(workspace.clone()), FileFor::Session(chat.clone()));
        for file in files {
            let Some(data) = self.attachment_files.read(&from, &file.id).await? else {
                return Err(ApiError::new(ErrorCode::NotFound, format!("the hub no longer has {}", file.name)));
            };
            self.attachment_files.write(&to, &file.id, data).await?;
        }
        Ok(())
    }

    pub(super) async fn remove_start_files(&self, workspace: &WorkspaceId) {
        if let Err(e) = self.attachment_files.remove_start(workspace).await {
            warn!(
                name: "start.files_not_let_go",
                workspace_id = %workspace,
                error = %e,
                "Couldn't remove the files of a start"
            );
        }
    }

    /// Removes the bytes `files` says nothing will send.
    pub(crate) async fn let_go_of_start_files(&self, files: FilesLetGo) {
        let FilesLetGo { starts, chats } = files;
        for workspace in &starts {
            self.remove_start_files(workspace).await;
        }
        for (chat, ids) in chats {
            self.let_go_of_bytes(&FileFor::Session(chat), &ids).await;
        }
    }

    /// Removes the folder of each start that has gone, as of a workspace the last hub left half made, or one it
    /// stopped before removing.
    pub(crate) async fn tidy_start_files(&self) {
        let tidied = match self.blocking(Store::workspaces_starting).await {
            Ok(kept) => self.attachment_files.remove_starts_except(kept).await,
            Err(e) => Err(e),
        };
        if let Err(e) = tidied {
            warn!(name: "start.files_untidied", error = %e, "Couldn't remove the files of starts that have gone");
        }
    }
}
