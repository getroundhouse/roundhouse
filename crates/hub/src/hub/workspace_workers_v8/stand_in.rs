//! A provider whose workers normally speak Worker 8. A worker dials the hub's real endpoint as it starts, and again
//! only as a test has it dial, and goes as the provider ends it or the test ends.

use std::collections::HashMap;
use std::future::{pending, ready};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use parking_lot::Mutex;
use protocol::dialing::{Ticket, WorkerTicket};
use protocol::model::InstanceId;
use protocol::paths::LOOPBACK_WORKER_ADDRESS_FILE;
use protocol::provider::machines::GithubCredentials;
use protocol::worker::connection::{StopOutcome, Worker as Control, WorkerService};
use protocol::worker::v8::{HubToWorker, RPC_TIMEOUT, WorkerV8};
use providers::{Capabilities, Instance, Provider, ProviderError, Size, WorkerBuilds, WorkerLiveness, WorkerReach};
use rrpc::{Context, Error, HandlerResult, Router};
use rrpc_runtime::ServerDrain;
use test_worker::{WorkerConfig, WorkerHandle};
use tokio::sync::{Barrier, Notify};
use worker_endpoint::{DialError, WorkerEndpoint};

use crate::hub::pause::Pause;

/// How far a worker that's asked to stop gets.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Stops {
    /// It answers, and closes the connection once `before_closing` lets it.
    #[default]
    Properly,
    /// It starts stopping but lets the hub's call time out.
    WithoutAnswering,
    /// It does nothing, as a frozen one does.
    Never,
}

#[derive(Default)]
struct Asked {
    /// Whose worker was asked to stop, and on which of its connections, counted from one.
    stops: Mutex<Vec<(InstanceId, usize)>>,
    how: Mutex<Stops>,
    /// Once the hub has given up on an answer to a stop.
    unanswered: Notify,
}

#[derive(Clone)]
struct Serves {
    asked: Arc<Asked>,
    instance: InstanceId,
    connection: usize,
    stopping: Arc<Notify>,
}

impl Control for Serves {
    fn build(&self, cx: Context) -> impl Future<Output = HandlerResult<String>> {
        ready(cx.reply("stand-in".to_owned()))
    }

    fn bind_github(&self, cx: Context, _: GithubCredentials) -> impl Future<Output = HandlerResult<()>> {
        ready(cx.reply(()))
    }

    #[expect(clippy::disallowed_methods, reason = "the hub gives up on an answer by its own clock")]
    async fn shutdown(&self, cx: Context) -> HandlerResult<StopOutcome> {
        self.asked.stops.lock().push((self.instance.clone(), self.connection));
        let how = *self.asked.how.lock();
        if how != Stops::Never {
            self.stopping.notify_one();
        }
        if how != Stops::Properly {
            // Its clock for this call can have started a little after ours.
            tokio::time::sleep_until((cx.deadline() + RPC_TIMEOUT / 10).into()).await;
            self.asked.unanswered.notify_one();
            pending::<()>().await;
        }
        cx.reply(StopOutcome::Stopping)
    }
}

pub(super) struct Worker {
    endpoint: WorkerEndpoint,
    ticket: Ticket,
    instance: InstanceId,
    asked: Arc<Asked>,
    links: Mutex<Vec<Arc<rrpc_runtime::Connection<WorkerV8>>>>,
    services: WorkerHandle,
    before_closing: Arc<Pause<()>>,
}

impl Worker {
    /// Returns once the hub has admitted it. Any connection it had stays open until the hub closes it.
    pub(super) async fn dial(&self) {
        self.try_to_dial().await.unwrap();
    }

    async fn try_to_dial(&self) -> Result<(), DialError> {
        let (_, wire) = self.endpoint.dial_admitted_v8(&self.ticket.secret).await?;
        let link = rrpc_runtime::Connection::<WorkerV8>::builder(rrpc_iroh::Iroh::new(wire));
        let mut links = self.links.lock();
        let (asked, instance, stopping) = (self.asked.clone(), self.instance.clone(), Arc::new(Notify::new()));
        let serves = Serves { asked, instance, connection: links.len() + 1, stopping: stopping.clone() };
        let drain = ServerDrain::default();
        let link = link.serve(self.router(serves)).with_server_drain(drain.clone()).start().unwrap();
        let link = Arc::new(link);
        links.push(link.clone());
        let (asked, before_closing) = (self.asked.clone(), self.before_closing.clone());
        tokio::spawn(async move {
            tokio::select! {
                () = stopping.notified() => {}
                _ = link.closed() => return,
            }
            if *asked.how.lock() == Stops::Properly {
                // The hub has read the answer once this returns.
                drain.begin_shutdown().await;
            }
            before_closing.hold(()).await;
            link.close(Error::Disconnected);
        });
        Ok(())
    }

