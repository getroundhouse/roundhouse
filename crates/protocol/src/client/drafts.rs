//! Keeping what's kept already changes nothing, so sending one again does nothing more.

use serde::{Deserialize, Serialize};

use crate::attachment::{AttachmentBytes, MediaType};
use crate::model::{
    AttachmentId, CommentDraft, DecisionDraft, DraftToKeep, NewWorkspaceDraftToKeep, SessionId, WorkspaceId,
};

/// An empty one clears it. Of two changes, the hub keeps the one typed last, so a change typed before the draft it has
/// is refused with `Conflict`, unless it says what's kept already, and the client shows the hub's draft in its place.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionDraft {
    pub id: SessionId,
    pub draft: DraftToKeep,
    /// By the device's clock, so one typed while the hub couldn't be reached keeps its time. The hub takes one later
    /// than its own clock as typed now, so a device whose clock runs ahead can't keep every other client's change out.
    /// A change without it counts as typed when it arrives, and is never refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typed_at_ms: Option<i64>,
}

/// Keeps a draft answer to the request the session's agent is waiting on. `None` clears it, as one with nothing chosen
/// or typed does, and so does the request being answered or cancelled, after which one for it is left out.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionDecisionDraft {
    pub id: SessionId,
    pub draft: Option<DecisionDraft>,
}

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
    /// Uses the same device clock and conflict rule as `SessionDraft`.
    pub typed_at_ms: i64,
}

/// Entries correspond to the questions in order. A draft may end early. In a reply, an empty entry skips one question.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ChatQuestionAnswers {
    pub id: SessionId,
    pub question_id: crate::model::ApprovalId,
    pub answers: Vec<crate::capability::asking::QuestionAnswer>,
}
