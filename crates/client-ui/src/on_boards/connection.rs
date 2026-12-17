//! Sample hub connections.

use std::time::Duration;

use client_core::diagnostics::IpVersion;

use super::performance::RELAY_HOST;
use crate::performance::connection::{Change, Connection, Route, Status};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RouteSample {
    OnThisComputer,
    Relayed,
    Direct,
    PeerStandby,
    Nearby,
    Retrying,
    Denied,
    CustomRelay,
    SharedNetwork,
}

impl RouteSample {
    pub(super) fn sample(self) -> (Connection, Vec<Change>) {
        let ms = Duration::from_millis;
        let mut changes = Vec::new();
        let mut sample = Connection {
            hub: "Ada’s Mac mini".into(),
            paths: Vec::new(),
            relay: None,
            hint: None,
            reconnects: 0,
            idle: "Reconnecting to",
        };
        let direct = Route::Direct(None);
        let v4 = Route::Direct(Some(IpVersion::V4));
        let wifi = Route::PeerWifi;
        let relay = Route::Relay;
        let mut relayed = |host: &'static str| {
            sample.relay = Some(host.into());
            vec![(direct, Status::Available), (wifi, Status::Available), (relay, Status::InUse)]
        };
        sample.paths = match self {
            Self::OnThisComputer => vec![(Route::Local, Status::InUse)],
            Self::Relayed | Self::Direct | Self::PeerStandby => {
                changes = vec![(ms(3800), "Connected via relay"), (ms(1600), "Switched to direct IP")];
                if self == Self::Relayed {
                    relayed(RELAY_HOST)
                } else {
                    sample.relay = Some(RELAY_HOST.into());
                    let backup = if self == Self::PeerStandby { Status::Standby } else { Status::Available };
                    vec![(v4, Status::InUse), (wifi, backup), (relay, Status::Standby)]
                }
            }
            Self::Retrying | Self::Nearby => {
                changes.push((ms(2800), "Lost direct IP"));
                let status = if self == Self::Retrying {
                    Status::Connecting
                } else {
                    sample.reconnects = 1;
                    changes.push((ms(400), "Reconnected via peer-to-peer Wi-Fi"));
                    Status::InUse
                };
                vec![(direct, Status::Disconnected), (wifi, status), (relay, Status::Unreachable)]
            }
            Self::Denied => {
                sample.hint = Some("Allow local network access to find this hub nearby.");
                vec![(direct, Status::Available), (wifi, Status::Unknown), (relay, Status::Unreachable)]
            }
            Self::CustomRelay => relayed("relay.at-the-edge-of-the-network.example.org:8443"),
            Self::SharedNetwork => {
                sample.hub = "Ada’s Linux desktop".into();
                sample.relay = Some(RELAY_HOST.into());
                vec![(Route::Direct(Some(IpVersion::V6)), Status::InUse), (relay, Status::Standby)]
            }
        };
        (sample, changes)
    }
}
