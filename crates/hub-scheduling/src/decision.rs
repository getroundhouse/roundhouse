use protocol::capability::approvals::ApprovalMode;
use protocol::capability::turns::GoalStatus;
use protocol::client::chat_view::{Hold, Unconfirmed, Waiting};
use protocol::model::{AgentKind, ApprovalId, ClientDevice, ClientMessageId, Interaction, RunId};
use protocol::prompt::ModelSelection;
use protocol::worker::sessions::{AgentRun, ControlId, Execution, Foreground, Input, StopRequest};
use serde::{Deserialize, Serialize};

use super::agents::Agents;
use super::asking::{Answered, Question};
use super::control::{Refusal, SessionControl};
use super::conversation::Conversation;
use super::memory::InMemory;
use super::prompts::{Disposition, PromptRecord};

/// What the hub has recorded of a chat.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSession {
    pub control: SessionControl,
    /// In order, those queued or pending.
    pub queue: Vec<PromptRecord>,
    /// In the order the prompts entered the chat log.
    pub unconfirmed: Vec<Unconfirmed>,
    /// Saved just before sending. Until the hub records an outcome the worker may have this prompt.
    pub handoff: Option<ClientMessageId>,
    /// Saved just before a launch for no prompt is sent. Until the hub records an outcome that run may be starting.
    pub launch: Option<RunId>,
    /// The last the worker reported. `None` before its first, when no prompt can have been offered.
    pub execution: Option<Execution>,
    /// What has ended of `execution`, until the worker reports the next.
    pub ended: Option<Ended>,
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

/// A worker lost now takes neither with it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Ended {
    Turn,
    Run,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Disconnected,
    CatchingUp,
    /// The saved execution is the current stream's, as of when the watch opened or later, and the worker has said what
    /// it still has from before.
    CaughtUp,
}

/// All that decides what happens next, and all that clients are shown.
#[derive(Clone, Copy, Debug)]
pub struct Facts<'a> {
    pub saved: &'a SavedSession,
    pub memory: &'a InMemory,
    pub agents: &'a Agents,
    pub stream: Stream,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next<'a> {
    Nothing,
    Wait(Waiting),
    /// It's released first, which takes it out of the queue and changes the chat to its agent.
    Offer(&'a PromptRecord),
    Stop(StopRequest),
    Ask(Question<'a>),
}

/// What the hub is to give the worker launch inputs for now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToPrepare<'a> {
    /// With its files.
    Prompt(&'a PromptRecord),
    Control(&'a ControlId, &'a ModelSelection),
}

impl SavedSession {
    /// Check an immediate Send or Send Now before claiming files or changing the queue.
    pub fn resume_for(&self, prompt: &PromptRecord) -> Result<SessionControl, Refusal> {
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
    pub(crate) fn awaits_approval(&self) -> bool {
        match self.execution.as_ref().map(|execution| &execution.foreground) {
            // Until the agent hears an answer it's owed, its worker says it still waits.
            Some(Foreground::WaitingApproval { .. }) => self.answered.is_empty() || !self.undecided.is_empty(),
            Some(Foreground::Running { .. }) => self.undecided.iter().any(ApprovalId::is_the_hubs),
            Some(Foreground::Starting | Foreground::Idle | Foreground::Terminating) | None => false,
        }
    }

    /// A pending prompt can start a turn before the worker reports it.
    pub fn at_work(&self) -> bool {
        self.first_pending().is_some()
            || self.execution.as_ref().is_some_and(|work| work.foreground != Foreground::Idle)
    }

    /// Only the device with the conversation can say a prompt out loud, or say how a reply was heard. Devices are the
    /// same by their IDs, so a renamed one still has it.
    pub fn in_conversation_on(&self, device: Option<&ClientDevice>) -> Result<&ClientDevice, Refusal> {
        let has_it = self.interaction.device().ok_or(Refusal::ConversationOff)?;
        let same = device.is_some_and(|asking| asking.id == has_it.id);
        same.then_some(has_it).ok_or(Refusal::ConversationElsewhere)
    }

    /// It takes up all that comes before it, so a second would find nothing to compact.
    pub fn will_compact(&self) -> bool {
        self.queue.iter().any(|prompt| prompt.compaction.is_some() && prompt.disposition == Disposition::Queued)
    }

    /// Nothing passes the first pending prompt. The queue moves only when there's none.
    pub fn next_in_line(&self) -> Option<&PromptRecord> {
        let promotes = self.control == SessionControl::Active;
        self.first_pending().or_else(|| self.queue.first().filter(|_| promotes))
    }

    /// Whether a prompt is on its way to the agent, or next to go.
    pub fn has_pending(&self) -> bool {
        self.first_pending().is_some()
    }

    pub(crate) fn first_pending(&self) -> Option<&PromptRecord> {
        self.queue.iter().find(|prompt| prompt.disposition == Disposition::Pending)
    }

    /// Its agent can still be asked to go on with it, unless the chat changes to another.
    pub(crate) fn has_unfinished_goal(&self) -> bool {
        self.goal.is_some_and(|goal| goal != GoalStatus::Met)
    }

    /// The chat's run that hasn't ended, as far as its worker has said.
    pub fn run(&self) -> Option<&AgentRun> {
        let run = self.execution.as_ref().and_then(|execution| execution.run.as_ref());
        run.filter(|_| self.ended != Some(Ended::Run))
    }

    pub fn has_running(&self, agent: AgentKind) -> bool {
        self.run().is_some_and(|run| run.selection.agent == agent)
    }

    /// What the chat has to change to before the prompt can go, if that's another agent. The change is saved before
    /// the prompt is sent, so one that still needs it never was.
    pub fn change_for<'a>(&self, prompt: &'a PromptRecord) -> Option<&'a ModelSelection> {
        prompt.prompt.selection.as_deref().filter(|selection| selection.agent != self.conversation.agent)
    }
}

