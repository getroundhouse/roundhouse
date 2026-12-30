use super::PromptRefusal;
use crate::capability::approvals::ApprovalMode;
use crate::model::{AccountId, AccountSource, AskingToCompact, ChatId, Interaction, Rev, RunCapabilities, WorkspaceId};
use crate::prompt::{ComposerSelection, ModelSelection};
use crate::worker::executions::{Steering, TurnId};

/// The facts the controls need together to choose Send, Steer or Stop.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatControlState {
    #[n(1)]
    pub id: ChatId,
    #[n(2)]
    pub workspace_id: WorkspaceId,
    /// Execution settings. The composer can request a different agent.
    #[n(6)]
    pub agent: ChatAgent,
    #[n(7)]
    pub composer: ComposerSelection,
    #[n(8)]
    pub interaction: Interaction,
    #[n(9)]
    pub activity: ChatActivity,
    #[n(10)]
    pub delivery: PromptDeliveryState,
    /// Includes committed model and mode edits. Scheduler and connection changes can share a revision.
    #[n(12)]
    pub rev: Rev,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatAgent {
    #[n(1)]
    pub selection: ModelSelection,
    #[n(2)]
    pub mode: ApprovalMode,
    #[n(3)]
    pub capabilities: Option<RunCapabilities>,
    #[n(4)]
    pub account: ChatAccount,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatAccount {
    #[n(1)]
    pub id: Option<AccountId>,
    #[n(2)]
    pub source: Option<AccountSource>,
    #[n(3)]
    pub placed_automatically: bool,
    #[n(4)]
    pub needs_an_account: bool,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatActivity {
    #[n(1)]
    pub status: ChatStatus,
    /// The last known work while the worker is disconnected or catching up.
    #[n(2)]
    pub stale: bool,
    #[n(3)]
    pub turn: Option<TurnId>,
    /// The most recent start, even after the turn ends.
    #[n(4)]
    pub turn_started_at_ms: Option<i64>,
    #[n(5)]
    pub has_tasks: bool,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptDeliveryState {
    #[n(1)]
    pub has_pending: bool,
    #[n(2)]
    pub waiting: Option<Waiting>,
    #[n(3)]
    pub suspended: Option<Suspension>,
    #[n(4)]
    pub steering: Option<Steering>,
    #[n(5)]
    pub switch_refused: Option<PromptRefusal>,
    #[n(6)]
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
    /// True if the attempt failed and Stop can be tried again.
    #[n(7)]
    Stopping(#[n(1)] bool),
    #[n(8)]
    Stopped,
}

/// Something outside the chat that delivery waits for.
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

/// A reason to hold the queue. The transcript carries the explanation.
#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suspension {
    #[n(1)]
    Turn,
    #[n(2)]
    Launch,
    #[n(3)]
    Exit,
    #[n(4)]
    Interrupted,
    #[n(5)]
    Unknown,
}

impl Suspension {
    pub fn interrupted(self) -> bool {
        matches!(self, Self::Interrupted | Self::Exit | Self::Launch)
    }
}
