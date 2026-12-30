//! Keeping what's kept already changes nothing, so sending one again does nothing more.

use serde::{Deserialize, Serialize};

use crate::attachment::{AttachmentBytes, MediaType};
use crate::model::{AttachmentId, ChatId, CommentDraft, NewWorkspaceDraftToKeep, WorkspaceId};

/// `None` clears it. Saving the comment lets go of it on the hub, so a client has the hub keep what it saves before
/// saving it, rather than clearing it first, which would lose it if the save failed. One on a side of a diff the hub
/// doesn't know is refused, as `CommentAdd` refuses it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceCommentDraft {
    pub id: WorkspaceId,
    pub draft: Option<CommentDraft>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NewWorkspaceDraftKeep {
    pub draft: NewWorkspaceDraftToKeep,
}

/// Kept before any workspace or chat exists to add it to, with the same checks as `AttachmentAdd`. Sent again with the
/// same ID, it returns what the first one added without looking at the rest.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NewWorkspaceDraftFileAdd {
    pub id: AttachmentId,
    pub name: String,
    pub media_type: MediaType,
    pub data: AttachmentBytes,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NewWorkspaceDraftFileRead {
    pub id: AttachmentId,
}

/// The hub keeps one the draft still names. One that isn't there changes nothing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NewWorkspaceDraftFileRemove {
    pub id: AttachmentId,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ChatQuestionDraft {
    #[serde(flatten)]
    pub change: ChatQuestionAnswers,
    /// Time on the device that edited the draft.
    pub typed_at_ms: i64,
}

/// Entries correspond to the questions in order. A draft may end early. In a reply, an empty entry skips one question.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ChatQuestionAnswers {
    pub id: ChatId,
    pub question_id: crate::model::ApprovalId,
    pub answers: Vec<crate::capability::asking::QuestionAnswer>,
}
