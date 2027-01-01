use std::collections::HashMap;
use std::sync::Arc;

use agent_interface::ModelSource;
use hub::store::{Store, StoreError};
use hub::{
    AgentOffer, BrowserBuilds, Clock, FilesInMemory, GithubConfig, GithubScript, GithubStandIn, Hub, HubChrome,
    InMemoryDial, InMemoryHub, Timers, UpdateFeed,
};
use parking_lot::Mutex;
use protocol::client::HubStart;
use protocol::dialing::HubAddress;
use protocol::model::{AgentDescription, AgentKind, LoginDescription, ProviderName};
use protocol::{Build, StampedBuild};
use providers::WorkerReach;
use test_worker::{ConnectWorker, InMemoryProvider, ScriptedAgents, WorkerConfig, WorkerRegistry};
use tool_sign_in::{CLIENT_DOCUMENT, ToolSignIn};

use crate::chosen::Chosen;
use crate::connections::Connections;
use crate::harness::TestHub;
use crate::runtime;
use crate::stand_ins::StandIns;
use crate::wire::{CLIENT_KEY, CLIENT_NAME, WireRules};

/// Build version reported by a default test hub so gallery pictures stay stable across builds.
pub const BUILD: &str = "1.0.0";
pub const BUILD_NUMBER: u64 = 2;

/// 1 November 2026, at 2 PM in UTC, which gallery pictures show times in.
pub(crate) const START_MS: i64 = 1_793_541_600_000;
pub(crate) const RECORD_GAP_MS: i64 = 60_000;
pub(crate) const EVENT_GAP_MS: i64 = 1_000;
pub(crate) const MINUTE_MS: i64 = 60_000;
pub const HOUR_MS: i64 = 60 * MINUTE_MS;
/// Later than any record a hub seeds, and on the same day, so a turn that ended says only its time.
pub const NOW_MS: i64 = START_MS + 60 * MINUTE_MS;

/// The key each worker's ticket says the hub has, which no worker of a test's hub reads.
const HUB_KEY: &str = "a-test-hubs-key";

/// Where a hub given no stand-in for GitHub has GitHub's API, which nothing serves, so a call that reaches it fails at
/// once.
const NO_GITHUB: &str = "http://127.0.0.1:9";

#[derive(Clone, Copy)]
pub struct HubBuild {
    pub version: &'static str,
    pub number: u64,
    pub start: HubStart,
}

impl Default for HubBuild {
    fn default() -> Self {
        Self { version: BUILD, number: BUILD_NUMBER, start: HubStart::ByHand }
    }
}

impl HubBuild {
    pub const fn older(version: &'static str, number: u64, on_demand: bool) -> Self {
        let start = if on_demand { HubStart::OnDemand } else { HubStart::ByHand };
        Self { version, number, start }
    }

    /// The default test build started on demand by the app.
    pub const fn on_demand() -> Self {
        Self { version: BUILD, number: BUILD_NUMBER, start: HubStart::OnDemand }
    }

    /// The default test build installed as a service, which updates itself, so its settings have a switch for that. It
    /// reads no update feed, so it never finds a release by itself.
    pub const fn as_service() -> Self {
        Self { version: BUILD, number: BUILD_NUMBER, start: HubStart::AsService }
    }
}

/// Whose relays the hub says it's on. It connects to none.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Relays {
    #[default]
    Roundhouses,
    Others,
}

/// Boot-time configuration for [`TestHub`]. Everything else is mutated live on the running [`TestHub`].
#[derive(Default)]
pub struct TestHubBuilder {
    build: HubBuild,
    clock: Option<Clock>,
    agents: Option<Vec<AgentOffer>>,
    github: Option<GithubStandIn>,
    github_script: Option<GithubScript>,
    scripted_agent: bool,
    no_browser: bool,
    relays: Relays,
    image_provider: bool,
    microsandboxes: Vec<ProviderName>,
}

impl TestHubBuilder {
    /// A second provider with its own image store, for exercising the project settings with a stand-in worker.
    #[must_use]
    pub fn with_image_provider(mut self) -> Self {
        self.image_provider = true;
        self
    }

    /// Start with this connection already configured so examples that display its ID stay reproducible.
    #[must_use]
    pub fn with_microsandbox(mut self, id: &str) -> Self {
        self.microsandboxes.push(id.into());
        self
    }

