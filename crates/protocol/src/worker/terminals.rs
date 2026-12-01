//! A worker from before one of these requests refuses it as unsupported.

use serde::{Deserialize, Serialize};

use super::{Reply, Request, WorkerRequest, WorkerResponse};
use crate::model::TerminalId;
use crate::terminal::{
    Bounds, Numbering, RowNumber, TerminalBoundsReply, TerminalFitReply, TerminalPoint, TerminalRange,
    TerminalRowsReply, TerminalSize, TerminalTextReply, Typed,
};

/// Starting one that runs already changes nothing, so a hub can send it again.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalStart {
    pub terminal: TerminalId,
    pub size: TerminalSize,
    pub cwd: String,
    pub env: Vec<(String, String)>,
    /// By the hub's clock. The worker gives it back in [`RunningTerminal`], so a hub that takes over the worker orders
    /// its terminals by the same clock as the ones it opens itself.
    pub opened_at_ms: i64,
}

impl Request for TerminalStart {
    type Reply = ();

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::TerminalStart(self)
    }
}

/// A worker takes what's pressed in the order it was sent, after the sizes sent before it, unlike other requests, so a
/// hub needn't wait for each reply.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalTyped {
    pub terminal: TerminalId,
    pub typed: Typed,
}

impl Request for TerminalTyped {
    type Reply = ();

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::TerminalTyped(self)
    }
}

/// Keeps the cells in `keep`, as [`TerminalFitReply`](crate::terminal::TerminalFitReply) says. Taken in the order
/// sent, with what's pressed. Sent again, it starts no new numbering.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalFit {
    pub terminal: TerminalId,
    pub size: TerminalSize,
    pub numbering: Numbering,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keep: Vec<TerminalPoint>,
}

impl Request for TerminalFit {
    type Reply = TerminalFitReply;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::TerminalFit(self)
    }
}

impl Reply for TerminalFitReply {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::TerminalFit(fit) = response else { return Err(response) };
        Ok(fit)
    }
}

/// `count` from `from` on, or as many as come to [`MOST_ROWS`](crate::terminal::MOST_ROWS) or about a frame's worth,
/// whichever is fewer. A program can't write to history, so asking again gets the same. None while a full-screen
/// program is up, or once the terminal's rows are in another numbering.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalRows {
    pub terminal: TerminalId,
    pub numbering: Numbering,
    pub from: RowNumber,
    pub count: u32,
}

impl Request for TerminalRows {
    type Reply = TerminalRowsReply;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::TerminalRows(self)
    }
}

impl Reply for TerminalRowsReply {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::TerminalRows(rows) = response else { return Err(response) };
        Ok(rows)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalBounds {
    pub terminal: TerminalId,
    pub numbering: Numbering,
    pub at: TerminalPoint,
    pub of: Bounds,
}

impl Request for TerminalBounds {
    type Reply = TerminalBoundsReply;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::TerminalBounds(self)
    }
}

impl Reply for TerminalBoundsReply {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::TerminalBounds(bounds) = response else { return Err(response) };
        Ok(bounds)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalText {
    pub terminal: TerminalId,
    pub numbering: Numbering,
    pub range: TerminalRange,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rectangle: bool,
}

impl Request for TerminalText {
    type Reply = TerminalTextReply;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::TerminalText(self)
    }
}

impl Reply for TerminalTextReply {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::TerminalText(text) = response else { return Err(response) };
        Ok(text)
    }
}

/// While the hub watches, the worker sends it pictures, a whole one first, at most about 60 a second, and one frame at
/// a time. Only the hub that asked is sent them, so one that connects after watches again.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalWatch {
    pub terminal: TerminalId,
    pub watching: bool,
}

impl Request for TerminalWatch {
    type Reply = ();

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::TerminalWatch(self)
    }
}

/// Ends the shell and the job it runs in front. Ending one that's gone changes nothing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalStop {
    pub terminal: TerminalId,
}

impl Request for TerminalStop {
    type Reply = ();

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::TerminalStop(self)
    }
}

/// Lists the terminals that run, for a hub that connects to a worker another hub started, so it has their records
/// again.
#[derive(Clone, Copy, Debug)]
pub struct RunningTerminals;

impl Request for RunningTerminals {
    type Reply = RunningTerminalsReply;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::RunningTerminals
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RunningTerminalsReply {
    pub terminals: Vec<RunningTerminal>,
}

impl Reply for RunningTerminalsReply {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::RunningTerminals(running) = response else { return Err(response) };
        Ok(running)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RunningTerminal {
    pub terminal: TerminalId,
    pub opened_at_ms: i64,
}
