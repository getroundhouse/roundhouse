use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{
    ClientRequestId, CommentDraft, CommentId, DiffComment, DiffSide, RecordKey, Rev, Workspace, WorkspaceId,
};

use super::super::{Hub, new_id};
use crate::store::{Commented, Made};

const UNKNOWN_SIDE: &str = "this hub doesn't know that side of a diff";

impl Hub {
    pub(crate) async fn workspace_comment_draft(
        &self,
        id: WorkspaceId,
        draft: Option<CommentDraft>,
    ) -> Result<Workspace, ApiError> {
        // Not `Unsupported`, which says the hub doesn't keep comments being written at all.
        if draft.as_ref().is_some_and(|draft| draft.side == DiffSide::Unknown) {
            return Err(ApiError::new(ErrorCode::InvalidRequest, UNKNOWN_SIDE));
        }
        let (workspace, changed) = self.committing(move |store| store.set_comment_draft(&id, draft.as_ref())).await?;
        if changed {
            self.notify(HubNotice::Workspace(workspace.clone()));
        }
        Ok(workspace)
    }

    pub(crate) async fn comment_add(
        &self,
        workspace_id: WorkspaceId,
        path: String,
        side: DiffSide,
        line: u32,
        text: String,
        client_request_id: Option<ClientRequestId>,
    ) -> Result<DiffComment, ApiError> {
        // Goes at client protocol 8 if 7 requires operation IDs. A durable call must see even an older
        // client's comment under the writer lock so it can record the receipt before returning it.
        if crate::store::operations::Operation::current().is_none()
            && let Some(made) = self.made_earlier(client_request_id.as_ref()).await?
        {
            return Ok(made);
        }
        if text.trim().is_empty() {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "a comment can't be empty"));
        }
        if side == DiffSide::Unknown {
            return Err(ApiError::new(ErrorCode::InvalidRequest, UNKNOWN_SIDE));
        }
        self.workspace(&workspace_id).await?;
        let comment = DiffComment {
            id: new_id().into(),
            workspace_id,
            path,
            side,
            line,
            text,
            created_at_ms: self.now_ms(),
            rev: Rev::default(),
        };
        let commented = self.committing(move |store| store.add_comment(&comment, client_request_id.as_ref())).await?;
        Ok(self.told_of_comment_added(commented))
    }

    /// Tells clients of a comment just added, and of the comment being written that it saved. One added earlier by the
    /// same request has been told of.
    pub(in crate::hub) fn told_of_comment_added(&self, added: Commented<Made<DiffComment>>) -> DiffComment {
        let Commented { made, workspace } = added;
        match made {
            Made::New(made) => {
                self.notify(HubNotice::Comment(made.clone()));
                self.told_of_writing(workspace);
                made
            }
            Made::Earlier(made) => made,
        }
    }

    pub(crate) async fn comment_list(&self, workspace_id: WorkspaceId) -> Result<Vec<DiffComment>, ApiError> {
        self.blocking(move |store| store.list_comments(&workspace_id)).await
    }

    pub(crate) async fn comment_edit(&self, id: CommentId, text: String) -> Result<DiffComment, ApiError> {
        if text.trim().is_empty() {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "a comment can't be empty"));
        }
        let Commented { made, workspace } = self.committing(move |store| store.edit_comment(&id, &text)).await?;
        self.notify(HubNotice::Comment(made.clone()));
        self.told_of_writing(workspace);
        Ok(made)
    }

    pub(crate) async fn comment_delete(&self, id: CommentId) -> Result<(), ApiError> {
        let deleted = id.clone();
        let Commented { made, workspace } = self.committing(move |store| store.delete_comment(&deleted)).await?;
        if let Some(rev) = made {
            self.notify(HubNotice::Removed { record: RecordKey::Comment { id }, rev });
        }
        self.told_of_writing(workspace);
        Ok(())
    }

    pub(super) fn told_of_writing(&self, workspace: Option<Workspace>) {
        if let Some(workspace) = workspace {
            self.notify(HubNotice::Workspace(workspace));
        }
    }
}
