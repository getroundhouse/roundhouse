use std::sync::Arc;

use client_core::{ClientError, Connection, Introduction};
use client_dial::PairedHub;
use mobile::PairedHubs;
use parking_lot::Mutex;
use protocol::client::startup::Startup;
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

/// What the phone finds the next time it connects.
#[derive(Clone, Copy)]
pub(super) enum Finds {
    TheHub,
    Nothing,
    /// The hub, saying its update has got to this percentage for as long as the phone is open.
    AnUpdate(u8),
}

/// Lets go of a connection waiting for an update once it's dropped, which it is as the phone closes.
pub(super) type Holding = flume::Sender<()>;

pub(super) fn connecting_to(
    connector: Option<DirectConnect>,
    finds: Arc<Mutex<Finds>>,
    fails: fn(&PairedHub) -> ClientError,
) -> (Holding, impl Fn(&PairedHub, Introduction) -> Result<Connection, ClientError> + Send + Sync + 'static) {
    let (holding, held) = flume::bounded(0);
    let connect = move |hub: &PairedHub, introduction: Introduction| {
        let finds = *finds.lock();
        match (finds, &connector) {
            (Finds::TheHub, Some(connect)) => connect(&introduction),
            (Finds::AnUpdate(percent), _) => {
                if let Some(hears) = &introduction.starting {
                    hears.hear(&Startup::UpdatingDatabase { percent });
                }
                let _ = held.recv();
                Err(fails(hub))
            }
            (Finds::Nothing, _) | (Finds::TheHub, None) => Err(fails(hub)),
        }
    };
    (holding, connect)
}

pub(super) fn unreachable(_: &PairedHub) -> ClientError {
    let timed_out = std::io::Error::new(std::io::ErrorKind::TimedOut, "timed out");
    ClientError::Io(timed_out)
}

pub(super) fn older(_: &PairedHub) -> ClientError {
    let speaks = Versions::only(CLIENT_PROTOCOL_VERSION - 1);
    ApiError::versions_differ("refused", HubRefusing { version: "0.9.0".to_string(), speaks }).into()
}
