use protocol::attachment::{Attachment, AttachmentBytes, MediaType};
use protocol::client::drafts;
use protocol::client::new_workspace::{NewWorkspaceCreate, NewWorkspaceMade};
use protocol::model::{
    AttachmentId, ClientRequestId, CommentDraft, DecisionDraft, DraftToKeep, NewWorkspaceDraft,
    NewWorkspaceDraftToKeep, Session, SessionId, Workspace, WorkspaceId,
};

use super::{Connection, Result};

impl Connection {
    /// `typed_at_ms` is when the change was typed, and one without it counts as typed as it arrives. A hub that has a
    /// change typed after it refuses it as `is_conflict` says.
    pub fn session_draft(&self, id: &SessionId, draft: &DraftToKeep, typed_at_ms: Option<i64>) -> Result<Session> {
        self.call(drafts::SessionDraft { id: id.clone(), draft: draft.clone(), typed_at_ms })
    }

    pub fn session_decision_draft(&self, id: &SessionId, draft: Option<&DecisionDraft>) -> Result<Session> {
        self.call(drafts::SessionDecisionDraft { id: id.clone(), draft: draft.cloned() })
    }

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

    pub fn new_workspace_create(
        &self,
        made_of: &NewWorkspaceDraftToKeep,
        client_request_id: ClientRequestId,
    ) -> Result<NewWorkspaceMade> {
        self.call(NewWorkspaceCreate { made_of: made_of.clone(), client_request_id })
    }
}
