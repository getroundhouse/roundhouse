use protocol::capability::approvals::ApprovalMode;
use protocol::capability::turns::GoalStatus;
use protocol::client::chat_controls::{Hold, Waiting};
use protocol::model::{AgentKind, ApprovalId, ClientDevice, ClientMessageId, DeviceId, Interaction, RunId};
use protocol::prompt::ModelSelection;
use protocol::worker::executions::{AgentRun, ControlId, Execution, Foreground, Input, StopRequest, TurnId};

use super::agents::Agents;
use super::asking::{Answered, Question};
use super::control::{Refusal, ScheduleControl};
use super::conversation::Conversation;
use super::memory::InMemory;
use super::prompts::{Disposition, PromptRecord, Scheduled};

/// What the hub has recorded of a chat.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSchedule<P = PromptRecord> {
    pub control: ScheduleControl,
    /// In order, those queued or pending.
    pub queue: Vec<P>,
    /// Saved just before sending. Until the hub records an outcome the worker may have this prompt.
    pub handoff: Option<ClientMessageId>,
    /// Saved just before a launch for no prompt is sent. Until the hub records an outcome that run may be starting.
    pub launch: Option<RunId>,
    /// Last execution on the worker's stream. Absent before its first report and after confirmed loss.
    pub execution: Option<Execution>,
    /// Last result in the current run. Distinguishes a call ahead of replay from one whose turn already ended.
    pub finished_through: Option<u64>,
    /// The status of the goal its conversation has, as the last run said it. A goal outlives the run.
    pub goal: Option<GoalStatus>,
    pub cursor: Option<rrpc::Cursor>,
    pub hold: Option<Hold>,
    pub conversation: Conversation,
    pub mode: ApprovalMode,
    /// With the device that has the conversation, while conversation mode is on.
    pub interaction: Interaction,
    pub answered: Vec<Answered>,
    /// What the person has yet to decide. Only the hub knows which of its requests are holding up a turn.
    pub undecided: Vec<ApprovalId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Disconnected,
    CatchingUp,
    /// The saved execution is the current stream's, as of when the watch opened or later, and the worker has said what
    /// it still has from before.
    CaughtUp,
}

/// All that decides what happens next.
#[derive(Debug)]
pub struct Facts<'a, P = PromptRecord> {
    pub saved: &'a SavedSchedule<P>,
    pub memory: &'a InMemory,
    pub agents: &'a Agents,
    pub stream: Stream,
}

impl<P> Copy for Facts<'_, P> {}

