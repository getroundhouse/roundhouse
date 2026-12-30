//! Read a complete set of rows and send the changes. Register before the snapshot and compare on a coalesced wake.
use std::time::Instant;

use protocol::client_to_hub::INITIAL_READ;
use rrpc::{Change, Context, Error, Feed, Message};
use tokio::sync::watch;

use super::rpc::Service;
use crate::store::{Scan, Store, StoreError};

pub(super) fn replacement<T: Clone + Eq>(before: &T, after: &T) -> Option<T> {
    (before != after).then(|| after.clone())
}

struct Watching<T, U, R> {
    service: Service,
    read: R,
    compare: fn(&T, &T) -> Option<U>,
    changes: watch::Receiver<()>,
    current: T,
    through: u64,
}

impl Service {
    pub(super) async fn watch_rows<T, U, R>(
        &self,
        cx: Context,
        watch: impl FnOnce(&Store) -> watch::Receiver<()> + Send + 'static,
        read: R,
        compare: fn(&T, &T) -> Option<U>,
    ) -> rrpc::Result<Feed<T, U>>
    where
        T: Message + Clone + Sync,
        U: Message,
        R: Fn(&Store, &Scan) -> Result<T, StoreError> + Clone + Send + Sync + 'static,
    {
        let initial = read.clone();
        let (current, changes) = self
            .scan_until(cx.open_deadline(), |scan| {
                self.hub.read_store(move |store| {
                    let changes = cx.watching().then(|| watch(store));
                    Ok((initial(store, &scan)?, changes))
                })
            })
            .await?;
        let Some(changes) = changes else { return Ok(Feed::new(current, 0)) };
        Ok(Feed::new(current.clone(), 0).follow(Watching {
            service: self.clone(),
            read,
            compare,
            changes,
            current,
            through: 0,
        }))
    }
}

impl<T, U, R> rrpc::FeedSource<U> for Watching<T, U, R>
where
    T: Message + Sync,
    U: Message,
    R: Fn(&Store, &Scan) -> Result<T, StoreError> + Clone + Send + Sync + 'static,
{
    async fn next(&mut self) -> rrpc::Result<Change<U>> {
        let mut revoked = self.service.access.revoked().clone();
        loop {
            tokio::select! {
                _ = revoked.wait_for(|value| *value) => return Err(Error::Unauthorized),
                changed = self.changes.changed() => changed.map_err(|_| Error::Disconnected)?,
            }
            let read = self.read.clone();
            let next = self
                .service
                .scan_until(Instant::now() + INITIAL_READ, |scan| {
                    self.service.hub.read_store(move |store| read(store, &scan))
                })
                .await?;
            if let Some(value) = (self.compare)(&self.current, &next) {
                self.current = next;
                self.through += 1;
                return Ok(Change::Value { value, through: self.through });
            }
        }
    }
}
