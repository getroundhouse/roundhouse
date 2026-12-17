//! A publication belongs to a listening socket. Neither a worker-only endpoint nor a loopback
//! listener should announce itself to the LAN.

use std::num::NonZeroU16;
use std::time::Duration;

use connection_iroh::nearby::{PairedKeys, publish};
use iroh::Watcher as _;
use tokio::sync::watch;
use tracing::warn;

use crate::HubEndpoint;

// If multicast is temporarily unavailable, avoid repeatedly waking the radio.
const RETRY_AFTER: Duration = Duration::from_secs(60);

impl HubEndpoint {
    pub(super) fn announcement_port(&self) -> Option<NonZeroU16> {
        self.endpoint
            .bound_sockets()
            .iter()
            .find(|socket| socket.is_ipv4() && !socket.ip().is_loopback())
            .and_then(|socket| NonZeroU16::new(socket.port()))
    }

    #[expect(clippy::disallowed_methods, reason = "retry a failed multicast publisher after a minute")]
    pub fn announce(&self, keys: watch::Receiver<PairedKeys>) {
        let Some(port) = self.announcement_port() else { return };
        let mut addresses = self.endpoint.watch_addr();
        let closed = self.endpoint.closed();
        tokio::spawn(async move {
            tokio::pin!(closed);
            let mut keys = keys;
            addresses.update();
            loop {
                tokio::select! {
                    () = &mut closed => return,
                    changed = addresses.updated() => if changed.is_err() { return; },
                    result = publish(port, keys.clone()) => {
                        let Err(error) = result else { return };
                        warn!(name: "discovery.unavailable", %error, "Couldn't advertise the hub on this network");
                        keys.borrow_and_update();
                        let retry = tokio::time::Instant::now() + RETRY_AFTER;
                        tokio::select! {
                            () = &mut closed => return,
                            changed = keys.changed() => if changed.is_err() { return; },
                            changed = addresses.updated() => if changed.is_err() { return; },
                            () = tokio::time::sleep_until(retry) => (),
                        }
                    }
                }
            }
        });
    }
}
