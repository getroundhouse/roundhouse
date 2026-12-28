use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use parking_lot::Mutex;
use protocol::client::ApiError;
use protocol::dialing::WorkerTicket;
use protocol::model::InstanceId;
use protocol::worker::v7::WorkerV7;
use providers::{
    Capabilities, Feature, Instance, InstanceState, Provider, ProviderError, Size, WorkerBuilds, WorkerEnvironment,
    WorkerLiveness, WorkerReach,
};
use rrpc::Side;
use rrpc_runtime::Limits;
use rrpc_stdio::{Stdio, negotiate_profile};
use tokio::io::{duplex, split};
use tokio::sync::oneshot;

use crate::calls::{Asked, Call, Hooks, WorkerAnswer};
use crate::handle::{WorkerConfig, WorkerHandle};

const DUPLEX_BYTES: usize = 64 * 1024;

/// Gives the hub its end of a worker's connection, with the ticket the worker was started with.
pub type ConnectWorker = Arc<dyn Fn(&WorkerTicket, Stdio) + Send + Sync>;

type DestroyHook = Box<dyn Fn(&InstanceId) + Send + Sync>;

/// Shared registry of per-instance [`WorkerHandle`]s and default worker configuration, shared across any number of
/// [`InMemoryProvider`] instances (e.g. `"local"` and `"remote"`).
#[derive(Clone, Default)]
pub struct WorkerRegistry {
    inner: Arc<Mutex<RegistryState>>,
}

#[derive(Default)]
struct RegistryState {
    default_config: WorkerConfig,
    default_hooks: Hooks,
    asked: Asked,
    workers: HashMap<InstanceId, WorkerHandle>,
}

impl WorkerRegistry {
    pub fn with_default(default_config: WorkerConfig) -> Self {
        Self { inner: Arc::new(Mutex::new(RegistryState { default_config, ..RegistryState::default() })) }
    }

    /// Returns the live [`WorkerHandle`] for `instance_id`, creating one initialized from the default config if absent.
    pub fn worker(&self, instance_id: &InstanceId) -> WorkerHandle {
        let mut inner = self.inner.lock();
        if let Some(handle) = inner.workers.get(instance_id) {
            return handle.clone();
        }
        let handle = inner.made(inner.default_config.clone());
        inner.workers.insert(instance_id.clone(), handle.clone());
        handle
    }

    /// Inserts or replaces the initial [`WorkerHandle`] for `instance_id`.
    pub fn insert(&self, instance_id: InstanceId, config: WorkerConfig) -> WorkerHandle {
        let mut inner = self.inner.lock();
        let handle = inner.made(config);
        inner.workers.insert(instance_id, handle.clone());
        handle
    }

    /// Updates the default [`WorkerConfig`] used for future workers and applies `edit` to every worker already created.
    pub fn update_all_files(&self, mut edit: impl FnMut(&mut crate::files::WorktreeFilesState)) {
        let mut inner = self.inner.lock();
        edit(&mut inner.default_config.files);
        for handle in inner.workers.values() {
            edit(&mut handle.state.lock().files);
        }
    }

    /// As [`WorkerHandle::on`], on every worker, including those still to come.
    pub fn on<R: Call>(&self, hook: impl Fn(&R) -> Option<WorkerAnswer<R::Reply>> + Send + Sync + 'static) {
        let mut hooks = Hooks::default();
        hooks.set(hook);
        let mut inner = self.inner.lock();
        for handle in inner.workers.values() {
            handle.state.lock().hooks.extend(&hooks);
        }
        inner.default_hooks.extend(&hooks);
    }

    /// Those of one kind that any of its workers was asked, in the order they arrived.
    pub fn asked<R: Call>(&self) -> Vec<R> {
        self.inner.lock().asked.of()
    }
}

impl RegistryState {
    fn made(&self, config: WorkerConfig) -> WorkerHandle {
        WorkerHandle::with(config, self.default_hooks.clone(), self.asked.clone())
    }
}

/// Observable provider lifecycle calls and fault switches for tests.
#[derive(Default)]
pub struct ProviderAsked {
    starts: AtomicUsize,
    creates: AtomicUsize,
    destroys: AtomicUsize,
    fail_environment: AtomicBool,
    pause: Mutex<Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>>,
    fail_destroy: AtomicBool,
    fail_list: AtomicBool,
    copy_error: Mutex<Option<ApiError>>,
    state_asks: AtomicUsize,
    state_answer: Mutex<Option<WorkerLiveness>>,
    on_destroy: Mutex<Option<DestroyHook>>,
    made: Mutex<Vec<(InstanceId, Option<InstanceId>)>>,
    sizes: Mutex<Vec<Option<Size>>>,
    base_images: Mutex<Vec<InstanceId>>,
}

