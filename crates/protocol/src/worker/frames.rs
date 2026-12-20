use serde::{Deserialize, Serialize};

use super::{AskId, WorkerAsk, WorkerOutcome};
use crate::attachment::NewAttachment;
use crate::capability::Report;
use crate::event::EventBody;
use crate::model::{Branches, ChangeSummary, RunId, SessionId, TerminalId};
use crate::tail::{Retrying, StreamDelta, Tail};
use crate::terminal::{TerminalPicture, TerminalUpdate};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "frame", rename_all = "snake_case")]
pub enum WorkerFrame {
    Reply {
        id: u64,
        #[serde(flatten)]
        outcome: WorkerOutcome,
    },
    AgentEvent {
        session_id: SessionId,
        run: RunId,
        body: EventBody,
        /// Without the bytes of any of `attachments`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        raw: Option<String>,
        /// For the hub to keep before it records the event.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<NewAttachment>,
        /// Its number among what the worker keeps until a hub has recorded it, for a hub that said
        /// [`keep_running_without_hub`](super::Hello::keep_running_without_hub). `None` otherwise.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timing: Option<crate::event::EventTiming>,
    },
    AgentDelta {
        session_id: SessionId,
        run: RunId,
        delta: StreamDelta,
    },
    /// It isn't an event, since only the newest matters, so the hub keeps it in the session's tail.
    AgentRetrying {
        session_id: SessionId,
        run: RunId,
        retrying: Retrying,
    },
    /// Sent to a hub as it says hello, after what the worker kept for it and before anything new, so this hub's tail of
    /// `run` is this from here on. Only for a run with something in it. *Unconfirmed.*
    AgentTail {
        session_id: SessionId,
        run: RunId,
        tail: Tail,
    },
    /// The hub drops it unless the run claims what it needs, as [`Report`] says.
    AgentReport {
        session_id: SessionId,
        run: RunId,
        report: Report,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timing: Option<crate::event::EventTiming>,
    },
    /// Answered with an [`AskAnswer`](super::AskAnswer) naming `id`, which counts apart from the hub's calls.
    Ask {
        id: AskId,
        /// A durable ask keeps this ID across connections. Other asks have no operation ID.
        /// Goes at worker protocol 8 with the JSON frame. Workers on 6 can omit the ID.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        operation_id: Option<crate::model::RpcId>,
        session_id: SessionId,
        ask: WorkerAsk,
    },
    /// Whole, so a frame replaces every one before it.
    Branches {
        branches: Branches,
    },
    /// Whole, so a frame replaces every one before it for that worktree.
    ChildBranches {
        path: String,
        branches: Branches,
    },
    /// Whole, so a frame replaces every one before it for that worktree. Sent only to a hub that asked.
    Changes {
        path: String,
        /// None clears a stale summary. Only sent when the watch asked for failures.
        summary: Option<ChangeSummary>,
    },
    /// It isn't kept for a hub that isn't there, since a hub that connects lists the terminals that run.
    Terminal {
        terminal: TerminalId,
        update: TerminalUpdate,
    },
    /// Never kept, since a hub that connects watches again, and is sent a whole picture.
    TerminalPicture {
        terminal: TerminalId,
        picture: TerminalPicture,
    },
}
