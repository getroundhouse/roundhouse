//! What an agent says for the transcript, and what the hub does about it in the same commit.

use protocol::capability::Report;
use protocol::capability::approvals::{Decision, Remember, Request};
use protocol::capability::output::Rerouted;
use protocol::capability::settings::Settings;
use protocol::capability::turns::GoalStatus;
use protocol::event::{EventBody, ModelReroute};
use protocol::model::{ApprovalId, RunId, Seq, SessionId};
use protocol::worker::sessions::{Execution, Said};
use tracing::debug;

use super::super::approvals::asked_by_on;
use super::super::events::{again_on, blocked_goal_on, insert_said, insert_scheduled};
use super::super::follows::{asked_on, waits_on};
use super::super::hub_settings::allows_asked_in_full_access_on;
use super::super::sessions::set_settings;
use super::super::{StoreError, cancelled_approval};
use super::Commit;
use super::reporting::Recorder;
use super::turns::turn_started_at;
use crate::scheduling::Answered;
use crate::session::{from_worker, the_hub_allows};

impl Recorder<'_, '_> {
    pub(super) fn said(&mut self, run: RunId, said: &Said) -> Result<(), StoreError> {
        let Some(mut body) = from_worker(said.body.clone()) else { return Ok(()) };
        if let EventBody::RequestFailed { subagent, failure, again, .. } = &mut body {
            *again = if subagent.is_none() { again_on(self.tx, self.session, failure)? } else { None };
        }
        if let EventBody::ApprovalRequested { approval_id, request, .. } = &body {
            return self.asked(run, said, &body, approval_id, request);
        }
        waits_on(self.tx, self.session, &mut body)?;
        if let EventBody::AgentMode { mode, .. } = &body
            && self.is_the_chats(run)
        {
            // The next launch starts in it, and this run needs no telling.
            if self.saved.mode != *mode {
                let settings = Settings { mode: Some(*mode), ..Settings::default() };
                set_settings(self.tx, self.session, &settings, None, false)?;
                self.saved.mode = *mode;
            }
            if let Some(run) = self.saved.execution.as_mut().and_then(|execution| execution.run.as_mut()) {
                run.mode = *mode;
            }
        }
        self.keep(run, said, &body).map(drop)
    }

    /// One that nobody will be asked is settled in the same commit, so no client ever shows it waiting.
    fn asked(
        &mut self,
        run: RunId,
        said: &Said,
        body: &EventBody,
        id: &ApprovalId,
        request: &Request,
    ) -> Result<(), StoreError> {
        self.keep(run, said, body)?;
        if !self.is_current(run) {
            return self.log(None, &cancelled_approval(id.clone())).map(drop);
        }
        let set_to = allows_asked_in_full_access_on(self.tx)?;
        if the_hub_allows(self.saved.conversation.agent, self.saved.mode, request, set_to) {
            let decision = Decision::Allow { remember: Remember::Once };
            let logged = Some(Box::new(decision.clone()));
            let allowed = EventBody::ApprovalResolved { approval_id: id.clone(), decision: logged, by_setting: true };
            self.log(None, &allowed)?;
            self.saved.answered.push(Answered { run, approval: id.clone(), decision });
            return Ok(());
        }
        self.tx.told(asked_on(self.tx, self.session, self.now, body)?);
        Ok(())
    }

    fn keep(&self, run: RunId, said: &Said, body: &EventBody) -> Result<Seq, StoreError> {
        insert_said(self.tx, self.session, self.now, run, body, said)
    }

    /// The hub keeps most of these outside the log, once this commits. Only the current run speaks for the chat, and
    /// only as its claims allow.
    pub(super) fn reported(&self, run: RunId, report: &Report) -> Result<(), StoreError> {
        let current = self.running().filter(|_| self.is_the_chats(run));
        let Some(claims) = current.and_then(|run| run.capabilities.as_ref()) else { return Ok(()) };
        if !report.allowed(claims) {
            debug!(name: "session.report_unclaimed", %run, needs = ?report.needs(), "Dropping a report its run doesn't claim");
            return Ok(());
        }
        if let Report::Rerouted(route) = report {
            return self.rerouted(run, route);
        }
        let mut report = report.clone();
        if let Report::Goal { goal: Some(goal) } = &mut report {
            goal.blocked_at = if goal.status == GoalStatus::Blocked && goal.reply.is_some() {
                blocked_goal_on(self.tx, self.session, &goal.target())?.map(|event| event.place)
            } else {
                None
            };
        }
        self.tx.reported(run, report);
        Ok(())
    }

    /// A change of model belongs at the point the agent reported it, even if the turn never finishes.
    fn rerouted(&self, run: RunId, route: &Rerouted) -> Result<(), StoreError> {
        if !self.saved.execution.as_ref().is_some_and(Execution::in_turn) {
            return Ok(());
        }
        let started_at_ms = turn_started_at(self.tx, self.session)?;
        let Rerouted { from, to, after_models, why: _, lasts: _ } = route.clone();
        let after_ms = started_at_ms.and_then(|start| u64::try_from(self.now - start).ok());
        self.log(Some(run), &EventBody::ModelRerouted(ModelReroute { from, to, after_models, after_ms })).map(drop)
    }
}

/// Cancels the open approvals that `run` asked for, and any that no run did, since nobody can answer them any more.
/// With no `run`, all of them.
pub(super) fn cancel_approvals(
    tx: &Commit<'_>,
    session: &SessionId,
    now: i64,
    run: Option<RunId>,
) -> Result<(), StoreError> {
    for approval in asked_by_on(tx, session, run)? {
        insert_scheduled(tx, session, now, None, &cancelled_approval(approval), None)?;
    }
    Ok(())
}
