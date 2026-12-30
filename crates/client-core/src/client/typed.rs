use protocol::attachment::{Attachment, AttachmentBytes, MediaType};
use protocol::client::drafts;
use protocol::model::{AttachmentId, CommentDraft, NewWorkspaceDraft, NewWorkspaceDraftToKeep, Workspace, WorkspaceId};

use super::{Connection, Result};

impl Connection {
    pub fn workspace_comment_draft(&self, id: &WorkspaceId, draft: Option<&CommentDraft>) -> Result<Workspace> {
        self.call(drafts::WorkspaceCommentDraft { id: id.clone(), draft: draft.cloned() })
    }

    pub fn new_workspace_draft_keep(&self, draft: &NewWorkspaceDraftToKeep) -> Result<NewWorkspaceDraft> {
        self.call(drafts::NewWorkspaceDraftKeep { draft: draft.clone() })
    }

    pub fn new_workspace_draft_file_add(
        &self,
        id: &AttachmentId,
        name: &str,
        media_type: MediaType,
        data: Vec<u8>,
    ) -> Result<Attachment> {
        let data = AttachmentBytes::new(data);
        self.call(drafts::NewWorkspaceDraftFileAdd { id: id.clone(), name: name.to_string(), media_type, data })
    }

    pub fn new_workspace_draft_file_read(&self, id: &AttachmentId) -> Result<Vec<u8>> {
        Ok(self.call(drafts::NewWorkspaceDraftFileRead { id: id.clone() })?.data.into_vec())
    }

    pub fn new_workspace_draft_file_remove(&self, id: &AttachmentId) -> Result<()> {
        self.call(drafts::NewWorkspaceDraftFileRemove { id: id.clone() })
    }
}
