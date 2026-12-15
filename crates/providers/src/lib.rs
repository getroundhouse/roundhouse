//! [`Provider`] is the provider protocol in `protocol::provider` as a Rust trait, with the same rules: every request is
//! safe to repeat, and a provider is never in a worker's stream. "Workers and providers" in `docs/principles/parts.md`
//! has the rules a provider follows.

#![warn(clippy::wildcard_enum_match_arm)]

mod error;
pub mod local;
pub mod serve;

use std::time::Duration;

use async_trait::async_trait;
use protocol::dialing::WorkerTicket;
use protocol::model::InstanceId;
pub use protocol::provider::{
    Capabilities, ClonePersistence, Feature, Instance, InstanceState, OpenPreflight, PublishedWorker, Size,
    WorkerBinary, WorkerBuild, WorkerBuilds, WorkerEnvironment, WorkerFilesystem, WorkerLiveness, WorkerMachines,
};

pub type WorkerCommand = protocol::provider::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerReach {
    /// The workers of every provider but the local one.
    Relayed,
    /// The local provider's, whose workers dial the hub's endpoint on loopback, using no relay.
    Loopback,
    /// They don't dial: the hub runs the command `connect` gives, and the worker stops with it. Only the hub's own
    /// tests' providers.
    Command,
}

pub use error::ProviderError;

/// Instance IDs are chosen by the hub, one per workspace. [`serve`](serve::serve) gives up on a slow request by
/// dropping its future, so a provider ends what it started outside that future, such as a child process, when it's
/// dropped.
#[async_trait]
pub trait Provider: Send + Sync {
    fn name(&self) -> &str;
    fn capabilities(&self) -> Capabilities;
    /// Public, non-secret details for people choosing a connection. Read at hello.
    async fn info(&self) -> Option<protocol::provider::ProviderInfo> {
        None
    }
    async fn environment(&self) -> Result<WorkerEnvironment, ProviderError>;
    /// The longest it takes to start one of its instances, up to running its worker there, or to stop one, with what
    /// runs there.
    fn starts_or_stops_within(&self) -> Duration;
    /// Does nothing if the instance is there. `from` is a base image to copy, or `None` for a plain instance.
    async fn create(
        &self,
        instance_id: &InstanceId,
        from: Option<&InstanceId>,
        size: Option<Size>,
    ) -> Result<(), ProviderError>;
    fn workers_reach(&self) -> WorkerReach {
        WorkerReach::Relayed
    }
    /// Does nothing to an instance that's running, whatever runs there. First puts in place the one of `workers` built
    /// for the instance's target, if it holds a different one: a file is copied in, and a published one the instance
    /// fetches. A worker it starts dials the hub with `ticket`, which the hub gives every provider whose workers dial.
    async fn start(
        &self,
        instance_id: &InstanceId,
        workers: &WorkerBuilds,
        ticket: Option<&WorkerTicket>,
    ) -> Result<(), ProviderError>;
    /// Ends whatever runs on the instance, which can be a worker an earlier hub left, and leaves it awake. The hub has
    /// closed its own worker's stream and given it time to stop first. Safe on an instance that isn't running or
    /// doesn't exist.
    async fn end_worker(&self, instance_id: &InstanceId) -> Result<(), ProviderError>;
    /// Ends the worker as `end_worker` does, but at once, for a worker that isn't responding.
    async fn kill_worker(&self, instance_id: &InstanceId) -> Result<(), ProviderError>;
    /// Safe on an instance that doesn't exist.
    async fn destroy(&self, instance_id: &InstanceId) -> Result<(), ProviderError>;
    async fn list(&self) -> Result<Vec<Instance>, ProviderError>;
    /// Can be asked again. Only the local provider's, for a worker that doesn't dial: one whose [`WorkerReach`] is
    /// `Command`, or one an earlier build left listening.
    async fn connect(&self, _instance_id: &InstanceId) -> Result<WorkerCommand, ProviderError> {
        Err(ProviderError::Unsupported("reach a worker but by its dialing the hub"))
    }
    /// Includes one an earlier hub left. Only the local provider's, since the hub knows a worker that dials it by its
    /// dialing.
    async fn workers_running(&self) -> Result<Vec<InstanceId>, ProviderError> {
        Err(ProviderError::Unsupported("say which workers run but by their dialing the hub"))
    }
    /// [`WorkerLiveness::Gone`] only when the provider is sure no worker runs there, since the hub then ends what's
    /// left and starts afresh. Anything else it can't be sure of is `Unknown`, as the hub takes `Unsupported`.
    async fn worker_state(&self, _instance_id: &InstanceId) -> Result<WorkerLiveness, ProviderError> {
        Err(ProviderError::Unsupported("say whether a worker runs"))
    }
    /// Opens a stream to run preflight in the prospective launch environment.
    async fn open_preflight(&self, _launch: &OpenPreflight) -> Result<protocol::provider::Command, ProviderError> {
        Err(ProviderError::Unsupported("open preflight"))
    }
    /// Turns a stopped instance into a base image. Refused by a provider without [`Feature::BaseImages`].
    /// Returns allocated bytes when known. An unavailable measurement must not fail a build.
    async fn make_base_image(&self, instance_id: &InstanceId) -> Result<Option<u64>, ProviderError>;
}
