use std::path::Path;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::capability::{context, settings, turns};
use protocol::client::ApiError;
use protocol::model::{CacheTtl, InstanceId, ProviderName, RepoUrl};
use protocol::provider::{ClonePersistence, WorkerFilesystem, WorkerMachines};
use protocol::worker::{ArchivedBranch, ArchivedBundle, ArchivedGit, WorkerRequest, WorkerResponse};
use providers::{Provider, WorkerEnvironment, WorkerLiveness, WorkerReach};
use test_worker::{
    ConnectWorker, InMemoryProvider, ProviderAsked, RequestHook, WorkerAnswer, WorkerConfig, WorkerRegistry,
};

use super::super::Hub;
use super::super::base_images::Ages;
use super::super::doubles::in_memory_dial;
use super::super::tests::{claimed, described, hub_provided_in_memory, hub_reading_in_memory, reading_as_ada};
use crate::hub::read_and_linked;
use crate::incoming::InMemoryDial;

pub(in super::super) fn hub_with_stand_in_workers(dir: &Path) -> (Arc<Hub>, Arc<Asked>) {
    hub_whose_stand_ins_answer_first(dir, vec![described()], |_| None)
}

pub(in super::super) fn hub_whose_stand_ins_answer_first(
    dir: &Path,
    agents: Vec<protocol::model::AgentDescription>,
    first: impl Fn(&WorkerRequest) -> Option<Result<WorkerResponse, ApiError>> + Send + Sync + 'static,
) -> (Arc<Hub>, Arc<Asked>) {
    hub_with_environment(dir, WorkerEnvironment::HUB_MACHINE, agents, first)
}

pub(in super::super) fn hub_with_environment(
    dir: &Path,
    environment: WorkerEnvironment,
    agents: Vec<protocol::model::AgentDescription>,
    first: impl Fn(&WorkerRequest) -> Option<Result<WorkerResponse, ApiError>> + Send + Sync + 'static,
) -> (Arc<Hub>, Arc<Asked>) {
    let set_up = |provider: InMemoryProvider| provider.with_environment(environment);
    stand_ins(set_up, first, |provider, dial| hub_provided_in_memory(dir, provider, dial, agents))
}

/// Its provider gives each workspace a machine that goes as the workspace is archived, and keeps base images.
pub(in super::super) fn hub_keeping_base_images(
    dir: &Path,
    ages: Ages,
    first: impl Fn(&WorkerRequest) -> Option<Result<WorkerResponse, ApiError>> + Send + Sync + 'static,
) -> (Arc<Hub>, Arc<Asked>) {
    let separate = WorkerEnvironment {
        filesystem: WorkerFilesystem::Separate,
        clones: ClonePersistence::Ephemeral,
        machines: WorkerMachines::PerWorkspace,
    };
    let set_up = |provider: InMemoryProvider| provider.with_environment(separate).keeping_base_images();
    stand_ins(set_up, first, |provider, dial| {
        let mut hub = hub_provided_in_memory(dir, provider, dial, vec![described()]);
        hub.base_image_ages = ages;
        hub
    })
}

/// As [`hub_whose_stand_ins_answer_first`], reading GitHub at `api` as ada, with its repository `r` example/project on
/// github.com. `again` opens the hub `dir` has, as a restart does, with stand-ins that have been asked nothing yet, and
/// ada's login heard of again, as a hub hears of each as it starts.
pub(in super::super) fn hub_with_stand_in_workers_reading(
    dir: &Path,
    api: &str,
    again: bool,
    first: impl Fn(&WorkerRequest) -> Option<Result<WorkerResponse, ApiError>> + Send + Sync + 'static,
) -> (Arc<Hub>, Arc<Asked>) {
    let made = |provider, dial| hub_reading_in_memory(dir, provider, dial, api.to_string(), again);
    let set_up = |provider: InMemoryProvider| provider.with_environment(WorkerEnvironment::HUB_MACHINE);
    let (hub, asked) = stand_ins(set_up, first, made);
    if !again {
        let address = RepoUrl::try_from("https://github.com/example/project".to_string()).unwrap();
        read_and_linked(&hub, &address);
    }
    reading_as_ada(&hub);
    (hub, asked)
}

/// `set_up` says what the stand-ins' provider is like, and `made` makes the hub that has it.
fn stand_ins(
    set_up: impl FnOnce(InMemoryProvider) -> InMemoryProvider,
    first: impl Fn(&WorkerRequest) -> Option<Result<WorkerResponse, ApiError>> + Send + Sync + 'static,
    made: impl FnOnce(Arc<dyn Provider>, InMemoryDial) -> Hub,
) -> (Arc<Hub>, Arc<Asked>) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let hook: RequestHook = Arc::new(move |request| first(request).map(WorkerAnswer::Now));
    let config = WorkerConfig {
        workspace_root: "/ws".into(),
        default_capabilities: claims(),
        archive_bundle: Some(ArchivedGit {
            branches: vec![ArchivedBranch { name: "birch/start".into(), commit: "c0ffee".into() }],
            bundle: Some(ArchivedBundle::from(b"BODY".as_slice())),
            bundle_omitted: false,
        }),
        on_request: Some(hook),
        shared_asked: Some(Arc::clone(&requests)),
        ..WorkerConfig::default()
    };
    let registry = WorkerRegistry::with_default(config);
    let dial = in_memory_dial();
    let dial_for_provider = dial.clone();
    let connect: ConnectWorker = Arc::new(move |instance_id, stream| dial_for_provider.arrive(instance_id, stream));
    let provider =
        set_up(InMemoryProvider::new(ProviderName::LOCAL, WorkerReach::Loopback, connect.clone(), registry.clone()));
    let asked = Arc::new(Asked { provider: provider.asked(), registry, requests, connect });
    let hub = Arc::new(made(Arc::new(provider), dial));
    (hub, asked)
}

