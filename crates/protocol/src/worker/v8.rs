//! A worker dials the hub. Both directions share the connection admitted by the worker ticket.

use std::time::Duration;

pub struct WorkerV8;

impl rrpc::Profile for WorkerV8 {
    const WIRE: rrpc::Wire = rrpc::Wire::new("roundhouse/worker/8", 8 << 20).zstd();
}

impl WorkerV8 {
    pub const ALPN: &'static [u8] = rrpc::protocol_id::<Self>().as_bytes();
}

// One short exchange on an admitted link. Waiting for a process to exit is separate.
pub const RPC_TIMEOUT: Duration = Duration::from_secs(3);
// Two seconds after registration for the initial pages of a worker subscription.
pub const INITIAL_READ: Duration = Duration::from_secs(5);

#[rrpc::protocol(
    profile = WorkerV8,
    caller = rrpc::Side::Responder,
    subscription_open_timeout = RPC_TIMEOUT,
    subscription_read_timeout = INITIAL_READ,
)]
pub trait HubToWorker:
    crate::worker::connection::Worker
    + crate::worker::tool_proxy::ToolProxy
    + rrpc_jobs::Jobs
    + crate::worker::preflight::Preflight
    + crate::worker::worktree_reads::WorktreeReads
    + crate::worker::worktree_watches::WorktreeWatches
    + crate::worker::worktree_writes::WorktreeWrites
    + crate::worker::executions::Executions
    + crate::worker::preparation::Preparation
    + crate::worker::link_settings::LinkSettings
    + crate::worker::setup::WorkspaceSetup
    + crate::worker::workspaces::Workspaces
    + crate::worker::archiving::Archiving
    + crate::worker::base_images::BaseImages
    + crate::worker::repo_url::Repositories
    + crate::worker::one_off::OneOffs
    + crate::worker::terminals::Terminals
{
}

#[rrpc::protocol(
    profile = WorkerV8,
    caller = rrpc::Side::Initiator,
    subscription_open_timeout = RPC_TIMEOUT,
    subscription_read_timeout = INITIAL_READ,
)]
pub trait WorkerToHub:
    crate::worker::computer::Computer
    + crate::worker::agent_calls::AgentCalls
    + crate::worker::held_files::HeldFiles
    + crate::worker::metrics::Metrics
    + crate::worker::aws::WorkloadIdentity
{
}

#[cfg(test)]
mod tests {
    use rrpc::{Kind, Processing, Profile, Side};

    use super::*;
    use crate::dialing::{HubProtocol, WorkerProtocol};

    #[test]
    fn one_worker_profile_has_two_callers() {
        let worker = HubToWorker::spec();
        let hub = WorkerToHub::spec();
        assert_eq!(WorkerV8::ALPN, b"roundhouse/worker/8/rrpc/2");
        assert_eq!(worker.profile, Some(WorkerV8::WIRE));
        assert_eq!(hub.profile, worker.profile);
        assert_eq!(worker.caller, Some(Side::Responder));
        assert_eq!(hub.caller, Some(Side::Initiator));
        assert_eq!(worker.open_timeout, RPC_TIMEOUT);
        assert_eq!(worker.read_timeout, INITIAL_READ);
        assert_eq!(worker.method("Worker.build").unwrap().kind, Kind::Query);
        assert_eq!(worker.method("Worker.bind_github").unwrap().kind, Kind::Command);
        assert_eq!(worker.method("Worker.shutdown").unwrap().kind, Kind::Command);
        let listen = worker.method("ToolProxy.listen").unwrap();
        assert_eq!(listen.kind, Kind::Command);
        assert_eq!(listen.timeout, Some(RPC_TIMEOUT));
        let start = worker.method("Preflight.start_models").unwrap();
        assert_eq!(start.kind, Kind::Command);
        assert_eq!(start.timeout, Some(RPC_TIMEOUT));
        assert_eq!(worker.method("Jobs.status").unwrap().kind, Kind::State);
        assert_eq!(worker.method("Jobs.output").unwrap().kind, Kind::Events(Processing::BestEffort));
        assert_eq!(worker.method("Jobs.cancel").unwrap().kind, Kind::Command);
        assert_eq!(worker.method("Executions.events").unwrap().kind, Kind::Events(Processing::AtLeastOnce));
        for name in ["Executions.deliver", "Executions.stop", "Executions.control"] {
            let command = worker.method(name).unwrap();
            assert_eq!(command.kind, Kind::Command);
            assert_eq!(command.timeout, Some(RPC_TIMEOUT));
        }
        let there = worker.method("WorktreeReads.there").unwrap();
        assert_eq!(there.kind, Kind::Query);
        assert_eq!(there.timeout, Some(crate::worker::worktree_reads::READ_WITHIN));
        assert_eq!(hub.method("Computer.allowed").unwrap().kind, Kind::Query);
        let sign = hub.method("WorkloadIdentity.sign_for_aws").unwrap();
        assert_eq!(sign.kind, Kind::Query);
        assert_eq!(sign.timeout, Some(crate::worker::aws::SIGN_WITHIN));
        assert_eq!(crate::worker::WORKER_PROTOCOL_VERSION, 8);
        assert!(crate::worker::HUB_SPEAKS.speaks(8));
        assert!(!crate::worker::HUB_SPEAKS.speaks(7));
        assert_eq!(HubProtocol::selected(WorkerV8::ALPN), Some(HubProtocol::Worker(WorkerProtocol::V8)));
    }
}
