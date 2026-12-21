use protocol::attachment::NewAttachment;
use protocol::capability::Report;
use protocol::capability::approvals::Decision;
use protocol::capability::setup::ServerName;
use protocol::client::ApiError;
use protocol::client::agent::PromptSent;
use protocol::event::{EventBody, ExitReason};
use protocol::model::{ApprovalId, AttachmentId, ClientDevice, ClientMessageId, RunId, Session};
use protocol::prompt::Prompt;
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

pub(crate) enum Command {
    Prompt {
        operation: Option<crate::store::operations::Operation>,
        client_msg_id: Option<ClientMessageId>,
        prompt: Prompt<AttachmentId>,
        /// The device the person sent it from, if their client said one in its hello.
        device: Option<ClientDevice>,
        /// What becomes of a `/compact` the hub reads as a compaction while the agent can't compact yet.
        unready: Unready,
        reply: oneshot::Sender<Result<PromptSent, ApiError>>,
    },
    Decide {
        approval_id: ApprovalId,
        decision: Decision,
        reply: oneshot::Sender<Result<(), ApiError>>,
    },
    Cancel {
        by: protocol::model::StoppedBy,
        reply: oneshot::Sender<Result<(), ApiError>>,
    },
    Compact {
        operation: Option<crate::store::operations::Operation>,
        client_msg_id: Option<ClientMessageId>,
        keeping: Option<String>,
        reply: oneshot::Sender<Result<(), ApiError>>,
    },
    Goal {
        stopped: tokio::sync::watch::Receiver<()>,
        change: protocol::client::agent::GoalChange,
        reply: oneshot::Sender<Result<(), ApiError>>,
    },
    /// Asks the run to connect again to one of its tool servers, by the name the run has it under.
    ReloadToolServer {
        server: ServerName,
        reply: oneshot::Sender<Result<(), ApiError>>,
    },
    StopForArchive {
        reply: oneshot::Sender<Result<(), ApiError>>,
    },
    /// Sends the first queued prompt, if the agent is ready for it by the time this runs.
    SendQueued,
    /// Sends each prompt the hub queued now, unless the agent can't take them yet.
    SendTheHubs,
    /// Give an agent's message its chance to go before reporting whether it's still queued.
    DeliverMessage {
        between_turns: bool,
        reply: oneshot::Sender<()>,
    },
    /// Sends the queued prompt with this ID now, whether or not the agent is ready for it.
    SendQueuedNow {
        agent: Option<crate::store::operations::Operation>,
        client_msg_id: ClientMessageId,
        reply: oneshot::Sender<Result<Session, ApiError>>,
    },
    /// Starts the agent, if it's waiting on nothing but a wait, so it hears how the wait ended.
    WakeAgent,
    /// If that changed since it was last told, after whatever was asked before, so a prompt said out loud reaches a run
    /// that knows the mode is on.
    TellTheMode,
    /// Asks the run to connect again to each tool server that's due, after whatever was asked before, so after a
    /// launch.
    ReconnectToolServers,
    /// Sends the prompts kept for the turn's end, which has come.
    SendAfterTheTurn,
    /// Resolves once everything queued ahead of it has run, for tests.
    #[cfg(test)]
    Flush(oneshot::Sender<()>),
    /// The session is gone. What's queued ahead of this is carried out, and then the task stops.
    End,
}
