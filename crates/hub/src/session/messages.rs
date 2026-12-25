use protocol::attachment::NewAttachment;
use protocol::capability::Report;
use protocol::event::{EventBody, ExitReason};
use protocol::model::RunId;
use protocol::tail::{Retrying, StreamDelta, Tail};
use tokio::sync::oneshot;

use crate::worker_link::WorkerLinkId;

/// What becomes of a `/compact` while the agent can't compact yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unready {
    /// As `SessionSend` asks. Before any turn it's refused.
    Queued,
    /// As `SessionPrompt` has it, whose reply can't say it was queued.
    AsAPrompt,
}

pub(crate) enum Item {
    Diagnostic {
        run: RunId,
        fact: Box<protocol::event::diagnostic::Report>,
        timing: Option<protocol::event::EventTiming>,
    },
    Event {
        run: RunId,
        /// Boxed, since it's far larger than anything else a session is sent.
        body: Box<EventBody>,
        raw: Option<String>,
        /// Images `body` names, which are kept before it's recorded.
        attachments: Vec<NewAttachment>,
        /// For a hub that asked the worker to keep running without it.
        seq: Option<u64>,
        timing: Option<protocol::event::EventTiming>,
    },
    Delta {
        run: RunId,
        delta: StreamDelta,
    },
    /// The agent of `run` is trying a failed request to its model again, which goes in the tail until it writes again.
    Retrying {
        run: RunId,
        retrying: Retrying,
    },
    /// What the agent of `run` is writing, as its worker kept it for this hub, which missed the deltas that wrote it.
    /// Before anything new, so the deltas after it follow on from it.
    Tail {
        run: RunId,
        tail: Tail,
    },
    /// What the agent of `run` reported that isn't an event. In the queue with the agent's events, so it's never taken
    /// for a later run's, or kept after the run has gone.
    Report {
        run: RunId,
        report: Report,
        /// For a hub that asked the worker to keep running without it.
        seq: Option<u64>,
        timing: Option<protocol::event::EventTiming>,
    },
    /// The agent on `link` has gone, unless a newer one has replaced it. Everything it sent has been queued ahead of
    /// this.
    AgentLost {
        link: WorkerLinkId,
        reason: ExitReason,
    },
    /// The agent has had long enough to pick up again in this `wait`. In the queue with the agent's events, which may
    /// have ended the wait.
    PickupDue {
        wait: u64,
    },
    /// Resolves once everything queued ahead of it has been recorded.
    Flush(oneshot::Sender<()>),
    /// The session is gone. What's queued ahead of this is dealt with, and then the task stops.
    End,
}
