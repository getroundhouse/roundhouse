use connection_iroh::RelayMode;
use parking_lot::Mutex;
use protocol::client::roundhouse_link::{PublicAddressStanding, PublicAddressStatus};
use protocol::model::Rev;
use tokio::sync::{Notify, watch};

/// Whether the hub's public address is on and how it's doing, for as long as the hub runs.
pub struct PublicAddress {
    relays: Option<RelayMode>,
    on: watch::Sender<bool>,
    again: Notify,
    status: Mutex<PublicAddressStatus>,
    changed: watch::Sender<()>,
}

impl PublicAddress {
    /// `relays` are Roundhouse's, since the gateway reaches hubs only through those. On a hub with others it's `None`,
    /// and the address is off whatever the setting says.
    pub fn new(relays: Option<RelayMode>) -> Self {
        let status = PublicAddressStatus { through: Rev::new(1), standing: PublicAddressStanding::Off, trying: false };
        Self {
            relays,
            on: watch::Sender::new(false),
            again: Notify::new(),
            status: Mutex::new(status),
            changed: watch::Sender::new(()),
        }
    }

    pub fn can_be_on(&self) -> bool {
        self.relays.is_some()
    }

    pub fn turn(&self, on: bool) {
        self.on.send_if_modified(|was| std::mem::replace(was, on) != on);
    }

    /// Has the hub ask for what the address lacks and check it, without waiting for when it next would.
    pub fn try_now(&self) {
        self.again.notify_one();
    }

    pub fn status(&self) -> PublicAddressStatus {
        self.status.lock().clone()
    }

    pub fn changes(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    pub(crate) fn relays(&self) -> Option<RelayMode> {
        self.relays.clone()
    }

    /// Whether it's set to be on.
    pub fn setting(&self) -> watch::Receiver<bool> {
        self.on.subscribe()
    }

    pub async fn asked_again(&self) {
        self.again.notified().await;
    }

    pub fn say(&self, standing: PublicAddressStanding) {
        self.change(|status| status.standing = standing);
    }

    pub fn say_trying(&self, trying: bool) {
        self.change(|status| status.trying = trying);
    }

    fn change(&self, change: impl FnOnce(&mut PublicAddressStatus)) {
        {
            let mut status = self.status.lock();
            let before = status.clone();
            change(&mut status);
            if *status == before {
                return;
            }
            status.through = Rev::new(before.through.get() + 1);
        }
        self.changed.send_replace(());
    }
}
