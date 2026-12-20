//! Only paths observed on the hub connection count as open. The pairing tells us what else we can try.

use client_core::diagnostics::{ConnectionReading, IpVersion, Network, Path};

#[derive(Clone, Copy)]
pub enum Destination<'a> {
    Here(&'a str),
    Paired { name: &'a str, relay: bool },
}

pub(super) fn name(path: Option<Path>) -> &'static str {
    match path {
        Some(Path::Direct(IpVersion::V4)) => "Direct · IPv4",
        Some(Path::Direct(IpVersion::V6)) => "Direct · IPv6",
        Some(Path::Loopback) => "Loopback",
        Some(Path::Relay) => "Relay",
        None => "—",
    }
}

/// Traffic and RTT change on most samples, even when all the paths stay the same.
pub(super) fn paths_changed(before: &ConnectionReading, after: &ConnectionReading) -> bool {
    fn paths(net: &Network) -> (Option<Path>, Option<IpVersion>, Option<&str>) {
        (net.path, net.direct, net.relay.as_deref())
    }
    before.round != after.round
        || before.connected != after.connected
        || before.network.as_ref().map(paths) != after.network.as_ref().map(paths)
}

pub(super) fn same_route(before: &Network, after: &Network) -> bool {
    before.path == after.path && (before.path != Some(Path::Relay) || before.relay == after.relay)
}

pub(super) fn event(before: &ConnectionReading, after: &ConnectionReading) -> Option<&'static str> {
    let old = before.network.as_ref();
    let new = after.network.as_ref();
    let from = old.and_then(|net| net.path);
    if before.round != after.round && after.connected {
        let again = before.round > 0;
        return Some(match (new.and_then(|net| net.path), again) {
            (Some(Path::Relay), false) => "Connected via relay",
            (Some(Path::Relay), true) => "Reconnected via relay",
            (Some(Path::Direct(_)), false) => "Connected via direct IP",
            (Some(Path::Direct(_)), true) => "Reconnected via direct IP",
            (Some(Path::Loopback) | None, false) => "Connected",
            (Some(Path::Loopback) | None, true) => "Reconnected",
        });
    }
    if before.connected && !after.connected {
        return Some(match from {
            Some(Path::Direct(_)) => "Lost direct IP",
            Some(Path::Relay) => "Lost relay",
            Some(Path::Loopback) | None => "Lost connection",
        });
    }
    let new = new?;
    match (from?, new.path?) {
        (Path::Relay, Path::Relay) => (old?.relay.as_ref()? != new.relay.as_ref()?).then_some("Switched relays"),
        (Path::Direct(a), Path::Direct(b)) => (a != b).then_some(match b {
            IpVersion::V4 => "Switched to IPv4",
            IpVersion::V6 => "Switched to IPv6",
        }),
        (Path::Relay | Path::Loopback, Path::Direct(_)) => Some("Switched to direct IP"),
        (Path::Direct(_) | Path::Loopback, Path::Relay) => Some("Switched to relay"),
        (_, Path::Loopback) => None,
    }
}
