use protocol::client::comments::CommentAdd;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{
    CommentDraft, CommentId, CommentRange, DiffComment, DiffSide, RecordKey, Rev, Workspace, WorkspaceId,
};

use super::super::{Hub, new_id};
use crate::store::{Commented, Made};

const UNKNOWN_SIDE: &str = "this hub doesn't know that side of a diff";

fn check_lines(side: DiffSide, line: u32, range: Option<CommentRange>) -> Result<(), ApiError> {
    if side == DiffSide::Unknown {
        return Err(ApiError::new(ErrorCode::InvalidRequest, UNKNOWN_SIDE));
    }
    if let Some(range) = range {
        let spans = [range.old, range.new].into_iter().flatten();
        if range.on(side).is_none_or(|span| span.last != line)
            || spans.clone().any(|span| span.first == 0 || span.first > span.last)
            || (spans.count() == 1 && range.on(side).is_some_and(|span| span.first == line))
        {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "invalid lines for a diff comment"));
        }
    }
    Ok(())
}

impl Hub {
    pub(crate) async fn workspace_comment_draft(
        &self,
        id: WorkspaceId,
        draft: Option<CommentDraft>,
    ) -> Result<Workspace, ApiError> {
        // Not `Unsupported`, which says the hub doesn't keep comments being written at all.
        if let Some(draft) = &draft {
            check_lines(draft.side, draft.line, draft.range)?;
        }
        let (workspace, changed) = self.committing(move |store| store.set_comment_draft(&id, draft.as_ref())).await?;
        if changed {
            self.notify(HubNotice::Workspace(workspace.clone()));
        }
        Ok(workspace)
    }

    pub(crate) async fn comment_add(&self, asked: CommentAdd) -> Result<DiffComment, ApiError> {
        let CommentAdd { workspace_id, path, side, line, range, text, client_request_id } = asked;
        // Goes at client protocol 8. A durable JSON call must read even an older client's comment
        // under the writer lock so it can record the receipt before returning it.
        if crate::store::operations::Operation::current().is_none()
            && let Some(made) = self.made_earlier(client_request_id.as_ref()).await?
        {
            return Ok(made);
        }
        if text.trim().is_empty() {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "a comment can't be empty"));
        }
        check_lines(side, line, range)?;
        self.workspace(&workspace_id).await?;
        let comment = DiffComment {
            id: new_id().into(),
            workspace_id,
            path,
            side,
            line,
            range,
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
