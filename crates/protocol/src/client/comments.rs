use serde::{Deserialize, Serialize};

use crate::model::{ClientRequestId, CommentId, DiffComment, DiffSide, WorkspaceId};

/// A retry returns the current comment. A durable retry after deletion gets `NotFound` during the retry window.
/// Older clients have only the ID on the comment and deletion forgets it.
/// The draft goes with the new comment if it's on the same line, says the
/// same and changes no comment, since it's this one saved.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CommentAdd {
    pub workspace_id: WorkspaceId,
    pub path: String,
    pub side: DiffSide,
    pub line: u32,
    pub text: String,
    #[serde(default)]
    /// Goes at client protocol 8 if 7 carries this ID only on the envelope. Clients on 6 send it here.
    pub client_request_id: Option<ClientRequestId>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CommentList {
    pub workspace_id: WorkspaceId,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Comments {
    pub comments: Vec<DiffComment>,
}

/// Replaces a comment's text, keeping its place in the diff. Sending it again sets the same text. The comment being
/// written goes with it if it changes this one and says the same.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CommentEdit {
    pub id: CommentId,
    pub text: String,
}

/// Deleting a comment that's already gone does nothing. The comment being written, if it changes this one, becomes a
/// new comment on the same line, so what's typed in it isn't lost.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CommentDelete {
    pub id: CommentId,
}
