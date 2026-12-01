//! The hub keeps none of a terminal's history, so it asks the worker, and waits only as long as one that answers at
//! once is given, since the worker's terminal thread answers between reads and the client can ask again.

use protocol::client::ApiError;
use protocol::client::terminals::{TerminalBounds, TerminalRows, TerminalText};
use protocol::model::TerminalId;
use protocol::terminal::{TerminalBoundsReply, TerminalRowsReply, TerminalTextReply};
use protocol::worker::{self, Request};

use crate::hub::Hub;

impl Hub {
    pub(crate) async fn terminal_rows(&self, asked: TerminalRows) -> Result<TerminalRowsReply, ApiError> {
        let TerminalRows { id, numbering, from, count } = asked;
        self.read_terminal(&id, worker::TerminalRows { terminal: id.clone(), numbering, from, count }).await
    }

    pub(crate) async fn terminal_bounds(&self, asked: TerminalBounds) -> Result<TerminalBoundsReply, ApiError> {
        let TerminalBounds { id, numbering, at, of } = asked;
        self.read_terminal(&id, worker::TerminalBounds { terminal: id.clone(), numbering, at, of }).await
    }

    pub(crate) async fn terminal_text(&self, asked: TerminalText) -> Result<TerminalTextReply, ApiError> {
        let TerminalText { id, numbering, range, rectangle } = asked;
        self.read_terminal(&id, worker::TerminalText { terminal: id.clone(), numbering, range, rectangle }).await
    }

    async fn read_terminal<R: Request>(&self, id: &TerminalId, request: R) -> Result<R::Reply, ApiError> {
        let (_, link) = self.open_terminal(id)?;
        link.call_at_once(request).await?
    }
}
