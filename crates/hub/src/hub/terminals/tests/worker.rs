use std::path::Path;
use std::sync::Arc;

use protocol::model::Terminal;
use protocol::terminal::TerminalExit;
use test_worker::WorkerHandle;

use crate::hub::Hub;
use crate::hub::stand_in_workers::hub_with_stand_in_workers;
use crate::hub::tests::terminal_in_w;

/// The worker of the workspace `w`, whose terminals show what a test writes in them.
pub(crate) struct TerminalWorker {
    pub(crate) hub: Arc<Hub>,
    pub(crate) worker: WorkerHandle,
}

impl TerminalWorker {
    pub(crate) async fn running(dir: &Path) -> Self {
        let (hub, asked) = hub_with_stand_in_workers(dir);
        hub.ensure_worker(&"w".into()).await.unwrap();
        Self { worker: asked.worker(&"w".into()), hub }
    }

    /// With the terminal `t` open.
    pub(crate) async fn with_terminal(dir: &Path) -> Self {
        let this = Self::running(dir).await;
        this.open().await;
        this
    }

    pub(crate) async fn open(&self) -> Terminal {
        self.hub.terminal_open(terminal_in_w("t")).await.unwrap()
    }

    pub(crate) fn writes(&self, output: &str) {
        self.worker.write_terminal_output(&"t".into(), output.as_bytes()).unwrap();
    }

    pub(crate) fn exits(&self, code: i32) {
        self.worker.end_terminal(&"t".into(), TerminalExit { code: Some(code) });
    }

    /// Its shells run on, and it can dial again.
    pub(crate) async fn loses_its_connection(&self) {
        self.worker.hang_up();
        waiting::task::wait("the connection to end", || self.hub.running_worker(&"w".into()).is_none()).await;
    }

    /// Once the hub has heard that `t` ended.
    pub(crate) async fn until_closed(&self) {
        waiting::task::wait("the terminal to go", || self.hub.terminals.count() == 0).await;
    }
}
