//! Read a complete set of rows and send the changes. Register before the snapshot and compare on a coalesced wake.
use std::collections::VecDeque;
use std::time::Instant;

use protocol::client_to_hub::INITIAL_READ;
use rrpc::{Change, Context, Error, Feed, Message};
use tokio::sync::watch;

use super::rpc::Service;
use crate::hub::{Followed, Following};
use crate::store::{Scan, Store, StoreError, View};

pub(super) fn replacement<T: Clone + Eq>(before: &T, after: &T) -> Option<T> {
    (before != after).then(|| after.clone())
}

struct Watching<T, U, C, R> {
    service: Service,
    read: R,
    compare: fn(&T, &T) -> C,
    changes: watch::Receiver<()>,
    current: T,
    /// Of `current`, still to be sent.
    pending: VecDeque<U>,
    through: u64,
    _following: Option<Following>,
}

impl Service {
    pub(super) async fn watch_rows<T, U, R>(
        &self,
        cx: Context,
        view: View,
        read: R,
        compare: fn(&T, &T) -> Option<U>,
    ) -> rrpc::Result<Feed<T, U>>
    where
        T: Message + Clone + Sync,
        U: Message,
        R: Fn(&Store, &Scan) -> Result<T, StoreError> + Clone + Send + Sync + 'static,
    {
        self.follow_rows(cx, view, None, read, compare).await
    }

    /// `followed` is kept current while its rows are watched, which a read alone doesn't ask for.
    pub(super) async fn follow_rows<T, U, C, R>(
        &self,
        cx: Context,
        view: View,
        followed: Option<Followed>,
        read: R,
        compare: fn(&T, &T) -> C,
    ) -> rrpc::Result<Feed<T, U>>
    where
        T: Message + Clone + Sync,
        U: Message,
        C: IntoIterator<Item = U> + 'static,
        R: Fn(&Store, &Scan) -> Result<T, StoreError> + Clone + Send + Sync + 'static,
    {
        let initial = read.clone();
        let (current, changes) = self
            .scan_until(cx.open_deadline(), |scan| {
                self.hub.read_store(move |store| {
                    let changes = cx.watching().then(|| store.watch(view));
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
            pending: VecDeque::new(),
            through: 0,
            _following: followed.map(|followed| self.hub.follow([followed])),
        }))
    }
}

impl<T, U, C, R> rrpc::FeedSource<U> for Watching<T, U, C, R>
where
    T: Message + Sync,
    U: Message,
    C: IntoIterator<Item = U> + 'static,
    R: Fn(&Store, &Scan) -> Result<T, StoreError> + Clone + Send + Sync + 'static,
{
    async fn next(&mut self) -> rrpc::Result<Change<U>> {
        let mut revoked = self.service.access.revoked().clone();
        loop {
            tokio::select! {
                biased;
                _ = revoked.wait_for(|value| *value) => return Err(Error::Unauthorized),
                Some(value) = std::future::ready(self.pending.pop_front()) => {
                    self.through += 1;
                    return Ok(Change::Value { value, through: self.through });
                }
                changed = self.changes.changed() => changed.map_err(|_| Error::Disconnected)?,
            }
            let read = self.read.clone();
            let next = self
                .service
                .scan_until(Instant::now() + INITIAL_READ, |scan| {
                    self.service.hub.read_store(move |store| read(store, &scan))
                })
                .await?;
            self.pending.extend((self.compare)(&self.current, &next));
            self.current = next;
        }
    }
}
