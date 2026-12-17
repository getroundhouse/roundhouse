//! Recovery across application protocol breaks. Keep the methods and their encodings frozen.
//! A breaking change gets a separate ALPN and service alongside this one.

use std::time::Duration;

use crate::client::HubStatus;

/// Recovery has one direction. Its identifier and plain framing survive application version changes.
pub struct RecoveryV1;

impl rrpc::Profile for RecoveryV1 {
    // Bound a partial request or reply. Even a complete status fits in a small frame.
    const WIRE: rrpc::Wire = rrpc::Wire::new("roundhouse/admin/1", 16 * 1024);
}

// Allow a round trip on a slow relay. Waiting for the process to exit is separate.
const TIMEOUT: Duration = Duration::from_secs(10);

#[rrpc::service]
pub trait Admin {
    #[rpc(timeout = TIMEOUT, retry = safe)]
    fn inspect() -> Query<HubStatus>;

    #[rpc(timeout = TIMEOUT, retry = never)]
    fn restart() -> Command<()>;

    #[rpc(timeout = TIMEOUT, retry = never)]
    fn shutdown() -> Command<()>;
}

#[rrpc::protocol(profile = RecoveryV1, caller = rrpc::Side::Initiator)]
pub trait AdminV1: Admin {}

#[cfg(test)]
mod tests {
    use rrpc::{Kind, Reply, Retry};

    use super::*;
    use crate::client::HubStart;

    #[test]
    fn the_recovery_methods_and_retry_rules_stay_fixed() {
        let spec = AdminV1::spec();
        assert_eq!(spec.profile, Some(rrpc::Wire::new("roundhouse/admin/1", 16 * 1024)));
        assert_eq!(spec.caller, Some(rrpc::Side::Initiator));
        assert_eq!(spec.direction, "AdminV1");
        assert_eq!(
            spec.methods.iter().map(|method| (method.name, method.kind)).collect::<Vec<_>>(),
            [
                ("Admin.inspect", Kind::Query(Retry::Safe)),
                ("Admin.restart", Kind::Command(Retry::Never)),
                ("Admin.shutdown", Kind::Command(Retry::Never)),
            ]
        );
    }

    #[test]
    fn an_admin_one_client_and_hub_keep_reading_each_others_replies() {
        let reply = Reply::new(HubStatus {
            pid: 1,
            hub_version: "v".into(),
            protocol_version: 3,
            started_at_ms: 4,
            workers: 5,
            running_sessions: 6,
            clients: 7,
            on_demand: true,
            started_by: Some(HubStart::OnDemand),
            build_number: Some(10),
            running_setups: 11,
            requests: 12,
            keeping_awake: false,
            keeps_workers: true,
            oldest_protocol_version: Some(2),
            oldest_running_worker_protocol: Some(16),
            open_terminals: 17,
        });
        let bytes = [
            0xa1, 1, 0xb1, 1, 1, 2, 0x61, b'v', 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 0xf5, 9, 0x82, 2, 0xa0, 10, 10, 11,
            11, 12, 12, 13, 0xf4, 14, 0xf5, 15, 2, 16, 16, 17, 17,
        ];
        assert_eq!(rrpc::encode(&reply).unwrap(), bytes);
        assert_eq!(rrpc::decode::<Reply<HubStatus>>(&bytes).unwrap(), reply);
        assert_eq!(rrpc::encode(Reply::new(())).unwrap(), [0xa1, 1, 0x80]);
    }
}
