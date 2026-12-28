use std::sync::Arc;

use protocol::attachment::{
    Attachment, AttachmentBytes, AttachmentFile, AttachmentProblem, MediaType, NewAttachment, file_name,
};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AttachmentId, ByteRange, FileRange, SessionId, WorkspaceId};
use protocol::worker::AttachmentWrite;
use tracing::warn;

use crate::attachment_files::FileFor;
use crate::error::internal;
use crate::hub::Hub;
use crate::store::AddedBy;
use crate::worker_link::WorkerLink;

fn gone(file: &OnRecord) -> ApiError {
    let OnRecord { file, from_agent, kept_for } = file;
    let why = if *from_agent || file.media_type.is_bitmap() || kept_for == &FileFor::NewWorkspace {
        "the hub no longer has it"
    } else {
        "the hub keeps only images once they've been sent"
    };
    ApiError::new(ErrorCode::NotFound, format!("{} can't be read: {why}", file.name))
}

struct OnRecord {
    file: Attachment,
    from_agent: bool,
    kept_for: FileFor,
}

/// A kind from a newer client is refused as unsupported, so it can fall back to sending the file as `Other`.
pub(in crate::hub) fn checked(media_type: MediaType, data: &AttachmentBytes) -> Result<(), ApiError> {
    let Err(problem) = media_type.check(data.as_slice()) else { return Ok(()) };
    let code = match problem {
        AttachmentProblem::Unsupported => ErrorCode::Unsupported,
        AttachmentProblem::Empty | AttachmentProblem::TooLarge { .. } | AttachmentProblem::NotWhatItSays { .. } => {
            ErrorCode::InvalidRequest
        }
    };
    Err(ApiError::new(code, problem.to_string()))
}

impl Hub {
    pub(in crate::hub) async fn remove_session_files(&self, id: &SessionId) {
        if let Err(e) = self.attachment_files.remove_session(id).await {
            warn!(name: "session.files_unremoved", session_id = %id, error = %e, "Couldn't remove a session's files");
        }
    }

    /// Sent again with the same ID, it returns what the first one added without looking at the rest.
    pub(crate) async fn file_add(
        &self,
        kept_for: FileFor,
        id: AttachmentId,
        name: String,
        media_type: MediaType,
        data: AttachmentBytes,
        by: AddedBy,
    ) -> Result<Attachment, ApiError> {
        crate::attachment_files::AttachmentFiles::check(&kept_for, &id)?;
        let earlier = {
            let (kept_for, id) = (kept_for.clone(), id.clone());
            self.blocking(move |store| {
                if let FileFor::Session(session_id) = &kept_for {
                    store.get_session(session_id)?;
                }
                store.file(&kept_for, &id)
            })
            .await?
        };
        if let Some(earlier) = earlier {
            return Ok(earlier);
        }
        checked(media_type, &data)?;
        let size_bytes = u64::try_from(data.len()).unwrap_or(u64::MAX);
        let file = Attachment { id: id.clone(), name: file_name(&name), media_type, size_bytes };
        self.attachment_files.write(&kept_for, &id, data.into_vec()).await?;
        let added = {
            let kept_for = kept_for.clone();
            self.blocking(move |store| store.add_file(&kept_for, &file, by)).await
        };
        if added.is_err() {
            let _ = self.attachment_files.remove(&kept_for, &id).await;
        }
        added
    }

    /// Runs before the event is recorded, so a client never asks for a file the hub doesn't have yet.
    pub(crate) async fn keep_from_agent(&self, session_id: &SessionId, attachments: Vec<NewAttachment>) {
        for NewAttachment { attachment: Attachment { id, name, media_type, .. }, data } in attachments {
            if !media_type.is_shown_in_transcript() {
                let kind = media_type.mime();
                warn!(
                    name: "attachment.kind_not_shown",
                    session_id = %session_id,
                    attachment = %id,
                    kind,
                    "An agent sent a kind of file the transcript doesn't show"
                );
                continue;
            }
            let kept_for = FileFor::Session(session_id.clone());
            let added = self.file_add(kept_for, id.clone(), name, media_type, data, AddedBy::Agent);
            if let Err(e) = added.await {
                warn!(
                    name: "attachment.unkept",
                    session_id = %session_id,
                    attachment = %id,
                    error = %e,
                    "Couldn't keep a file from the agent"
                );
            }
        }
    }

