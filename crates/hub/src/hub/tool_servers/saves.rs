use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::ToolServerSaveId;
use tokio::sync::watch;

/// No other client is told an ID, so none can cancel another's. In memory, since none outlasts its connection or the
/// hub.
#[derive(Default)]
pub(super) struct Saves {
    by_id: Mutex<HashMap<ToolServerSaveId, Arc<Save>>>,
}

pub(super) struct Save(watch::Sender<Stands>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stands {
    Waiting,
    Cancelled,
    /// The hub has begun to save it, so a cancel is too late.
    Keeping,
}

impl Saves {
    pub(super) fn begin(&self, id: &ToolServerSaveId) -> Result<Arc<Save>, ApiError> {
        let mut by_id = self.by_id.lock();
        if by_id.contains_key(id) {
            return Err(ApiError::new(ErrorCode::Conflict, "a save of an MCP server with that ID is under way"));
        }
        let save = Arc::new(Save(watch::Sender::new(Stands::Waiting)));
        by_id.insert(id.clone(), Arc::clone(&save));
        Ok(save)
    }

    /// Cancels the save, unless the hub has begun to save it. One that isn't under way has ended already.
    pub(super) fn cancel(&self, id: &ToolServerSaveId) {
        if let Some(save) = self.by_id.lock().get(id) {
            save.0.send_if_modified(|stands| {
                let waiting = *stands == Stands::Waiting;
                if waiting {
                    *stands = Stands::Cancelled;
                }
                waiting
            });
        }
    }

    pub(super) fn end(&self, id: &ToolServerSaveId, save: &Arc<Save>) {
        self.by_id.lock().retain(|held, under_way| held != id || !Arc::ptr_eq(under_way, save));
    }
}

impl Save {
    pub(super) async fn cancelled(&self) {
        let mut stands = self.0.subscribe();
        // Its sender is this, which outlives the wait.
        let _ = stands.wait_for(|stands| *stands == Stands::Cancelled).await;
    }

    /// Marks the save as being kept, after which a cancel is too late. False if it was cancelled first.
    pub(super) fn keep(&self) -> bool {
        let mut kept = false;
        self.0.send_if_modified(|stands| {
            if *stands == Stands::Waiting {
                *stands = Stands::Keeping;
            }
            kept = *stands == Stands::Keeping;
            // Nothing waits for it to be kept.
            false
        });
        kept
    }
}
