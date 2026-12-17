use serde::{Deserialize, Serialize};

use super::{
    Bounds, Numbering, RowNumber, TerminalBoundsReply, TerminalPoint, TerminalRange, TerminalRowsReply,
    TerminalTextReply,
};
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{Rev, TerminalId};

/// In another numbering, the reply has no rows, and says which numbering the terminal's rows are in now.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalRows {
    #[n(1)]
    pub id: TerminalId,
    #[n(2)]
    pub numbering: Numbering,
    #[n(3)]
    pub from: RowNumber,
    #[n(4)]
    pub count: u32,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalBounds {
    #[n(1)]
    pub id: TerminalId,
    #[n(2)]
    pub numbering: Numbering,
    #[n(3)]
    pub at: TerminalPoint,
    #[n(4)]
    pub of: Bounds,
}

/// Reads the text in `range`, and for a `rectangle`, only the columns between `range`'s two cells in each of its rows.
/// A page at a time, as [`TerminalTextReply`] says.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalText {
    #[n(1)]
    pub id: TerminalId,
    #[n(2)]
    pub numbering: Numbering,
    #[n(3)]
    pub range: TerminalRange,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[n(4)]
    pub rectangle: bool,
}

/// The same hub can adopt a shell on a new worker link. A copy in progress stops at that change of record.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectionPage {
    #[n(1)]
    pub record: Rev,
    #[n(2)]
    pub page: TerminalTextReply,
    /// Even the first page of a long selection must still be retained when the last page arrives.
    #[n(3)]
    pub first: RowNumber,
}

pub type ReadResult<T> = Result<T, ReadFailure>;

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadFailure {
    #[n(1)]
    NotOpen,
    #[n(2)]
    Unavailable,
    #[n(3)]
    InvalidRange,
    #[n(4)]
    SelectionLost,
}

#[rrpc::service]
pub trait Terminals {
    #[rpc(timeout = RPC_TIMEOUT, retry = safe)]
    fn rows(request: TerminalRows) -> Query<ReadResult<TerminalRowsReply>>;

    #[rpc(timeout = RPC_TIMEOUT, retry = safe)]
    fn bounds(request: TerminalBounds) -> Query<ReadResult<TerminalBoundsReply>>;

    #[rpc(timeout = RPC_TIMEOUT, retry = safe)]
    fn text(request: TerminalText, continuing: Option<Rev>) -> Query<ReadResult<SelectionPage>>;
}
