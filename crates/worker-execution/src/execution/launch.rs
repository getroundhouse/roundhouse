use std::fmt;
use std::pin::Pin;
use std::sync::Arc;

use agent_interface::{AgentError, AgentOutput, AgentProcess, HubToolServer};
use protocol::attachment::{Attachment, AttachmentFile};
use protocol::model::{RunId, ToolServerId};
use protocol::prompt::ModelSelection;
use protocol::worker::executions::LaunchRequest;
use tokio::sync::{mpsc, watch};

use super::Enrich;

type Starting = Pin<Box<dyn Future<Output = Result<Arc<dyn AgentProcess>, AgentError>> + Send>>;

type StartAgent =
    dyn FnOnce(mpsc::Sender<AgentOutput>, watch::Sender<bool>, watch::Receiver<Option<u64>>) -> Starting + Send;

/// What the worker holds ready for one chat's commands. Each is asked as a command is admitted, so none can wait.
pub trait PreparedChat: Send + Sync {
    /// What starts the agent if none is running. A cause the person should hear is the launch's own failure, since a
    /// prompt that joins a running agent never needs it.
    fn launch(&self, request: LaunchRequest) -> rrpc::Result<Launch>;

    /// Where each is on this machine.
    fn files(&self, files: Vec<Attachment>) -> rrpc::Result<Vec<AttachmentFile>>;

    /// Those the worker still serves, in the order asked.
    fn tool_servers(&self, ids: &[ToolServerId]) -> rrpc::Result<Vec<HubToolServer>>;
}

/// A run that's ready to start. Finding the CLI comes before this, so a slow download never holds up the chat's
/// Stop.
pub struct Launch {
    pub(super) run: RunId,
    pub(super) selection: ModelSelection,
    pub(super) enrich: Option<Box<dyn Enrich>>,
    start: Box<StartAgent>,
}

impl Launch {
    /// `start` is given where the agent's output goes, and what to set once its process has gone. It has to have the
    /// agent report its execution. The receiver names the turn a tool call can be admitted under.
    pub fn new(
        run: RunId,
        selection: ModelSelection,
        start: impl FnOnce(mpsc::Sender<AgentOutput>, watch::Sender<bool>, watch::Receiver<Option<u64>>) -> Starting
        + Send
        + 'static,
    ) -> Self {
        Self { run, selection, enrich: None, start: Box::new(start) }
    }

    #[must_use]
    pub fn enriched_by(self, enrich: impl Enrich + 'static) -> Self {
        Self { enrich: Some(Box::new(enrich)), ..self }
    }

    /// Starts nothing until it's polled.
    pub(super) fn start(
        self,
        output: mpsc::Sender<AgentOutput>,
        gone: watch::Sender<bool>,
        turn: watch::Receiver<Option<u64>>,
    ) -> Starting {
        (self.start)(output, gone, turn)
    }
}

impl fmt::Debug for Launch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Launch").field("run", &self.run).finish_non_exhaustive()
    }
}
