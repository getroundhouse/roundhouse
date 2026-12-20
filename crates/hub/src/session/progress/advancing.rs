use protocol::event::{AgentTask, EventBody, ExitReason};
use protocol::model::{ApprovalId, Interaction, RunId, Seq, Session, SessionId, SessionStatus};

use super::super::Origin;
use super::super::queue::QueueWatch;
use super::super::status::{
    Approvals, Known, Open, after_background, never_started, next_status, of_the_turn, open_after, turn_edge,
};
use super::failing::{self, Failing, FailingAfter};
use crate::store::{Judged, SessionChange, StatusChange, Store, StoreError, TurnEdge};

/// [`Progress::step`] is the only thing that works out a change to any of it, whether the session is live or not, so a
/// new kind of event, or a new piece of this, goes there. [`Progress::step_answered`] is the one exception.
#[derive(Debug)]
pub(crate) struct Progress {
    /// A request to stop can race a normal finish. Only attribute an actual cancellation.
    pub(in super::super) stopped_by: Option<protocol::model::StoppedBy>,
    pub(in super::super) status: SessionStatus,
    pub(in super::super) approvals: Approvals,
    /// A wait the hub keeps outlives the agent, though nothing else does.
    pub(in super::super) background_tasks: Vec<AgentTask>,
    /// When the newest turn started, for the turn's end to carry.
    pub(in super::super) turn_started_at_ms: Option<i64>,
    pub(in super::super) queue: QueueWatch,
    /// Whether the session's only work is a wait the hub keeps, as this hub stops, so its agent's exit cuts nothing
    /// off.
    pub(in super::super) outlives_this_hub: bool,
    pub(in super::super) archive_stop: Option<RunId>,
    /// The prompt or compaction that opened the turn, until the agent says anything of that turn, so the hub dropping
    /// it before then is a turn that never started.
    pub(super) opened_by: Option<Seq>,
    /// The agent's own newest failed request, while nothing since has ended its row, so the next can say it repeats
    /// it.
    pub(super) failing: Option<Failing>,
}

/// Worked out before it's recorded, for [`Progress::take`] once it's committed.
pub(in super::super) struct Step {
    pub(in super::super) body: EventBody,
    pub(in super::super) change: SessionChange,
    pub(in super::super) next: Next,
    pub(in super::super) waits: bool,
}

#[derive(Debug)]
pub(in super::super) struct Next {
    pub(super) status: SessionStatus,
    pub(super) turn: TurnEdge,
    pub(super) approvals: Approvals,
    pub(super) background_tasks: Vec<AgentTask>,
    pub(super) held: Option<bool>,
    pub(super) opens: bool,
    pub(super) of_the_turn: bool,
    pub(super) failing: FailingAfter,
}

impl Progress {
    pub(crate) fn recorded(
        session: &Session,
        open_approvals: &[ApprovalId],
        asked_by: Option<RunId>,
        untaken: Vec<Seq>,
        failing: Option<Failing>,
    ) -> Self {
        let mut queue = QueueWatch::starting(session.queue_held);
        queue.set_untaken(untaken);
        Self {
            stopped_by: None,
            status: session.status,
            approvals: open_approvals.iter().map(|id| (id.clone(), asked_by)).collect(),
            background_tasks: session.background_tasks.clone(),
            turn_started_at_ms: session.turn_started_at_ms,
            queue,
            outlives_this_hub: false,
            archive_stop: None,
            opened_by: None,
            failing,
        }
    }

    /// Only the hub and the current agent speak for the session, so what a replaced agent says changes nothing but
    /// which approvals are open and the failures in a row. As the hub stops, the agent of a session whose only work is
    /// a wait the next hub keeps cuts nothing off by going. A turn's end says when the hub recorded that turn's start,
    /// which the agent can't know.
    pub(in super::super) fn step(&self, origin: Origin, mut body: EventBody, agent: bool) -> Step {
        let (approvals, background_tasks) = open_after(&self.approvals, &self.background_tasks, origin.run(), &body);
        let failing = failing::after(self.failing.as_ref(), &mut body);
        let speaks = origin.speaks_for_session();
        let outlived = speaks && self.outlives_this_hub && matches!(body, EventBody::AgentExited { .. });
        if !speaks || outlived {
            let held = (outlived && self.queue.is_held()).then_some(false);
            let change = SessionChange { timing: None, queue_held: held, ..SessionChange::default() };
            let background_tasks = self.background_tasks.clone();
            let next = Next {
                status: self.status,
                turn: TurnEdge::Neither,
                approvals,
                background_tasks,
                held,
                opens: false,
                of_the_turn: false,
                failing,
            };
            return Step { body, change, next, waits: false };
        }
        if let EventBody::TurnEnded { started_at_ms, .. } = &mut body {
            *started_at_ms = self.turn_started_at_ms;
        }
        let open = Open { approvals: approvals.len(), tasks: background_tasks.len(), agent };
        let known = self.known(origin, &body);
        let status = next_status(self.status, &body, open, known);
        let turn = turn_edge(self.status, status, &body);
        let opens = turn == TurnEdge::Starts
            && matches!(body, EventBody::UserPrompt { .. } | EventBody::CompactionAsked { .. });
        let changed_tasks = (background_tasks != self.background_tasks).then(|| background_tasks.clone());
        let changed = status != self.status || changed_tasks.is_some();
        let held = self.queue.held_after(&body, self.status, status, never_started(known, open));
        let change = SessionChange {
            timing: None,
            stopped_by: self.stopped_by.clone(),
            request_error: if matches!(body, EventBody::TurnEnded { request_failed: true, .. }) {
                self.failing.as_ref().map(|f| f.failure.message.clone())
            } else {
                None
            },
            initialized: None,
            fresh: None,
            claims: None,
            status: changed.then_some(StatusChange { status, turn, background_tasks: changed_tasks }),
            queue_held: held,
            recorded: None,
            // Turning conversation mode on puts the conversation on the device that turned it on.
            interaction: if let EventBody::ConversationStarted { device } = &body {
                Some(Interaction::Conversation { device: Box::new(device.clone()) })
            } else {
                None
            },
            settings: None,
            title: None,
        };
        let waits = after_background(self.status, status, self.background_tasks.len(), background_tasks.len());
        let of_the_turn = origin.run().is_some() && of_the_turn(&body, known);
        let next = Next { status, turn, approvals, background_tasks, held, opens, of_the_turn, failing };
        Step { body, change, next, waits }
    }

