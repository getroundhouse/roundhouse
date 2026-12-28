use std::sync::Arc;

use agents::{Activity, AgentForeground, AgentOutput, AgentProcess, TurnId};
use protocol::capability::Capabilities;
use protocol::capability::approvals::ApprovalMode;
use protocol::capability::turns::GoalStatus;
use protocol::event::{AgentTask, TaskKind};
use protocol::model::{InteractionMode, RunId, TaskId};
use tokio::sync::mpsc;
use tracing::warn;

use super::Launching;
use super::run_output::RunOutput;

/// How a run ended, kept while a command that has to classify it first is running.
#[derive(Debug, Default)]
pub(super) struct Exit {
    pub(super) requested: bool,
    pub(super) code: Option<i32>,
    pub(super) signal: Option<i32>,
    pub(super) stderr_tail: Vec<String>,
}

/// What `foreground` doesn't show yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    /// Shown as starting until its first turn begins or its first command settles, so it never looks free in between.
    Opening,
    /// The turn has ended, and the agent has yet to say it's free.
    TurnOver,
    /// `foreground` shows it all.
    Shown,
}

/// The session's one agent, from before its process starts until its exit is published.
pub(super) struct Agent {
    pub(super) run: RunId,
    /// `None` while it starts.
    pub(super) process: Option<Arc<dyn AgentProcess>>,
    pub(super) capabilities: Option<Box<Capabilities>>,
    pub(super) pid: Option<u32>,
    /// `None` once it has said all it will.
    pub(super) output: Option<RunOutput>,
    pub(super) foreground: AgentForeground,
    pub(super) phase: Phase,
    /// The approval mode it has, which it can leave by itself.
    pub(super) mode: ApprovalMode,
    /// What it was last told, whether or not it took any notice.
    pub(super) interaction: InteractionMode,
    /// It was asked for something that could still start a turn it hasn't reported. A cancel would miss that turn, so
    /// only its exit ends all work.
    pub(super) may_start_a_turn: bool,
    pub(super) goal: Option<GoalStatus>,
    pub(super) tasks: Vec<AgentTask>,
    /// It stopped some of them itself between turns and hasn't gone on since, as it does on its way out.
    pub(super) stopped_work: bool,
    pub(super) exit: Option<Exit>,
    /// It should have exited, since it was told to or its adapter said that it had, and it wasn't seen to. It still
    /// could at any moment. Also set once a Stop has cut a call to it short, since it may have had part of a message.
    /// It's given nothing more either way, and only its exit is a success.
    pub(super) overdue: bool,
}

impl Agent {
    pub(super) fn starting(launching: &mut Launching, output: mpsc::Receiver<AgentOutput>) -> Self {
        let Launching { launch, mode, interaction } = launching;
        Self {
            run: launch.run,
            process: None,
            capabilities: None,
            pid: None,
            output: Some(RunOutput::new(output, launch.enrich.take())),
            foreground: AgentForeground {
                activity: Activity::Idle,
                takes_input: false,
                selection: launch.selection.clone(),
            },
            phase: Phase::Opening,
            mode: *mode,
            interaction: *interaction,
            may_start_a_turn: false,
            goal: None,
            tasks: Vec::new(),
            stopped_work: false,
            exit: None,
            overdue: false,
        }
    }

    pub(super) fn turn(&self) -> Option<&TurnId> {
        match &self.foreground.activity {
            Activity::Idle => None,
            Activity::Running(turn) | Activity::WaitingApproval(turn) => turn.as_ref(),
        }
    }

    pub(super) fn now_doing(&mut self, foreground: AgentForeground) {
        let still = match self.phase {
            Phase::Opening => foreground.activity == Activity::Idle,
            Phase::TurnOver => foreground.activity == self.foreground.activity,
            Phase::Shown => false,
        };
        if !still {
            self.phase = Phase::Shown;
        }
        self.stopped_work &= foreground.activity == Activity::Idle;
        self.foreground = foreground;
    }

    /// The hub keeps a wait, so stopping one cuts nothing short.
    pub(super) fn now_lists(&mut self, tasks: &[AgentTask], stopped: &[TaskId]) {
        let cut = |task: &AgentTask| task.kind != TaskKind::Wait && stopped.contains(&task.id);
        self.stopped_work |= !self.in_a_turn() && self.tasks.iter().any(cut);
        self.tasks = tasks.to_vec();
    }

    /// Its first command has settled.
    pub(super) fn opened(&mut self) {
        if self.phase == Phase::Opening {
            self.phase = Phase::Shown;
        }
    }

    pub(super) fn turn_ended(&mut self) {
        if self.foreground.activity != Activity::Idle {
            self.phase = Phase::TurnOver;
        }
    }

    pub(super) fn in_a_turn(&self) -> bool {
        self.foreground.activity != Activity::Idle && self.phase != Phase::TurnOver
    }

    /// Its output ended without saying that it had exited. It may still be running, and nothing more can be heard of
    /// it.
    pub(super) fn unheard(&self) -> bool {
        self.process.is_some() && self.output.is_none() && self.exit.is_none()
    }

    pub(super) fn warn_if_unheard(&self) {
        if self.unheard() {
            warn!(name: "session.agent_unheard", run = %self.run, "An agent's output ended and it wasn't seen to exit");
        }
    }

    /// Whether a prompt could still go to it.
    pub(super) fn usable(&self) -> bool {
        !self.overdue && !self.unheard()
    }

    /// Whether everything it started has ended, so its process can stay for the next prompt.
    pub(super) fn at_rest(&self) -> bool {
        self.foreground.activity == Activity::Idle && self.tasks.is_empty() && self.usable()
    }
}
