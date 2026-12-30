//! What a worker's session owner gives an agent, and the facts it hears back in the order the agent wrote them.

use protocol::attachment::AttachmentFile;
use protocol::model::ClientMessageId;
use protocol::prompt::{ModelSelection, Prompt};
use protocol::worker::executions::Intent;

/// One attempt to give an agent a prompt.
#[derive(Clone, Debug, PartialEq)]
pub struct Handoff {
    pub id: ClientMessageId,
    /// A turn it starts runs with its selection. With no selection it uses the agent's current settings.
    pub prompt: Prompt<AttachmentFile>,
    /// Only an immediate prompt can join a running turn, and only with settings the turn can take.
    pub intent: Intent,
    /// Goes before the prompt, unseen by the person.
    pub context: Option<String>,
}

/// Nothing of the prompt was written, so the agent can't have taken it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotHandedOff {
    /// [`AgentOutput::Exited`](crate::AgentOutput::Exited) follows, if it hasn't been read already.
    #[error("the agent had already exited")]
    Gone,
    #[error("the prompt's files couldn't be read")]
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandoffOutcome {
    /// The agent said it took the prompt.
    Accepted,
    /// The agent took nothing, and could take the same prompt later.
    Blocked,
    /// The agent took nothing, and would refuse the same prompt again.
    Rejected { why: String },
    /// The agent may have taken the prompt, and may yet. Evidence rather than an end, since `Accepted` can still
    /// follow. Once the run has exited, nothing more can come of the prompt.
    Unknown { why: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activity {
    Working,
    WaitingApproval,
}

/// One ordered stream per run. Only `Begin` opens a turn. Emit the main agent's
/// `TurnEnded` event once to close it, before reporting any subsequent readiness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExecutionReport {
    Begin {
        activity: Activity,
        takes_input: bool,
        selection: ModelSelection,
    },
    /// A continuation or approval changes the current turn, even if its native name changed.
    During {
        activity: Activity,
        takes_input: bool,
        selection: ModelSelection,
    },
    /// Fresh evidence between turns. This cannot finish a turn.
    Between {
        takes_input: bool,
        selection: ModelSelection,
    },
    Handoff {
        prompt: ClientMessageId,
        outcome: HandoffOutcome,
    },
}
