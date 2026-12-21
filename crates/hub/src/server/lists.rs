use std::sync::Arc;
use std::time::Instant;

use protocol::client::ErrorCode;
use protocol::client_to_hub::INITIAL_READ;
use rrpc::{Change, Context, Error, Feed, Message, Result};
use tokio::sync::{Mutex, watch};

use super::rpc::Service;
use crate::hub::{Counted, Hub};
use crate::incoming::ClientAccess;
use crate::store::{Scan, Store, StoreError};

pub(super) trait List: Message + Clone + Sync {
    type Change: Message;

    /// The value and the earliest time its membership can change without a write.
    fn read(hub: &Hub, scan: Scan) -> impl Future<Output = Result<(Self, Option<i64>)>> + Send;
    fn through(&self) -> u64;
    fn changes(&self, next: &Self) -> Option<Self::Change>;
}

impl ClientAccess {
    pub(super) async fn scan_until<T, F: Future<Output = Result<T>>>(
        &self,
        until: Instant,
        read: impl FnOnce(Scan) -> F,
    ) -> Result<T> {
        self.authorize_registered().map_err(|e| failure(e.code))?;
        let deadline = Arc::new(until);
        let answer = self.read_until(until, read(Scan::new(&deadline))).await?;
        self.authorize_registered().map_err(|e| failure(e.code))?;
        answer
    }
}

impl Service {
    pub(super) async fn scan_until<T, F: Future<Output = Result<T>>>(
        &self,
        until: Instant,
        read: impl FnOnce(Scan) -> F,
    ) -> Result<T> {
        let _count = Counted::request(&self.hub);
        self.access.scan_until(until, read).await
    }

    /// Register before waiting for SQLite. Losing the caller ends the scan even if time remains.
    pub(super) fn finite<T: Message, U: Message>(
        &self,
        cx: Context,
        scan: impl FnOnce(&Store, Scan, usize) -> std::result::Result<T, StoreError> + Send + 'static,
        through: fn(&T) -> u64,
    ) -> Result<Feed<T, U>> {
        self.access.authorize_registered().map_err(|e| failure(e.code))?;
        let service = self.clone();
        Ok(Feed::deferred(async move {
            let bytes = service.limits.snapshot_bytes;
            let hub = &service.hub;
            let list = service
                .scan_until(cx.deadline(), |waiting| async move {
                    hub.blocking(move |store| scan(store, waiting, bytes)).await.map_err(|e| failure(e.code))
                })
                .await?;
            let position = through(&list);
            Ok((list, position))
        }))
    }

    /// Register before reading. Changes during the baseline or its delivery wake the next read.
    pub(super) async fn list<L: List>(&self, cx: Context, waiting: watch::Receiver<()>) -> Result<Feed<L, L::Change>> {
        let (list, expires) = self.scan_until(cx.open_deadline(), |scan| L::read(&self.hub, scan)).await?;
        let through = list.through();
        if !cx.watching() {
            return Ok(Feed::new(list, through));
        }
        let feed = Feed::new(list.clone(), through);
        let following = Arc::new(Mutex::new(Following {
            hub: self.hub.clone(),
            access: self.access.clone(),
            previous: list,
            expires,
            waiting,
        }));
        Ok(feed.follow(move || {
            let following = following.clone();
            async move { following.lock().await.next().await }
        }))
    }
}

struct Following<L> {
    hub: Arc<Hub>,
    access: ClientAccess,
    previous: L,
    expires: Option<i64>,
    waiting: watch::Receiver<()>,
}

impl<L: List> Following<L> {
    async fn next(&mut self) -> Result<Change<L::Change>> {
        loop {
            let changed = self.waiting.changed();
            if let Some(end) = self.expires {
                // Time alone moves no hub revision. Relist at expiry even on a quiet connection.
                let left = end.saturating_sub(self.hub.now_ms()).max(0).unsigned_abs();
                tokio::time::timeout(std::time::Duration::from_millis(left), changed)
                    .await
                    .map_err(|_| Error::Lagged)?
            } else {
                changed.await
            }
            .map_err(|_| Error::Disconnected)?;
            // A refresh reads the same full list as the baseline. Give it the same budget after
            // the wake. If it stalls, ask the client to relist once with a fresh admission deadline.
            let until = tokio::time::Instant::now().into_std() + INITIAL_READ;
            let (list, expires) = match self.access.scan_until(until, |scan| L::read(&self.hub, scan)).await {
                Err(Error::Timeout) => return Err(Error::Lagged),
                result => result?,
            };
            self.expires = expires;
            let through = list.through();
            let change = self.previous.changes(&list);
            if through <= self.previous.through() {
                if change.is_some() {
                    return Err(Error::Lagged);
                }
                continue;
            }
            self.previous = list;
            return Ok(match change {
                Some(value) => Change::Value { value, through },
                None => Change::Progress(through),
            });
        }
    }
}

pub(super) fn failure(code: ErrorCode) -> Error {
    match code {
        ErrorCode::Conflict => Error::Conflict,
        ErrorCode::Unauthorized => Error::Unauthorized,
        ErrorCode::Unavailable => Error::Unavailable,
        ErrorCode::InvalidRequest => Error::Malformed,
        ErrorCode::Internal
        | ErrorCode::Unknown
        | ErrorCode::NotFound
        | ErrorCode::NameTaken
        | ErrorCode::Worker
        | ErrorCode::NeedsForce
        | ErrorCode::VersionMismatch
        | ErrorCode::Unsupported => Error::Internal,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use protocol::client::v7::ClientToHub;
    use tokio::sync::oneshot;

    use super::*;
    use crate::hub::tests::hub_in;
    use crate::server::tests::{WAIT, revocable_service};

    #[tokio::test]
    async fn dropping_a_registered_read_stops_an_active_scan_before_its_deadline() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = hub.updates.clients.connection();
        let (service, _revoke) = revocable_service(hub, &client);
        let method = ClientToHub::spec().method("Transcripts.outline").unwrap();
        let deadline = Instant::now() + WAIT;
        let cx = Context::incoming(method, deadline, None, false).unwrap();
        let (started, running) = oneshot::channel();
        let (finish, wait) = std::sync::mpsc::channel();
        let feed = service
            .finite::<_, ()>(
                cx,
                move |_, scan, _| {
                    let _ = started.send(scan);
                    wait.recv_timeout(WAIT).unwrap();
                    Ok(())
                },
                |()| 0,
            )
            .unwrap();
        let rrpc::Response::Deferred { mut initial, .. } = feed.response().unwrap() else { panic!() };
        let scan = tokio::select! {
            result = &mut initial => panic!("unexpected result {result:?}"),
            scan = running => scan.unwrap(),
        };
        assert!(scan.active());
        assert!(!scan.owner_dropped());
        drop(initial);
        assert!(scan.owner_dropped());
        assert!(!scan.active());
        finish.send(()).unwrap();
    }
}
