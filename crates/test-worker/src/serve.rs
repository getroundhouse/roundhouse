use std::sync::Arc;

use parking_lot::Mutex;
use protocol::worker::archiving::ArchivingService;
use protocol::worker::base_images::BaseImagesService;
use protocol::worker::connection::WorkerService;
use protocol::worker::executions::ExecutionsService;
use protocol::worker::link_settings::LinkSettingsService;
use protocol::worker::one_off::OneOffsService;
use protocol::worker::preflight::PreflightService;
use protocol::worker::preparation::PreparationService;
use protocol::worker::repo_url::RepositoriesService;
use protocol::worker::setup::WorkspaceSetupService;
use protocol::worker::terminals::TerminalsService;
use protocol::worker::tool_proxy::ToolProxyService;
use protocol::worker::v8::{HubToWorker, WorkerToHub, WorkerV8};
use protocol::worker::workspaces::WorkspacesService;
use protocol::worker::worktree_reads::WorktreeReadsService;
use protocol::worker::worktree_watches::WorktreeWatchesService;
use protocol::worker::worktree_writes::WorktreeWritesService;
use rrpc::{Client, Error, Router};
use rrpc_jobs::JobsService;
use rrpc_runtime::{Connection, Duplex, ServerDrain, Session};
use tokio::sync::Notify;
use worker_execution::ConnectedExecutions;

use crate::agent::ServedChats;
use crate::handle::WorkerHandle;

/// The worker's connections. A new one takes the place of the last.
#[derive(Default)]
pub(crate) struct Links(Mutex<Option<Link>>);

struct Link {
    connection: Arc<Connection<WorkerV8>>,
    hub: Session,
}

impl Links {
    pub(crate) fn current(&self) -> Option<Client> {
        self.0.lock().as_ref().filter(|link| !link.connection.is_stopped()).map(|link| link.hub.client())
    }

    pub(crate) fn close(&self) {
        if let Some(link) = self.0.lock().take() {
            link.connection.close(Error::Disconnected);
            link.hub.end(Error::Disconnected);
        }
    }
}

/// One connection's view of the worker.
#[derive(Clone)]
pub(crate) struct Serves {
    pub(crate) worker: WorkerHandle,
    pub(crate) chats: Arc<ConnectedExecutions>,
    pub(crate) stopping: Arc<Notify>,
}

impl WorkerHandle {
    /// Serves the hub at the other end, until it closes the connection or asks the worker to stop.
    pub fn serve(&self, transport: impl Duplex) -> rrpc::Result<()> {
        let (stopping, drain) = (Arc::new(Notify::new()), ServerDrain::default());
        let executions = self.chats();
        let chats = Arc::new(executions.connect());
        let router = self.router(Serves { worker: self.clone(), chats, stopping: stopping.clone() });
        let connection = Connection::<WorkerV8>::builder(transport).serve(router).with_server_drain(drain.clone());
        let connection = Arc::new(connection.start()?);
        let mut hub = Session::new(WorkerToHub::spec());
        hub.authenticated(connection.channel())?;
        self.links.close();
        *self.links.0.lock() = Some(Link { connection: connection.clone(), hub });
        let manual = self.executions.clone();
        tokio::spawn(async move {
            let ends = async {
                stopping.notified().await;
                executions.close();
                let _left_running = executions.exited().await;
                executions.recorded().await;
                // A manually driven chat holds each reply until the test drops the command.
                // Release any the test left queued so shutdown can finish sending replies.
                let done = drain.begin_shutdown();
                tokio::pin!(done);
                loop {
                    tokio::select! {
                        () = &mut done => break,
                        command = manual.commanded() => drop(command),
                    }
                }
                connection.close(Error::Disconnected);
            };
            tokio::select! {
                () = ends => {}
                _ = connection.closed() => {}
            }
        });
        Ok(())
    }

    /// Registers every service but `Worker`, for a test of how one stops.
    pub fn serve_on(&self, router: &mut Router) {
        let chats = Arc::new(self.chats().connect());
        self.register(router, Arc::new(Serves { worker: self.clone(), chats, stopping: Arc::default() }));
    }

    fn router(&self, serves: Serves) -> Router {
        let mut router = Router::new(HubToWorker::spec());
        let serves = Arc::new(serves);
        WorkerService::register(&mut router, serves.clone());
        self.register(&mut router, serves);
        router
    }

    fn register(&self, router: &mut Router, serves: Arc<Serves>) {
        LinkSettingsService::register(router, serves.clone());
        ToolProxyService::register(router, serves.clone());
        PreflightService::register(router, serves.clone());
        JobsService::register(router, serves.clone());
        PreparationService::register(router, serves.clone());
        OneOffsService::register(router, serves.clone());
        WorkspacesService::register(router, serves.clone());
        WorkspaceSetupService::register(router, serves.clone());
        ArchivingService::register(router, serves.clone());
        RepositoriesService::register(router, serves.clone());
        BaseImagesService::register(router, serves.clone());
        WorktreeReadsService::register(router, serves.clone());
        WorktreeWritesService::register(router, serves.clone());
        WorktreeWatchesService::register(router, serves.clone());
        let (by_hand, scripted) = (self.executions.next_connection(), serves.chats.clone());
        let chats = ServedChats { worker: self.clone(), by_hand, scripted };
        ExecutionsService::register(router, Arc::new(chats));
        TerminalsService::register(router, serves);
    }
}
