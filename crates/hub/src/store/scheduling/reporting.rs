use protocol::capability::Report as AgentReport;
use protocol::event::{EventBody, ExitReason, NoticeLevel, TurnOutcome};
use protocol::model::{ChatId, PromptDrop, RunId, Seq, StoppedBy};
use protocol::worker::executions::{EndRunOutcome, Execution, TurnEnd, TurnId, WorkerEvent};
use rrpc::Event;

use super::super::events::{insert_opened, insert_scheduled};
use super::super::follows::reported_on;
use super::super::{Store, StoreError};
use super::asking::Stop;
use super::exiting::any_work;
use super::rows::{read_conversation, write_schedule};
use super::said::cancel_approvals;
use super::turns::{turn_ended, turn_replied, turn_started};
use super::{Commit, FromWorker, Schedule};
use crate::scheduling::{Failure, Hold, SavedSchedule, ScheduleControl};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub(crate) enum Report {
    Recorded,
    /// It finished the Stop under way.
    StopFinished,
    /// A replayed event or a repeated result from a turn this run has passed.
    Repeated,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ReportError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("event {position} doesn't follow event {after}")]
    OutOfOrder { position: u64, after: u64 },
    #[error("the worker's events don't start with what it runs")]
    NoExecution,
}

impl From<rusqlite::Error> for ReportError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Store(error.into())
    }
}

impl Store {
    /// Its effects, its place in the chat's log and the cursor past it are one commit.
    pub(crate) fn record_worker_event(
        &self,
        chat: &mut Schedule,
        event: &Event<WorkerEvent, u64>,
        connected: FromWorker<'_>,
    ) -> Result<Report, ReportError> {
        chat.change(self, |tx, chat, now, saved| {
            let read = saved.cursor.filter(|cursor| cursor.source == event.source);
            let after = read.map_or(0, |cursor| cursor.through);
            if event.position <= after {
                tx.cursor_only();
                return Ok(Report::Repeated);
            }
            if event.position != after + 1 {
                return Err(ReportError::OutOfOrder { position: event.position, after });
            }
            if read.is_none() && !matches!(event.value, WorkerEvent::ExecutionChanged(_)) {
                return Err(ReportError::NoExecution);
            }
            let mut recorder = Recorder::new(tx, chat, now, saved, connected);
            recorder.new_worker = read.is_none();
            Ok(recorder.apply(self, &event.value, Some(event.cursor()))?)
        })
    }

    /// Retire the previous worker's obligations as on replacement. There is no new stream to refresh.
    pub(crate) fn worker_lost(&self, chat: &mut Schedule) -> Result<(), StoreError> {
        chat.change(self, |tx, chat, now, saved| {
            let mut recorder = Recorder::new(tx, chat, now, saved, FromWorker::default());
            recorder.new_worker = true;
            let nothing = WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent()));
            let _recorded = recorder.apply(self, &nothing, None)?;
            // An idle report would go stale on disconnect and require a replacement just to verify it.
            saved.execution = None;
            Ok(())
        })
    }

    /// Something the hub has to say in the chat that no agent did.
    pub(crate) fn log_notice(
        &self,
        chat: &mut Schedule,
        level: NoticeLevel,
        message: String,
    ) -> Result<(), StoreError> {
        self.log(chat, &EventBody::Notice { level, message, subagent: None })
    }

    pub(crate) fn log(&self, chat: &mut Schedule, body: &EventBody) -> Result<(), StoreError> {
        chat.change(self, |tx, chat, now, _| insert_scheduled(tx, chat, now, None, body, None).map(drop))
    }
}

pub(super) struct Recorder<'a, 'tx> {
    pub(super) tx: &'a Commit<'tx>,
    pub(super) chat: &'a ChatId,
    pub(super) now: i64,
    pub(super) saved: &'a mut SavedSchedule,
    /// Whether the chat could start work until this event.
    before: ScheduleControl,
    /// The one before it, if there was one, took its events with it.
    new_worker: bool,
    pub(super) connected: FromWorker<'a>,
}

