use std::path::Path;
use std::sync::{Arc, OnceLock, Weak};

use protocol::capability::{context, settings, turns};
use protocol::client::ApiError;
use protocol::model::{AgentDescription, CacheTtl, InstanceId, ProviderName, RepoUrl, WorkspaceId};
use protocol::provider::{ClonePersistence, WorkerFilesystem, WorkerMachines};
use protocol::worker::{ArchivedBranch, ArchivedBundle, ArchivedGit};
use providers::{Provider, WorkerEnvironment, WorkerReach};
use test_worker::{
    Call, ConnectWorker, InMemoryProvider, ProviderAsked, ScriptedAgents, WorkerAnswer, WorkerConfig, WorkerHandle,
    WorkerRegistry,
};

use super::super::Hub;
use super::super::base_images::Ages;
use super::super::doubles::in_memory_dial;
use super::super::tests::{claimed, described, hub_provided_in_memory, hub_reading_in_memory, reading_as_ada};
use super::turns::HeldTurns;
use crate::hub::read_and_linked;
use crate::incoming::InMemoryDial;

/// Beside the workspaces a test makes, it has `w`, whose worktree is at `/w`, with the chat `s`.
pub(in super::super) fn hub_with_stand_in_workers(dir: &Path) -> (Arc<Hub>, Arc<Asked>) {
    hub_with_environment(dir, WorkerEnvironment::HUB_MACHINE, vec![described()])
}

/// `set_up` changes the hub before anything else holds it.
pub(in super::super) fn hub_set_up_with_stand_in_workers(
    dir: &Path,
    set_up: impl FnOnce(&mut Hub),
) -> (Arc<Hub>, Arc<Asked>) {
    stand_ins(
        |provider| provider,
        |provider, dial| {
            let mut hub = hub_provided_in_memory(dir, provider, dial, vec![described()]);
            set_up(&mut hub);
            hub
        },
    )
}

pub(in super::super) fn hub_with_environment(
    dir: &Path,
    environment: WorkerEnvironment,
    agents: Vec<AgentDescription>,
) -> (Arc<Hub>, Arc<Asked>) {
    let set_up = |provider: InMemoryProvider| provider.with_environment(environment);
    stand_ins(set_up, |provider, dial| hub_provided_in_memory(dir, provider, dial, agents))
}

/// Its provider gives each workspace a machine that goes as the workspace is archived, and keeps base images.
pub(in super::super) fn hub_keeping_base_images(dir: &Path, ages: Ages) -> (Arc<Hub>, Arc<Asked>) {
    let separate = WorkerEnvironment {
        filesystem: WorkerFilesystem::Separate,
        clones: ClonePersistence::Ephemeral,
        machines: WorkerMachines::PerWorkspace,
    };
    let set_up = |provider: InMemoryProvider| provider.with_environment(separate).keeping_base_images();
    stand_ins(set_up, |provider, dial| {
        let mut hub = hub_provided_in_memory(dir, provider, dial, vec![described()]);
        hub.base_image_ages = ages;
        hub
    })
}

