//! What the hub records of something it asks an agent besides a prompt, and what comes of it.

use hub_scheduling::Hold;
use protocol::capability::Control;
use protocol::capability::approvals::{ApprovalMode, Decision, Request};
use protocol::capability::settings::Settings;
use protocol::capability::turns::{GoalAction, GoalResolution, GoalStatus};
use protocol::event::{EventBody, ExitReason, NoticeLevel};
use protocol::model::{AgentKind, ApprovalId, PromptDrop, RunId, SessionId, StoppedBy, Title};
use protocol::worker::sessions::{ControlOutcome, Foreground};

use super::super::approvals::{asked_by_on, asked_for_on, request_on};
use super::super::database::bump;
use super::super::events::{blocked_goal_on, insert_scheduled};
use super::super::follows::asked_on;
use super::super::sessions::set_settings;
use super::super::{LaunchLogin, Store, StoreError, lock};
use super::Schedule;
use super::asking::{Stop, record_launch, stop};
use super::reporting::Recorder;
use crate::scheduling::Answered;

const KEPT_ITS_MODE: &str = "The agent couldn’t change its approval mode, so the chat went back to the one it’s in.";
const MISSED_ITS_ANSWER: &str = "The agent didn’t confirm that it got the answer to its request.";

impl Store {
    /// `None` unless `run` asked it and still waits for the answer.
    pub(crate) fn open_request(
        &self,
        chat: &SessionId,
        run: RunId,
        approval: &ApprovalId,
    ) -> Result<Option<Request>, StoreError> {
        let conn = lock(&self.reader);
        if asked_by_on(&conn, chat, Some(run))?.contains(approval) {
            request_on(&conn, chat, approval)
        } else {
            Ok(None)
        }
    }

    /// For an agent that can't be reached now. It's in the log as answered, and owed to the agent until it says it has
    /// it.
    pub(crate) fn answer(&self, chat: &mut Schedule, answered: Answered) -> Result<(), StoreError> {
        chat.change(self, |tx, session, now, saved| {
            let (approval_id, decision) = (answered.approval.clone(), Some(Box::new(answered.decision.clone())));
            let resolved = EventBody::ApprovalResolved { approval_id, decision, by_setting: false };
            insert_scheduled(tx, session, now, None, &resolved, None)?;
            saved.answered.push(answered);
            Ok(())
        })
    }

    /// For when no agent has to agree. The log says that the mode changed, since no agent will.
    pub(crate) fn configure(
        &self,
        chat: &mut Schedule,
        change: &Settings,
        title: Option<&Title>,
    ) -> Result<(), StoreError> {
        chat.change(self, |tx, session, now, saved| {
            set_settings(tx, session, change, title, true)?;
            if let Some(mode) = change.mode.filter(|mode| *mode != saved.mode) {
                saved.mode = mode;
                insert_scheduled(tx, session, now, None, &EventBody::AgentMode { mode, from: None }, None)?;
            }
            Ok(())
        })
    }

    /// Gives a run its number just before a launch for no prompt goes. `None`, with nothing saved, if something has
    /// changed since the chat was prepared for it.
    pub(crate) fn start_run(
        &self,
        chat: &mut Schedule,
        agent: AgentKind,
        login: Option<&LaunchLogin>,
    ) -> Result<Option<RunId>, StoreError> {
        chat.change(self, |tx, session, _, saved| {
            if saved.hold.is_some() || saved.conversation.agent != agent {
                return Ok(None);
            }
            let run = RunId::new(bump(tx, "run")?);
            let on_it = login.map_or(Ok(true), |login| record_launch(tx, session, saved, run, agent, login))?;
            if !on_it {
                return Ok(None);
            }
            saved.launch = Some(run);
            Ok(Some(run))
        })
    }

    /// Stops a chat whose agent may have been asked something the hub hasn't heard the outcome of. It can be stopped
    /// already, and that a goal which has it work again.
    pub(crate) fn stop_asked(&self, chat: &mut Schedule, by: StoppedBy) -> Result<(), StoreError> {
        chat.change(self, |tx, session, now, saved| {
            if let Some(resumed) = saved.control.resumed() {
                saved.control = resumed;
            }
            stop(tx, session, now, saved, Stop { by, why: PromptDrop::NotTaken, may_be_running: true })
        })
    }

    /// For a launch that no prompt asked for.
    pub(crate) fn log_failed_start(&self, chat: &mut Schedule, cause: String) -> Result<(), StoreError> {
        self.log(chat, &failed_start(cause))
    }
}

impl Recorder<'_, '_> {
    pub(super) fn control_completed(
        &mut self,
        run: RunId,
        control: Option<&Control>,
        outcome: &ControlOutcome,
    ) -> Result<(), StoreError> {
        self.saved.launch.take_if(|launch| *launch == run);
        match (control, outcome) {
            (None, ControlOutcome::Refused(cause)) => self.log(None, &failed_start(cause.clone())).map(drop),
            (Some(Control::Decide { approval, decision }), _) => self.decided(run, approval, decision, outcome),
            (Some(Control::Change(change)), ControlOutcome::Done) => self.configured(change),
            (Some(Control::Change(change)), _) => self.not_configured(run, change),
            (Some(control), ControlOutcome::Done) => self.goal_controlled(control),
            (None | Some(_), _) => Ok(()),
        }
    }