impl<'a, 'tx> Recorder<'a, 'tx> {
    /// Direct loss and a replacement stream both retire the old turn, even without a result.
    fn apply(mut self, store: &Store, event: &WorkerEvent, cursor: Option<rrpc::Cursor>) -> Result<Report, StoreError> {
        let open = self.saved.turn();
        if let WorkerEvent::TurnEnded { turn, .. } = event
            && self.is_current(turn.run)
            && !self.saved.accepts_result(*turn)
        {
            self.saved.cursor = cursor;
            self.tx.cursor_only();
            return Ok(Report::Repeated);
        }
        self.record(event)?;
        let replaced = self.new_worker && self.saved.cursor.is_some();
        if cursor.is_none() || (replaced && self.saved.execution.as_ref() == Some(&Execution::without_an_agent())) {
            self.saved.control = std::mem::take(&mut self.saved.control).all_work_ended();
        }
        let finished = self.before != ScheduleControl::Stopped && self.saved.control == ScheduleControl::Stopped;
        if finished {
            self.saved.handoff = None;
            self.saved.launch = None;
        }
        self.saved.cursor = cursor;
        if let Some(turn) = open.filter(|turn| self.saved.turn() != Some(*turn)) {
            self.tx.turn_ended();
            super::hub_requests::expire(self.tx, self.chat, self.now, &self.saved.undecided)?;
            let request = super::super::archive_after_turn::take_archive_request(self.tx, self.chat, turn)?;
            if let Some(workspace) = request
                && let WorkerEvent::TurnEnded { turn: replied, end } = event
                && turn == *replied
                && self.saved.control == ScheduleControl::Active
                && end.outcome == TurnOutcome::Success
                && !end.only_compacted
                && !end.request_failed
            {
                // The claim checks the schedule, including any work that survived the turn.
                write_schedule(self.tx, self.chat, self.saved)?;
                if let Some(archive) = store.claim_after_turn(self.tx, workspace)? {
                    self.tx.archive_after_turn(archive);
                }
            }
        }
        Ok(if finished { Report::StopFinished } else { Report::Recorded })
    }

    pub(super) fn new(
        tx: &'a Commit<'tx>,
        chat: &'a ChatId,
        now: i64,
        saved: &'a mut SavedSchedule,
        connected: FromWorker<'a>,
    ) -> Self {
        Self { tx, chat, now, before: saved.control.clone(), saved, new_worker: false, connected }
    }

    pub(super) fn record(&mut self, event: &WorkerEvent) -> Result<(), StoreError> {
        match event {
            WorkerEvent::ExecutionChanged(execution) => self.execution_changed(event, execution)?,
            WorkerEvent::PromptAccepted { prompt, run } => {
                if let Some(prompt) = self.answered(prompt)? {
                    self.accepted(prompt, *run)?;
                }
            }
            WorkerEvent::PromptBlocked { prompt } => {
                if let Some(prompt) = self.answered(prompt)? {
                    self.blocked(prompt)?;
                }
            }
            WorkerEvent::PromptFailed { prompt, failure } => {
                if let Some(prompt) = self.answered(prompt)? {
                    self.failed(event, prompt, failure)?;
                }
            }
            WorkerEvent::TurnEnded { turn, end } => self.turn_ended(event, *turn, end)?,
            WorkerEvent::RunExited { run, requested, during_a_turn, exit } => {
                self.exited(event, *run, (*requested, *during_a_turn), exit)?;
            }
            WorkerEvent::Said { run, said } => self.said(*run, said)?,
            WorkerEvent::Reported { run, report } => {
                self.reported(*run, report)?;
                if !matches!(report.as_ref(), AgentReport::Rerouted(_)) {
                    self.tx.cursor_only();
                }
            }
            WorkerEvent::ConversationOpened { run, opened } => {
                insert_opened(self.tx, self.chat, self.now, *run, opened, self.is_the_chats(*run))?;
                (self.saved.conversation, self.saved.mode) = read_conversation(self.tx, self.chat)?;
            }
            WorkerEvent::GoalChanged { run, goal } => {
                if self.is_the_chats(*run) {
                    self.saved.goal = goal.as_ref().map(|goal| goal.status);
                    self.reported(*run, &AgentReport::Goal { goal: goal.as_deref().cloned() })?;
                }
            }
            WorkerEvent::OutputLost => self.output_lost()?,
            WorkerEvent::EndRunCompleted { run, outcome } => {
                if let EndRunOutcome::Failed(cause) = outcome {
                    self.end_failed(*run, cause)?;
                }
            }
            WorkerEvent::ControlCompleted { run, control, outcome, .. } => {
                self.control_completed(*run, control.as_deref(), outcome)?;
            }
            WorkerEvent::Stopped => {
                self.saved.control = std::mem::take(&mut self.saved.control).all_work_ended();
            }
            WorkerEvent::StopFailed { cause } => {
                self.saved.control = std::mem::take(&mut self.saved.control).stop_failed(cause.clone());
            }
            WorkerEvent::Outstanding { control, .. } => {
                // Keep the durable handoff until the watch catches up. This can be an older report.
                if control.is_none() && !self.connected.asking {
                    self.saved.launch = None;
                }
            }
        }
        Ok(())
    }

