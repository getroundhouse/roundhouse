use std::sync::Arc;

use protocol::client::ErrorCode;
use rrpc::{Change, Context, Error, Feed, Message, Result};
use tokio::sync::{Mutex, watch};

use super::rpc::Service;
use crate::hub::{Counted, Hub};
use crate::incoming::ClientAccess;

pub(super) trait List: Message + Clone + Sync {
    type Change: Message;

    fn read(hub: &Hub, access: &ClientAccess) -> impl Future<Output = Result<Self>> + Send;
    fn through(&self) -> u64;
    fn changes(&self, next: &Self) -> Option<Self::Change>;
}

impl Service {
    /// Register before reading. Changes during the baseline or its delivery wake the next read.
    pub(super) async fn list<L: List>(&self, cx: Context, waiting: watch::Receiver<()>) -> Result<Feed<L, L::Change>> {
        let _count = Counted::request(&self.hub);
        let list = L::read(&self.hub, &self.access).await?;
        let through = list.through();
        if !cx.watching() {
            return Ok(Feed::new(list, through));
        }
        let feed = Feed::new(list.clone(), through);
        let following = Arc::new(Mutex::new(Following {
            hub: self.hub.clone(),
            access: self.access.clone(),
            previous: list,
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
    waiting: watch::Receiver<()>,
}

impl<L: List> Following<L> {
    async fn next(&mut self) -> Result<Change<L::Change>> {
        loop {
            self.waiting.changed().await.map_err(|_| Error::Disconnected)?;
            let list = L::read(&self.hub, &self.access).await?;
            let through = list.through();
            if through <= self.previous.through() {
                continue;
            }
            let change = self.previous.changes(&list);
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
