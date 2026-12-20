use serde::{Deserialize, Serialize};

use super::rows::{Numbering, RowNumber, TerminalRow};

/// The most rows a worker sends for one ask, so one asks for little of the terminal's thread, whose reading is a few
/// milliseconds at the widest.
pub const MOST_ROWS: u32 = 200;

/// In the terminal's numbering now, so a client that asked in one that has gone learns the new.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalRowsReply {
    #[n(1)]
    pub numbering: Numbering,
    #[n(2)]
    pub first: RowNumber,
    #[n(3)]
    pub top: RowNumber,
    /// The number of the first of `rows`, which is `first` if that's after what was asked for.
    #[n(4)]
    pub from: RowNumber,
    #[n(5)]
    pub rows: Vec<TerminalRow>,
}