impl<P> Clone for Facts<'_, P> {
    fn clone(&self) -> Self {
        *self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next<'a, P = &'a PromptRecord> {
    Nothing,
    Wait(Waiting),
    Prepare(ToPrepare<'a, P>),
    /// It's released first, which takes it out of the queue and changes the chat to its agent.
    Offer(P),
    Stop(StopRequest),
    Ask(Question<'a>),
}

/// What the hub is to give the worker launch inputs for now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToPrepare<'a, P = &'a PromptRecord> {
    /// With its files.
    Prompt(P),
    Control(&'a ControlId, &'a ModelSelection),
}

/// The worker can still be waiting for an answer the hub already has.
pub(crate) fn awaits_approval<'a>(
    foreground: &Foreground,
    answered: bool,
    mut undecided: impl Iterator<Item = &'a ApprovalId>,
) -> bool {
    match foreground {
        Foreground::WaitingApproval { .. } => !answered || undecided.next().is_some(),
        Foreground::Running { .. } => undecided.any(ApprovalId::is_the_hubs),
        Foreground::Starting | Foreground::Idle | Foreground::Terminating { .. } => false,
    }
}

impl<P: Scheduled> SavedSchedule<P> {
    /// Check an immediate Send or Send Now before claiming files or changing the queue.
    pub fn resume_for(&self, prompt: &P) -> Result<ScheduleControl, Refusal> {
        let control = self.control.resumed().ok_or(Refusal::Stopping)?;
        match self.switch_refusal().filter(|_| self.change_for(prompt).is_some()) {
            Some(refusal) => Err(refusal),
            None => Ok(control),
        }
    }

    /// Why a prompt for another agent can't be sent now, only queued.
    pub(crate) fn switch_refusal(&self) -> Option<Refusal> {
        if self.has_unfinished_goal() {
            return Some(Refusal::UnfinishedGoal);
        }
        self.at_work().then_some(Refusal::AgentBusy)
    }

    /// The turn goes on once the person decides.
    pub fn awaits_approval(&self) -> bool {
        self.execution.as_ref().is_some_and(|execution| {
            awaits_approval(&execution.foreground, !self.answered.is_empty(), self.undecided.iter())
        })
    }

    /// A pending prompt can start a turn before the worker reports it.
    pub fn at_work(&self) -> bool {
        self.first_pending().is_some()
            || self.execution.as_ref().is_some_and(|work| work.foreground != Foreground::Idle)
    }

    /// Only the device with the conversation can say a prompt out loud, or say how a reply was heard. Devices are the
    /// same by their IDs, so a renamed one still has it.
    pub fn in_conversation_on(&self, device: Option<&DeviceId>) -> Result<&ClientDevice, Refusal> {
        let has_it = self.interaction.device().ok_or(Refusal::ConversationOff)?;
        let same = device == Some(&has_it.id);
        same.then_some(has_it).ok_or(Refusal::ConversationElsewhere)
    }

    /// It takes up all that comes before it, so a second would find nothing to compact.
    pub fn will_compact(&self) -> bool {
        self.queue.iter().any(|prompt| {
            let plan = prompt.plan();
            plan.compaction && *plan.disposition == Disposition::Queued
        })
    }

    /// Nothing passes the first pending prompt. The queue moves only when there's none.
    pub fn next_in_line(&self) -> Option<&P> {
        let promotes = self.control == ScheduleControl::Active;
        self.first_pending().or_else(|| self.queue.first().filter(|_| promotes))
    }

    /// Whether a prompt is on its way to the agent, or next to go.
    pub fn has_pending(&self) -> bool {
        self.first_pending().is_some()
    }

    pub(crate) fn first_pending(&self) -> Option<&P> {
        self.queue.iter().find(|prompt| *prompt.plan().disposition == Disposition::Pending)
    }

    /// Its agent can still be asked to go on with it, unless the chat changes to another.
    pub(crate) fn has_unfinished_goal(&self) -> bool {
        self.goal.is_some_and(|goal| goal != GoalStatus::Met)
    }

    /// The chat's run that hasn't ended, as far as its worker has said.
    pub fn run(&self) -> Option<&AgentRun> {
        self.execution.as_ref()?.run.as_ref()
    }

    pub fn turn(&self) -> Option<TurnId> {
        self.execution.as_ref()?.turn()
    }

    pub fn has_running(&self, agent: AgentKind) -> bool {
        self.run().is_some_and(|run| run.selection.agent == agent)
    }

    /// What the chat has to change to before the prompt can go, if that's another agent. The change is saved before
    /// the prompt is sent, so one that still needs it never was.
    pub fn change_for<'a>(&self, prompt: &'a P) -> Option<&'a ModelSelection> {
        prompt.plan().selection.filter(|selection| selection.agent != self.conversation.agent)
    }
}

impl<'a, P: Scheduled> Facts<'a, P> {
    pub fn next(self) -> Next<'a, &'a P> {
        if !matches!(self.saved.control, ScheduleControl::Stopping { .. })
            && let Some(next) = self.letting_go()
        {
            return next;
        }
        match self.saved.control {
            ScheduleControl::Stopped if matches!(self.saved.hold, Some(Hold::ChatClosed | Hold::EndingForArchive)) => {
                self.closed()
            }
            ScheduleControl::Stopping { .. } => self.stopping(),
            ScheduleControl::Stopped => self.control().unwrap_or(Next::Nothing),
            ScheduleControl::Active | ScheduleControl::Failed { .. } => {
                let prompt = || self.saved.next_in_line().map(|prompt| self.for_prompt(prompt));
                self.control().or_else(prompt).unwrap_or(Next::Nothing)
            }
        }
    }

    /// Whether an agent, or an attempt to give it a prompt, could still do something. An idle agent can, since some go
    /// back to work by themselves, and only the worker can tell. A stale report proves nothing.
    pub fn may_be_running(self) -> bool {
        let no_agent = match &self.saved.execution {
            None => true,
            Some(execution) => {
                self.stream == Stream::CaughtUp && execution.run.is_none() && execution.input == Input::Ready
            }
        };
        !no_agent || self.saved.handoff.is_some() || self.saved.launch.is_some() || self.memory.asking.is_some()
    }

    /// Whether even a stopped chat may have been set to work, by a control whose outcome the hub hasn't recorded. A
    /// connection that goes takes what the hub knew of it too, and only catching up with that worker says.
    pub fn may_be_asked(self) -> bool {
        self.memory.asking.is_some() || self.stream != Stream::CaughtUp && self.saved.cursor.is_some()
    }

    /// Stop may keep an idle agent. Closing also ends that run, once the worker has settled Stop.
    fn closed(self) -> Next<'a, &'a P> {
        if self.settled() {
            return Next::Nothing;
        }
        if let Some(waiting) = self.behind_the_stream() {
            return Next::Wait(waiting);
        }
        if self.memory.stop_sent {
            return Next::Wait(Waiting::AgentEnding);
        }
        match self.saved.run() {
            Some(run) => Next::Stop(StopRequest::End(run.id)),
            None => Next::Nothing,
        }
    }

