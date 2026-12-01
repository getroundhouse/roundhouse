use crate::AgentError;
use async_trait::async_trait;

#[async_trait]
pub trait AgentProcess: Send + Sync {
    fn capabilities(&self) -> protocol::capability::Capabilities;
    /// Refuses a control this run doesn't claim. An error from a prompt or a compaction means this process didn't take
    /// it, and only [`AgentProcess::is_gone`] permits starting another for it. A prompt can say nothing when it carries
    /// files.
    async fn control(&self, control: &protocol::capability::Control) -> Result<(), AgentError>;
    /// The CLI's, which leads its process group, or 0 once it has been reaped, since its pid may be another process's
    /// by then.
    fn pid(&self) -> u32;
    /// The process has exited, or can't be reached. A new prompt needs a new process, even though
    /// its last output may still be on the way.
    fn is_gone(&self) -> bool;
    /// Forces the process if it doesn't stop. Resolves once it has exited.
    async fn stop(&self);
}
