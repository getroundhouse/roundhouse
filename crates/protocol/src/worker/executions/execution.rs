use serde::{Deserialize, Serialize};

use super::Intent;
use crate::capability::approvals::ApprovalMode;
use crate::capability::settings::Takes;
use crate::capability::{Capabilities, prompts};
use crate::event::AgentTask;
use crate::model::{InteractionMode, RunId};
use crate::prompt::ModelSelection;

/// One logical turn, including any continuation the agent handles under another native ID.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnId {
    #[n(1)]
    pub run: RunId,
    /// Assigned by the worker from one within each run.
    #[n(2)]
    pub number: u64,
}

/// Everything the worker knows of what the chat runs. Each replaces the last.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Execution {
    #[n(1)]
    pub run: Option<AgentRun>,
    #[n(2)]
    pub foreground: Foreground,
    #[n(3)]
    pub input: Input,
    #[n(4)]
    pub tasks: Vec<AgentTask>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AgentRun {
    #[n(1)]
    pub id: RunId,
    /// What its turns run with. A prompt's turn can change it, which shows before the prompt is accepted.
    #[n(2)]
    pub selection: ModelSelection,
    /// `None` until the agent has started and said.
    #[n(3)]
    pub capabilities: Option<Capabilities>,
    /// The approval mode it has, which it can leave by itself.
    #[n(4)]
    pub mode: ApprovalMode,
    /// What it was last told, whether or not it took any notice.
    #[n(5)]
    pub interaction: InteractionMode,
    /// The process that leads its group. `None` until it has started.
    #[n(6)]
    pub pid: Option<u32>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Foreground {
    #[n(1)]
    Idle,
    #[n(2)]
    Starting,
    #[n(3)]
    Running {
        #[n(1)]
        turn: u64,
    },
    #[n(4)]
    WaitingApproval {
        #[n(1)]
        turn: u64,
    },
    #[n(5)]
    Terminating {
        /// A Stop can fail. Only a result or an exit ends this turn.
        #[n(1)]
        turn: Option<u64>,
    },
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Input {
    #[n(1)]
    Ready,
    /// For now, such as while the agent writes its final answer. The worker reports when that changes.
    #[n(2)]
    Unavailable,
}

impl Execution {
    /// Before the chat's first launch, or once its agent has gone.
    pub fn without_an_agent() -> Self {
        Self { run: None, foreground: Foreground::Idle, input: Input::Ready, tasks: Vec::new() }
    }

    /// A result revokes steering immediately. Only a later observation can make the agent ready again.
    pub fn finish_turn(&mut self) {
        match &mut self.foreground {
            Foreground::Terminating { turn } => *turn = None,
            Foreground::Starting | Foreground::Running { .. } | Foreground::WaitingApproval { .. } => {
                self.foreground = Foreground::Idle;
            }
            Foreground::Idle => {}
        }
        self.input = Input::Unavailable;
    }

    /// Starting can just reopen a conversation. Termination can still leave the turn open.
    pub fn turn(&self) -> Option<TurnId> {
        let number = match self.foreground {
            Foreground::Running { turn } | Foreground::WaitingApproval { turn } => turn,
            Foreground::Terminating { turn } => turn?,
            Foreground::Idle | Foreground::Starting => return None,
        };
        Some(TurnId { run: self.run.as_ref()?.id, number })
    }

    /// Both ends check this. A goal and an unanswered prompt also prevent a switch.
    pub fn idle_for_switch(&self) -> bool {
        self.foreground == Foreground::Idle && self.input == Input::Ready && self.tasks.is_empty()
    }

    /// Whether this input can join the current turn once the agent is ready. A separate turn always waits.
    pub fn can_join(&self, intent: Intent, selection: &ModelSelection) -> bool {
        intent == Intent::Immediate && self.steering().is_some_and(|turn| turn.takes(selection))
    }

    /// `None` with no turn under way, or one that takes nothing.
    pub fn steering(&self) -> Option<Steering> {
        if !matches!(self.foreground, Foreground::Running { .. } | Foreground::WaitingApproval { .. }) {
            return None;
        }
        let run = self.run.as_ref()?;
        let steers = run.capabilities.as_ref()?.has(prompts::Capability::Steer);
        steers.then(|| run.keeps_going_with())
    }
}

impl AgentRun {
    /// What a prompt can ask for without this run's turn having to end first.
    pub fn keeps_going_with(&self) -> Steering {
        let settings = self.capabilities.as_ref().map(|known| &known.settings);
        let changes_effort = settings
            .filter(|settings| settings.effort.is_some())
            .and_then(|settings| settings.live_changes.as_ref()?.effort);
        Steering { selection: self.selection.clone(), live_effort: changes_effort == Some(Takes::Now) }
    }
}

/// The settings a turn runs with, and whether a prompt that joins it can change the effort.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Steering {
    #[n(1)]
    pub selection: ModelSelection,
    #[n(2)]
    pub live_effort: bool,
}

impl Steering {
    pub fn takes(&self, asked: &ModelSelection) -> bool {
        let ModelSelection { agent, model, effort, speed } = &self.selection;
        (asked.agent, &asked.model, &asked.speed) == (*agent, model, speed)
            && (asked.effort == *effort || self.live_effort && asked.effort.as_str().is_some())
    }
}
