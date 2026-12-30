use std::sync::Arc;

use agent_interface::{AgentOutput, AgentProcess};
use protocol::capability::Capabilities;
use protocol::capability::approvals::ApprovalMode;
use protocol::capability::turns::GoalStatus;
use protocol::event::{AgentTask, TaskKind};
use protocol::model::{InteractionMode, RunId, TaskId};
use tokio::sync::mpsc;
use tracing::warn;

use super::Launching;
use super::run_output::RunOutput;
use super::turns::Turns;

/// How a run ended, kept while a command that has to classify it first is running.
#[derive(Debug, Default)]
pub(super) struct Exit {
    pub(super) requested: bool,
    pub(super) code: Option<i32>,
    pub(super) signal: Option<i32>,
    pub(super) stderr_tail: Vec<String>,
}

/// The chat's one agent, from before its process starts until its exit is published.
pub(super) struct Agent {
    pub(super) run: RunId,
    pub(super) turns: Turns,
    /// `None` while it starts.
    pub(super) process: Option<Arc<dyn AgentProcess>>,
    pub(super) capabilities: Option<Box<Capabilities>>,
    pub(super) pid: Option<u32>,
    /// `None` once it has said all it will.
    pub(super) output: Option<RunOutput>,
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
            turns: Turns::new(launch.selection.clone()),
            process: None,
            capabilities: None,
            pid: None,
            output: Some(RunOutput::new(output, launch.enrich.take())),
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

    /// The hub keeps a wait, so stopping one cuts nothing short.
    pub(super) fn now_lists(&mut self, tasks: &[AgentTask], stopped: &[TaskId]) {
        let cut = |task: &AgentTask| task.kind != TaskKind::Wait && stopped.contains(&task.id);
        self.stopped_work |= !self.turns.active() && self.tasks.iter().any(cut);
        self.tasks = tasks.to_vec();
    }

    /// Its output ended without saying that it had exited. It may still be running, and nothing more can be heard of
    /// it.
    pub(super) fn unheard(&self) -> bool {
        self.process.is_some() && self.output.is_none() && self.exit.is_none()
    }

    pub(super) fn warn_if_unheard(&self) {
        if self.unheard() {
            warn!(name: "execution.agent_unheard", run = %self.run, "An agent's output ended and it wasn't seen to exit");
        }
    }

    pub(super) fn at_rest(&self) -> bool {
        !self.turns.active() && self.tasks.is_empty() && self.usable()
    }

    /// Whether a prompt could still go to it.
    pub(super) fn usable(&self) -> bool {
        !self.overdue && !self.unheard()
    }
}
