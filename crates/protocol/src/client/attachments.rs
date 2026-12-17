use serde::{Deserialize, Serialize};

use crate::attachment::{AttachmentBytes, MediaType};
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{AttachmentId, SessionId};

#[rrpc::service]
pub trait Attachments {
    /// Where the worker put a prompt's file, even after the hub released its bytes. The file may have changed or gone.
    #[rpc(timeout = RPC_TIMEOUT, retry = safe)]
    fn location(chat: SessionId, id: AttachmentId) -> Query<Location>;
}

#[must_use]
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub enum Location {
    /// The worker's full path. Opening it reads the file as it is now.
    #[n(1)]
    Placed(#[n(1)] String),
    /// The chat has this attachment but the worker hasn't saved it there yet.
    #[n(2)]
    NotPlaced,
    /// This chat has no attachment with that ID.
    #[n(3)]
    NotFound,
}

/// Sending the same `id` again returns the attachment it made, whatever else it says. Refused as [`MediaType::check`]
/// decides. A hub refuses a kind it doesn't know as unsupported, so a client finds out before it sends the prompt, and
/// can add the file as [`MediaType::Other`] instead.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AttachmentAdd {
    pub session_id: SessionId,
    pub id: AttachmentId,
    pub name: String,
    pub media_type: MediaType,
    pub data: AttachmentBytes,
}

/// Only the session it was added to has it, and once its prompt has gone, the hub keeps only images made of pixels, so
/// any other file, an SVG included, is not found. A video is refused with `InvalidRequest`, since it's read with
/// [`AttachmentReadRange`] as it plays.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AttachmentRead {
    pub session_id: SessionId,
    pub id: AttachmentId,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AttachmentData {
    pub data: AttachmentBytes,
}

/// Looks up the worker's path even after the hub has let go of the file's bytes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AttachmentLocate {
    pub session_id: SessionId,
    pub id: AttachmentId,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AttachmentLocation {
    /// The full path the worker chose, or `None` if it hasn't put the file in the worktree.
    pub path: Option<String>,
}

/// Reads part of an attachment, for playing a video an agent's text points to. Not found as `AttachmentRead`'s file
/// is, and refused with `InvalidRequest` when `length` is 0 or more than [`crate::model::MAX_RANGE_BYTES`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AttachmentReadRange {
    pub session_id: SessionId,
    pub id: AttachmentId,
    pub start: u64,
    pub length: u32,
}

/// The hub keeps one the session's draft, a queued prompt or a sent prompt still names, and one put in the worktree,
/// and never lets go of an image from the agent. One that isn't there changes nothing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AttachmentRemove {
    pub session_id: SessionId,
    pub id: AttachmentId,
}
