//! A start's files on the hub. Their bytes are written into the start's folder before the start is recorded, and into
//! its chat's folder before the commit that queues the prompt makes them the chat's. Once nothing will send them, they
//! go.

use std::collections::HashSet;

use protocol::attachment::{Attachment, NewAttachment, file_name};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{SessionId, WorkspaceId};
use protocol::paths;
use tracing::warn;

use super::super::super::Hub;
use super::super::super::attachments::checked;
use crate::attachment_files::FileFor;
use crate::store::{FilesLetGo, Store};

/// Refused for a file a prompt can't carry, or one whose ID can't name a file or is another's.
pub(super) fn checked_files(files: &[NewAttachment]) -> Result<(), ApiError> {
    let mut ids = HashSet::new();
    for NewAttachment { attachment, data } in files {
        checked(attachment.media_type, data)?;
        paths::file_name_id("an attachment's", attachment.id.as_str())?;
        if !ids.insert(&attachment.id) {
            return Err(ApiError::new(ErrorCode::InvalidRequest, format!("two files have the ID {}", attachment.id)));
        }
    }
    Ok(())
}

impl Hub {
    /// Writes each file's bytes into the folder of the start of `workspace`, and returns their records. One that can't
    /// be written leaves none.
    pub(super) async fn keep_start_files(
        &self,
        workspace: &WorkspaceId,
        files: Vec<NewAttachment>,
    ) -> Result<Vec<Attachment>, ApiError> {
        let kept_for = FileFor::Start(workspace.clone());
        let mut kept = Vec::with_capacity(files.len());
        for NewAttachment { attachment: Attachment { id, name, media_type, .. }, data } in files {
            let size_bytes = u64::try_from(data.len()).unwrap_or(u64::MAX);
            if let Err(e) = self.attachment_files.write(&kept_for, &id, data.into_vec()).await {
                self.remove_start_files(workspace).await;
                return Err(e);
            }
            kept.push(Attachment { id, name: file_name(&name), media_type, size_bytes });
        }
        Ok(kept)
    }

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
