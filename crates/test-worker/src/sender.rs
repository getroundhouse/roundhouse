use protocol::client::ApiError;
use protocol::worker::{WorkerFrame, WorkerResponse};
use tokio::sync::mpsc;

/// Cloneable sender pushing outbound [`WorkerFrame`]s onto a stand-in worker's stream.
#[derive(Clone)]
pub struct WorkerSender {
    tx: mpsc::UnboundedSender<WorkerFrame>,
}

impl WorkerSender {
    pub(crate) fn new(tx: mpsc::UnboundedSender<WorkerFrame>) -> Self {
        Self { tx }
    }

    pub fn send(&self, frame: WorkerFrame) -> bool {
        self.tx.send(frame).is_ok()
    }

    pub fn reply(&self, id: u64, outcome: Result<WorkerResponse, ApiError>) -> bool {
        self.send(WorkerFrame::Reply { id, outcome: outcome.into() })
    }
}
