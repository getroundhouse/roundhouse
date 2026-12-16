use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use protocol::model::InstanceId;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::watch;

use crate::worker_link::Carrier;

/// The stream carries the worker protocol from then on.
pub(crate) struct Dialed {
    pub(crate) instance_id: InstanceId,
    pub(crate) carrier: Carrier,
    pub(crate) reader: Box<dyn AsyncRead + Send + Unpin>,
    pub(crate) writer: Box<dyn AsyncWrite + Send + Unpin>,
}

/// The newest connection for each instance. One that dials again replaces what it left, which is closed, so a worker
/// always has one connection the hub can use.
#[derive(Default)]
pub(super) struct Arrivals {
    waiting: Mutex<HashMap<InstanceId, Dialed>>,
    /// Moves on each arrival, so whoever waits for one looks again.
    arrived: watch::Sender<u64>,
    /// Once the hub stops, each that arrives is closed, and none is taken.
    refusing: AtomicBool,
}

impl Arrivals {
    pub(super) fn arrive(&self, dialed: Dialed) {
        if self.refusing.load(Ordering::SeqCst) {
            dialed.carrier.close_replaced();
            return;
        }
        if let Some(older) = self.waiting.lock().insert(dialed.instance_id.clone(), dialed) {
            older.carrier.close_replaced();
        }
        self.arrived.send_modify(|count| *count = count.wrapping_add(1));
    }

    /// Closes each that's waiting, and tells whoever waits for one that none will come.
    pub(super) fn refuse(&self) {
        self.refusing.store(true, Ordering::SeqCst);
        for (_, dialed) in self.waiting.lock().drain() {
            dialed.carrier.close_replaced();
        }
        self.arrived.send_modify(|count| *count = count.wrapping_add(1));
    }

    /// A worker whose hub still holds a connection to it dials again once its own timer says that connection has
    /// dropped, before the hub's does.
    pub(super) async fn dialed_again(&self, instance_id: &InstanceId) {
        let mut arrived = self.arrived.subscribe();
        loop {
            let waiting = self.waiting.lock().get(instance_id).is_some_and(|dialed| dialed.carrier.is_open());
            if waiting {
                return;
            }
            if arrived.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }

    pub(super) async fn take(&self, instance_id: &InstanceId, within: Duration) -> Option<Dialed> {
        let mut arrived = self.arrived.subscribe();
        let waiting = async {
            loop {
                if self.refusing.load(Ordering::SeqCst) {
                    return None;
                }
                // One whose connection has closed since, such as a worker the hub has ended, is no use.
                let dialed = self.waiting.lock().remove(instance_id);
                if let Some(dialed) = dialed.filter(|dialed| dialed.carrier.is_open()) {
                    return Some(dialed);
                }
                arrived.changed().await.ok()?;
            }
        };
        tokio::time::timeout(within, waiting).await.ok().flatten()
    }
}