pub(in super::super) struct Asked {
    provider: Arc<ProviderAsked>,
    connect: ConnectWorker,
    pub(super) registry: WorkerRegistry,
    pub(super) requests: Arc<Mutex<Vec<WorkerRequest>>>,
}

impl Asked {
    /// A second provider on the same worker dial, with separate machines and requests.
    pub(in super::super) fn offer_second(&self, hub: &Hub) -> Arc<ProviderAsked> {
        let remote = Arc::new(
            InMemoryProvider::new("second", WorkerReach::Loopback, self.connect.clone(), self.registry.clone())
                .keeping_base_images(),
        );
        let mut providers = crate::provider_set::ProviderSet::from_providers(
            hub.providers().get(&"local".into()).unwrap(),
            vec![(remote.clone(), Some("microsandbox"))],
        );
        let (connect, registry) = (self.connect.clone(), self.registry.clone());
        providers.enable_edits(Some(Arc::new(move |name| {
            Arc::new(
                InMemoryProvider::new(name, WorkerReach::Loopback, connect.clone(), registry.clone())
                    .keeping_base_images(),
            )
        })));
        *hub.providers.write() = Arc::new(providers);
        hub.store.register_providers(&["local", "second"]).unwrap();
        remote.asked()
    }

    /// A request the hub doesn't wait for, such as an agent's launch, is taken some time after, so a test waits for it.
    pub(in super::super) fn requests<T>(&self, picked: impl Fn(&WorkerRequest) -> Option<T>) -> Vec<T> {
        self.requests.lock().iter().filter_map(picked).collect()
    }

    pub(in super::super) fn credentials(&self, id: &InstanceId) -> Vec<protocol::worker::GithubCredential> {
        self.registry
            .worker(id)
            .asked()
            .into_iter()
            .filter_map(
                |request| {
                    if let WorkerRequest::GitCredentialSet(set) = request { Some(set.credential) } else { None }
                },
            )
            .collect()
    }

    pub(in super::super) fn workers_started(&self) -> usize {
        self.provider.workers_started()
    }

    pub(in super::super) fn instances_created(&self) -> usize {
        self.provider.instances_created()
    }

    pub(in super::super) fn instances_destroyed(&self) -> usize {
        self.provider.instances_destroyed()
    }

    pub(in super::super) fn sizes(&self) -> Vec<Option<protocol::provider::Size>> {
        self.provider.sizes()
    }

    pub(in super::super) fn instances_made(&self) -> Vec<(InstanceId, Option<InstanceId>)> {
        self.provider.instances_made()
    }

    pub(in super::super) fn base_images_made(&self) -> Vec<InstanceId> {
        self.provider.base_images_made()
    }

    pub(in super::super) fn fail_lists(&self, fail: bool) {
        self.provider.fail_lists(fail);
    }

    pub(in super::super) fn refuse_copies(&self, error: ApiError) {
        self.provider.refuse_copies(error);
    }

    pub(in super::super) fn fail_environment_reads(&self) {
        self.provider.fail_environment_reads();
    }

    pub(in super::super) fn state_asks(&self) -> usize {
        self.provider.state_asks()
    }

    pub(in super::super) fn say_workers_are(&self, state: WorkerLiveness) {
        self.provider.say_workers_are(state);
    }

    pub(in super::super) fn fail_destroys(&self, fail: bool) {
        self.provider.fail_destroys(fail);
    }

    pub(in super::super) fn on_destroy(&self, hook: impl Fn(&InstanceId) + Send + Sync + 'static) {
        self.provider.on_destroy(hook);
    }
}

/// What Claude claims, and what lets a test stop a turn, change a chat's settings, mark the prompt cache, or report its
/// account's limits.
fn claims() -> protocol::capability::Capabilities {
    let mut claims = claimed();
    let ttls = vec![CacheTtl::FiveMinutes, CacheTtl::OneHour];
    claims.context.cache = Some(context::Cache { kind: context::CacheKind::Marked { ttls } });
    claims.turns.cancel = Some(turns::Cancel { stops: turns::CancelStops::Nothing });
    let (now, next_turn) = (Some(settings::Takes::Now), Some(settings::Takes::NextTurn));
    claims.prompts.steer = Some(protocol::capability::Claimed {});
    let live = settings::LiveChanges { model: next_turn, mode: now, effort: now, ..Default::default() };
    claims.settings.live_changes = Some(live);
    claims.account.limits = Some(protocol::capability::Claimed {});
    claims
}