impl ProviderAsked {
    pub fn workers_started(&self) -> usize {
        self.starts.load(Ordering::SeqCst)
    }

    pub fn instances_created(&self) -> usize {
        self.creates.load(Ordering::SeqCst)
    }

    pub fn instances_destroyed(&self) -> usize {
        self.destroys.load(Ordering::SeqCst)
    }

    pub fn sizes(&self) -> Vec<Option<Size>> {
        self.sizes.lock().clone()
    }

    /// Each instance it was asked to make, in order, with the base image it's a copy of.
    pub fn instances_made(&self) -> Vec<(InstanceId, Option<InstanceId>)> {
        self.made.lock().clone()
    }

    /// Each instance it was asked to keep as a base image, in order.
    pub fn base_images_made(&self) -> Vec<InstanceId> {
        self.base_images.lock().clone()
    }

    /// The next environment request signals its arrival, then waits for the sender to release it.
    pub fn pause_environment(&self) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
        let (arrive, arrived) = oneshot::channel();
        let (resume, resumed) = oneshot::channel();
        *self.pause.lock() = Some((arrive, resumed));
        (arrived, resume)
    }

    pub fn fail_environment_reads(&self) {
        self.fail_environment.store(true, Ordering::SeqCst);
    }

    pub fn state_asks(&self) -> usize {
        self.state_asks.load(Ordering::SeqCst)
    }

    pub fn say_workers_are(&self, state: WorkerLiveness) {
        *self.state_answer.lock() = Some(state);
    }

    pub fn fail_destroys(&self, fail: bool) {
        self.fail_destroy.store(fail, Ordering::SeqCst);
    }

    pub fn fail_lists(&self, fail: bool) {
        self.fail_list.store(fail, Ordering::SeqCst);
    }

    pub fn refuse_copies(&self, error: ApiError) {
        *self.copy_error.lock() = Some(error);
    }

    pub fn on_destroy(&self, hook: impl Fn(&InstanceId) + Send + Sync + 'static) {
        *self.on_destroy.lock() = Some(Box::new(hook));
    }
}

/// In-memory [`Provider`] whose workers speak Worker 7 over `tokio::io::duplex`. The hub gets its end of each through
/// [`ConnectWorker`].
pub struct InMemoryProvider {
    name: String,
    reach: WorkerReach,
    environment: WorkerEnvironment,
    connect: ConnectWorker,
    registry: WorkerRegistry,
    instances: Mutex<BTreeMap<InstanceId, Instance>>,
    keeps_base_images: bool,
    asked: Arc<ProviderAsked>,
}

impl InMemoryProvider {
    pub fn new(name: &str, reach: WorkerReach, connect: ConnectWorker, registry: WorkerRegistry) -> Self {
        Self {
            name: name.to_string(),
            reach,
            environment: WorkerEnvironment::HUB_MACHINE,
            connect,
            registry,
            instances: Mutex::default(),
            keeps_base_images: false,
            asked: Arc::new(ProviderAsked::default()),
        }
    }

    #[must_use]
    pub fn with_environment(mut self, environment: WorkerEnvironment) -> Self {
        self.environment = environment;
        self
    }

    /// Keeps an instance as a base image when asked, and makes one from it.
    #[must_use]
    pub fn keeping_base_images(mut self) -> Self {
        self.keeps_base_images = true;
        self
    }

    pub fn asked(&self) -> Arc<ProviderAsked> {
        Arc::clone(&self.asked)
    }
}

#[async_trait]
impl Provider for InMemoryProvider {
    fn name(&self) -> &str {
        &self.name
    }

    async fn info(&self) -> Option<protocol::provider::ProviderInfo> {
        use protocol::provider::{ProviderDetail, ProviderInfo};
        self.keeps_base_images.then(|| ProviderInfo {
            first: ProviderDetail { label: "Host".into(), value: "Build Studio".into() },
            second: None,
        })
    }

    fn capabilities(&self) -> Capabilities {
        let mut features = vec![Feature::FilesystemSurvivesStop];
        if self.name() != "local" {
            features.push(Feature::ProjectGithub);
        }
        if self.keeps_base_images {
            features.extend([Feature::BaseImages, Feature::Sizes]);
        }
        Capabilities { targets: Vec::new(), features }
    }

    async fn environment(&self) -> Result<WorkerEnvironment, ProviderError> {
        let pause = self.asked.pause.lock().take();
        if let Some((arrive, resumed)) = pause {
            let _ = arrive.send(());
            let _ = resumed.await;
        }
        if self.asked.fail_environment.load(Ordering::SeqCst) {
            return Err(ProviderError::io("environment", std::io::Error::other("provider unavailable")));
        }
        Ok(self.environment)
    }

    fn starts_or_stops_within(&self) -> Duration {
        Duration::from_secs(5)
    }