    /// A video the agent's text points to is refused, so no reply holds one whole, up to 100 MB. A client reads one in
    /// parts with [`Self::file_read_range`].
    pub(crate) async fn file_read(&self, kept_for: FileFor, id: AttachmentId) -> Result<AttachmentBytes, ApiError> {
        let on_record = self.kept_file(kept_for, &id).await?;
        if on_record.from_agent && on_record.file.media_type.is_video() {
            let why = format!("{} is a video, which is read a part at a time", on_record.file.name);
            return Err(ApiError::new(ErrorCode::InvalidRequest, why));
        }
        match self.attachment_files.read(&on_record.kept_for, &id).await? {
            Some(bytes) => Ok(AttachmentBytes::new(bytes)),
            None => Err(gone(&on_record)),
        }
    }

    pub(crate) async fn file_read_range(
        &self,
        kept_for: FileFor,
        id: AttachmentId,
        range: ByteRange,
    ) -> Result<FileRange, ApiError> {
        let on_record = self.kept_file(kept_for, &id).await?;
        match self.attachment_files.read_range(&on_record.kept_for, &id, range).await? {
            Some(part) => Ok(part),
            None => Err(gone(&on_record)),
        }
    }

    async fn kept_file(&self, kept_for: FileFor, id: &AttachmentId) -> Result<OnRecord, ApiError> {
        let kept = {
            let id = id.clone();
            self.blocking(move |store| {
                let from_agent = store.added_by_agent(&kept_for, &id)?;
                Ok(store.file(&kept_for, &id)?.map(|file| OnRecord { file, from_agent, kept_for }))
            })
            .await?
        };
        kept.ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("no attachment {id}")))
    }

    pub(crate) async fn file_remove(&self, kept_for: FileFor, id: AttachmentId) -> Result<(), ApiError> {
        crate::attachment_files::AttachmentFiles::check(&kept_for, &id)?;
        let removed = {
            let (kept_for, id) = (kept_for.clone(), id.clone());
            self.blocking(move |store| store.let_go_of_file(&kept_for, &id)).await?
        };
        if removed {
            self.let_go_of_bytes(&kept_for, &[id]).await;
        }
        Ok(())
    }

    pub(crate) async fn let_go_of_bytes(&self, kept_for: &FileFor, files: &[AttachmentId]) {
        for id in files {
            if let Err(e) = self.attachment_files.remove(kept_for, id).await {
                warn!(
                    name: "attachment.not_let_go",
                    ?kept_for,
                    attachment = %id,
                    error = %e,
                    "Couldn't let go of a file nothing will send"
                );
            }
        }
    }

    pub(crate) async fn attachment_path(
        &self,
        session: SessionId,
        id: AttachmentId,
    ) -> Result<Option<String>, ApiError> {
        self.blocking(move |store| store.attachment_placed_at(&session, &id)).await
    }

    /// Where each file went is recorded before the hub's copy goes, so failing partway only leaves a copy behind. Only
    /// images are kept, since that's all the transcript draws of a prompt's files.
    pub(crate) async fn place_attachments(
        self: &Arc<Self>,
        session_id: &SessionId,
        workspace_id: &WorkspaceId,
        attachments: &[Attachment],
    ) -> Result<Vec<AttachmentFile>, ApiError> {
        if attachments.is_empty() {
            return Ok(Vec::new());
        }
        let ready = self.ready_worktree(workspace_id).await?;
        let (worktree, link) = (ready.path(), ready.link());
        let mut placed = Vec::with_capacity(attachments.len());
        for attachment in attachments {
            let path = match self.attachment_path(session_id.clone(), attachment.id.clone()).await? {
                Some(path) => path,
                None => self.place(session_id, link, worktree, attachment).await?,
            };
            placed.push(AttachmentFile { attachment: attachment.clone(), path });
        }
        Ok(placed)
    }

    async fn place(
        &self,
        session_id: &SessionId,
        link: &WorkerLink,
        worktree: &str,
        attachment: &Attachment,
    ) -> Result<String, ApiError> {
        let kept_for = FileFor::Session(session_id.clone());
        let Some(data) = self.attachment_files.read(&kept_for, &attachment.id).await? else {
            return Err(internal(format!("the hub doesn't have {} to send", attachment.name)));
        };
        let (path, name) = (worktree.to_string(), attachment.name.clone());
        let (data, offer) = link.hold(AttachmentBytes::new(data))?;
        let path = link.call(AttachmentWrite { path, name, data }).await?.path;
        drop(offer);
        let (session, id, kept) = (session_id.clone(), attachment.id.clone(), path.clone());
        self.blocking(move |store| store.set_attachment_placed_at(&session, &id, &kept)).await?;
        if !attachment.media_type.is_bitmap()
            && let Err(e) = self.attachment_files.remove(&kept_for, &attachment.id).await
        {
            warn!(
                name: "attachment.sent_not_let_go",
                attachment = %attachment.id,
                error = %e,
                "Couldn't let go of a sent attachment"
            );
        }
        Ok(path)
    }
}
