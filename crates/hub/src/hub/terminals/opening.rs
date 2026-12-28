use std::sync::Arc;
use std::time::Duration;

use protocol::client::terminals::TerminalOpen;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Terminal, TerminalId, WorkspaceId};
use protocol::paths;
use protocol::terminal::TerminalSize;
use protocol::worker::terminals::TerminalStart;
use tokio::time::timeout;

use super::open_terminals::{Asked, Waiting};
use crate::hub::Hub;

/// For the worker's list to say what its answer already has.
const LISTED_WITHIN: Duration = Duration::from_secs(5);

impl Hub {
    /// One open already is answered with its record. One whose start got no answer may run all the same, and is then
    /// open once its worker lists it.
    pub(crate) async fn terminal_open(self: &Arc<Self>, open: TerminalOpen) -> Result<Terminal, ApiError> {
        let TerminalOpen { workspace_id, id, size } = open;
        // Its ID names the files the worker keeps its process records in, so one the worker would refuse is refused
        // before anything is noted or started.
        paths::file_name_id("a terminal's", id.as_str())?;
        let mut waiting = match self.terminals.ask(&id, &workspace_id)? {
            Asked::Open(record) => return Ok(record),
            Asked::Opening(waiting) => waiting,
        };
        let Waiting { opened, .. } = &mut waiting;
        match self.terminal_start(id, &workspace_id, size).await {
            Ok(()) => {}
            Err(e) => return opened.try_recv().unwrap_or(Err(e)),
        }
        let unlisted = || ApiError::new(ErrorCode::Worker, "the terminal's shell ended at once, or its worker went");
        timeout(LISTED_WITHIN, opened).await.ok().and_then(Result::ok).ok_or_else(unlisted)?
    }

    async fn terminal_start(
        self: &Arc<Self>,
        terminal: TerminalId,
        workspace_id: &WorkspaceId,
        size: TerminalSize,
    ) -> Result<(), ApiError> {
        let opened_at_ms = self.now_ms();
        let ready = self.ready_worktree(workspace_id).await?;
        let (link, cwd) = (ready.link().clone(), ready.path().to_owned());
        let workspace = ready.into_ready().into_workspace();
        let env = self.workspace_env(&workspace).await?;
        link.call(TerminalStart { terminal, size, cwd, env, opened_at_ms }).await
    }

    /// Answers with one the stand-in worker runs already as it is.
    #[cfg(feature = "testing")]
    pub async fn seed_terminal(self: &Arc<Self>, open: TerminalOpen) -> Result<Terminal, ApiError> {
        self.terminal_open(open).await
    }
}
