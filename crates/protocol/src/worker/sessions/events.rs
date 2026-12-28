use serde::{Deserialize, Serialize};

use super::{ControlId, Execution, TurnId};
use crate::attachment::Attachment;
use crate::capability::approvals::ApprovalMode;
use crate::capability::turns::Goal;
use crate::capability::{Control, Report};
use crate::event::{EventBody, EventTiming, TokenUsage, TurnOutcome};
use crate::model::{AgentSessionId, ClientMessageId, ModelName, RunId};

/// The hub can schedule after any of these, so their order matters.
///
/// - What the agent is doing comes before the prompt outcome it explains: `Starting` or `Running` before
///   [`WorkerEvent::PromptAccepted`], and the reason for a block before [`WorkerEvent::PromptBlocked`].
/// - How work ended comes before the foreground is free.
/// - The end of all work comes before [`WorkerEvent::Stopped`].
/// - A conversation the agent names comes before any prompt it accepts there.
/// - A goal comes before the foreground is free of the turn that changed it, and before any prompt it blocks.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub enum WorkerEvent {
    #[n(1)]
    ExecutionChanged(#[n(1)] Box<Execution>),
    /// The agent's interface took the prompt. A write into a local buffer doesn't count.
    #[n(2)]
    PromptAccepted {
        #[n(1)]
        prompt: ClientMessageId,
        #[n(2)]
        run: RunId,
        /// The one it started or joined, if the agent has said.
        #[n(3)]
        turn: Option<TurnId>,
    },
    /// The attempt ended and delivered nothing. The worker keeps no copy, and another attempt can come at once. A
    /// launch that can still take effect is never this.
    #[n(3)]
    PromptBlocked {
        #[n(1)]
        prompt: ClientMessageId,
    },
    #[n(4)]
    PromptFailed {
        #[n(1)]
        prompt: ClientMessageId,
        #[n(2)]
        failure: PromptFailure,
    },
    /// The only report of it, so the hub's one history entry and what it does next come from the same event.
    #[n(5)]
    TurnEnded {
        #[n(1)]
        run: RunId,
        /// If the agent has said.
        #[n(2)]
        turn: Option<TurnId>,
        #[n(3)]
        end: Box<TurnEnd>,
    },
    /// A prompt the run was given and never answered fails next, as [`PromptFailure::Unconfirmed`].
    #[n(6)]
    RunExited {
        #[n(1)]
        run: RunId,
        /// The worker told it to exit.
        #[n(2)]
        requested: bool,
        /// It cut a turn short, which gets no [`WorkerEvent::TurnEnded`].
        #[n(3)]
        during_a_turn: bool,
        #[n(4)]
        exit: RunExit,
    },
    #[n(7)]
    Stopped,
    /// The session could not confirm that all work ended.
    #[n(8)]
    StopFailed {
        #[n(1)]
        cause: String,
    },
    /// The agent's `AgentInit`. Some repeat it each turn, and a run can go on to another conversation.
    #[n(9)]
    ConversationOpened {
        #[n(1)]
        run: RunId,
        #[n(2)]
        opened: Box<OpenedConversation>,
    },
    /// Every command from before this connection that nothing earlier in the stream settles. Each new connection has
    /// one of these to catch up with, made once the connections before it could send no more. So by then a command
    /// that's neither here nor settled never reached the session, and can be sent again.
    ///
    /// One read again from an earlier connection says nothing of what that connection sent after it. Only a hub that
    /// has caught up can act on the last it read.
    #[n(10)]
    Outstanding {
        /// Even one whose agent hasn't said whether it took it.
        #[n(1)]
        prompt: Option<ClientMessageId>,
        #[n(2)]
        stop: bool,
        #[n(3)]
        control: Option<ControlId>,
    },
    /// The conversation's goal, whole each time. A run that opens one it had before says so again, since the goal can
    /// have changed with no agent running.
    #[n(11)]
    GoalChanged {
        #[n(1)]
        run: RunId,
        /// `None` once it's cleared, or the conversation it was for is gone.
        #[n(2)]
        goal: Option<Box<Goal>>,
    },
    /// A gap in the transcript. The worker ends the run even offline. The hub sends Stop behind any deliveries
    /// already on their way, so none of them can start another run.
    #[n(12)]
    OutputLost,
    /// Answers `IfIdle` or `End` after any changes to execution. Never completes a user Stop.
    #[n(13)]
    EndRunCompleted {
        #[n(1)]
        run: RunId,
        #[n(2)]
        outcome: EndRunOutcome,
    },
    /// What the agent said for the transcript, apart from what has its own event here. It comes before anything the
    /// hub could do because of it.
    #[n(14)]
    Said {
        #[n(1)]
        run: RunId,
        #[n(2)]
        said: Box<Said>,
    },
    /// What the agent said of itself, apart from its goal.
    #[n(15)]
    Reported {
        #[n(1)]
        run: RunId,
        #[n(2)]
        #[cbor(with = "crate::client::reader::agent")]
        report: Box<Report>,
    },
    /// Comes after what the control changed of the execution.
    #[n(20)]
    ControlCompleted {
        #[n(1)]
        id: ControlId,
        /// The one that was asked, or launched.
        #[n(2)]
        run: RunId,
        /// What was asked, without any secret answer, so a hub that has restarted can still record it.
        #[n(3)]
        #[cbor(with = "crate::client::reader::agent")]
        control: Option<Box<Control>>,
        #[n(4)]
        outcome: ControlOutcome,
    },
}

