use std::sync::Arc;

use protocol::client::ErrorCode;
use rrpc::{Change, Context, Error, Feed, Message, Result};
use tokio::sync::{Mutex, watch};

use super::rpc::Service;
use crate::hub::{Counted, Hub};
use crate::incoming::ClientAccess;

pub(super) trait List: Message + Clone + Sync {
    type Change: Message;

    /// The value and the earliest time its membership can change without a write.
    fn read(hub: &Hub, access: &ClientAccess) -> impl Future<Output = Result<(Self, Option<i64>)>> + Send;
    fn through(&self) -> u64;
    fn changes(&self, next: &Self) -> Option<Self::Change>;
}

impl Service {
    /// Register before reading. Changes during the baseline or its delivery wake the next read.
    pub(super) async fn list<L: List>(&self, cx: Context, waiting: watch::Receiver<()>) -> Result<Feed<L, L::Change>> {
        let _count = Counted::request(&self.hub);
        let (list, expires) = L::read(&self.hub, &self.access).await?;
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
            let (list, expires) = L::read(&self.hub, &self.access).await?;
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