    fn end_failed(&mut self, run: RunId, cause: &str) -> Result<(), StoreError> {
        // A closed chat still wants this run gone. Only another Stop may try again.
        let requested = match self.saved.hold {
            Some(Hold::ChatClosed) => Some(StoppedBy::Person),
            Some(Hold::EndingForArchive) => Some(StoppedBy::Unknown),
            None | Some(Hold::SetupRunning | Hold::WorkspaceUnavailable | Hold::Unknown) => None,
        };
        if let Some(by) = requested
            && self.saved.control == ScheduleControl::Stopped
        {
            self.saved.control = ScheduleControl::Stopping { failed: Some(cause.to_owned()), by };
        }
        let message = format!("Couldn’t end the agent. {cause}. Try Stop again.");
        self.log(Some(run), &EventBody::Notice { level: NoticeLevel::Warning, message, subagent: None })?;
        Ok(())
    }

    fn turn_ended(&mut self, event: &WorkerEvent, turn: TurnId, end: &TurnEnd) -> Result<(), StoreError> {
        let open = self.saved.turn();
        let body = turn_ended(self.tx, self.chat, turn.run, end, open == Some(turn))?;
        let seq = self.log(Some(turn.run), &body)?;
        if !self.saved.accepts_result(turn) {
            return Ok(());
        }
        // The result can be the first evidence of a turn, so there may be no open turn to retire.
        self.tx.turn_ended();
        self.saved.finished_through = Some(turn.number);
        turn_replied(self.tx, self.chat, seq, end.outcome, end.request_failed)?;
        self.tell(event, seq)?;
        if let Some(execution) = &mut self.saved.execution {
            execution.finish_turn();
        }
        if end.outcome != TurnOutcome::Success {
            self.fail(Failure::Turn { errors: end.errors.clone() });
        }
        Ok(())
    }

    fn output_lost(&mut self) -> Result<(), StoreError> {
        let message = "Some output is missing because the chat’s buffer filled up. Roundhouse asked the agent to stop.";
        let notice = EventBody::Notice { level: NoticeLevel::Warning, message: message.into(), subagent: None };
        self.log(self.saved.run().map(|run| run.id), &notice)?;
        let stop = Stop { by: StoppedBy::Unknown, why: PromptDrop::NotTaken, may_be_running: true };
        super::asking::stop(self.tx, self.chat, self.now, self.saved, stop)
    }

    fn execution_changed(&mut self, event: &WorkerEvent, now: &Execution) -> Result<(), StoreError> {
        if self.new_worker {
            self.lost_the_handoff(event)?;
            self.saved.launch = None;
        }
        let same_run = self.saved.run().map(|run| run.id) == now.run.as_ref().map(|run| run.id);
        if !same_run {
            self.saved.finished_through = None;
        } else if let Some(turn) = now.turn()
            && self.saved.finished_through.is_some_and(|n| n >= turn.number)
        {
            return Ok(());
        }
        if let Some(turn) = now.turn()
            && Some(turn) != self.saved.turn()
        {
            turn_started(self.tx, self.chat, self.now)?;
            self.tx.turn_started();
        }
        if let Some(run) = &now.run {
            self.run_started(run)?;
        }
        if self.saved.execution.as_ref().map_or_default(|e| e.tasks.as_slice()) != now.tasks {
            self.tx.tasks_changed.set(true);
        }
        let Some(before) = self.saved.execution.replace(now.clone()) else { return Ok(()) };
        let Some(run) = &before.run else { return Ok(()) };
        if same_run || !self.new_worker {
            return Ok(());
        }
        self.answers_missed(run.id)?;
        let body =
            EventBody::AgentExited { reason: ExitReason::WorkerLost, code: None, signal: None, stderr_tail: vec![] };
        cancel_approvals(self.tx, self.chat, self.now, None)?;
        let seq = self.log(Some(run.id), &body)?;
        if before.turn().is_some() || self.cuts_background_work_short(any_work(&before.tasks)) {
            self.tell(event, seq)?;
            self.fail(Failure::Interrupted);
        }
        Ok(())
    }

    /// Whether what happened to `run` can say anything of what the chat runs now.
    pub(super) fn is_current(&self, run: RunId) -> bool {
        self.saved.run().is_some_and(|running| running.id == run)
    }

    /// A run can have more to say after the chat has changed to another agent.
    pub(super) fn is_the_chats(&self, run: RunId) -> bool {
        let agent = self.saved.conversation.agent;
        self.saved.run().is_some_and(|running| running.id == run && running.selection.agent == agent)
    }

    pub(super) fn fail(&mut self, why: Failure) {
        self.saved.control = std::mem::take(&mut self.saved.control).after_a_failure(why);
    }

    /// `seq` is where the log has it.
    pub(super) fn tell(&self, event: &WorkerEvent, seq: Seq) -> Result<(), StoreError> {
        let tasks = self.saved.execution.as_ref().map_or_default(|execution| execution.tasks.as_slice());
        self.tx.told(reported_on(self.tx, self.chat, self.now, &self.before, event, seq, tasks)?);
        Ok(())
    }

    pub(super) fn log(&self, run: Option<RunId>, body: &EventBody) -> Result<Seq, StoreError> {
        insert_scheduled(self.tx, self.chat, self.now, run, body, None)
    }
}