    fn router(&self, serves: Serves) -> Router {
        let mut router = Router::new(HubToWorker::spec());
        WorkerService::register(&mut router, Arc::new(serves));
        self.services.serve_on(&mut router);
        router
    }

    fn moved_to(&self, dir: &Path) {
        let now = connection_iroh::address_file::read(&dir.join(LOOPBACK_WORKER_ADDRESS_FILE)).unwrap();
        self.endpoint.moved_to(&now).unwrap();
    }

    pub(super) async fn dial_the_hub_in(&self, dir: &Path) {
        self.moved_to(dir);
        self.dial().await;
    }

    pub(super) async fn dial_as_seven(&self, dir: &Path) -> connection_iroh::Connection {
        use connection_iroh::{read_frame, write_frame};
        use protocol::client::Outcome;
        use protocol::dialing::{Admission, Admitted};

        self.moved_to(dir);
        let connection = self.endpoint.dial_v7().await.unwrap();
        let (mut send, mut recv) = connection.open_bi().await.unwrap();
        write_frame(&mut send, &Admission { secret: self.ticket.secret.clone() }).await.unwrap();
        let admitted: Outcome<Admitted> =
            waiting::task::for_signal("the worker to be admitted", read_frame(&mut recv)).await.unwrap();
        assert!(matches!(admitted, Outcome::Response(_)));
        connection
    }

    pub(super) fn hang_up(&self) {
        for link in self.links.lock().drain(..) {
            link.close(Error::Disconnected);
        }
    }
}

pub(super) struct TestProvider {
    workers: Mutex<HashMap<InstanceId, Arc<Worker>>>,
    asked: Arc<Asked>,
    started: AtomicUsize,
    ended: AtomicUsize,
    /// Its next worker starts and never dials.
    pub(super) next_is_silent: AtomicBool,
    /// Its next request to end a worker fails, and leaves it running.
    pub(super) next_end_fails: AtomicBool,
    relayed: bool,
    /// What each worker it starts serves, besides how it stops.
    pub(super) services: WorkerHandle,
    /// Before a worker that's stopping closes its connection.
    pub(super) before_closing: Arc<Pause<()>>,
    /// Before a worker's end does anything.
    pub(super) before_ending: Pause<()>,
    pub(super) before_starting: Pause<()>,
    /// Once the worker runs, and has dialed unless it's silent.
    pub(super) before_started: Pause<()>,
    /// Ends no worker until as many are being ended at once.
    pub(super) ends_together: Mutex<Option<Arc<Barrier>>>,
}

impl Default for TestProvider {
    fn default() -> Self {
        Self {
            workers: Mutex::default(),
            asked: Arc::default(),
            started: AtomicUsize::default(),
            ended: AtomicUsize::default(),
            next_is_silent: AtomicBool::default(),
            next_end_fails: AtomicBool::default(),
            relayed: false,
            services: WorkerHandle::from_config(WorkerConfig::default()),
            before_closing: Arc::default(),
            before_ending: Pause::default(),
            before_starting: Pause::default(),
            before_started: Pause::default(),
            ends_together: Mutex::default(),
        }
    }
}

impl TestProvider {
    /// As a provider's program is, whose workers aren't on the hub's machine.
    pub(super) fn relayed() -> Arc<Self> {
        Arc::new(Self { relayed: true, ..Self::default() })
    }

    /// The one of the workspace `w`.
    pub(super) fn worker(&self) -> Arc<Worker> {
        self.workers.lock().get(&InstanceId::from("w")).cloned().expect("a worker is running")
    }

