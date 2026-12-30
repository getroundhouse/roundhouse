//! One chat sees one agent through this service. The worker and its adapter own delivery together. The hub
//! offers one prompt and one control at a time, and can always ask for Stop. Only the ordered stream answers those
//! commands. A connection can change without losing the chat. A replacement stream cannot answer for the old one.
//!
//! [`HubToWorker`](super::v8::HubToWorker) carries this service alongside the workspace's other calls.
//! The worker must have a launch prepared for a chat before it serves it.

mod events;
mod execution;
mod output;
mod service;
#[cfg(test)]
mod tests;

pub use events::{
    ControlOutcome, EndRunOutcome, OpenedConversation, PromptFailure, RunExit, Said, SentCommand, TurnEnd, WorkerEvent,
};
pub use execution::{AgentRun, Execution, Foreground, Input, Steering, TurnId};
pub use output::{FilePart, LiveChange, LiveOutput, LiveUpdate};
pub use service::{
    Compaction, ControlId, ControlRequest, ExecutionCommands, Executions, ExecutionsClient, ExecutionsService, Intent,
    LaunchRequest, MAX_PROMPT_ID_BYTES, Opening, PromptDelivery, StopRequest,
};
