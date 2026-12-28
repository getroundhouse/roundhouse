//! What a test prepares a chat with.

use std::sync::Arc;

use agents::{AgentError, AgentOptions, AgentOutput, AgentProcess, HubToolServer};
use protocol::attachment::{Attachment, AttachmentFile};
use protocol::model::{RunId, ToolServerId};
use protocol::prompt::ModelSelection;
use protocol::worker::AgentSpec;
use protocol::worker::sessions::LaunchRequest;
use rrpc::Error;
use tokio::sync::mpsc;

use super::{Launch, PreparedChat};

/// A chat with no files on its machine and no tool servers.
pub struct Launches<F>(pub F);

impl<F: Fn(LaunchRequest) -> Launch + Send + Sync> PreparedChat for Launches<F> {
    fn launch(&self, request: LaunchRequest) -> rrpc::Result<Launch> {
        Ok((self.0)(request))
    }

    fn files(&self, files: Vec<Attachment>) -> rrpc::Result<Vec<AttachmentFile>> {
        if files.is_empty() { Ok(Vec::new()) } else { Err(Error::Conflict) }
    }

    fn tool_servers(&self, ids: &[ToolServerId]) -> rrpc::Result<Vec<HubToolServer>> {
        if ids.is_empty() { Ok(Vec::new()) } else { Err(Error::Conflict) }
    }
}

/// Launches one of the agents' CLIs, or a stand-in for one.
pub fn cli(spec: AgentSpec, options: AgentOptions) -> Result<Launch, AgentError> {
    let selection = agents::selection(&spec)?;
    Ok(Launch::new(spec.run, selection, move |output, gone| {
        Box::pin(agents::spawn(spec, output, AgentOptions { gone, ..options }))
    }))
}

/// Launches a stand-in process.
pub fn stand_in(
    run: RunId,
    agent: impl FnOnce(mpsc::Sender<AgentOutput>) -> Arc<dyn AgentProcess> + Send + 'static,
) -> Launch {
    let selection = ModelSelection::execution(&protocol::fixtures::session("s"));
    Launch::new(run, selection, move |output, _| Box::pin(async move { Ok(agent(output)) }))
}
