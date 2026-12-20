use serde::{Deserialize, Serialize};

use crate::model::{RunId, SessionId};
use crate::provider::machines::GithubCredentials;

/// A hub from before ranges leaves out the oldest version, since it speaks only the newest.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "each offer in the worker greeting is independent")]
pub struct Hello {
    pub protocol_version: u32,
    /// Offer in a hello, acceptance in the reply. Without both, everything stays on the first stream.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub streams: bool,
    /// The hub accepts worker-initiated OTLP streams after admission.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub metrics_v1: bool,
    /// Goes at worker protocol 8. Version 6 peers negotiate durable retries in the JSON Hello.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub durable_retries_v1: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oldest_protocol_version: Option<u32>,
    /// The hub asks with [`Stop`] when it means the worker to stop, so a worker that loses it without being asked
    /// keeps its agents running for the next hub, and numbers what it sends. A worker not told this stops when it
    /// loses it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_running_without_hub: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HelloReply {
    /// The one chosen: the newest both sides speak.
    pub protocol_version: u32,
    /// Offer in a hello, acceptance in the reply. Without both, everything stays on the first stream.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub streams: bool,
    /// Goes at worker protocol 8. Version 6 peers negotiate durable retries in the JSON Hello.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub durable_retries_v1: bool,
    /// The worker's build, so a hub can move a worker from another build onto its own once nothing is at work in its
    /// workspace. `None` from an older worker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    /// That each [`RunningAgent`] says what the worker holds of its agent's line. A hub can't tell what an older
    /// worker holds, so it sends it nothing it would have to send again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reports_what_it_holds: bool,
    /// Which agents on this worker can start with recent chat history. Earlier workers can't read that launch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub takes_history: Vec<crate::model::AgentKind>,
}

/// Stops the worker's agents and setup script once the hub closes the connection, and then the worker, as losing a
/// hub that didn't say [`Hello::keep_running_without_hub`] does. Answered at once.
#[derive(Clone, Copy, Debug)]
pub struct Stop;

/// Asks the worker for the agents it's running, so a hub that connects again carries on with their sessions rather
/// than taking them for stopped.
#[derive(Clone, Copy, Debug)]
pub struct RunningAgents;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RunningAgentsReply {
    pub agents: Vec<RunningAgent>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RunningAgent {
    pub session_id: SessionId,
    pub run: RunId,
    /// The run's capabilities, so a hub that carries on with the run holds it to them.
    pub capabilities: Box<crate::capability::Capabilities>,
    /// The prompts and requests to compact the worker gave the agent that it hasn't taken, oldest first, so a hub that
    /// connects again sends the rest and no more. `None` from a worker that doesn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread: Option<Vec<crate::model::Seq>>,
    /// The approvals the agent is waiting on, which a hub that has recorded an answer to one gives it again. `None`
    /// from a worker that doesn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approvals: Option<Vec<crate::model::ApprovalId>>,
}

impl RunningAgent {
    pub fn claims(&self) -> crate::model::RunCapabilities {
        crate::model::RunCapabilities::new(self.run, (*self.capabilities).clone())
    }
}

/// What the hub has recorded, through the frame numbered `through`, so the worker can stop keeping it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Received {
    pub through: u64,
}

/// The worker will stop when the hub closes this link. Only its provider can confirm exit.
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum StopOutcome {
    #[n(1)]
    Stopping,
}

#[rrpc::service]
pub trait Worker {
    #[rpc(timeout = crate::worker::v7::RPC_TIMEOUT)]
    fn build() -> Query<String>;

    /// Bind once per worker process. A new connection must confirm the same source.
    #[rpc(timeout = crate::worker::v7::RPC_TIMEOUT)]
    fn bind_github(source: GithubCredentials) -> Command<()>;

    #[rpc(timeout = crate::worker::v7::RPC_TIMEOUT)]
    fn shutdown() -> Command<StopOutcome>;
}