    /// One the agent didn't take is open for another answer, for as long as the agent waits for one.
    fn decided(
        &mut self,
        run: RunId,
        approval: &ApprovalId,
        decision: &Decision,
        outcome: &ControlOutcome,
    ) -> Result<(), StoreError> {
        let owed = self.saved.answered.len();
        self.saved.answered.retain(|answered| answered.run != run || answered.approval != *approval);
        let owed = self.saved.answered.len() < owed;
        if *outcome == ControlOutcome::Done {
            // The log has one that was owed.
            if asked_by_on(self.tx, self.session, Some(run))?.contains(approval) {
                let (approval_id, decision) = (approval.clone(), Some(Box::new(decision.clone())));
                self.log(None, &EventBody::ApprovalResolved { approval_id, decision, by_setting: false })?;
            }
            return Ok(());
        }
        if !owed {
            return Ok(());
        }
        self.warn(MISSED_ITS_ANSWER)?;
        let foreground = self.saved.execution.as_ref().map(|execution| &execution.foreground);
        if self.is_current(run)
            && matches!(foreground, Some(Foreground::WaitingApproval { .. }))
            && let Some(asked) = asked_for_on(self.tx, self.session, approval)?
        {
            self.log(Some(run), &asked)?;
            self.tx.told(asked_on(self.tx, self.session, self.now, &asked)?);
        }
        Ok(())
    }

    /// `run` has ended.
    pub(super) fn answers_missed(&mut self, run: RunId) -> Result<(), StoreError> {
        let owed = self.saved.answered.len();
        self.saved.answered.retain(|answered| answered.run != run);
        if self.saved.answered.len() < owed { self.warn(MISSED_ITS_ANSWER) } else { Ok(()) }
    }

    fn warn(&self, message: &str) -> Result<(), StoreError> {
        let notice = EventBody::Notice { level: NoticeLevel::Warning, message: message.into(), subagent: None };
        self.log(None, &notice).map(drop)
    }

    /// The agent says in the log that its mode changed.
    fn configured(&mut self, change: &Settings) -> Result<(), StoreError> {
        set_settings(self.tx, self.session, change, self.connected.title, true)?;
        self.saved.mode = change.mode.unwrap_or(self.saved.mode);
        Ok(())
    }

    /// Only a mode saved while the agent couldn't be asked is already the chat's.
    fn not_configured(&mut self, run: RunId, change: &Settings) -> Result<(), StoreError> {
        let Some(mode) = self.running().filter(|running| running.id == run).map(|running| running.mode) else {
            return Ok(());
        };
        if change.mode != Some(self.saved.mode) || mode == self.saved.mode {
            return Ok(());
        }
        self.put_back(mode)
    }

    fn put_back(&mut self, mode: ApprovalMode) -> Result<(), StoreError> {
        let was = Settings { mode: Some(mode), ..Settings::default() };
        set_settings(self.tx, self.session, &was, None, false)?;
        self.saved.mode = mode;
        self.log(None, &EventBody::AgentMode { mode, from: None })?;
        self.warn(KEPT_ITS_MODE)
    }

    fn goal_controlled(&mut self, control: &Control) -> Result<(), StoreError> {
        let settled = if let Control::ResumeGoal { target } = control {
            Some((target, GoalAction::Resumed))
        } else if let Control::ClearGoal { target } = control {
            Some((target, GoalAction::Cleared))
        } else {
            None
        };
        if let Some((target, action)) = settled.filter(|(target, _)| target.status == GoalStatus::Blocked)
            && let Some(event) = blocked_goal_on(self.tx, self.session, target)?
        {
            let blocked = event.seq;
            let wait_ms = self.now.checked_sub(event.ts_ms).and_then(|ms| u64::try_from(ms).ok());
            self.log(None, &EventBody::GoalResolved { blocked, resolution: GoalResolution { action, wait_ms } })?;
        }
        // The person has the agent work again, as sending a prompt does. In a chat closed or archived meanwhile it's to
        // end instead, which only a stopped chat has it do.
        let ending = matches!(self.saved.hold, Some(Hold::ChatClosed | Hold::EndingForArchive));
        if !ending
            && matches!(control, Control::SetGoal { .. } | Control::ResumeGoal { .. })
            && let Some(resumed) = self.saved.control.resumed()
        {
            self.saved.control = resumed;
        }
        Ok(())
    }
}

fn failed_start(cause: String) -> EventBody {
    EventBody::AgentExited { reason: ExitReason::StartFailed, code: None, signal: None, stderr_tail: vec![cause] }
}