    fn known(&self, origin: Origin, body: &EventBody) -> Known {
        Known {
            idle_is_stale: self.queue.idle_is_stale(),
            // An agent that drops a prompt itself says more, such as that it has exited.
            opening_dropped: origin == Origin::Hub
                && matches!(body, EventBody::PromptDropped { prompt } if self.opened_by == Some(*prompt)),
            archive_stop: matches!(body, EventBody::AgentExited { reason: ExitReason::Requested, .. })
                && origin.run().is_some_and(|run| self.archive_stop == Some(run)),
        }
    }

    /// Nothing but the log, since nobody waited on it. Taken one at a time by [`Progress::step`], the answer would end
    /// a wait that never began.
    pub(in super::super) fn step_answered(&self, request: EventBody, answer: EventBody) -> [Step; 2] {
        let unmoved = |body| Step {
            body,
            change: SessionChange::default(),
            next: Next {
                status: self.status,
                turn: TurnEdge::Neither,
                approvals: self.approvals.clone(),
                background_tasks: self.background_tasks.clone(),
                held: None,
                opens: false,
                of_the_turn: true,
                failing: FailingAfter::Ends,
            },
            waits: false,
        };
        [unmoved(request), unmoved(answer)]
    }

    /// The same step decided what was committed, so this is what the record now says.
    pub(in super::super) fn take(&mut self, next: Next, seq: Seq, ts_ms: i64, untaken: Option<Vec<Seq>>) {
        if next.turn == TurnEdge::Starts {
            self.turn_started_at_ms = Some(ts_ms);
        }
        self.opened_by = if next.opens {
            Some(seq)
        } else if next.of_the_turn || !next.status.in_turn() {
            None
        } else {
            self.opened_by
        };
        if !next.status.in_turn() || next.turn == TurnEdge::Starts {
            self.stopped_by = None;
        }
        self.status = next.status;
        self.approvals = next.approvals;
        self.background_tasks = next.background_tasks;
        if let Some(untaken) = untaken {
            self.queue.set_untaken(untaken);
        }
        if let Some(held) = next.held {
            self.queue.hold(held);
        }
        match next.failing {
            FailingAfter::Keeps => {}
            FailingAfter::Ends => self.failing = None,
            FailingAfter::Fails { failure, times } => self.failing = Some(Failing { failure, last: seq, times }),
        }
    }

    /// Recording a prompt marks the chat as running. Until the agent says something of that turn,
    /// only delivery can tell whether the agent has the prompt. A turn carried over from an earlier
    /// hub counts as started since we don't know what opened it.
    pub(in super::super) fn agent_started_turn(&self) -> bool {
        self.status.in_turn() && self.opened_by.is_none()
    }

    pub(in super::super) fn waits_for_pickup(&self) -> bool {
        self.status == SessionStatus::Background && self.background_tasks.is_empty()
    }

    /// Has the agent's exit cut nothing off if the session's only work is that wait.
    pub(crate) fn outlive_this_hub(&mut self, waiting: bool) {
        self.outlives_this_hub = waiting && self.status.only_waits(&self.background_tasks);
    }

    /// Records `body` from the hub with no live copy and no agent running, as before the hub serves, or once it serves
    /// for a chat whose worker it reached only then. Returns the news the caller needs to send to followers.
    pub(crate) fn record_in(&mut self, store: &Store, id: &SessionId, body: EventBody) -> Result<Judged, StoreError> {
        let Step { body, change, next, .. } = self.step(Origin::Hub, body, false);
        let appended = store.append(id, None, &body, None, None, Some(change))?;
        super::super::diagnostics::log_diagnostic(&appended.event, None);
        self.take(next, appended.event.seq, appended.event.ts_ms, appended.untaken);
        Ok(appended.told)
    }
}
