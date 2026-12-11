use std::time::Duration;

use tokio::sync::watch;
use tracing::warn;

use crate::child_process::ChildProcess;

/// The connection a worker dialed, which the hub holds until the worker has gone, or the command the hub runs to reach
/// a local worker that doesn't dial.
pub(crate) enum Carrier {
    Command(ChildProcess),
    Dialed(client_endpoint::Connection),
    InMemory { stop: watch::Sender<bool>, ended: watch::Receiver<bool> },
}

const ENDED: u32 = 0;

impl Carrier {
    pub(crate) fn is_open(&self) -> bool {
        match self {
            Self::Command(_) => true,
            Self::Dialed(connection) => connection.close_reason().is_none(),
            Self::InMemory { stop, ended } => !*ended.borrow() && !*stop.borrow(),
        }
    }

    pub(crate) fn close_replaced(&self) {
        match self {
            Self::Command(_) => self.kill(),
            Self::Dialed(connection) => connection.close(ENDED.into(), b"the worker dialed again"),
            Self::InMemory { stop, .. } => {
                stop.send_replace(true);
            }
        }
    }

    /// Ends the worker's process or connection without waiting, which leaves its provider to end the worker.
    pub(crate) fn kill(&self) {
        match self {
            Self::Command(process) => process.kill(),
            Self::Dialed(connection) => connection.close(ENDED.into(), b"the hub ended the worker's connection"),
            Self::InMemory { stop, .. } => {
                stop.send_replace(true);
            }
        }
    }

    /// Waits up to `grace` for it to end, once the worker has stopped, and ends it if it hasn't.
    pub(crate) async fn end(&self, grace: Duration) {
        match self {
            Self::Command(process) => process.end(grace).await,
            Self::Dialed(connection) => {
                if tokio::time::timeout(grace, connection.closed()).await.is_err() {
                    warn!(name: "dialed.not_closed", "A worker that dialed the hub didn't close its connection in time, so the hub closes it");
                    self.kill();
                }
            }
            Self::InMemory { ended, .. } => {
                let mut ended = ended.clone();
                if tokio::time::timeout(grace, ended.wait_for(|done| *done)).await.is_err() {
                    self.kill();
                }
            }
        }
    }
}