    /// Its provider says it's gone from here on. Its endpoint goes too, so it hangs up first for the hub to hear of it.
    pub(super) fn worker_dies(&self) {
        self.workers.lock().remove(&InstanceId::from("w"));
    }

    pub(super) fn running(&self) -> usize {
        self.workers.lock().len()
    }

    pub(super) fn asked_to_stop(&self) -> Vec<(InstanceId, usize)> {
        self.asked.stops.lock().clone()
    }

    /// What a worker that's asked to stop does from here on.
    pub(super) fn stop(&self, how: Stops) {
        *self.asked.how.lock() = how;
    }

    /// Once the hub has given up on an answer to a stop.
    pub(super) async fn unanswered(&self) {
        self.asked.unanswered.notified().await;
    }

    /// How many workers it was asked to start, and to end.
    pub(super) fn counts(&self) -> (usize, usize) {
        (self.started.load(Ordering::SeqCst), self.ended.load(Ordering::SeqCst))
    }
}

#[async_trait]
impl Provider for TestProvider {
    fn name(&self) -> &'static str {
        if self.relayed { "machines" } else { "local" }
    }

    fn starts_or_stops_within(&self) -> Duration {
        if self.next_is_silent.swap(false, Ordering::SeqCst) { Duration::ZERO } else { waiting::LIMIT }
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn workers_reach(&self) -> WorkerReach {
        if self.relayed { WorkerReach::Relayed } else { WorkerReach::Loopback }
    }

    async fn environment(&self) -> Result<providers::WorkerEnvironment, ProviderError> {
        Ok(providers::WorkerEnvironment::HUB_MACHINE)
    }

    async fn create(&self, _: &InstanceId, _: Option<&InstanceId>, _: Option<Size>) -> Result<(), ProviderError> {
        Ok(())
    }

    async fn start(&self, instance: &InstanceId, _: &WorkerBuilds, ticket: &WorkerTicket) -> Result<(), ProviderError> {
        self.started.fetch_add(1, Ordering::SeqCst);
        let ticket = ticket.read().unwrap();
        assert!(!self.workers.lock().contains_key(instance), "the instance has a worker already");
        self.before_starting.hold(()).await;
        let endpoint = WorkerEndpoint::bind(&ticket.hub, None, None, waiting::LIMIT).await.unwrap();
        let (asked, instance, links) = (self.asked.clone(), instance.clone(), Mutex::default());
        let (services, before_closing) = (self.services.clone(), self.before_closing.clone());
        let worker = Worker { endpoint, ticket, instance: instance.clone(), asked, links, services, before_closing };
        let worker = Arc::new(worker);
        self.workers.lock().insert(instance, worker.clone());
        if !self.next_is_silent.load(Ordering::SeqCst) {
            // A hub that's stopping refuses it, as it does a real one, which then goes on dialing.
            let _ = worker.try_to_dial().await;
        }
        self.before_started.hold(()).await;
        Ok(())
    }

    async fn end_worker(&self, instance: &InstanceId) -> Result<(), ProviderError> {
        self.ended.fetch_add(1, Ordering::SeqCst);
        self.before_ending.hold(()).await;
        if self.next_end_fails.swap(false, Ordering::SeqCst) {
            return Err(ProviderError::Unsupported("end this worker"));
        }
        let together = self.ends_together.lock().clone();
        if let Some(together) = together {
            together.wait().await;
        }
        let worker = self.workers.lock().remove(instance);
        if let Some(worker) = worker {
            worker.hang_up();
        }
        Ok(())
    }

    async fn kill_worker(&self, id: &InstanceId) -> Result<(), ProviderError> {
        self.end_worker(id).await
    }

    async fn destroy(&self, id: &InstanceId) -> Result<(), ProviderError> {
        self.end_worker(id).await
    }

    async fn list(&self) -> Result<Vec<Instance>, ProviderError> {
        Ok(Vec::new())
    }

    async fn worker_state(&self, instance: &InstanceId) -> Result<WorkerLiveness, ProviderError> {
        Ok(if self.workers.lock().contains_key(instance) { WorkerLiveness::Running } else { WorkerLiveness::Gone })
    }

    async fn make_base_image(&self, _: &InstanceId) -> Result<Option<u64>, ProviderError> {
        Err(ProviderError::Unsupported("make base images"))
    }
}
