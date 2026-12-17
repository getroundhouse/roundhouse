use serde::{Deserialize, Serialize};

use super::{ProviderResponse, Reply, WorkerBuilds};
use crate::dialing::WorkerTicket;
use crate::model::{InstanceId, ids};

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

/// Does nothing to one that's running, whatever runs there. First puts in place the one of `workers` built for the
/// instance's target, so a worker always runs its hub's build: a file is copied in, and a published one the instance
/// fetches. A worker it starts dials the hub with `ticket`, so the provider is never in its stream, and one already
/// running uses the ticket it was given.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Start {
    pub instance_id: InstanceId,
    #[serde(flatten)]
    pub workers: WorkerBuilds,
    pub ticket: WorkerTicket,
}

/// Ends whatever runs on it, and leaves it awake. Does nothing to one that's stopped or gone.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EndWorker {
    pub instance_id: InstanceId,
}

/// Ends whatever runs on it as [`EndWorker`] does, without giving a worker that isn't responding time to finish.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct KillWorker {
    pub instance_id: InstanceId,
}

/// Removes it, or does nothing if it's gone. A base image can be destroyed while instances made from it run.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Destroy {
    pub instance_id: InstanceId,
}

#[derive(Clone, Copy, Debug)]
pub struct List;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Instances {
    pub instances: Vec<Instance>,
}

/// Asked by a hub that has just started, of a worker an earlier hub left that hasn't dialed it. Optional: a provider
/// that can't say answers `Unsupported`, which the hub takes as [`WorkerLiveness::Unknown`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkerState {
    pub instance_id: InstanceId,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkerStateReply {
    pub state: WorkerLiveness,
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
    /// An older hub expects only Ok, even if this provider can measure the saved image.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub report_storage: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BaseImageMade {
    pub allocated_bytes: Option<u64>,
}

impl Reply for BaseImageMade {
    fn tagged(self) -> ProviderResponse {
        if self.allocated_bytes.is_some() { ProviderResponse::ImageStorage(self) } else { ProviderResponse::Ok }
    }

    fn read(response: ProviderResponse) -> Result<Self, ProviderResponse> {
        if let ProviderResponse::ImageStorage(made) = response {
            return Ok(made);
        }
        <()>::read(response)?;
        Ok(Self { allocated_bytes: None })
    }
}

/// What an instance is given. A provider takes the nearest it offers.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    #[n(1)]
    pub cpus: u32,
    #[n(2)]
    pub memory_mib: u32,
}

ids!(
    /// Issued for one lifetime of an instance. Compare only for the same name, hub and provider connection.
    /// A different backend, a database reset or a restore can reuse an ID.
    #[rrpc::message(transparent)]
    AllocationId,
);

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    #[n(1)]
    pub instance_id: InstanceId,
    #[n(2)]
    pub state: InstanceState,
    #[serde(default)]
    #[n(3)]
    pub base_image: bool,
    /// Provider 2 only. Without an epoch, two observations of this name may be different machines.
    #[serde(skip)]
    #[n(4)]
    pub epoch: Option<AllocationId>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InstanceState {
    #[n(1)]
    Stopped,
    #[n(2)]
    Starting,
    #[n(3)]
    Running,
    #[n(4)]
    Stopping,
    #[serde(other)]
    #[n(5)]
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