    /// A held queue waits for a new command. A prompt waiting for workspace setup still needs its observer.
    pub fn settled(self) -> bool {
        !matches!(self.saved.control, ScheduleControl::Stopping { .. })
            && self.saved.next_in_line().is_none()
            && self.saved.answered.is_empty()
            && self.saved.undecided.is_empty()
            && !self.may_be_running()
            && self
                .saved
                .execution
                .as_ref()
                .is_none_or(|execution| execution.foreground == Foreground::Idle && execution.tasks.is_empty())
            && self.memory.in_flight.is_none()
            && self.memory.requested.is_empty()
            && self.memory.letting_go.is_none()
            && !self.memory.stop_sent
    }

    fn stopping(self) -> Next<'a, &'a P> {
        if matches!(self.saved.control, ScheduleControl::Stopping { failed: Some(_), .. }) {
            return Next::Wait(Waiting::StopAgain);
        }
        if let Some(waiting) = self.behind_the_stream() {
            return Next::Wait(waiting);
        }
        if self.memory.stop_sent { Next::Wait(Waiting::StopOutcome) } else { Next::Stop(StopRequest::Work) }
    }

    fn for_prompt(self, prompt: &'a P) -> Next<'a, &'a P> {
        if let Some(waiting) = self.waiting(prompt) {
            return Next::Wait(waiting);
        }
        let Some(execution) = &self.saved.execution else { return Next::Wait(Waiting::Replay) };
        match execution.foreground {
            Foreground::Starting => return Next::Wait(Waiting::AgentStarting),
            Foreground::Terminating { .. } => return Next::Wait(Waiting::AgentEnding),
            Foreground::Idle | Foreground::Running { .. } | Foreground::WaitingApproval { .. } => {}
        }
        if let Some(to) = self.saved.change_for(prompt) {
            if execution.run.is_some() && !execution.idle_for_switch() {
                return Next::Wait(Waiting::AnotherAgent);
            }
            if self.agents.change(self.saved.conversation.agent, to, self.saved.mode).is_none() {
                return Next::Wait(Waiting::AgentUnfit);
            }
            if !self.memory.is_prepared(prompt) {
                return Next::Prepare(ToPrepare::Prompt(prompt));
            }
            if let Some(run) = &execution.run {
                return Next::Stop(StopRequest::IfIdle(run.id));
            }
        }
        let selection = prompt.plan().selection;
        if let (Some(run), Some(selected)) = (&execution.run, selection)
            && selected.agent != run.selection.agent
        {
            return Next::Wait(Waiting::AnotherAgent);
        }
        if execution.foreground != Foreground::Idle
            && !selection.is_some_and(|selected| execution.can_join(prompt.plan().intent, selected))
        {
            return Next::Wait(Waiting::TurnEnd);
        }
        // An active goal can start a turn with the current settings before the new input arrives.
        if self.saved.goal == Some(GoalStatus::Active)
            && let (Some(run), Some(selected)) = (&execution.run, selection)
            && !run.keeps_going_with().takes(selected)
        {
            return Next::Wait(Waiting::GoalTurns);
        }
        match execution.input {
            Input::Ready if self.memory.is_prepared(prompt) => Next::Offer(prompt),
            Input::Ready => Next::Prepare(ToPrepare::Prompt(prompt)),
            Input::Unavailable if self.saved.awaits_approval() => Next::Wait(Waiting::Approval),
            Input::Unavailable => Next::Wait(Waiting::Input),
        }
    }

    fn waiting(self, prompt: &P) -> Option<Waiting> {
        if let Some(hold) = self.saved.hold {
            return Some(Waiting::Held(hold));
        }
        if (*prompt.plan().disposition == Disposition::Queued || self.saved.change_for(prompt).is_some())
            && self.saved.has_unfinished_goal()
        {
            return Some(Waiting::Goal);
        }
        if let Some(waiting) = self.behind_the_stream() {
            return Some(waiting);
        }
        if self.memory.stop_sent {
            return Some(Waiting::AgentEnding);
        }
        if self.saved.handoff.is_some() {
            return Some(Waiting::Handoff);
        }
        None
    }

    pub(crate) fn behind_the_stream(self) -> Option<Waiting> {
        match self.stream {
            Stream::Disconnected => Some(Waiting::Connection),
            Stream::CatchingUp => Some(Waiting::Replay),
            Stream::CaughtUp if self.saved.execution.is_none() => Some(Waiting::Replay),
            Stream::CaughtUp => None,
        }
    }
}
