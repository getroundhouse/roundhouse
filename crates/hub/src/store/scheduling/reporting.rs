use protocol::capability::Report as AgentReport;
use protocol::event::{EventBody, ExitReason, NoticeLevel, TurnOutcome};
use protocol::model::{PromptDrop, RunId, Seq, SessionId, StoppedBy};
use protocol::worker::sessions::{AgentRun, EndRunOutcome, Execution, TurnEnd, WorkerEvent};
use rrpc::Event;

use super::super::archive_after_turn::cancel_for_chat;
use super::super::events::{insert_opened, insert_scheduled};
use super::super::follows::reported_on;
use super::super::{Store, StoreError};
use super::asking::Stop;
use super::exiting::any_work;
use super::rows::{read_conversation, write_session};
use super::said::cancel_approvals;
use super::turns::{running_claims, starts_a_turn, turn_ended, turn_replied, turn_started};
use super::{Commit, FromWorker, Schedule};
use crate::scheduling::{Ended, Failure, Hold, SavedSession, SessionControl};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub(crate) enum Report {
    Recorded,
    /// It finished the Stop under way.
    StopFinished,
    /// The hub had recorded it and lost the worker before the worker heard so.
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
        chat.change(self, |tx, session, now, saved| {
            let read = saved.cursor.filter(|cursor| cursor.source == event.source);
            let after = read.map_or(0, |cursor| cursor.through);
            if event.position <= after {
                return Ok(Report::Repeated);
            }
            if event.position != after + 1 {
                return Err(ReportError::OutOfOrder { position: event.position, after });
            }
            if read.is_none() && !matches!(event.value, WorkerEvent::ExecutionChanged(_)) {
                return Err(ReportError::NoExecution);
            }
            let stopped = saved.control == SessionControl::Stopped;
            let mut recorder = Recorder::new(tx, session, now, saved, connected);
            recorder.new_worker = read.is_none();
            recorder.record(&event.value)?;
            let finished = !stopped && saved.control == SessionControl::Stopped;
            if finished {
                // Whatever the worker had taken is over, even a prompt it never gave an outcome for.
                saved.handoff = None;
                saved.launch = None;
            }
            saved.cursor = Some(event.cursor());
            if let WorkerEvent::TurnEnded { run, end, .. } = &event.value
                && saved.control == SessionControl::Active
                && saved.execution.as_ref().and_then(|now| now.run.as_ref()).is_some_and(|now| now.id == *run)
                && end.outcome == TurnOutcome::Success
                && !end.only_compacted
                && !end.request_failed
            {
                // The claim reads whether this chat still has work.
                write_session(tx, session, saved)?;
                if let Some(archive) = self.claim_after_turn(tx, session)? {
                    tx.archive_after_turn(archive);
                }
            }
            Ok(if finished { Report::StopFinished } else { Report::Recorded })
        })
    }

    /// The worker is confirmed gone and nothing has taken its place. As when a new worker reports that it runs nothing,
    /// so doing both changes nothing more. The next worker's events are read from their start.
    pub(crate) fn worker_lost(&self, chat: &mut Schedule) -> Result<(), StoreError> {
        chat.change(self, |tx, session, now, saved| {
            let mut recorder = Recorder::new(tx, session, now, saved, FromWorker::default());
            recorder.new_worker = true;
            let nothing = WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent()));
            recorder.record(&nothing)?;
            saved.cursor = None;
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
        chat.change(self, |tx, session, now, _| insert_scheduled(tx, session, now, None, body, None).map(drop))
    }
}

pub(super) struct Recorder<'a, 'tx> {
    pub(super) tx: &'a Commit<'tx>,
    pub(super) session: &'a SessionId,
    pub(super) now: i64,
    pub(super) saved: &'a mut SavedSession,
    /// Whether the chat could start work until this event.
    before: SessionControl,
    /// The one before it, if there was one, took its events with it.
    new_worker: bool,
    pub(super) connected: FromWorker<'a>,
}

impl<'a, 'tx> Recorder<'a, 'tx> {
    pub(super) fn new(
        tx: &'a Commit<'tx>,
        session: &'a SessionId,
        now: i64,
        saved: &'a mut SavedSession,
        connected: FromWorker<'a>,
    ) -> Self {
        Self { tx, session, now, before: saved.control.clone(), saved, new_worker: false, connected }
    }

