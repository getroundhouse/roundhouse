use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{FilePart, LiveOutput, LiveUpdate, WorkerEvent};
use crate::attachment::Attachment;
use crate::capability::Control;
use crate::capability::approvals::ApprovalMode;
use crate::capability::conversation::Start;
use crate::model::{AttachmentId, ClientMessageId, InteractionMode, RunId, Seq, SessionId, ids};
use crate::prompt::{ModelSelection, Prompt};

ids!(
    /// A UUID the hub makes for each control it asks for, so an outcome from before a restart can't answer a later
    /// one.
    #[rrpc::message(transparent)]
    ControlId,
);

/// Every command for one chat shares this order.
pub struct SessionCommands;

impl rrpc::Domain for SessionCommands {
    type Key = SessionId;

    const NAME: &'static str = "session-commands";
}

/// Long enough for [`FilePart::MAX`] on a slow link.
const READ_PART: Duration = Duration::from_secs(30);

#[rrpc::service]
pub trait Sessions {
    /// Every change to what the session runs, and the outcome of every prompt, control and Stop. Each stream starts
    /// with [`WorkerEvent::ExecutionChanged`], even when no agent is running.
    #[subscription(processing = at_least_once)]
    fn events(session: SessionId) -> Events<WorkerEvent, u64>;

    /// What the agent is writing now. Its position is the last of [`Sessions::events`] published before the agent
    /// wrote it, so the hub can tell what a finished message has already replaced. Losing any of it loses nothing the
    /// hub keeps.
    #[subscription]
    fn output(session: SessionId) -> Live<LiveOutput, LiveUpdate>;

    /// Part of a file that an event names, starting `from` bytes into it. The worker keeps the file until the hub has
    /// recorded the event.
    #[rpc(timeout = READ_PART)]
    fn file(session: SessionId, file: AttachmentId, from: u64) -> Query<FilePart>;

    /// A reply says only that the session's owner on the worker has the command. What came of it is an event. Reply
    /// without waiting for the handoff, since a call that times out blocks every later one for the chat, Stop
    /// included, until the connection is replaced.
    #[rpc(timeout = crate::worker::v7::RPC_TIMEOUT, ordering = SessionCommands(session))]
    fn deliver(session: SessionId, delivery: PromptDelivery) -> Command<()>;

    /// Stops work or ends a particular run. Replies as [`Sessions::deliver`] does.
    #[rpc(timeout = crate::worker::v7::RPC_TIMEOUT, ordering = SessionCommands(session))]
    fn stop(session: SessionId, request: StopRequest) -> Command<()>;

    /// Asks one thing of a run, launches the agent, or both. The hub sends one at a time, and it can overtake a prompt
    /// the agent has yet to answer, since the prompt may be waiting for an approval. Replies as [`Sessions::deliver`]
    /// does.
    #[rpc(timeout = crate::worker::v7::RPC_TIMEOUT, ordering = SessionCommands(session))]
    fn control(session: SessionId, request: ControlRequest) -> Command<()>;
}

/// All three share the Stop slot. Only `Work` asks to stop the chat.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopRequest {
    /// May keep a quiet agent for the next turn.
    #[n(1)]
    Work,
    /// Leave the run alone if it has work by the time the request arrives.
    #[n(2)]
    IfIdle(#[n(1)] RunId),
    /// Even if it has work. Neither request for a run applies to its successor.
    #[n(3)]
    End(#[n(1)] RunId),
}

/// One attempt to give the agent a prompt. Another attempt keeps the ID. The worker can treat two as one if the second
/// arrives while the first is under way.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptDelivery {
    #[n(1)]
    pub id: ClientMessageId,
    /// Always with its selection.
    #[n(2)]
    pub prompt: Prompt<Attachment>,
    #[n(3)]
    pub intent: Intent,
    /// For if this has to launch the agent. A prompt meant to steer has it too, since the agent can be gone by the
    /// time the prompt gets there.
    #[n(4)]
    pub opening: Opening,
    /// The prompt's text asked for this, so the agent compacts its context instead of reading the text.
    #[n(5)]
    pub compaction: Option<Compaction>,
    /// Goes before the prompt, for the agent alone. The worker leaves it out for an agent that doesn't claim
    /// `prompts.hidden_context`.
    #[n(6)]
    pub context: Option<String>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compaction {
    /// Its `CompactionAsked` in the chat's log, which the agent's own account of it names.
    #[n(1)]
    pub asked: Seq,
    #[n(2)]
    pub keeping: Option<String>,
}

/// What a launch needs besides the model settings.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opening {
    /// What to call the run.
    #[n(1)]
    pub run: RunId,
    #[n(2)]
    pub mode: ApprovalMode,
    #[n(3)]
    pub interaction: InteractionMode,
    /// How it opens the chat's conversation, which only the hub keeps.
    #[n(4)]
    pub start: Start,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchRequest {
    #[n(1)]
    pub selection: ModelSelection,
    #[n(2)]
    pub opening: Opening,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct ControlRequest {
    #[n(1)]
    pub id: ControlId,
    /// The run it's for. Another run never gets it, unless `launch` starts one.
    #[n(2)]
    pub run: RunId,
    /// Starts the agent first if none is running.
    #[n(3)]
    pub launch: Option<LaunchRequest>,
    /// `None` only starts the agent.
    #[n(4)]
    #[cbor(with = "crate::client::reader::agent")]
    pub control: Option<Box<Control>>,
    /// What [`WorkerEvent::ControlCompleted`] repeats in place of `control`, whose answer has a secret the hub mustn't
    /// record.
    #[n(5)]
    #[cbor(with = "crate::client::reader::agent")]
    pub without_secrets: Option<Box<Control>>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    /// Steers the active turn if it can, and otherwise starts one.
    #[n(1)]
    Immediate,
    /// Never steers.
    #[n(2)]
    SeparateTurn,
}

/// The worker has to fit the ID in its final reports even when ordinary output fills the stream.
pub const MAX_PROMPT_ID_BYTES: usize = 4096;
