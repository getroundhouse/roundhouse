use serde::{Deserialize, Serialize};

use super::PromptRefusal;
use crate::event::AgentTask;
use crate::model::{AgentKind, AskingToCompact, ClientMessageId, QueuedPrompt, Seq};
use crate::worker::sessions::Steering;

/// A chat as every client shows it. The hub makes it from the same facts that decide what it sends next.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatView {
    #[n(1)]
    pub status: ChatStatus,
    /// `status` and `tasks` are the last known, from before the hub lost its worker or while it catches up.
    #[n(2)]
    pub stale: bool,
    /// Those still to be settled, in order.
    #[n(3)]
    pub prompts: Vec<PromptView>,
    /// Delivery ended without an answer. The person can send the prompt again with a new ID.
    #[n(4)]
    pub unconfirmed: Vec<Unconfirmed>,
    /// Of the prompt that goes next, or of Stop.
    #[n(5)]
    pub waiting: Option<Waiting>,
    /// Set while queued prompts stay put, after a failure, until someone sends another.
    #[n(6)]
    pub suspended: Option<Failure>,
    #[n(7)]
    pub tasks: Vec<AgentTask>,
    #[n(8)]
    pub agent: AgentKind,
    /// What the turn under way takes. `None` if a prompt can't join it.
    #[n(9)]
    pub steering: Option<Steering>,
    /// Why a prompt for another agent can't be sent now. It can still be queued.
    #[n(10)]
    pub switch_refused: Option<PromptRefusal>,
    #[n(11)]
    pub compacting: AskingToCompact,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatStatus {
    /// A prompt is on its way and no turn is running.
    #[n(1)]
    Preparing,
    #[n(2)]
    Starting,
    #[n(3)]
    Working,
    #[n(4)]
    WaitingApproval,
    #[n(5)]
    Idle,
    #[n(6)]
    Failed,
    /// With the cause, if the attempt failed.
    #[n(7)]
    Stopping(#[n(1)] Option<String>),
    #[n(8)]
    Stopped,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(clippy::large_enum_variant, reason = "a chat has few waiting, and each view is made once and sent")]
pub enum PromptView {
    /// The person can still edit it.
    #[n(1)]
    Queued(#[n(1)] QueuedPrompt),
    #[n(2)]
    Sent {
        #[n(1)]
        id: ClientMessageId,
        /// Where the transcript has it.
        #[n(2)]
        logged: Seq,
        #[n(3)]
        state: PromptState,
    },
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptState {
    /// Not with the worker.
    #[n(1)]
    Pending,
    #[n(2)]
    Sending,
    /// It went to the worker, and what came of it isn't known.
    #[n(3)]
    Uncertain,
}

/// A prompt that may have reached the agent. Stop can withdraw it without settling that question.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unconfirmed {
    #[n(1)]
    pub id: ClientMessageId,
    #[n(2)]
    pub withdrawn: bool,
}

/// Something outside the session that delivery waits for.
#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    #[n(1)]
    ChatClosed,
    #[n(2)]
    WorkspaceUnavailable,
    #[n(3)]
    EndingForArchive,
    #[n(4)]
    SetupRunning,
    #[n(6)]
    Unknown,
}

/// Why the next prompt, or Stop, can't go yet.
#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waiting {
    #[n(1)]
    Held(#[n(1)] Hold),
    /// The goal to be met or cleared, for a queued prompt. No other status lets the queue move.
    #[n(2)]
    Goal,
    /// The worker to have its files.
    #[n(3)]
    Files,
    /// The worker to have what a launch would need.
    #[n(4)]
    Preparing,
    /// Its outcome, or that of the prompt before it.
    #[n(5)]
    Handoff,
    #[n(6)]
    Connection,
    #[n(7)]
    Replay,
    #[n(8)]
    AgentStarting,
    #[n(9)]
    AgentEnding,
    /// The running agent to go, since the prompt is for another.
    #[n(10)]
    AnotherAgent,
    /// The hub to find a login for the agent the chat is to change to.
    #[n(11)]
    Login,
    /// The chat to leave a mode that the prompt's agent doesn't have. It can be an agent that takes over no chat at
    /// all, and then only Stop helps.
    #[n(12)]
    AgentUnfit,
    /// Someone to answer the agent, which takes no input until then.
    #[n(13)]
    Approval,
    /// The turn's end, for a prompt that can't join it.
    #[n(14)]
    TurnEnd,
    /// The goal to stop being active, for a prompt with other settings than the turns the agent starts for it.
    #[n(15)]
    GoalTurns,
    /// The agent to take input again.
    #[n(16)]
    Input,
    #[n(17)]
    StopOutcome,
    /// Someone to press Stop again.
    #[n(18)]
    StopAgain,
    #[n(19)]
    Unknown,
}

/// The hub also keeps it as JSON.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "failed", rename_all = "snake_case")]
pub enum Failure {
    #[n(1)]
    Turn {
        #[n(1)]
        errors: Vec<String>,
    },
    #[n(2)]
    Launch {
        #[n(1)]
        cause: String,
    },
    /// During a turn.
    #[n(3)]
    Exit {
        #[n(1)]
        code: Option<i32>,
        #[n(2)]
        signal: Option<i32>,
    },
    /// The worker was replaced during a turn, so nobody can say how the turn ended.
    #[n(4)]
    Interrupted,
    #[serde(other)]
    #[n(5)]
    Unknown,
}
