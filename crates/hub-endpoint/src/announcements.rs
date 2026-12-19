//! A publication belongs to a listening socket. Neither a worker-only endpoint nor a loopback
//! listener should announce itself to the LAN.

use std::num::NonZeroU16;
use std::time::Duration;

use connection_iroh::nearby::{PairedKeys, publish};
use connection_iroh::{Endpoint, Watcher as _};
use tokio::sync::watch;
use tracing::warn;

use crate::HubEndpoint;

// If multicast is temporarily unavailable, avoid repeatedly waking the radio.
const RETRY_AFTER: Duration = Duration::from_secs(60);

#[cfg(test)]
pub(super) type Publisher = std::sync::Arc<
    dyn Fn(
            NonZeroU16,
            watch::Receiver<PairedKeys>,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = std::io::Result<()>> + Send>>
        + Send
        + Sync,
>;

#[derive(Clone)]
pub(super) struct Announcement {
    keys: watch::Receiver<PairedKeys>,
    #[cfg(test)]
    publisher: Option<Publisher>,
}

impl Announcement {
    async fn run(&self, port: NonZeroU16) -> std::io::Result<()> {
        #[cfg(test)]
        if let Some(publisher) = &self.publisher {
            return publisher(port, self.keys.clone()).await;
        }
        publish(port, self.keys.clone()).await
    }
}

pub(super) fn announcement_port(endpoint: &Endpoint) -> Option<NonZeroU16> {
    endpoint
        .bound_sockets()
        .iter()
        .find(|socket| socket.is_ipv4() && !socket.ip().is_loopback())
        .and_then(|socket| NonZeroU16::new(socket.port()))
}

#[expect(clippy::disallowed_methods, reason = "retry a failed multicast publisher after a minute")]
pub(super) fn spawn(endpoint: &Endpoint, announcement: Announcement) {
    let Some(port) = announcement_port(endpoint) else { return };
    let mut addresses = endpoint.watch_addr();
    let closed = endpoint.closed();
    tokio::spawn(async move {
        tokio::pin!(closed);
        let mut keys = announcement.keys.clone();
        addresses.update();
        loop {
            tokio::select! {
                () = &mut closed => return,
                changed = addresses.updated() => if changed.is_err() { return; },
                result = announcement.run(port) => {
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

impl HubEndpoint {
    #[cfg(test)]
    pub(super) fn announcement_port(&self) -> Option<NonZeroU16> {
        self.listener.current_endpoint().and_then(|endpoint| announcement_port(&endpoint))
    }

    pub fn announce(&self, keys: watch::Receiver<PairedKeys>) {
        self.start_announcement(Announcement {
            keys,
            #[cfg(test)]
            publisher: None,
        });
    }

    #[cfg(test)]
    pub(super) fn announce_with(&self, keys: watch::Receiver<PairedKeys>, publisher: Publisher) {
        self.start_announcement(Announcement { keys, publisher: Some(publisher) });
    }

    fn start_announcement(&self, announcement: Announcement) {
        self.listener.hooks().set_announcement(announcement.clone());
        if let Some(endpoint) = self.listener.current_endpoint() {
            spawn(&endpoint, announcement);
        }
    }
}
