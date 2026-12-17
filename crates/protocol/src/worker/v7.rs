//! A worker dials the hub. Both directions share the connection admitted by the worker ticket.

use std::time::Duration;

pub struct WorkerV7;

impl rrpc::Profile for WorkerV7 {
    const WIRE: rrpc::Wire = rrpc::Wire::new("roundhouse/worker/7", 8 << 20).zstd();
}

impl WorkerV7 {
    pub const ALPN: &'static [u8] = <Self as rrpc::Profile>::WIRE.id().as_bytes();
}

// One short exchange on an admitted link. Waiting for a process to exit is separate.
pub const RPC_TIMEOUT: Duration = Duration::from_secs(3);

#[rrpc::protocol(profile = WorkerV7, caller = rrpc::Side::Responder)]
pub trait HubToWorker: crate::worker::connection::Worker + crate::worker::tool_proxy::ToolProxy {}

#[rrpc::protocol(profile = WorkerV7, caller = rrpc::Side::Initiator)]
pub trait WorkerToHub: crate::worker::computer::Computer {}

#[cfg(test)]
mod tests {
    use rrpc::{Kind, Profile, Retry, Side};

    use super::*;

    #[test]
    fn one_worker_profile_has_two_callers_and_only_reads_and_listening_can_be_repeated() {
        let worker = HubToWorker::spec();
        let hub = WorkerToHub::spec();
        assert_eq!(WorkerV7::ALPN, b"roundhouse/worker/7");
        assert_eq!(worker.profile, Some(WorkerV7::WIRE));
        assert_eq!(hub.profile, worker.profile);
        assert_eq!(worker.caller, Some(Side::Responder));
        assert_eq!(hub.caller, Some(Side::Initiator));
        assert_eq!(worker.method("Worker.build").unwrap().kind, Kind::Query(Retry::Safe));
        assert_eq!(worker.method("Worker.bind_github").unwrap().kind, Kind::Command(Retry::Never));
        assert_eq!(worker.method("Worker.shutdown").unwrap().kind, Kind::Command(Retry::Never));
        let listen = worker.method("ToolProxy.listen").unwrap();
        assert_eq!(listen.kind, Kind::Command(Retry::Safe));
        assert_eq!(listen.timeout, Some(RPC_TIMEOUT));
        assert_eq!(hub.method("Computer.allowed").unwrap().kind, Kind::Query(Retry::Safe));
        assert_eq!(crate::worker::WORKER_PROTOCOL_VERSION, 6);
        assert!(crate::worker::HUB_SPEAKS.speaks(5));
        assert!(!crate::worker::HUB_SPEAKS.speaks(7));
        assert_eq!(crate::dialing::HubProtocol::selected(WorkerV7::ALPN), None);
    }
}
