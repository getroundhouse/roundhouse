use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::{HubNotice, RecordNotice};
use protocol::model::{RecordKey, Rev};
use tokio::sync::broadcast;
use tracing::trace;

/// More than a burst sends, such as GitHub's observer working out each workspace as the hub starts. Every level's
/// notices share them, and a receiver that falls this far behind recovers in its own way, as a `Subscribe`
/// subscription is sent its level's list again.
const CAPACITY: usize = 256;

pub(in super::super) struct Feed {
    pub(super) sender: broadcast::Sender<Arc<HubNotice>>,
    /// The revision of the newest copy sent of each record, or of its removal. Kept for every record since the hub
    /// started, since a late copy of one removed long ago is still older.
    pub(super) sent: Mutex<HashMap<RecordKey, Rev>>,
}

impl Feed {
    pub(in super::super) fn new() -> Self {
        Self { sender: broadcast::channel(CAPACITY).0, sent: Mutex::default() }
    }

    pub(in super::super) fn subscribe(&self) -> broadcast::Receiver<Arc<HubNotice>> {
        self.sender.subscribe()
    }

    /// Leaves out a copy no newer than the last told of its record, or than its removal. Several tasks can announce one
    /// record and finish in either order, so the check and the send happen under one lock.
    pub(in super::super) fn send(&self, notice: HubNotice) {
        let mut sent = self.sent.lock();
        let notice = match RecordNotice::try_from(notice) {
            Ok(of) => {
                let (newest, rev) = (sent.entry(of.key()).or_default(), of.rev());
                if rev <= *newest {
                    trace!(
                        name: "feed.copy_left_out",
                        rev = rev.get(),
                        newest = newest.get(),
                        "Left out a copy no newer than one told of"
                    );
                    return;
                }
                *newest = rev;
                HubNotice::from(of)
            }
            // Not of one record, such as `Resync`.
            Err(notice) => notice,
        };
        // An error only means nobody is listening.
        let _ = self.sender.send(Arc::new(notice));
    }
}
