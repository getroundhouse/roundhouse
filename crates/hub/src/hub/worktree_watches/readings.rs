use protocol::client::ApiError;
use rrpc::{Message, Read, Update, Updates};
use tokio::sync::oneshot;

use crate::worker_link::failed;

/// What a watch says from when it opens until the hub stops it, or an error once it ends any other way.
pub(super) struct Readings<T> {
    opening: Option<Read<T, T>>,
    updates: Option<Updates<T, T>>,
    stopped: oneshot::Receiver<()>,
}

impl<T: Message> Readings<T> {
    pub(super) fn new(watch: Read<T, T>, stopped: oneshot::Receiver<()>) -> Self {
        Self { opening: Some(watch), updates: None, stopped }
    }

    /// `None` once the hub has stopped it. Whoever takes a reading does so in full, since only this wait is cut short.
    pub(super) async fn next(&mut self) -> Result<Option<T>, ApiError> {
        tokio::select! {
            biased;
            _ = &mut self.stopped => Ok(None),
            next = read(&mut self.opening, &mut self.updates) => next.map(Some).map_err(failed),
        }
    }
}

async fn read<T: Message>(opening: &mut Option<Read<T, T>>, updates: &mut Option<Updates<T, T>>) -> rrpc::Result<T> {
    if let Some(opening) = opening.take() {
        let (first, following) = opening.watch().await?.into_parts();
        *updates = Some(following);
        return Ok(first);
    }
    loop {
        match updates.as_mut().ok_or(rrpc::Error::Unavailable)?.next().await? {
            Update::Replace(value) | Update::Value(value) => return Ok(value),
            Update::Progress => {}
        }
    }
}
