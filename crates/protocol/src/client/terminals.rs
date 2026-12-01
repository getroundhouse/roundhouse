//! A hub whose worker is from before terminals were sent as rows refuses those the worker doesn't know.

use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::model::{Terminal, TerminalId, WorkspaceId};
use crate::terminal::{
    Bounds, Numbering, RowNumber, TerminalBoundsReply, TerminalFitReply, TerminalPoint, TerminalRange,
    TerminalRowsReply, TerminalSize, TerminalTextReply, Typed,
};

/// Opening one with the same `id` again answers with the one open, and one that's another workspace's is refused with
/// `Conflict`. Refused unless the workspace is ready.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalOpen {
    pub workspace_id: WorkspaceId,
    pub id: TerminalId,
    pub size: TerminalSize,
}

impl Request for TerminalOpen {
    type Reply = Terminal;

    fn into_request(self) -> ClientRequest {
        ClientRequest::TerminalOpen(self)
    }
}

impl Reply for Terminal {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Terminal(terminal) = response else { return Err(response) };
        Ok(terminal)
    }
}

/// In another numbering, the reply has no rows, and says which numbering the terminal's rows are in now.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalRows {
    pub id: TerminalId,
    pub numbering: Numbering,
    pub from: RowNumber,
    pub count: u32,
}

impl Request for TerminalRows {
    type Reply = TerminalRowsReply;

    fn into_request(self) -> ClientRequest {
        ClientRequest::TerminalRows(self)
    }
}

impl Reply for TerminalRowsReply {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::TerminalRows(rows) = response else { return Err(response) };
        Ok(rows)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalBounds {
    pub id: TerminalId,
    pub numbering: Numbering,
    pub at: TerminalPoint,
    pub of: Bounds,
}

impl Request for TerminalBounds {
    type Reply = TerminalBoundsReply;

    fn into_request(self) -> ClientRequest {
        ClientRequest::TerminalBounds(self)
    }
}

impl Reply for TerminalBoundsReply {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::TerminalBounds(bounds) = response else { return Err(response) };
        Ok(bounds)
    }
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

impl Request for TerminalText {
    type Reply = TerminalTextReply;

    fn into_request(self) -> ClientRequest {
        ClientRequest::TerminalText(self)
    }
}

impl Reply for TerminalTextReply {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::TerminalText(text) = response else { return Err(response) };
        Ok(text)
    }
}

/// Unlike other requests, it isn't safe to send again: a client sends what's pressed once, and drops what's pressed
/// while it can't reach the hub, as a terminal over SSH does. A hub takes what one connection types in the order it was
/// sent, so a client needn't wait for each reply.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalTyped {
    pub id: TerminalId,
    pub typed: Typed,
}

impl Request for TerminalTyped {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::TerminalTyped(self)
    }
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

impl Request for TerminalFit {
    type Reply = TerminalFitReply;

    fn into_request(self) -> ClientRequest {
        ClientRequest::TerminalFit(self)
    }
}

impl Reply for TerminalFitReply {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::TerminalFit(fit) = response else { return Err(response) };
        Ok(fit)
    }
}

/// Ends the shell and its job in front. Answers once the worker has been told, without waiting for the shell to end,
/// and the feed says it's removed once it has. Closing one that's gone is refused with `NotFound`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalClose {
    pub id: TerminalId,
}

impl Request for TerminalClose {
    type Reply = Terminal;

    fn into_request(self) -> ClientRequest {
        ClientRequest::TerminalClose(self)
    }
}