    pub(super) fn record(&mut self, event: &WorkerEvent) -> Result<(), StoreError> {
        match event {
            WorkerEvent::ExecutionChanged(execution) => self.execution_changed(event, execution)?,
            WorkerEvent::PromptAccepted { prompt, run, .. } => {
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
            WorkerEvent::TurnEnded { run, end, .. } => self.turn_ended(event, *run, end)?,
            WorkerEvent::RunExited { run, requested, during_a_turn, exit } => {
                self.exited(event, *run, (*requested, *during_a_turn), exit)?;
            }
            WorkerEvent::Said { run, said } => self.said(*run, said)?,
            WorkerEvent::Reported { run, report } => self.reported(*run, report)?,
            WorkerEvent::ConversationOpened { run, opened } => {
                insert_opened(self.tx, self.session, self.now, *run, opened, self.is_the_chats(*run))?;
                (self.saved.conversation, self.saved.mode) = read_conversation(self.tx, self.session)?;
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
            WorkerEvent::Outstanding { prompt, control, .. } => {
                // The worker can have said this before it got what went on this connection.
                if !self.connected.in_flight {
                    self.saved.handoff.clone_from(prompt);
                }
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
            && self.saved.control == SessionControl::Stopped
        {
            self.saved.control = SessionControl::Stopping { failed: Some(cause.to_owned()), by };
        }
        let message = format!("Couldn’t end the agent. {cause}. Try Stop again.");
        self.log(Some(run), &EventBody::Notice { level: NoticeLevel::Warning, message, subagent: None })?;
        Ok(())
    }

    fn turn_ended(&mut self, event: &WorkerEvent, run: RunId, end: &TurnEnd) -> Result<(), StoreError> {
        let current = self.is_current(run);
        let seq = self.log(Some(run), &turn_ended(self.tx, self.session, run, end, current)?)?;
        if !current {
            return Ok(());
        }
        turn_replied(self.tx, self.session, seq, end.outcome, end.request_failed)?;
        self.tell(event, seq)?;
        self.saved.ended = Some(Ended::Turn);
        if end.outcome != TurnOutcome::Success {
            self.fail(Failure::Turn { errors: end.errors.clone() });
        } else if end.only_compacted || end.request_failed {
            cancel_for_chat(self.tx, self.session)?;
        }
        Ok(())
    }

    fn output_lost(&mut self) -> Result<(), StoreError> {
        let message = "Some output is missing because the chat’s buffer filled up. Roundhouse asked the agent to stop.";
        let notice = EventBody::Notice { level: NoticeLevel::Warning, message: message.into(), subagent: None };
        self.log(self.running().map(|run| run.id), &notice)?;
        let stop = Stop { by: StoppedBy::Unknown, why: PromptDrop::NotTaken, may_be_running: true };
        super::asking::stop(self.tx, self.session, self.now, self.saved, stop)
    }

    fn execution_changed(&mut self, event: &WorkerEvent, now: &Execution) -> Result<(), StoreError> {
        if self.new_worker {
            self.lost_the_handoff(event)?;
            self.saved.launch = None;
        }
        if starts_a_turn(self.saved.execution.as_ref(), self.saved.ended, now) {
            turn_started(self.tx, self.session, self.now)?;
            self.tx.turn_started();
        }
        running_claims(self.tx, self.session, now)?;
        if let Some(run) = &now.run {
            self.run_started(run)?;
        }
        let Some(before) = self.saved.execution.replace(now.clone()) else { return Ok(()) };
        let same_run = now.run.as_ref().map(|run| run.id) == before.run.as_ref().map(|run| run.id);
        let ended = self.saved.ended;
        if !same_run || now.foreground != before.foreground {
            self.saved.ended = None;
        }
        let Some(run) = &before.run else { return Ok(()) };
        if same_run || !self.new_worker || ended == Some(Ended::Run) {
            return Ok(());
        }
        self.answers_missed(run.id)?;
        let body =
            EventBody::AgentExited { reason: ExitReason::WorkerLost, code: None, signal: None, stderr_tail: vec![] };
        cancel_approvals(self.tx, self.session, self.now, None)?;
        let seq = self.log(Some(run.id), &body)?;
        let in_a_turn = ended.is_none() && before.in_turn();
        if in_a_turn || self.cuts_background_work_short(any_work(&before.tasks)) {
            self.tell(event, seq)?;
            self.fail(Failure::Interrupted);
        }
        Ok(())
    }

    /// Whether what happened to `run` can say anything of what the chat runs now.
    pub(super) fn is_current(&self, run: RunId) -> bool {
        self.running().is_some_and(|running| running.id == run)
    }

    /// A run can have more to say after the chat has changed to another agent.
    pub(super) fn is_the_chats(&self, run: RunId) -> bool {
        let agent = self.saved.conversation.agent;
        self.running().is_some_and(|running| running.id == run && running.selection.agent == agent)
    }

    pub(super) fn running(&self) -> Option<&AgentRun> {
        self.saved.execution.as_ref()?.run.as_ref()
    }

    pub(super) fn fail(&mut self, why: Failure) {
        self.saved.control = std::mem::take(&mut self.saved.control).after_a_failure(why);
    }

    /// `seq` is where the log has it.
    pub(super) fn tell(&self, event: &WorkerEvent, seq: Seq) -> Result<(), StoreError> {
        let tasks = self.saved.execution.as_ref().map_or_default(|execution| execution.tasks.as_slice());
        self.tx.told(reported_on(self.tx, self.session, self.now, &self.before, event, seq, tasks)?);
        Ok(())
    }

    pub(super) fn log(&self, run: Option<RunId>, body: &EventBody) -> Result<Seq, StoreError> {
        insert_scheduled(self.tx, self.session, self.now, run, body, None)
    }
}
