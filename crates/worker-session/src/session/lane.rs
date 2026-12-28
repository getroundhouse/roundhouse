use std::collections::VecDeque;
use std::sync::Arc;

use agents::{Handoff, HubToolServer};
use parking_lot::Mutex;
use protocol::capability::Control;
use protocol::capability::approvals::ApprovalMode;
use protocol::model::{ClientMessageId, InteractionMode, RunId};
use protocol::worker::sessions::{Compaction, ControlId, SentCommand, StopRequest, WorkerEvent};
use rrpc::Cursor;
use tokio::sync::Notify;
use tokio::time::{Instant, timeout_at};

use super::Launch;
use super::commands::STOP_WAIT;

/// A prompt with all it needs to be given to an agent, or to start one for it.
#[derive(Debug)]
pub(super) struct Delivery {
    pub(super) handoff: Handoff,
    /// Asked for in place of the handoff's text.
    pub(super) compaction: Option<Compaction>,
    /// Used only if no agent is running.
    pub(super) launch: Launching,
}

#[derive(Debug)]
pub(super) struct Launching {
    pub(super) launch: Launch,
    pub(super) mode: ApprovalMode,
    pub(super) interaction: InteractionMode,
}

/// A control with all it needs, to ask it or to start an agent for it.
#[derive(Debug)]
pub(super) struct Asked {
    pub(super) id: ControlId,
    pub(super) run: RunId,
    /// Used only if no agent is running.
    pub(super) launch: Option<Launching>,
    /// `None` only starts the agent.
    pub(super) question: Option<Question>,
    /// What the outcome says was asked.
    pub(super) repeated: Option<Box<Control>>,
}

#[derive(Debug)]
pub(super) struct Question {
    pub(super) control: Box<Control>,
    /// Those it names, for a `SetToolServers`.
    pub(super) tool_servers: Option<Vec<HubToolServer>>,
}

#[derive(Debug)]
pub(super) enum Command {
    Deliver(Box<Delivery>),
    Control(Box<Asked>),
    Stop(StopRequest),
}

impl Command {
    /// The least a session can still take and take this.
    fn needs(&self) -> Takes {
        match self {
            Self::Stop(_) => Takes::Stops,
            Self::Control(asked) if !asked.starts_work() => Takes::Questions,
            Self::Control(_) | Self::Deliver(_) => Takes::Commands,
        }
    }
}