    async fn create(
        &self,
        instance_id: &InstanceId,
        from: Option<&InstanceId>,
        size: Option<Size>,
    ) -> Result<(), ProviderError> {
        let mut instances = self.instances.lock();
        if let Some(image) = from {
            if !self.keeps_base_images {
                return Err(ProviderError::Unsupported("make an instance from a base image"));
            }
            if let Some(error) = self.asked.copy_error.lock().clone() {
                return Err(ProviderError::Answered(error));
            }
            if !instances.get(image).is_some_and(|instance| instance.base_image) {
                return Err(ProviderError::NotFound(image.clone()));
            }
        }
        self.asked.creates.fetch_add(1, Ordering::SeqCst);
        self.asked.sizes.lock().push(size);
        self.asked.made.lock().push((instance_id.clone(), from.cloned()));
        instances.insert(instance_id.clone(), running(instance_id));
        Ok(())
    }

    fn workers_reach(&self) -> WorkerReach {
        self.reach
    }

    async fn start(
        &self,
        instance_id: &InstanceId,
        _workers: &WorkerBuilds,
        ticket: &WorkerTicket,
    ) -> Result<(), ProviderError> {
        self.asked.starts.fetch_add(1, Ordering::SeqCst);
        self.instances.lock().insert(instance_id.clone(), running(instance_id));
        let handle = self.registry.worker(instance_id);
        let dial = Dial { connect: self.connect.clone(), ticket: ticket.clone(), instance_id: instance_id.clone() };
        let dialed = dial.reach(&handle).await;
        handle.state.lock().dial = Some(dial);
        dialed.map_err(|error| ProviderError::io("connecting the worker", std::io::Error::other(error.to_string())))
    }

    async fn end_worker(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.registry.worker(instance_id).end();
        Ok(())
    }

    async fn kill_worker(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.end_worker(instance_id).await
    }

    async fn destroy(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.asked.destroys.fetch_add(1, Ordering::SeqCst);
        if let Some(hook) = self.asked.on_destroy.lock().as_ref() {
            hook(instance_id);
        }
        if self.asked.fail_destroy.load(Ordering::SeqCst) {
            return Err(ProviderError::io("destroy", std::io::Error::other("transient destroy failure")));
        }
        self.instances.lock().remove(instance_id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Instance>, ProviderError> {
        if self.asked.fail_list.load(Ordering::SeqCst) {
            return Err(ProviderError::io("listing instances", std::io::Error::other("provider unavailable")));
        }
        Ok(self.instances.lock().values().cloned().collect())
    }

    async fn worker_state(&self, _instance_id: &InstanceId) -> Result<WorkerLiveness, ProviderError> {
        self.asked.state_asks.fetch_add(1, Ordering::SeqCst);
        (*self.asked.state_answer.lock()).ok_or(ProviderError::Unsupported("say whether a worker runs"))
    }

    async fn make_base_image(&self, instance_id: &InstanceId) -> Result<Option<u64>, ProviderError> {
        if !self.keeps_base_images {
            return Err(ProviderError::Unsupported("make a base image"));
        }
        let mut instances = self.instances.lock();
        let image = instances.get_mut(instance_id).ok_or_else(|| ProviderError::NotFound(instance_id.clone()))?;
        image.state = InstanceState::Stopped;
        image.base_image = true;
        self.asked.base_images.lock().push(instance_id.clone());
        Ok(Some(1536 * 1024 * 1024))
    }
}

/// How a worker that was started reaches the hub, however often it has to.
#[derive(Clone)]
pub(crate) struct Dial {
    connect: ConnectWorker,
    ticket: WorkerTicket,
    instance_id: InstanceId,
}

impl Dial {
    pub(crate) async fn reach(&self, worker: &WorkerHandle) -> rrpc::Result<()> {
        let (to_hub, to_worker) = connected(&self.instance_id).await?;
        (self.connect)(&self.ticket, to_worker);
        worker.serve(to_hub)
    }
}

/// Both ends of a connection, the worker's first. Each instance has its own key, which its workers keep.
async fn connected(id: &InstanceId) -> rrpc::Result<(Stdio, Stdio)> {
    let (worker, hub) = duplex(DUPLEX_BYTES);
    let ((worker_reads, worker_writes), (hub_reads, hub_writes)) = (split(worker), split(hub));
    let (key, limits) = (format!("key-of-{id}").into_bytes(), Limits::default());
    tokio::try_join!(
        negotiate_profile::<WorkerV7>(worker_reads, worker_writes, Side::Initiator, b"the-hub".to_vec(), limits),
        negotiate_profile::<WorkerV7>(hub_reads, hub_writes, Side::Responder, key, limits),
    )
}

fn running(id: &InstanceId) -> Instance {
    Instance { instance_id: id.clone(), state: InstanceState::Running, base_image: false, epoch: None }
}
