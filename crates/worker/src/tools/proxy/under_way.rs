use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::model::ToolServerId;

/// How many requests each of the hub's servers can have under way at once, from all of this worker's agents together:
/// room for several to call it at once, and few enough that a server that never answers stays within what
/// [`MAX_CONNECTIONS`](super::super::server::MAX_CONNECTIONS) is sized for. *Unconfirmed.*
pub(super) const MOST_UNDER_WAY: usize = 8;

/// By server ID, so the count outlives a new set of the servers, which makes each again.
#[derive(Default)]
pub(super) struct UnderWay(Arc<Mutex<HashMap<ToolServerId, Count>>>);

#[derive(Default)]
struct Count {
    under_way: usize,
    /// Whether one has been refused since the last that ended, so the log says so once.
    refused: bool,
}

pub(super) struct Counted {
    counts: Arc<Mutex<HashMap<ToolServerId, Count>>>,
    id: ToolServerId,
}

/// `first` is whether it's the first refused since one ended.
pub(super) struct TooMany {
    pub(super) first: bool,
}

impl UnderWay {
    pub(super) fn counted(&self, id: &ToolServerId) -> Result<Counted, TooMany> {
        let mut counts = self.0.lock();
        let count = counts.entry(id.clone()).or_default();
        if count.under_way >= MOST_UNDER_WAY {
            return Err(TooMany { first: !std::mem::replace(&mut count.refused, true) });
        }
        count.under_way += 1;
        Ok(Counted { counts: self.0.clone(), id: id.clone() })
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        let mut counts = self.counts.lock();
        if let Some(count) = counts.get_mut(&self.id) {
            count.under_way -= 1;
            count.refused = false;
            if count.under_way == 0 {
                counts.remove(&self.id);
            }
        }
    }
}
