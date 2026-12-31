//! How a worker that its hub asks to stop ends what it runs, and then the connection.

use protocol::worker::v8::{RPC_TIMEOUT, WorkerV8};
use rrpc::Error;
use rrpc_runtime::{Connection, ServerDrain};
use tokio::sync::watch;
use tracing::warn;

use super::service::WorkerToolsV8;

/// Whether the hub has asked the worker to stop on this connection.
pub(super) struct Shutdown {
    asked: watch::Sender<bool>,
    #[cfg(any(test, feature = "testing"))]
    pub(super) close_at_stop: std::sync::atomic::AtomicBool,
    #[cfg(any(test, feature = "testing"))]
    pub(super) close_at_listen: parking_lot::Mutex<Option<tokio::sync::oneshot::Sender<u16>>>,
    pub(super) wire: connection_iroh::Connection,
}

impl Shutdown {
    pub(super) fn on(wire: connection_iroh::Connection) -> Self {
        Self {
            asked: watch::Sender::new(false),
            #[cfg(any(test, feature = "testing"))]
            close_at_stop: std::sync::atomic::AtomicBool::new(false),
            #[cfg(any(test, feature = "testing"))]
            close_at_listen: parking_lot::Mutex::default(),
            wire,
        }
    }

    pub(super) fn ask(&self) {
        self.asked.send_replace(true);
        #[cfg(any(test, feature = "testing"))]
        if self.close_at_stop.load(std::sync::atomic::Ordering::SeqCst) {
            self.wire.close(0u32.into(), b"disconnect before shutdown reply");
        }
    }

    pub(super) fn requested(&self) -> bool {
        *self.asked.borrow()
    }

    pub(super) fn connected(&self) -> bool {
        !self.requested() && self.wire.close_reason().is_none()
    }

    /// Resolves once it has.
    pub(super) async fn asked(&self) {
        let mut asked = self.asked.subscribe();
        // `self` has the sender, so this can't fail.
        let _asked = asked.wait_for(|asked| *asked).await;
    }
}

impl WorkerToolsV8 {
    /// Ends everything the worker runs, and refuses more. The hub has until `hub_gone` to record what its executions
    /// did. Can be called again, which waits for whatever is left.
    pub(crate) async fn end(&self, hub_gone: impl Future<Output = ()>) {
        let state = &self.state;
        self.executions.close();
        state.stopping.send_replace(true);
        state.setup.close();
        let recorded = async {
            tokio::select! {
                biased;
                () = self.executions.recorded() => {}
                () = hub_gone => {
                    warn!(name: "executions.unrecorded", "The hub went before it had recorded all that the executions did");
                }
            }
        };
        let set_up = async {
            if let Err(error) = state.setup.end().await {
                warn!(name: "setup.not_stopped", error, "The setup script outlasted being stopped");
            }
        };
        let terminals = async {
            if let Err(error) = state.terminals.stop_all().await {
                warn!(name: "terminals.not_stopped", error, "Terminals outlasted being stopped");
            }
        };
        // Only the hub knows how long it will wait, so no chat or job is given up on here. A chat logs an agent
        // that wasn't seen to exit.
        let _ = tokio::join!(self.executions.exited(), recorded, self.preflight.stop_all(), terminals, set_up);
        // An agent can use each until it has gone.
        state.tools.stop().await;
        state.git_environment.remove();
        state.aws.remove();
    }

    /// Keeps the connection until everything has ended, and then closes it, which is how the hub knows that nothing
    /// more will come on it.
    pub(super) async fn end_and_close(&self, rpc: &Connection<WorkerV8>, drain: &ServerDrain) {
        self.end(async {
            rpc.closed().await;
        })
        .await;
        // Closing can overtake a reply that's still on its way. This refuses every new request, including one to read a
        // chat's events again, so it has to come last. No caller waits longer than this for a reply.
        let replied = async {
            tokio::select! {
                () = drain.begin_shutdown() => {}
                _ = rpc.closed() => {}
            }
        };
        if tokio::time::timeout(RPC_TIMEOUT, replied).await.is_err() {
            warn!(name: "hub.reply_unread", "The worker closed its connection with a reply still on its way");
        }
        rpc.close(Error::Disconnected);
    }
}