/// Reads GitHub at `api` as ada, with its repository `r` example/project on github.com. `again` opens the hub `dir`
/// has, as a restart does, with stand-ins that have been asked nothing yet, and ada's login heard of again, as a hub
/// hears of each as it starts.
pub(in super::super) fn hub_with_stand_in_workers_reading(
    dir: &Path,
    api: &str,
    again: bool,
) -> (Arc<Hub>, Arc<Asked>) {
    let made = |provider, dial: &InMemoryDial| hub_reading_in_memory(dir, provider, dial, api.to_string(), again);
    let (hub, asked) = stand_ins(|provider| provider, made);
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
    made: impl FnOnce(Arc<dyn Provider>, &InMemoryDial) -> Hub,
) -> (Arc<Hub>, Arc<Asked>) {
    let turns = HeldTurns::default();
    let agents = turns.agents();
    agents.set_capabilities(claims());
    let registry = WorkerRegistry::with_default(WorkerConfig {
        workspace_root: "/ws".into(),
        archive_bundle: Some(ArchivedGit {
            branches: vec![ArchivedBranch {
                name: "birch/start".into(),
                commit: "c0ffee".into(),
                origin_branch: Some("birch/start".into()),
            }],
            bundle: Some(ArchivedBundle::from(b"BODY".as_slice())),
            bundle_omitted: false,
        }),
        scripted: Some(agents.clone()),
        ..WorkerConfig::default()
    });
    let dial = in_memory_dial();
    let dialing = dial.clone();
    let connect: ConnectWorker = Arc::new(move |ticket, transport| dialing.dial(ticket, transport));
    let provider =
        set_up(InMemoryProvider::new(ProviderName::LOCAL, WorkerReach::Loopback, connect.clone(), registry.clone()));
    let asked_of_it = provider.asked();
    let hub = Arc::new(made(Arc::new(provider), &dial));
    dial.reaches(&hub);
    if hub.store.get_workspace(&"w".into()).unwrap().path.is_none() {
        hub.store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
    }
    let asked = Asked { provider: asked_of_it, connect, registry, agents, turns, hub: OnceLock::new() };
    let _ = asked.hub.set(Arc::downgrade(&hub));
    (hub, Arc::new(asked))
}

pub(in super::super) struct Asked {
    pub(in super::super) provider: Arc<ProviderAsked>,
    pub(in super::super) registry: WorkerRegistry,
    pub(in super::super) agents: ScriptedAgents,
    pub(super) turns: HeldTurns,
    connect: ConnectWorker,
    hub: OnceLock<Weak<Hub>>,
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

    /// Every `R` asked of any worker so far, in order. The hub doesn't wait for some, so a test has to.
    pub(in super::super) fn requests<R: Call>(&self) -> Vec<R> {
        self.registry.asked()
    }

    /// Has every worker answer each `R` with this first. `None` leaves one to the stand-in.
    pub(in super::super) fn on<R: Call>(
        &self,
        answer: impl Fn(&R) -> Option<Result<R::Reply, ApiError>> + Send + Sync + 'static,
    ) {
        self.registry.on(move |request| answer(request).map(WorkerAnswer::Now));
    }

    pub(in super::super) fn worker(&self, workspace: &WorkspaceId) -> WorkerHandle {
        self.registry.worker(&self.hub().store.get_workspace(workspace).expect("a workspace").instance_id)
    }

    pub(super) fn hub(&self) -> Arc<Hub> {
        self.hub.get().and_then(Weak::upgrade).expect("the test still has its hub")
    }

    pub(in super::super) fn credentials(&self, id: &InstanceId) -> Vec<protocol::worker::GithubCredential> {
        let sets = self.registry.worker(id).asked::<protocol::worker::GitCredentialSet>();
        sets.into_iter().map(|set| set.credential).collect()
    }
}

/// What Claude claims, and what lets a test stop a turn, change a chat's settings, mark the prompt cache, or report its
/// account's limits.
fn claims() -> protocol::capability::Capabilities {
    let mut claims = claimed();
    let ttls = vec![CacheTtl::FiveMinutes, CacheTtl::OneHour];
    claims.context.usage = Some(protocol::capability::Claimed {});
    claims.context.cache = Some(context::Cache { kind: context::CacheKind::Marked { ttls } });
    claims.turns.cancel = Some(turns::Cancel { stops: turns::CancelStops::Nothing });
    let (now, next_turn) = (Some(settings::Takes::Now), Some(settings::Takes::NextTurn));
    claims.prompts.steer = Some(protocol::capability::Claimed {});
    claims.asking.chat_questions = Some(protocol::capability::Claimed {});
    let live = settings::LiveChanges { model: next_turn, mode: now, effort: now, ..Default::default() };
    claims.settings.live_changes = Some(live);
    claims.account.limits = Some(protocol::capability::Claimed {});
    claims
}
