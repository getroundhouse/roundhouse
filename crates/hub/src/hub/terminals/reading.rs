//! The worker holds the only scrollback. Its terminal thread answers between reads of the program's output.

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Rev, TerminalId};
use protocol::terminal::reads::SelectionPage;
use protocol::terminal::{
    MOST_ROWS, MOST_TEXT_BYTES, TerminalBounds, TerminalBoundsReply, TerminalRows, TerminalRowsReply, TerminalText,
    TerminalTextReply,
};
use protocol::worker;

use super::terminal_calls::not_open;
use crate::hub::Hub;
use crate::worker_link::WorkerLink;

impl Hub {
    pub(crate) async fn terminal_rows(&self, asked: TerminalRows) -> Result<TerminalRowsReply, ApiError> {
        let TerminalRows { id, numbering, from, count } = asked;
        let count = count.min(MOST_ROWS);
        if from.get().checked_add(u64::from(count)).is_none() {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "terminal row number out of range"));
        }
        self.read_terminal(&id, async |link, _| {
            link.call_at_once(worker::TerminalRows { terminal: id.clone(), numbering, from, count }).await?
        })
        .await
    }

    pub(crate) async fn terminal_bounds(&self, asked: TerminalBounds) -> Result<TerminalBoundsReply, ApiError> {
        let TerminalBounds { id, numbering, at, of } = asked;
        self.read_terminal(&id, async |link, _| {
            link.call_at_once(worker::TerminalBounds { terminal: id.clone(), numbering, at, of }).await?
        })
        .await
    }

    pub(crate) async fn terminal_text(&self, asked: TerminalText) -> Result<TerminalTextReply, ApiError> {
        self.read_terminal(&asked.id, async |link, _| text(link, &asked).await).await
    }

    /// None if the shell changed, its rows were renumbered or the start of the page was evicted.
    pub(crate) async fn terminal_selection(
        &self,
        asked: TerminalText,
        continuing: Option<Rev>,
    ) -> Result<Option<SelectionPage>, ApiError> {
        self.read_terminal(&asked.id, async |link, record| {
            if continuing.is_some_and(|previous| previous != record) {
                return Ok(None);
            }
            let page = text(link, &asked).await?;
            if page.numbering != asked.numbering {
                return Ok(None);
            }
            let TerminalText { id, numbering, range, .. } = &asked;
            if page.text.len() > MOST_TEXT_BYTES {
                return Err(ApiError::new(ErrorCode::Worker, "terminal text page too large"));
            }
            // Goes at worker protocol 8, once no worker needs the 6 adapter. On 6 the mirror silently clips the
            // range. Check retention on the same shell and numbering until the mirror reports it with the text.
            let check =
                worker::TerminalRows { terminal: id.clone(), numbering: *numbering, from: range.from.row, count: 0 };
            let kept = link.call_at_once(check).await??;
            if kept.numbering != *numbering || kept.first > range.from.row {
                return Ok(None);
            }
            Ok(Some(SelectionPage { record, page, first: kept.first }))
        })
        .await
    }

    async fn read_terminal<T>(
        &self,
        id: &TerminalId,
        read: impl AsyncFnOnce(&WorkerLink, Rev) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let (record, link) = self.open_terminal(id)?;
        let result = read(&link, record.rev).await?;
        let (current, worker) = self.open_terminal(id)?;
        if current != record || worker.id != link.id {
            return Err(not_open(id));
        }
        Ok(result)
    }
}

async fn text(link: &WorkerLink, asked: &TerminalText) -> Result<TerminalTextReply, ApiError> {
    let TerminalText { ref id, numbering, range, rectangle } = *asked;
    link.call_at_once(worker::TerminalText { terminal: id.clone(), numbering, range, rectangle }).await?
}
