//! A hub talks to a provider on its stdin and stdout. Provider 1 uses JSON. [Provider 2](v2) declares each
//! operation and its retry policy with its service.

mod hello;
mod instances;
pub mod inventory;
pub mod machines;
mod preflight;
pub mod v2;
pub use hello::{
    Capabilities, ClonePersistence, Feature, Hello, HelloReply, ProviderDetail, ProviderInfo, WorkerEnvironment,
    WorkerFilesystem, WorkerMachines,
};
pub use instances::{
    AllocationId, BaseImageMade, Command, Create, Destroy, EndWorker, Instance, InstanceState, Instances, KillWorker,
    List, MakeBaseImage, Size, Start, WorkerLiveness, WorkerState, WorkerStateReply,
};
pub use preflight::OpenPreflight;

mod worker_builds;
pub use worker_builds::{PublishedWorker, WorkerBinary, WorkerBuild, WorkerBuilds};

mod messages;
pub use messages::{
    ANSWERED_AS_THE_HUB_STARTS_WITHIN, ANSWERED_WITHIN, HELLO_ANSWERED_WITHIN, Incoming, PROVIDER_PROTOCOL_VERSION,
    ProviderCall, ProviderEvent, ProviderFrame, ProviderOutcome, ProviderRequest, ProviderResponse, Reply, Request,
    Respond,
};