impl Asked {
    fn starts_work(&self) -> bool {
        let sets_a_goal =
            |asked: &Question| matches!(*asked.control, Control::SetGoal { .. } | Control::ResumeGoal { .. });
        self.launch.is_some() || self.question.as_ref().is_some_and(sets_a_goal)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(super) enum NotAdmitted {
    #[error("a newer connection has taken this session over")]
    Superseded,
    #[error("another command of the same kind has no result yet")]
    Busy,
    #[error("the session no longer takes this")]
    Closed,
}

/// The commands a session has admitted whose results it hasn't published: at most one prompt, one control and one
/// Stop, so nothing can take the room a Stop needs.
#[derive(Default)]
struct Admitted {
    connection: u64,
    takes: Takes,
    waiting: VecDeque<Command>,
    prompt: Option<ClientMessageId>,
    control: Option<ControlId>,
    stop: Stop,
    /// Only the last, compared for equality. The hub saves each outcome before it sends another prompt, so only the
    /// last can come again.
    accepted: Option<ClientMessageId>,
}

/// Each takes less than the one before it, and a session never goes back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Takes {
    #[default]
    Commands,
    /// Nothing that gives an agent work, since its worker is to be emptied.
    Questions,
    /// The session is closing or has closed. The hub can't know that before it asks, and waits for the outcome.
    Stops,
    /// There's nobody left to answer.
    Nothing,
}

#[derive(Default, PartialEq, Eq)]
enum Stop {
    #[default]
    None,
    Requested(StopRequest, Instant),
    /// Work has ended or the attempt failed. Repeated Stops still join this one until its result is published.
    Reporting(StopRequest),
}

impl Stop {
    /// Waiting for a prompt or control and interrupting the turn share one limit, even across a reconnect.
    fn cancel_by(&self) -> Option<Instant> {
        let Self::Requested(StopRequest::Work, at) = self else { return None };
        Some(*at + STOP_WAIT)
    }
}

pub(super) struct Lane {
    admitted: Mutex<Admitted>,
    // Only the session task waits. It always checks the queue before waiting again.
    changed: Notify,
}

impl Lane {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self { admitted: Mutex::default(), changed: Notify::new() })
    }

    pub(super) fn connect(self: &Arc<Self>) -> Connection {
        let mut admitted = self.admitted.lock();
        admitted.connection += 1;
        Connection { lane: Arc::clone(self), number: admitted.connection }
    }

    /// Once it returns, all that was admitted before is waiting or taken, and nothing else gets in.
    pub(super) fn takes_only(&self, takes: Takes) {
        let mut admitted = self.admitted.lock();
        admitted.takes = admitted.takes.max(takes);
        drop(admitted);
        self.changed.notify_one();
    }

    /// The next Stop of a session that has closed. `None` once the lane is abandoned.
    pub(super) async fn next_stop(&self) -> Option<StopRequest> {
        loop {
            {
                let mut admitted = self.admitted.lock();
                if admitted.takes == Takes::Nothing {
                    return None;
                }
                if let Some(Command::Stop(request)) = admitted.waiting.pop_front() {
                    return Some(request);
                }
            }
            self.changed.notified().await;
        }
    }

    /// While a prompt waits for an answer, a control can resolve an approval. A Stop waits only until its
    /// interrupt deadline. Safe to drop and call again.
    pub(super) async fn next(&self, unanswered: bool) -> Option<Command> {
        loop {
            let by = {
                let mut admitted = self.admitted.lock();
                let by = admitted.stop.cancel_by();
                let wait = unanswered && by.is_none_or(|by| Instant::now() < by);
                let goes = |command: &Command| !wait || matches!(command, Command::Control(_));
                let next = admitted.waiting.iter().position(goes);
                if let Some(command) = next.and_then(|at| admitted.waiting.remove(at)) {
                    return Some(command);
                }
                if admitted.takes >= Takes::Stops && !unanswered {
                    return None;
                }
                by
            };
            if let Some(by) = by {
                let _ = timeout_at(by, self.changed.notified()).await;
            } else {
                self.changed.notified().await;
            }
        }
    }

    /// A conditional request never interrupts delivery. Pass a run to check whether this can interrupt it.
    /// Without a run, any unconditional Stop counts.
    pub(super) fn ending(&self, run: Option<RunId>) -> bool {
        let admitted = self.admitted.lock();
        admitted.takes >= Takes::Stops
            || match admitted.stop {
                Stop::Requested(StopRequest::Work, _) => true,
                Stop::Requested(StopRequest::End(id), _) => run.is_none_or(|current| current == id),
                Stop::Requested(StopRequest::IfIdle(_), _) | Stop::None | Stop::Reporting(_) => false,
            }
    }

    pub(super) fn cancel_by(&self) -> Option<Instant> {
        self.admitted.lock().stop.cancel_by()
    }

    /// Resolves once [`Lane::ending`] is so.
    pub(super) async fn ending_asked(&self, run: Option<RunId>) {
        while !self.ending(run) {
            self.changed.notified().await;
        }
    }

    /// The attempt ended, though its result is still to be published.
    pub(super) fn finish_stop(&self, request: StopRequest) {
        self.admitted.lock().stop = Stop::Reporting(request);
    }

    /// Publish before releasing the slot. Reconnecting sees either the command or its answer.
    pub(super) fn settle(
        &self,
        event: &WorkerEvent,
        publish: impl FnOnce() -> rrpc::Result<Cursor>,
    ) -> rrpc::Result<()> {
        let mut admitted = self.admitted.lock();
        publish()?;
        match event.answers() {
            Some(SentCommand::Deliver(prompt)) => {
                admitted.prompt.take_if(|id| id == prompt);
                if matches!(event, WorkerEvent::PromptAccepted { .. }) {
                    admitted.accepted = Some(prompt.clone());
                }
            }
            Some(SentCommand::Control(id)) => {
                admitted.control.take_if(|asked| *asked == id);
            }
            Some(SentCommand::Stop) => admitted.stop = Stop::None,
            None => {}
        }
        Ok(())
    }

    /// `publish` puts what it's given on the stream, before the result of any of it.
    pub(super) fn observe(&self, publish: impl FnOnce(WorkerEvent) -> rrpc::Result<Cursor>) -> rrpc::Result<()> {
        let admitted = self.admitted.lock();
        publish(WorkerEvent::Outstanding {
            prompt: admitted.prompt.clone(),
            stop: admitted.stop != Stop::None,
            control: admitted.control.clone(),
        })
        .map(drop)
    }

    fn admit(&self, connection: u64, command: Command) -> Result<(), NotAdmitted> {
        let mut admitted = self.admitted.lock();
        if admitted.takes > command.needs() {
            return Err(NotAdmitted::Closed);
        }
        if admitted.connection != connection {
            return Err(NotAdmitted::Superseded);
        }
        match &command {
            Command::Deliver(delivery) => {
                let id = &delivery.handoff.id;
                if let Some(pending) = &admitted.prompt {
                    return if id == pending { Ok(()) } else { Err(NotAdmitted::Busy) };
                }
                if admitted.accepted.as_ref() == Some(id) {
                    return Ok(());
                }
                if admitted.stop != Stop::None {
                    return Err(NotAdmitted::Busy);
                }
                admitted.prompt = Some(id.clone());
            }
            Command::Control(asked) => {
                if let Some(pending) = &admitted.control {
                    return if asked.id == *pending { Ok(()) } else { Err(NotAdmitted::Busy) };
                }
                if admitted.stop != Stop::None {
                    return Err(NotAdmitted::Busy);
                }
                admitted.control = Some(asked.id.clone());
            }
            Command::Stop(request) => {
                if let Stop::Requested(first, _) | Stop::Reporting(first) = admitted.stop {
                    return if first == *request { Ok(()) } else { Err(NotAdmitted::Busy) };
                }
                if matches!(request, StopRequest::IfIdle(_)) && admitted.prompt.is_some() {
                    return Err(NotAdmitted::Busy);
                }
                admitted.stop = Stop::Requested(*request, Instant::now());
            }
        }
        admitted.waiting.push_back(command);
        drop(admitted);
        self.changed.notify_one();
        Ok(())
    }
}

/// What one connection from the hub admits commands through. A later connection to the session ends it, so nothing an
/// old connection's handler was still holding can get in behind the new one's commands.
#[derive(Clone)]
pub(super) struct Connection {
    lane: Arc<Lane>,
    number: u64,
}

impl Connection {
    /// Higher than that of any it ended.
    pub(super) fn number(&self) -> u64 {
        self.number
    }

    /// `Ok` says only that the session has it, and will finish it even if this connection goes away.
    pub(super) fn deliver(&self, delivery: Delivery) -> Result<(), NotAdmitted> {
        self.lane.admit(self.number, Command::Deliver(Box::new(delivery)))
    }

    /// As [`Connection::deliver`] does.
    pub(super) fn control(&self, asked: Asked) -> Result<(), NotAdmitted> {
        self.lane.admit(self.number, Command::Control(Box::new(asked)))
    }

    /// As [`Connection::deliver`] does, behind anything admitted before it.
    pub(super) fn request_stop(&self, request: StopRequest) -> Result<(), NotAdmitted> {
        self.lane.admit(self.number, Command::Stop(request))
    }

    #[cfg(test)]
    pub(super) fn stop(&self) -> Result<(), NotAdmitted> {
        self.request_stop(StopRequest::Work)
    }
}
