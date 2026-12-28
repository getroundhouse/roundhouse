//! What a worker's session owner gives an agent, and the facts it hears back in the order the agent wrote them.

use protocol::attachment::AttachmentFile;
use protocol::model::ClientMessageId;
use protocol::prompt::{ModelSelection, Prompt};

/// A turn as its agent names it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TurnId(String);

impl TurnId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for TurnId {
    fn from(id: &str) -> Self {
        Self(id.to_owned())
    }
}

/// One attempt to give an agent a prompt.
#[derive(Clone, Debug, PartialEq)]
pub struct Handoff {
    pub id: ClientMessageId,
    /// Its `separate_turn` keeps it out of a turn already running. A turn it starts runs with its selection, and it
    /// joins only one that already does. With no selection it uses the agent's current settings.
    pub prompt: Prompt<AttachmentFile>,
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
    Accepted { turn: Option<TurnId> },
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
    Idle,
    /// `None` until the agent names its turn.
    Running(Option<TurnId>),
    WaitingApproval(Option<TurnId>),
}

/// What the agent's own conversation is doing. Work it left in the background is reported as its tasks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentForeground {
    pub activity: Activity,
    /// Whether it could take an immediate prompt now, by steering its turn or by starting one.
    pub takes_input: bool,
    /// What its turns run with. A prompt that starts one can change it.
    pub selection: ModelSelection,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExecutionReport {
    /// Whole, each time it changes. A turn's `TurnEnded` comes before the foreground that shows it over.
    Foreground(AgentForeground),
    /// A `Foreground` showing why comes before a `Blocked`.
    Handoff { prompt: ClientMessageId, outcome: HandoffOutcome },
}
