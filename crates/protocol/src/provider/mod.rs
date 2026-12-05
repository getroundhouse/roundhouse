//! What a hub says to a provider's adapter, over the adapter's stdin and stdout. Requests are safe to repeat, so the
//! hub can ask again if the adapter restarts before answering. They can overlap, and each reply names the one it
//! answers.

mod hello;
mod instances;
mod preflight;
pub use preflight::OpenPreflight;

pub use hello::{
    Capabilities, ClonePersistence, Feature, Hello, HelloReply, WorkerEnvironment, WorkerFilesystem, WorkerMachines,
};
pub use instances::{
    Command, Create, Destroy, EndWorker, Instance, InstanceState, Instances, KillWorker, List, MakeBaseImage, Size,
    Start, WorkerLiveness, WorkerState, WorkerStateReply,
};

mod worker_builds;
pub use worker_builds::{PublishedWorker, WorkerBinary, WorkerBuild, WorkerBuilds};

mod messages;
pub use messages::{
    ANSWERED_AS_THE_HUB_STARTS_WITHIN, ANSWERED_WITHIN, HELLO_ANSWERED_WITHIN, PROVIDER_PROTOCOL_VERSION, ProviderCall,
    ProviderEvent, ProviderFrame, ProviderOutcome, ProviderRequest, ProviderResponse, Reply, Request,
};
