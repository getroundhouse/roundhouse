use std::time::Duration;

use async_trait::async_trait;
use protocol::capability::setup::ServerName;
use protocol::model::ToolServerId;

use crate::AgentError;

/// Includes CLI initialization and loading project instructions. Model turns have no RPC deadline.
pub const REPLY_WAIT: Duration = Duration::from_secs(30);

/// Its `url` is where its worker serves it, never the server's URL.
#[derive(Clone, Debug)]
pub struct HubToolServer {
    pub id: ToolServerId,
    pub name: ServerName,
    pub url: String,
}

/// A run can replace its CLI. The number identifies this lifetime within the run
/// without sending the OS start token, which can include a machine's boot ID.
#[derive(Clone)]
pub struct CliProcess {
    pub record: process::ProcessRecord,
    pub number: u32,
}

#[async_trait]
pub trait AgentProcess: Send + Sync {
    /// The owner vanished. Ask for immediate termination even if another caller holds a reference.
    /// The request alone cannot establish that the process exited.
    fn abandon(&self);

    fn capabilities(&self) -> protocol::capability::Capabilities;
    /// Refuses a control this run doesn't claim. An error from a compaction means this process didn't take it.
    async fn control(&self, control: &protocol::capability::Control) -> Result<(), AgentError>;
    /// Gives the agent a prompt once, and never holds it for later. What came of it arrives on the run's output as an
    /// [`ExecutionReport::Handoff`](crate::ExecutionReport::Handoff), in order with everything else the agent said, and
    /// can come before this returns. Give one prompt at a time.
    async fn hand_off(&self, handoff: &crate::Handoff) -> Result<(), crate::NotHandedOff>;
    /// Gives the agent every one of the hub's tool servers it's to have, as its worker serves each, in the place of
    /// those it was given before. Asked of a run whose claims say it takes them, rather than through
    /// [`AgentProcess::control`], since only the worker knows where it serves each.
    async fn set_tool_servers(&self, hubs: Vec<crate::HubToolServer>) -> Result<(), AgentError> {
        let _ = hubs;
        Err(AgentError::UnknownRequest("the agent can't be given other tool servers as it runs".into()))
    }
    /// The pid of the CLI, which leads its process group, or 0 once it has been reaped, since that pid may be another
    /// process's by then.
    fn pid(&self) -> u32 {
        self.cli().map_or(0, |cli| cli.record.pid)
    }
    /// Snapshot the launch record before measuring on another thread. Absent between CLIs and after exit.
    fn cli(&self) -> Option<CliProcess>;
    /// The process has exited, or can't be reached. A new prompt needs a new process, even though
    /// its last output may still be on the way.
    fn is_gone(&self) -> bool;
    /// Forces the process if it doesn't stop. Returns whether the adapter saw the process exit. A failed wait leaves it
    /// unknown. Limit the wait in case the process never exits.
    async fn stop(&self) -> bool;
}
