use protocol::client::Request as _;
use protocol::client::terminals::{
    TerminalBounds, TerminalClose, TerminalFit, TerminalOpen, TerminalRows, TerminalText, TerminalTyped,
};
use protocol::model::{Terminal, TerminalId, WorkspaceId};
use protocol::terminal::{
    Bounds, Numbering, RowNumber, TerminalBoundsReply, TerminalFitReply, TerminalPoint, TerminalRange,
    TerminalRowsReply, TerminalSize, TerminalTextReply, Typed,
};

use super::{Connection, Result};

impl Connection {
    /// `id` is new to the workspace, so opening it again opens it once.
    pub fn terminal_open(&self, workspace_id: &WorkspaceId, id: &TerminalId, size: TerminalSize) -> Result<Terminal> {
        self.call(TerminalOpen { workspace_id: workspace_id.clone(), id: id.clone(), size })
    }

    /// Rows from `from`, by their numbers in `numbering`. In another numbering, the reply has none, and says the one
    /// its rows are in now.
    pub fn terminal_rows(
        &self,
        id: &TerminalId,
        numbering: Numbering,
        from: RowNumber,
        count: u32,
    ) -> Result<TerminalRowsReply> {
        self.call(TerminalRows { id: id.clone(), numbering, from, count })
    }

    /// Sent without waiting for the reply, so a burst of keys isn't held to one a round trip. It still arrives in
    /// order, since a connection writes one request at a time. What's pressed with no connection fails, and is dropped.
    pub fn terminal_typed(&self, id: &TerminalId, typed: Typed) -> Result<()> {
        self.inner.send_only(TerminalTyped { id: id.clone(), typed }.into_request())
    }

    /// Fits the terminal to `size`, in order with what's pressed. `keep` is in `numbering`, and the reply says where
    /// each went in the numbering the new size starts.
    pub fn terminal_fit(
        &self,
        id: &TerminalId,
        size: TerminalSize,
        numbering: Numbering,
        keep: Vec<TerminalPoint>,
    ) -> Result<TerminalFitReply> {
        self.call(TerminalFit { id: id.clone(), size, numbering, keep })
    }

    /// The ends of the word or the line at `at`, as a double or a triple click selects them.
    pub fn terminal_bounds(
        &self,
        id: &TerminalId,
        numbering: Numbering,
        at: TerminalPoint,
        of: Bounds,
    ) -> Result<TerminalBoundsReply> {
        self.call(TerminalBounds { id: id.clone(), numbering, at, of })
    }

    /// A page of the text in `range`, or for a `rectangle`, of the columns between its two cells in each row. The reply
    /// says where the rest starts.
    pub fn terminal_text(
        &self,
        id: &TerminalId,
        numbering: Numbering,
        range: TerminalRange,
        rectangle: bool,
    ) -> Result<TerminalTextReply> {
        self.call(TerminalText { id: id.clone(), numbering, range, rectangle })
    }

    /// Returns the terminal's record as it last was, without waiting for the shell to end.
    pub fn terminal_close(&self, id: &TerminalId) -> Result<Terminal> {
        self.call(TerminalClose { id: id.clone() })
    }
}
