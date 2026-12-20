//! A hub whose worker is from before terminals were sent as rows refuses those the worker doesn't know.

use serde::{Deserialize, Serialize};

use crate::model::{TerminalId, WorkspaceId};
use crate::terminal::{Numbering, TerminalPoint, TerminalSize, Typed};
pub use crate::terminal::{TerminalBounds, TerminalRows, TerminalText};

/// Opening one with the same `id` again answers with the one open, and one that's another workspace's is refused with
/// `Conflict`. Refused unless the workspace is ready.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalOpen {
    pub workspace_id: WorkspaceId,
    pub id: TerminalId,
    pub size: TerminalSize,
}

/// Unlike other requests, it isn't safe to send again: a client sends what's pressed once, and drops what's pressed
/// while it can't reach the hub, as a terminal over SSH does. A hub takes what one connection types in the order it was
/// sent, so a client needn't wait for each reply.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalTyped {
    pub id: TerminalId,
    pub typed: Typed,
}

/// Keeps the cells in `keep`, as [`TerminalFitReply`] says. A hub takes it in order with what's pressed, so a key
/// pressed after it reaches a program that has the new size. Sent again, it starts no new numbering. Refused with more
/// than [`MOST_KEPT_POINTS`](crate::terminal::MOST_KEPT_POINTS) cells to keep.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalFit {
    pub id: TerminalId,
    pub size: TerminalSize,
    pub numbering: Numbering,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keep: Vec<TerminalPoint>,
}

/// Ends the shell and its job in front. Answers once the worker has been told, without waiting for the shell to end,
/// and the feed says it's removed once it has. Closing one that's gone is refused with `NotFound`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalClose {
    pub id: TerminalId,
}
