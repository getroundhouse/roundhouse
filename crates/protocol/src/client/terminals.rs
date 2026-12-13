//! A hub whose worker is from before terminals were sent as rows refuses those the worker doesn't know.

use serde::{Deserialize, Serialize};

use crate::model::{TerminalId, WorkspaceId};
use crate::terminal::{Bounds, Numbering, RowNumber, TerminalPoint, TerminalRange, TerminalSize, Typed};

/// Opening one with the same `id` again answers with the one open, and one that's another workspace's is refused with
/// `Conflict`. Refused unless the workspace is ready.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalOpen {
    pub workspace_id: WorkspaceId,
    pub id: TerminalId,
    pub size: TerminalSize,
}

/// In another numbering, the reply has no rows, and says which numbering the terminal's rows are in now.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalRows {
    pub id: TerminalId,
    pub numbering: Numbering,
    pub from: RowNumber,
    pub count: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalBounds {
    pub id: TerminalId,
    pub numbering: Numbering,
    pub at: TerminalPoint,
    pub of: Bounds,
}

/// Reads the text in `range`, and for a `rectangle`, only the columns between `range`'s two cells in each of its rows.
/// A page at a time, as [`TerminalTextReply`] says.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalText {
    pub id: TerminalId,
    pub numbering: Numbering,
    pub range: TerminalRange,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rectangle: bool,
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