/// The causes are for the person to read.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlOutcome {
    #[n(1)]
    Done,
    /// The run had gone, so nothing was asked of it.
    #[n(2)]
    Gone,
    /// The agent takes it only between turns.
    #[n(3)]
    AfterTheTurn,
    /// The agent refused it, or couldn't start.
    #[n(4)]
    Refused(#[n(1)] String),
    /// The agent may have acted on it.
    #[n(5)]
    Unconfirmed(#[n(1)] String),
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    #[n(1)]
    #[cbor(with = "crate::client::reader::agent")]
    pub body: EventBody,
    #[n(2)]
    pub timing: Option<EventTiming>,
    /// What the agent wrote, if it's small enough to keep. Without the files' bytes.
    #[n(3)]
    pub raw: Option<String>,
    /// The files `body` shows. The hub reads each with [`Sessions::file`](super::Sessions::file) before it records
    /// this.
    #[n(4)]
    pub files: Vec<Attachment>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EndRunOutcome {
    /// The requested run has gone. Only `RunExited` reports an actual exit.
    #[n(1)]
    Gone,
    /// Work or an unfinished goal prevented the change.
    #[n(2)]
    Busy,
    #[n(3)]
    Failed(#[n(1)] String),
}

/// A command whose result the session owes. The sender owns the ID and the result borrows it from the event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SentCommand<Id = ClientMessageId> {
    Deliver(Id),
    Stop,
    Control(ControlId),
}

impl WorkerEvent {
    /// What leaves the outstanding commands when this event is published. An exit alone says nothing about delivery.
    pub fn answers(&self) -> Option<SentCommand<&ClientMessageId>> {
        match self {
            Self::PromptAccepted { prompt, .. }
            | Self::PromptBlocked { prompt }
            | Self::PromptFailed { prompt, .. } => Some(SentCommand::Deliver(prompt)),
            Self::EndRunCompleted { .. } | Self::Stopped | Self::StopFailed { .. } => Some(SentCommand::Stop),
            Self::ControlCompleted { id, .. } => Some(SentCommand::Control(id.clone())),
            Self::ExecutionChanged(_)
            | Self::TurnEnded { .. }
            | Self::RunExited { .. }
            | Self::ConversationOpened { .. }
            | Self::GoalChanged { .. }
            | Self::Outstanding { .. }
            | Self::Said { .. }
            | Self::Reported { .. }
            | Self::OutputLost => None,
        }
    }
}

/// As [`EventBody::AgentInit`](crate::event::EventBody::AgentInit) says of each.
#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenedConversation {
    #[n(1)]
    pub id: Option<AgentSessionId>,
    #[n(2)]
    pub launch_only: bool,
    #[n(3)]
    pub recovered: bool,
    #[n(4)]
    pub model: Option<String>,
    #[n(5)]
    pub cwd: Option<String>,
    #[n(6)]
    pub mode: Option<ApprovalMode>,
    #[n(7)]
    pub agent_version: Option<String>,
}

/// The cause is for the person to read.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "failed", content = "cause", rename_all = "snake_case")]
pub enum PromptFailure {
    /// The agent refused this prompt and can take others.
    #[n(1)]
    Rejected(#[n(1)] String),
    #[n(2)]
    Launch(#[n(1)] String),
    /// The worker reports this after the agent exits without answering. The hub also records it if the worker
    /// is lost before the answer arrives. The agent may have acted, so only the person sends the prompt again.
    #[n(3)]
    Unconfirmed(#[n(1)] String),
}

/// How a turn went, as its agent said it.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct TurnEnd {
    #[n(1)]
    pub outcome: TurnOutcome,
    #[n(2)]
    pub errors: Vec<String>,
    #[n(3)]
    pub result: Option<String>,
    #[n(4)]
    pub duration_ms: Option<u64>,
    /// Across every launch.
    #[n(5)]
    pub cost_usd: Option<f64>,
    #[n(6)]
    pub num_turns: Option<u64>,
    /// In the order they first replied. Empty from an agent that doesn't say.
    #[n(7)]
    pub models: Vec<ModelName>,
    /// Its subagents' left out.
    #[n(8)]
    pub tokens: Option<TokenUsage>,
    /// The turn was only a compaction someone asked for.
    #[n(9)]
    pub only_compacted: bool,
    /// The agent has already said why the turn failed.
    #[n(10)]
    pub request_failed: bool,
}

#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunExit {
    #[n(1)]
    pub code: Option<i32>,
    #[n(2)]
    pub signal: Option<i32>,
    #[n(3)]
    pub stderr_tail: Vec<String>,
    /// It stopped its background work on the way out, so the tasks last listed don't show what the exit cut short.
    #[n(4)]
    pub stopped_work: bool,
}