    #[must_use]
    pub fn build_info(mut self, build: HubBuild) -> Self {
        self.build = build;
        self
    }

    #[must_use]
    pub fn clock(mut self, clock: Clock) -> Self {
        self.clock = Some(clock);
        self
    }

    #[must_use]
    pub fn adapters(self, agents: impl IntoIterator<Item = (AgentDescription, ModelSource)>) -> Self {
        let offers = agents.into_iter().map(|(description, source)| match source {
            ModelSource::Static(catalog) => AgentOffer::static_models(description, catalog),
            ModelSource::Discoverable { direct } => AgentOffer::discoverable(description, direct),
        });
        self.agent_offers(offers.collect())
    }

    /// Keeps Claude available without a preflight stand-in for every provider and account.
    #[must_use]
    pub fn adapters_with_static_claude(
        self,
        agents: impl IntoIterator<Item = (AgentDescription, ModelSource)>,
    ) -> Self {
        self.adapters(agents.into_iter().map(|(description, source)| {
            let source = if description.kind == AgentKind::Claude {
                ModelSource::Static(protocol::fixtures::claude_models())
            } else {
                source
            };
            (description, source)
        }))
    }

    #[must_use]
    pub fn agent_offers(mut self, agents: Vec<AgentOffer>) -> Self {
        self.agents = Some(agents);
        self
    }

    /// Connects the hub to an already-running [`GithubStandIn`] loopback server, keeping it alive with the hub.
    #[must_use]
    pub fn github(mut self, stand_in: GithubStandIn) -> Self {
        self.github = Some(stand_in);
        self
    }

    /// Starts a [`GithubStandIn`] from `script` on the shared test runtime and wires the hub's GitHub client to it.
    #[must_use]
    pub fn github_script(mut self, script: GithubScript) -> Self {
        self.github_script = Some(script);
        self
    }

    /// Has this hub's scripted agents say each prompt back until a test says otherwise. Without it they never answer.
    #[must_use]
    pub fn scripted_agent(mut self) -> Self {
        self.scripted_agent = true;
        self
    }

    /// A hub that runs no browser, as on a machine Chrome for Testing has no build for, whose settings have no switch
    /// for one.
    #[must_use]
    pub fn runs_no_browser(mut self) -> Self {
        self.no_browser = true;
        self
    }

    /// A hub on relays Roundhouse doesn't run, whose settings can't turn on a public address.
    #[must_use]
    pub fn on_other_relays(mut self) -> Self {
        self.relays = Relays::Others;
        self
    }

    /// Starts the real in-memory [`Hub`] immediately, ready for live setup and client connections.
    #[expect(clippy::unwrap_used, reason = "test harness panics loudly on invalid build labels or memdb setup")]
    pub fn build(self) -> TestHub {
        let clock = self.clock.unwrap_or_else(|| Clock::fixed(NOW_MS));
        let agents = self.agents.unwrap_or_else(|| vec![default_claude()]);
        let github_stand_in =
            self.github.or_else(|| self.github_script.map(|s| runtime::block_on(GithubStandIn::with(s))));
        let github_config = github_stand_in.as_ref().map(|stand_in| GithubConfig::at(stand_in.api()));

        let scripted = if self.scripted_agent { ScriptedAgents::new() } else { ScriptedAgents::silent() };
        let registry = WorkerRegistry::with_default(WorkerConfig {
            build: Some(self.build.version.to_string()),
            scripted: Some(scripted.clone()),
            ..WorkerConfig::default()
        });
        let stand_ins = StandIns::new();
        let browser_dir = (!self.no_browser).then(|| tempfile::tempdir().unwrap());
        // Its listing is where nothing listens, so a hub whose browser is turned on asks nobody for a build.
        let browser = browser_dir.as_ref().and_then(|dir| BrowserBuilds::from_env(|_| None).kept_in(dir.path().into()));
        let mut config = build_hub_config(
            self.build,
            Store::in_memory(clock.clone(), hub::store::migrated_for_memory()).unwrap(),
            agents,
            github_config,
            (registry.clone(), self.image_provider),
            &stand_ins,
            browser,
        );
        config.on_roundhouses_relays = self.relays == Relays::Roundhouses;
        let service = (self.build.start == HubStart::AsService).then(|| tempfile::tempdir().unwrap());
        config.update_feed = service.as_ref().map(|dir| (UpdateFeed::unserved(), dir.path().to_owned()));
        for id in self.microsandboxes {
            let provider = config.create_provider.as_ref().unwrap()(id.as_str());
            config.extra_providers.push((provider, Some("microsandbox")));
        }
        let files = config.files.clone();
        let hub = runtime::block_on(Hub::in_memory(config)).unwrap();
        let credential_notices = {
            let _entered = runtime::handle().enter();
            hub.spawn_credential_notices()
        };
        let wire = WireRules::default();
        wire.following.attach_hub(Arc::clone(&hub));

        let test = TestHub {
            hub,
            clock,
            wire,
            registry,
            github_stand_in,
            stand_ins,
            files,
            credential_notices,
            catalog_watcher: Mutex::new(None),
            connections: Connections::default(),
            scripted,
            chosen: Chosen::default(),
            attachment_bytes: Mutex::new(HashMap::new()),
            _browser_dir: browser_dir,
            kept: Mutex::new(Vec::new()),
        };
        if let Some(dir) = service {
            test.keep_alive(dir);
        }
        test
    }
}

