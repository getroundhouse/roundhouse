use std::collections::HashMap;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::TerminalId;
use protocol::terminal::{TerminalBoundsReply, TerminalFitReply, TerminalRowsReply, TerminalTextReply};
use protocol::worker::{
    RunningTerminal, TerminalBounds, TerminalFit, TerminalRows, TerminalStart, TerminalText, TerminalWatch,
};

use super::TerminalShows;
use crate::sender::WorkerSender;

#[derive(Default)]
pub(crate) struct TerminalsState {
    opened: HashMap<TerminalId, i64>,
}

fn unsupported() -> ApiError {
    ApiError::new(ErrorCode::Unsupported, "test-worker was built without the `terminals` feature")
}

impl TerminalsState {
    pub(crate) fn seed(&mut self, id: TerminalId, opened_at_ms: i64, _shows: &TerminalShows) {
        self.opened.insert(id, opened_at_ms);
    }

    pub(crate) fn start(&mut self, start: &TerminalStart) {
        self.opened.entry(start.terminal.clone()).or_insert(start.opened_at_ms);
    }

    pub(crate) fn stop(&mut self, id: &TerminalId) {
        self.opened.remove(id);
    }

    pub(crate) fn running(&self) -> Vec<RunningTerminal> {
        self.opened
            .iter()
            .map(|(id, opened_at_ms)| RunningTerminal { terminal: id.clone(), opened_at_ms: *opened_at_ms })
            .collect()
    }

    pub(crate) fn watch(&mut self, _watch: &TerminalWatch, _sender: &WorkerSender) -> Result<(), ApiError> {
        Err(unsupported())
    }

    pub(crate) fn write_output(
        &mut self,
        _id: &TerminalId,
        _bytes: &[u8],
        _sender: &WorkerSender,
    ) -> Result<(), ApiError> {
        Err(unsupported())
    }

    pub(crate) fn fit(&mut self, _fit: &TerminalFit, _sender: &WorkerSender) -> Result<TerminalFitReply, ApiError> {
        Err(unsupported())
    }

    pub(crate) fn rows(&mut self, _rows: &TerminalRows) -> Result<TerminalRowsReply, ApiError> {
        Err(unsupported())
    }

    pub(crate) fn bounds(&mut self, _bounds: &TerminalBounds) -> Result<TerminalBoundsReply, ApiError> {
        Err(unsupported())
    }

    pub(crate) fn text(&mut self, _text: &TerminalText) -> Result<TerminalTextReply, ApiError> {
        Err(unsupported())
    }
}
