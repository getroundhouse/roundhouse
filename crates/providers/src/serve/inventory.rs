//! A provider exposes a list, without a change cursor. Serialize scans within the bound child so
//! a slow observation can never supersede a later one. Only an active follow asks for periodic scans.

use std::sync::Arc;

use protocol::provider::inventory::{INVENTORY_READ_TIMEOUT, Inventory};
use rrpc::{Change, Context, Error, Feed, Result};
use tokio::sync::{Mutex, watch};
use tokio::time::{Instant, timeout};

use crate::Provider;

type Reading = (Inventory, u64);

pub(super) struct Scans {
    provider: Arc<dyn Provider>,
    next_scan: Mutex<Instant>,
    latest: watch::Sender<Reading>,
}

impl Scans {
    pub(super) fn new(provider: Arc<dyn Provider>) -> Self {
        Self { provider, next_scan: Mutex::new(Instant::now()), latest: watch::channel((Inventory::Unavailable, 0)).0 }
    }

    pub(super) fn register(self: &Arc<Self>, cx: &Context) -> Feed<Inventory, Inventory> {
        // A read stalled on its last page needs only the newest complete replacement.
        let deadline = Instant::from_std(cx.deadline());
        let waiting = Arc::new(Mutex::new(self.latest.subscribe()));
        let initial = waiting.clone();
        let source = self.clone();
        let feed = Feed::deferred(async move {
            let mut receiver = initial.lock().await;
            let mut next = source.next_scan.lock().await;
            source.scan(&mut next, deadline).await?;
            let reading = receiver.borrow_and_update().clone();
            Ok(reading)
        });
        if !cx.watching() {
            return feed;
        }
        let scans = self.clone();
        feed.follow(move || {
            let (waiting, scans) = (waiting.clone(), scans.clone());
            async move {
                let mut receiver = waiting.lock().await;
                scans.next(&mut receiver).await
            }
        })
    }

    async fn next(&self, waiting: &mut watch::Receiver<Reading>) -> Result<Change<Inventory>> {
        loop {
            // Leave at least one scan budget between background reads. A foreground read can wake us sooner.
            if let Ok(changed) = timeout(INVENTORY_READ_TIMEOUT, waiting.changed()).await {
                changed.map_err(|_| Error::Disconnected)?;
                let (value, through) = waiting.borrow_and_update().clone();
                return Ok(Change::Value { value, through });
            }
            if let Ok(mut next) = self.next_scan.try_lock()
                && *next <= Instant::now()
            {
                self.scan(&mut next, Instant::now() + INVENTORY_READ_TIMEOUT).await?;
            }
        }
    }

    async fn scan(&self, next: &mut Instant, deadline: Instant) -> Result<()> {
        let value = match tokio::time::timeout_at(deadline, self.provider.list()).await {
            Ok(Ok(mut rows)) => {
                rows.sort_unstable_by(|a, b| a.instance_id.cmp(&b.instance_id));
                Inventory::Snapshot(rows)
            }
            _ => Inventory::Unavailable,
        };
        *next = Instant::now() + INVENTORY_READ_TIMEOUT;
        // Discard a bad scan as a unit. Other watchers must also learn their last reading is stale.
        let value = if value.validate().is_ok() && Instant::now() < deadline { value } else { Inventory::Unavailable };
        let (changed, through) = {
            let latest = self.latest.borrow();
            (latest.0 != value, latest.1)
        };
        if changed {
            let through = through.checked_add(1).ok_or(Error::Internal)?;
            drop(self.latest.send_replace((value, through)));
        }
        Ok(())
    }
}