impl<'a> Facts<'a> {
    pub fn next(self) -> Next<'a> {
        if !matches!(self.saved.control, SessionControl::Stopping { .. })
            && let Some(next) = self.letting_go()
        {
            return next;
        }
        match self.saved.control {
            SessionControl::Stopped if matches!(self.saved.hold, Some(Hold::ChatClosed | Hold::EndingForArchive)) => {
                self.closed()
            }
            SessionControl::Stopping { .. } => self.stopping(),
            SessionControl::Stopped => self.control().unwrap_or(Next::Nothing),
            SessionControl::Active | SessionControl::Failed { .. } => {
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
            Some(execution) => self.stream == Stream::CaughtUp && execution.run.is_none(),
        };
        !no_agent || self.saved.handoff.is_some() || self.saved.launch.is_some() || self.memory.asking.is_some()
    }

    /// Whether even a stopped chat may have been set to work, by a control whose outcome the hub hasn't recorded. A
    /// connection that goes takes what the hub knew of it too, and only catching up with that worker says.
    pub fn may_be_asked(self) -> bool {
        self.memory.asking.is_some() || self.stream != Stream::CaughtUp && self.saved.cursor.is_some()
    }

    /// Stop may keep an idle agent. Closing also ends that run, once the worker has settled Stop.
    fn closed(self) -> Next<'a> {
        if self.settled_and_closed() {
            return Next::Nothing;
        }
        if let Some(waiting) = self.behind_the_stream() {
            return Next::Wait(waiting);
        }
        if self.memory.stop_sent || self.saved.ended == Some(Ended::Run) {
            return Next::Wait(Waiting::AgentEnding);
        }
        match self.saved.execution.as_ref().and_then(|work| work.run.as_ref()) {
            Some(run) => Next::Stop(StopRequest::End(run.id)),
            None => Next::Nothing,
        }
    }

    /// The last caller can release this chat only once nothing can still change it on the worker.
    pub fn settled_and_closed(self) -> bool {
        self.saved.hold == Some(Hold::ChatClosed)
            && self.saved.control == SessionControl::Stopped
            && !self.may_be_running()
            && !self.memory.stop_sent
    }

    fn stopping(self) -> Next<'a> {
        if matches!(self.saved.control, SessionControl::Stopping { failed: Some(_), .. }) {
            return Next::Wait(Waiting::StopAgain);
        }
        if let Some(waiting) = self.behind_the_stream() {
            return Next::Wait(waiting);
        }
        if self.memory.stop_sent { Next::Wait(Waiting::StopOutcome) } else { Next::Stop(StopRequest::Work) }
    }

    fn for_prompt(self, prompt: &'a PromptRecord) -> Next<'a> {
        if let Some(waiting) = self.waiting(prompt) {
            return Next::Wait(waiting);
        }
        let Some(execution) = &self.saved.execution else { return Next::Wait(Waiting::Replay) };
        match execution.foreground {
            Foreground::Starting => return Next::Wait(Waiting::AgentStarting),
            Foreground::Terminating => return Next::Wait(Waiting::AgentEnding),
            Foreground::Idle | Foreground::Running { .. } | Foreground::WaitingApproval { .. } => {}
        }
        if let Some(to) = self.saved.change_for(prompt) {
            if execution.run.is_some() && (!execution.idle_for_switch() || self.saved.ended == Some(Ended::Run)) {
                return Next::Wait(Waiting::AnotherAgent);
            }
            if let Some(wait) = self.before_changing(prompt, to) {
                return Next::Wait(wait);
            }
            if let Some(run) = &execution.run {
                return Next::Stop(StopRequest::IfIdle(run.id));
            }
        }
        let selection = prompt.prompt.selection.as_deref();
        if let (Some(run), Some(selected)) = (&execution.run, selection)
            && selected.agent != run.selection.agent
        {
            return Next::Wait(Waiting::AnotherAgent);
        }
        if execution.foreground != Foreground::Idle
            && !selection.is_some_and(|selected| execution.can_join(prompt.intent, selected))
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
            Input::Ready => self.unprepared(prompt).map_or(Next::Offer(prompt), Next::Wait),
            Input::Unavailable if self.saved.awaits_approval() => Next::Wait(Waiting::Approval),
            Input::Unavailable => Next::Wait(Waiting::Input),
        }
    }

    fn waiting(self, prompt: &PromptRecord) -> Option<Waiting> {
        if let Some(hold) = self.saved.hold {
            return Some(Waiting::Held(hold));
        }
        if (prompt.disposition == Disposition::Queued || self.saved.change_for(prompt).is_some())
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

    fn before_changing(self, prompt: &PromptRecord, to: &ModelSelection) -> Option<Waiting> {
        let Self { saved, agents, .. } = self;
        if agents.change(saved.conversation.agent, to, saved.mode).is_none() {
            return Some(Waiting::AgentUnfit);
        }
        self.unprepared(prompt)
    }

    /// Checked once nothing else stands in the prompt's way, so what's prepared is fresh as it goes.
    fn unprepared(self, prompt: &PromptRecord) -> Option<Waiting> {
        if self.memory.is_prepared(prompt) {
            None
        } else if !prompt.prompt.files.is_empty() {
            Some(Waiting::Files)
        } else if self.saved.change_for(prompt).is_some() {
            Some(Waiting::Login)
        } else {
            Some(Waiting::Preparing)
        }
    }

    pub fn to_prepare(self) -> Option<ToPrepare<'a>> {
        let Next::Wait(Waiting::Files | Waiting::Login | Waiting::Preparing) = self.next() else { return None };
        if self.control().is_some() {
            let requested = self.memory.requested.first()?;
            return Some(ToPrepare::Control(&requested.id, requested.launch.as_ref()?));
        }
        self.saved.next_in_line().map(ToPrepare::Prompt)
    }

    /// Whether a prompt or a Stop waits only for a worker, which the hub then finds or starts.
    pub fn needs_a_worker(self) -> bool {
        self.next() == Next::Wait(Waiting::Connection)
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
