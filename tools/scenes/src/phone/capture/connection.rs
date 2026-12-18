use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use client_core::{ClientError, Connection, Introduction};
use client_dial::PairedHub;
use mobile::PairedHubs;
use protocol::client::{ApiError, CLIENT_PROTOCOL_VERSION, HubRefusing};
use protocol::versions::Versions;

const HUB_NAME: &str = "Ada’s Mac mini";
const HUB_RELAY: &str = "https://usw1.relay.getroundhouse.dev/";

/// The hub the screens are of, shown, with another paired after it, which only the hub switcher shows.
pub(super) fn kept() -> PairedHubs {
    let shown = PairedHub {
        hub_name: HUB_NAME.to_string(),
        hub_key: "ab".repeat(32).into(),
        relay: Some(HUB_RELAY.to_string()),
        direct: Vec::new(),
    };
    let another = PairedHub { hub_name: "Studio".to_string(), hub_key: "cd".repeat(32).into(), ..shown.clone() };
    let mut hubs = PairedHubs::default();
    hubs.keep(shown.clone());
    hubs.keep(another);
    hubs.show(&shown.hub_key);
    hubs
}

pub(super) type DirectConnect = Arc<dyn Fn(&Introduction) -> Result<Connection, ClientError> + Send + Sync>;

pub(super) fn connecting_to(
    connector: Option<DirectConnect>,
    reachable: Arc<AtomicBool>,
    fails: fn(&PairedHub) -> ClientError,
) -> impl Fn(&PairedHub) -> Result<Connection, ClientError> + Send + Sync + 'static {
    move |hub| {
        if !reachable.load(Ordering::Relaxed) {
            return Err(fails(hub));
        }
        if let Some(connect) = &connector {
            return connect(&Introduction::from("roundhouse-ios"));
        }
        Err(fails(hub))
    }
}

pub(super) fn unreachable(_: &PairedHub) -> ClientError {
    let timed_out = std::io::Error::new(std::io::ErrorKind::TimedOut, "timed out");
    ClientError::Io(timed_out)
}

pub(super) fn older(_: &PairedHub) -> ClientError {
    let speaks = Versions::only(CLIENT_PROTOCOL_VERSION - 1);
    ApiError::versions_differ("refused", HubRefusing { version: "0.9.0".to_string(), speaks }).into()
}
