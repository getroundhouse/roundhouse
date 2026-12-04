use std::collections::HashMap;
use std::time::Duration;

use client_endpoint::{Connection, RecvStream, SendStream};
use parking_lot::Mutex;
use protocol::model::InstanceId;
use tokio::sync::watch;

/// The stream carries the worker protocol from then on.
pub(crate) struct Dialed {
    pub(crate) instance_id: InstanceId,
    pub(crate) connection: Connection,
    pub(crate) send: SendStream,
    pub(crate) recv: RecvStream,
}

/// The newest connection for each instance. One that dials again replaces what it left, which is closed, so a worker
/// always has one connection the hub can use.
#[derive(Default)]
pub(super) struct Arrivals {
    waiting: Mutex<HashMap<InstanceId, Dialed>>,
    /// Moves on each arrival, so whoever waits for one looks again.
    arrived: watch::Sender<u64>,
}

impl Arrivals {
    pub(super) fn arrive(&self, dialed: Dialed) {
        if let Some(older) = self.waiting.lock().insert(dialed.instance_id.clone(), dialed) {
            older.connection.close(0u32.into(), b"the worker dialed again");
        }
        self.arrived.send_modify(|count| *count = count.wrapping_add(1));
    }

    /// A worker whose hub still holds a connection to it dials again once its own timer says that connection has
    /// dropped, before the hub's does.
    pub(super) async fn dialed_again(&self, instance_id: &InstanceId) {
        let mut arrived = self.arrived.subscribe();
        loop {
            let waiting =
                self.waiting.lock().get(instance_id).is_some_and(|dialed| dialed.connection.close_reason().is_none());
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
                // One whose connection has closed since, such as a worker the hub has ended, is no use.
                let dialed = self.waiting.lock().remove(instance_id);
                if let Some(dialed) = dialed.filter(|dialed| dialed.connection.close_reason().is_none()) {
                    return Some(dialed);
                }
                arrived.changed().await.ok()?;
            }
        };
        tokio::time::timeout(within, waiting).await.ok().flatten()
    }
}
