use serde::{Deserialize, Serialize};

use super::{ProviderRequest, ProviderResponse, Reply, Request};
use crate::dialing::WorkerTicket;
use crate::model::{InstanceId, WorkerTarget};

/// Does nothing if it's there. Its only name is its workspace's ID, since a workspace's name can change while it's
/// being made.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Create {
    pub instance_id: InstanceId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<InstanceId>,
    /// Ignored by a provider without [`Feature::Sizes`](super::Feature::Sizes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
}

impl Request for Create {
    type Reply = ();

    fn into_request(self) -> ProviderRequest {
        ProviderRequest::Create(self)
    }
}

/// Does nothing to one that's running, whatever runs there. First puts in place the one of `workers` built for the
/// instance's target, so a worker always runs its hub's build. A worker it starts dials the hub with `ticket`, so the
/// adapter is never in its stream, and one already running uses the ticket it was given.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Start {
    pub instance_id: InstanceId,
    pub workers: Vec<WorkerBinary>,
    pub ticket: WorkerTicket,
}

impl Request for Start {
    type Reply = ();

    fn into_request(self) -> ProviderRequest {
        ProviderRequest::Start(self)
    }
}

/// Ends whatever runs on it, and leaves it awake. Does nothing to one that's stopped or gone.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EndWorker {
    pub instance_id: InstanceId,
}

impl Request for EndWorker {
    type Reply = ();

    fn into_request(self) -> ProviderRequest {
        ProviderRequest::EndWorker(self)
    }
}

/// Ends whatever runs on it as [`EndWorker`] does, without giving a worker that isn't responding time to finish.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct KillWorker {
    pub instance_id: InstanceId,
}

impl Request for KillWorker {
    type Reply = ();

    fn into_request(self) -> ProviderRequest {
        ProviderRequest::KillWorker(self)
    }
}

/// Removes it, or does nothing if it's gone. A base image can be destroyed while instances made from it run.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Destroy {
    pub instance_id: InstanceId,
}

impl Request for Destroy {
    type Reply = ();

    fn into_request(self) -> ProviderRequest {
        ProviderRequest::Destroy(self)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct List;

impl Request for List {
    type Reply = Instances;

    fn into_request(self) -> ProviderRequest {
        ProviderRequest::List
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Instances {
    pub instances: Vec<Instance>,
}

impl Reply for Instances {
    fn read(response: ProviderResponse) -> Result<Self, ProviderResponse> {
        let ProviderResponse::Instances(instances) = response else { return Err(response) };
        Ok(instances)
    }
}

/// Asked by a hub that has just started, of a worker an earlier hub left that hasn't dialed it. Optional: an adapter
/// that can't say answers `Unsupported`, which the hub takes as [`WorkerLiveness::Unknown`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkerState {
    pub instance_id: InstanceId,
}

impl Request for WorkerState {
    type Reply = WorkerStateReply;

    fn into_request(self) -> ProviderRequest {
        ProviderRequest::WorkerState(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkerStateReply {
    pub state: WorkerLiveness,
}

impl Reply for WorkerStateReply {
    fn read(response: ProviderResponse) -> Result<Self, ProviderResponse> {
        let ProviderResponse::WorkerState(state) = response else { return Err(response) };
        Ok(state)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkerLiveness {
    /// Whether or not it has reached the hub.
    Running,
    /// No worker runs there, as the provider says only when it's sure. Anything less is `Unknown`.
    Gone,
    /// The provider can't tell, and a reply of a kind this build doesn't know reads as this.
    #[serde(other)]
    Unknown,
}

/// Turns a stopped instance into a base image, which other instances are made from and which can't start again, or
/// does nothing if it's one already. Refused with `Unsupported` by a provider without
/// [`Feature::BaseImages`](super::Feature::BaseImages).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MakeBaseImage {
    pub instance_id: InstanceId,
}

impl Request for MakeBaseImage {
    type Reply = ();

    fn into_request(self) -> ProviderRequest {
        ProviderRequest::MakeBaseImage(self)
    }
}

/// What an instance is given. A provider takes the nearest it offers.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cpus: u32,
    pub memory_mib: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WorkerBinary {
    pub target: WorkerTarget,
    pub path: String,
    /// Of the file, in hex, so the adapter can tell whether an instance already holds it.
    pub sha256: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    pub instance_id: InstanceId,
    pub state: InstanceState,
    #[serde(default)]
    pub base_image: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InstanceState {
    Stopped,
    Starting,
    Running,
    Stopping,
    #[serde(other)]
    Unknown,
}

/// A program apart from its arguments, so a command can't be empty.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: Vec<(String, String)>,
}

impl Reply for Command {
    fn read(response: ProviderResponse) -> Result<Self, ProviderResponse> {
        let ProviderResponse::Command(command) = response else { return Err(response) };
        Ok(command)
    }
}