/// A hub that can be dropped and reopened on the same store. The full harness stops workers
/// and forgets their keys on drop, which would turn a restart into a shutdown.
pub async fn hub_on_store(store: Store) -> Result<Arc<Hub>, StoreError> {
    Hub::in_memory(build_hub_config(
        HubBuild::default(),
        store,
        vec![],
        None,
        (WorkerRegistry::default(), false),
        &StandIns::new(),
        None,
    ))
    .await
}

#[expect(clippy::unwrap_used, reason = "test harness panics loudly on invalid build labels")]
fn build_hub_config(
    hub_build: HubBuild,
    store: Store,
    agents: Vec<AgentOffer>,
    github: Option<GithubConfig>,
    (registry, image_provider): (WorkerRegistry, bool),
    stand_ins: &StandIns,
    browser: Option<HubChrome>,
) -> InMemoryHub {
    let build = Build::from(StampedBuild::new(hub_build.version, hub_build.number).unwrap());
    let dial = InMemoryDial::new(HubAddress { key: HUB_KEY.to_string(), relay: None, direct: Vec::new() });
    let dial_for_provider = dial.clone();
    let connect: ConnectWorker = Arc::new(move |ticket, transport| dial_for_provider.dial(ticket, transport));
    let local = Arc::new(InMemoryProvider::new(
        ProviderName::LOCAL,
        WorkerReach::Loopback,
        Arc::clone(&connect),
        registry.clone(),
    ));
    let remote = InMemoryProvider::new("remote", WorkerReach::Relayed, connect.clone(), registry.clone());
    let remote = Arc::new(if image_provider { remote.keeping_base_images() } else { remote });
    InMemoryHub {
        build,
        store,
        agents,
        start: hub_build.start,
        timers: Timers::FOR_TESTS,
        provider: local,
        extra_providers: vec![(remote, image_provider.then_some("microsandbox"))],
        create_provider: Some(Arc::new(move |name| {
            Arc::new(
                InMemoryProvider::new(name, WorkerReach::Relayed, connect.clone(), registry.clone())
                    .keeping_base_images(),
            )
        })),
        github: github.unwrap_or_else(|| GithubConfig::at(NO_GITHUB.to_string())),
        gh: stand_ins.gh.clone(),
        ssh: stand_ins.ssh.clone(),
        pairing: stand_ins.pairing.clone(),
        tool_sign_in: ToolSignIn::offline(CLIENT_DOCUMENT),
        browser,
        update_feed: None,
        dial,
        files: listing_the_client(),
        on_roundhouses_relays: true,
    }
}

/// Lists the key every connection's client is admitted by, as the app lists itself on the hub's machine.
fn listing_the_client() -> FilesInMemory {
    let files = FilesInMemory::default();
    files.client_list.list(CLIENT_KEY, CLIENT_NAME);
    files
}

pub(crate) fn default_claude() -> AgentOffer {
    let description = AgentDescription {
        sign_in: None,
        login: Some(LoginDescription {
            made_with: "claude setup-token".into(),
            lasts_ms: Some(365 * 24 * 60 * 60 * 1000),
        }),
        ..protocol::fixtures::claude()
    };
    AgentOffer::static_models(description, protocol::fixtures::claude_models())
}
