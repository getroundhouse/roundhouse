use std::sync::Arc;

use protocol::client::terminals::{TerminalClose, TerminalFit, TerminalTyped};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Terminal, TerminalId};
use protocol::terminal::{TerminalBoundsReply, TerminalFitReply, TerminalRowsReply, TerminalTextReply};
use protocol::worker::terminals::{self as worker, TerminalsClient};

use crate::hub::Hub;
use crate::hub::carrying_on::not_connected;
use crate::worker_link::{WorkerLink, worker_calls};

worker_calls!(TerminalsClient {
    worker::TerminalStart => start -> (),
    worker::TerminalTyped => typed -> (),
    worker::TerminalFit => fit -> TerminalFitReply,
    worker::TerminalStop => stop -> (),
    worker::TerminalRows => rows -> TerminalRowsReply,
    worker::TerminalBounds => bounds -> TerminalBoundsReply,
    worker::TerminalText => text -> Option<TerminalTextReply>,
});

impl Hub {
    /// Answers without waiting for the shell to end. The record goes once the worker says it has, as any shell's does.
    pub(crate) async fn terminal_close(&self, close: TerminalClose) -> Result<Terminal, ApiError> {
        let (record, link) = self.open_terminal(&close.id)?;
        link.call(worker::TerminalStop { terminal: close.id }).await?;
        Ok(record)
    }

    /// Admitted before it returns, so what's typed and new sizes reach the worker in the order they were asked for.
    pub(crate) fn terminal_typed(
        &self,
        typed: TerminalTyped,
    ) -> Result<impl Future<Output = Result<(), ApiError>> + use<>, ApiError> {
        let (_, link) = self.open_terminal(&typed.id)?;
        link.send(worker::TerminalTyped { terminal: typed.id, typed: typed.typed })
    }

    /// Answers once the worker says where the cells the client named went.
    pub(crate) fn terminal_fit(
        &self,
        fit: TerminalFit,
    ) -> Result<impl Future<Output = Result<TerminalFitReply, ApiError>> + use<>, ApiError> {
        let TerminalFit { id, size, numbering, keep } = fit;
        let (_, link) = self.open_terminal(&id)?;
        link.send(worker::TerminalFit { terminal: id, size, numbering, keep })
    }

    pub(super) fn open_terminal(&self, id: &TerminalId) -> Result<(Terminal, Arc<WorkerLink>), ApiError> {
        let record = self.terminals.record(id).ok_or_else(|| not_open(id))?;
        let link = self.running_worker(&record.workspace_id).ok_or_else(not_connected)?;
        Ok((record, link))
    }
}

pub(super) fn not_open(id: &TerminalId) -> ApiError {
    ApiError::new(ErrorCode::NotFound, format!("terminal {id} isn't open"))
}
